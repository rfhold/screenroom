use screenroom_backend::{
    Uuid,
    access::{self, Principal},
    chrono::{DateTime, Utc},
    sqlx::{self, PgConnection, PgPool, Row, postgres::PgRow},
};
use screenroom_proto::user::v1::{DeviceAction, DeviceInfo, DeviceView};
use tonic::Status;

fn db(_: sqlx::Error) -> Status {
    Status::internal("Device request failed")
}
fn denied() -> Status {
    Status::permission_denied("Device unavailable")
}
fn stale() -> Status {
    Status::failed_precondition("Device or playback session changed")
}
fn invalid() -> Status {
    Status::invalid_argument("Invalid device action")
}
fn uuid(value: &str) -> Result<Uuid, Status> {
    value.parse().map_err(|_| invalid())
}
fn text(value: &str, max: usize) -> bool {
    value.chars().count() <= max && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy)]
struct Device {
    id: Uuid,
    user: Uuid,
    effective: Uuid,
    household: Option<Uuid>,
    manager: bool,
    shared: bool,
    allow: bool,
}

#[derive(Debug, PartialEq)]
struct Rights {
    control: bool,
    stop: bool,
}

impl Device {
    fn rights(&self, user: Uuid, household: Option<Uuid>, shared: bool, allow: bool) -> Rights {
        let same = self.household.is_some() && self.household == household;
        let control = self.user == user || (same && (shared || allow));
        Rights {
            control,
            stop: control || (same && self.manager),
        }
    }

    fn permits(&self, target: &Device, operation: &str) -> bool {
        let rights = self.rights(target.user, target.household, target.shared, target.allow);
        if operation == "stop" {
            rights.stop
        } else {
            rights.control
        }
    }
}

pub(crate) async fn connect(
    pool: &PgPool,
    actor: &Principal,
    a: DeviceAction,
) -> Result<DeviceView, Status> {
    let mode =
        access::mode().map_err(|_| Status::failed_precondition("Invalid authentication mode"))?;
    let mut tx = pool.begin().await.map_err(db)?;
    let other = match a.operation.as_str() {
        "list" => None,
        "pulse" => sqlx::query_scalar::<_, Uuid>(
            "SELECT sender FROM identity.device_commands WHERE target=$1",
        )
        .bind(actor.device_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?,
        "share" | "allow" | "revoke" | "play" | "stop" | "pause" | "resume" | "seek" => {
            Some(uuid(&a.target)?)
        }
        _ => return Err(invalid()),
    };
    // Lock both sides in stable order. A pulse may consume only the sender it locked.
    let devices=sqlx::query("SELECT d.id,d.user_id,d.shared,d.allow_control,a.household_id,a.manager,
        CASE WHEN a.shared_history THEN h.shared_user_id ELSE a.user_id END AS effective
        FROM identity.devices d JOIN identity.accounts a ON a.user_id=d.user_id
        JOIN identity.users u ON u.id=a.user_id LEFT JOIN identity.households h ON h.id=a.household_id
        WHERE d.id IN ($1,$2) AND d.expires_at>clock_timestamp() AND a.mode=$3 AND u.state='enabled'
        ORDER BY a.user_id,d.id FOR UPDATE OF a,d FOR SHARE OF u")
        .bind(actor.device_id).bind(other).bind(mode)
        .map(|r:PgRow|Device{id:r.get("id"),user:r.get("user_id"),effective:r.get("effective"),
            household:r.get("household_id"),manager:r.get("manager"),shared:r.get("shared"),allow:r.get("allow_control")})
        .fetch_all(&mut *tx).await.map_err(db)?;
    let me = devices
        .iter()
        .find(|d| {
            d.id == actor.device_id && d.user == actor.user_id && d.effective == actor.effective_id
        })
        .ok_or_else(|| Status::unauthenticated("Session expired"))?;
    let peer = devices.iter().find(|d| Some(d.id) == other);
    let mut result = DeviceView::default();
    match a.operation.as_str() {
        "list" => result = list(&mut tx, me, mode).await?,
        "pulse" => {
            let session = pulse(&mut tx, me, &a).await?;
            if let Some(sender) = peer {
                result.command = receive(&mut tx, me, sender, session, a.duration_ms).await?;
            }
        }
        "share" | "allow" | "revoke" => {
            let target = peer.filter(|d| d.user == me.user).ok_or_else(denied)?;
            if a.operation == "revoke" {
                sqlx::query("DELETE FROM identity.devices WHERE id=$1")
                    .bind(target.id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db)?;
            } else {
                let enabled = match a.state.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(invalid()),
                };
                if enabled && me.household.is_none() {
                    return Err(denied());
                }
                let sql = if a.operation == "share" {
                    "UPDATE identity.devices SET shared=$2,updated_at=clock_timestamp() WHERE id=$1"
                } else {
                    "UPDATE identity.devices SET allow_control=$2,updated_at=clock_timestamp() WHERE id=$1"
                };
                sqlx::query(sql)
                    .bind(target.id)
                    .bind(enabled)
                    .execute(&mut *tx)
                    .await
                    .map_err(db)?;
                if !enabled {
                    sqlx::query("DELETE FROM identity.device_commands WHERE target=$1")
                        .bind(target.id)
                        .execute(&mut *tx)
                        .await
                        .map_err(db)?;
                }
            }
        }
        _ => send(&mut tx, me, peer.ok_or_else(denied)?, &a).await?,
    }
    tx.commit().await.map_err(db)?;
    Ok(result)
}

async fn pulse(
    conn: &mut PgConnection,
    me: &Device,
    a: &DeviceAction,
) -> Result<Option<Uuid>, Status> {
    let name = a.name.trim();
    if name.is_empty() || !text(name, 100) {
        return Err(invalid());
    }
    let session = match a.state.as_str() {
        "idle" if a.session_id.is_empty() => None,
        "playing" | "paused"
            if !a.item_id.is_empty() && (a.duration_ms == 0 || a.position_ms <= a.duration_ms) =>
        {
            let id = uuid(&a.session_id)?;
            let saved=sqlx::query("INSERT INTO identity.device_history AS h
                (session_id,device_id,device_name,user_id,household_id,item_id,title,position_ms,duration_ms)
                SELECT id,$2,$3,$4,$5,item_id,title,$6,$7 FROM identity.live_playback
                WHERE id=$1 AND user_id=$8 AND item_id=$9 AND app_device=$2::uuid::text
                ON CONFLICT(session_id) DO UPDATE SET position_ms=excluded.position_ms,
                duration_ms=excluded.duration_ms,updated_at=clock_timestamp()
                WHERE h.device_id=excluded.device_id AND h.user_id=excluded.user_id
                AND h.household_id IS NOT DISTINCT FROM excluded.household_id")
                .bind(id).bind(me.id).bind(name).bind(me.user).bind(me.household)
                .bind(i64::from(a.position_ms)).bind(i64::from(a.duration_ms)).bind(me.effective).bind(&a.item_id)
                .execute(&mut *conn).await.map_err(db)?;
            if saved.rows_affected() != 1 {
                return Err(stale());
            }
            Some(id)
        }
        _ => return Err(invalid()),
    };
    sqlx::query("UPDATE identity.devices SET name=$2,pulse_at=clock_timestamp(),session_id=$3,playback_state=$4 WHERE id=$1")
        .bind(me.id).bind(name).bind(session).bind(&a.state).execute(conn).await.map_err(db)?;
    Ok(session)
}

async fn playable(conn: &mut PgConnection, item: &str) -> Result<bool, Status> {
    sqlx::query_scalar("SELECT EXISTS(SELECT FROM personal.watch_targets t JOIN catalog.sources s ON s.id=t.source_id
        WHERE t.public_id=$1 AND t.kind IN ('movie','episode') AND s.state='enabled' AND s.provider='jellyfin')")
        .bind(item).fetch_one(conn).await.map_err(db)
}

async fn send(
    conn: &mut PgConnection,
    me: &Device,
    target: &Device,
    a: &DeviceAction,
) -> Result<(), Status> {
    if !me.permits(target, &a.operation) {
        return Err(denied());
    }
    let (active, duration): (Option<Uuid>, Option<i64>) =
        sqlx::query_as("SELECT session_id,duration_ms FROM identity.online_devices WHERE id=$1")
            .bind(target.id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(db)?
            .ok_or_else(stale)?;
    let mut item = "";
    let mut message = "";
    let mut position = 0;
    let session = if a.operation == "play" {
        if a.item_id.is_empty() || !text(&a.item_id, 512) || !playable(conn, &a.item_id).await? {
            return Err(invalid());
        }
        item = &a.item_id;
        None
    } else {
        if Some(uuid(&a.session_id)?) != active {
            return Err(stale());
        }
        if a.operation == "stop" {
            if !text(&a.message, 300) {
                return Err(invalid());
            }
            message = a.message.trim();
        }
        if a.operation == "seek" {
            position = i64::from(a.position_ms);
            if duration.is_some_and(|d| d > 0 && position > d) {
                return Err(invalid());
            }
        }
        active
    };
    sqlx::query(
        "DELETE FROM identity.device_commands WHERE target=$1 AND expires_at<=clock_timestamp()",
    )
    .bind(target.id)
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    let queued=sqlx::query("INSERT INTO identity.device_commands(target,sender,operation,session_id,item_id,message,position_ms)
        VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING")
        .bind(target.id).bind(me.id).bind(&a.operation).bind(session).bind(item).bind(message).bind(position)
        .execute(conn).await.map_err(db)?;
    if queued.rows_affected() == 0 {
        return Err(Status::already_exists("Device command pending"));
    }
    Ok(())
}

async fn receive(
    conn: &mut PgConnection,
    me: &Device,
    sender: &Device,
    session: Option<Uuid>,
    duration: u32,
) -> Result<Option<DeviceAction>, Status> {
    let Some(r)=sqlx::query("DELETE FROM identity.device_commands WHERE target=$1 AND sender=$2
        RETURNING operation,session_id,item_id,message,position_ms,expires_at>clock_timestamp() AS fresh")
        .bind(me.id).bind(sender.id).fetch_optional(&mut *conn).await.map_err(db)? else{return Ok(None)};
    let operation: String = r.get("operation");
    let bound: Option<Uuid> = r.get("session_id");
    let item_id: String = r.get("item_id");
    let position_ms = r.get::<i64, _>("position_ms") as u32;
    if !r.get::<bool, _>("fresh")
        || !sender.permits(me, &operation)
        || (operation != "play" && bound != session)
        || (operation == "seek" && duration != 0 && position_ms > duration)
        || (operation == "play" && !playable(conn, &item_id).await?)
    {
        return Ok(None);
    }
    Ok(Some(DeviceAction {
        operation,
        target: me.id.to_string(),
        item_id,
        message: r.get("message"),
        position_ms,
        session_id: bound.map(|id| id.to_string()).unwrap_or_default(),
        ..Default::default()
    }))
}

fn info(r: &PgRow) -> DeviceInfo {
    DeviceInfo {
        id: r.get::<Uuid, _>("id").to_string(),
        name: r.get("name"),
        user_id: r.get::<Uuid, _>("user_id").to_string(),
        user_name: r.get("display_name"),
        updated: r.get::<DateTime<Utc>, _>("updated").to_rfc3339(),
        ..Default::default()
    }
}

fn activity(info: &mut DeviceInfo, r: &PgRow) {
    info.item_id = r.get("item_id");
    info.title = r.get("title");
    info.position_ms = r.get::<i64, _>("position_ms") as u32;
    info.duration_ms = r.get::<i64, _>("duration_ms") as u32;
}

async fn list(conn: &mut PgConnection, me: &Device, mode: &str) -> Result<DeviceView, Status> {
    let devices = sqlx::query(
        "SELECT *,pulse_at AS updated FROM identity.online_devices WHERE mode=$1
        AND (user_id=$2 OR (household_id=$3 AND (shared OR allow_control OR $4)))
        ORDER BY pulse_at DESC,id LIMIT 200",
    )
    .bind(mode)
    .bind(me.user)
    .bind(me.household)
    .bind(me.manager)
    .map(|r: PgRow| {
        let mut row = info(&r);
        row.shared = r.get("shared");
        row.allow_control = r.get("allow_control");
        let rights = me.rights(
            r.get("user_id"),
            r.get("household_id"),
            row.shared,
            row.allow_control,
        );
        row.can_control = rights.control;
        row.state = r.get("state");
        if let Some(id) = r.get::<Option<Uuid>, _>("session_id") {
            row.can_stop = rights.stop;
            row.session_id = id.to_string();
            activity(&mut row, &r);
        }
        row
    })
    .fetch_all(&mut *conn)
    .await
    .map_err(db)?;
    let history = sqlx::query(
        "SELECT h.*,h.device_id AS id,h.device_name AS name,u.display_name,h.updated_at AS updated
        FROM identity.device_history h JOIN identity.users u ON u.id=h.user_id
        JOIN identity.accounts a ON a.user_id=h.user_id
        WHERE a.mode=$1 AND (h.user_id=$2 OR ($4 AND h.household_id=$3 AND a.household_id=$3))
        ORDER BY h.updated_at DESC,h.session_id LIMIT 50",
    )
    .bind(mode)
    .bind(me.user)
    .bind(me.household)
    .bind(me.manager)
    .map(|r: PgRow| {
        let mut row = info(&r);
        activity(&mut row, &r);
        row
    })
    .fetch_all(conn)
    .await
    .map_err(db)?;
    Ok(DeviceView {
        devices,
        history,
        command: None,
    })
}

#[cfg(test)]
mod tests;
