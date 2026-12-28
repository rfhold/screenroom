use screenroom_backend::{
    Uuid,
    access::{Principal, mode},
    chrono,
    sqlx::{self, PgConnection, PgPool},
};
use screenroom_proto::user::v1::{AccountAction, AccountMember, AccountView, LibraryStatus, User};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tonic::Status;

mod settings;
#[cfg(test)]
mod tests;

fn db(_: sqlx::Error) -> Status {
    Status::internal("account storage unavailable")
}

fn require(ok: bool) -> Result<(), Status> {
    ok.then_some(())
        .ok_or_else(|| Status::permission_denied("account operation unavailable"))
}

fn id(value: &str) -> Result<Uuid, Status> {
    Uuid::parse_str(value).map_err(|_| Status::invalid_argument("invalid account or household id"))
}

fn name(value: &str) -> Result<&str, Status> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 || value.chars().any(char::is_control) {
        return Err(Status::invalid_argument("invalid name"));
    }
    Ok(value)
}

pub(crate) async fn manage(
    pool: &PgPool,
    actor: &Principal,
    a: AccountAction,
) -> Result<AccountView, Status> {
    let mode = mode().map_err(|_| Status::failed_precondition("invalid authentication mode"))?;
    let mut tx = pool.begin().await.map_err(db)?;
    let mut invitation = String::new();
    if a.operation == "view" {
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(db)?;
    } else {
        // Share the registration lock so invite redemption cannot race last-manager checks.
        sqlx::query("SELECT pg_advisory_xact_lock(612300002)")
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        let (admin, manager, home, shared) = sqlx::query_as::<_, (bool, bool, Option<Uuid>, bool)>(
            "SELECT a.admin,a.manager,a.household_id,d.shared FROM identity.accounts a
             JOIN identity.users u ON u.id=a.user_id JOIN identity.devices d ON d.user_id=a.user_id
             WHERE a.user_id=$1 AND a.mode=$2 AND u.state='enabled' AND d.id=$3
             AND d.expires_at>clock_timestamp() FOR UPDATE OF a,d",
        )
        .bind(actor.user_id)
        .bind(mode)
        .bind(actor.device_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?
        .ok_or_else(expired)?;
        require(home == actor.household_id)?;
        let manages = admin || (manager && home.is_some());
        match a.operation.as_str() {
            "create" => {
                require(home.is_none())?;
                let label = name(&a.value)?;
                sqlx::query(
                    "WITH profile AS (INSERT INTO identity.users(public_id,display_name)
                     VALUES(gen_random_uuid()::text,$1) RETURNING id),
                     home AS (INSERT INTO identity.households(name,shared_user_id,mode)
                     SELECT $1,id,$2 FROM profile RETURNING id)
                     UPDATE identity.accounts SET household_id=home.id,manager=true,shared_history=false
                     FROM home WHERE user_id=$3")
                    .bind(label).bind(mode).bind(actor.user_id).execute(&mut *tx).await.map_err(db)?;
                reset_devices(&mut tx, actor.user_id, Some(actor.device_id)).await?;
            }
            "rename" => {
                require(manages && home.is_some())?;
                sqlx::query(
                    "WITH home AS (UPDATE identity.households SET name=$1 WHERE id=$2
                    RETURNING shared_user_id) UPDATE identity.users SET display_name=$1
                    FROM home WHERE id=home.shared_user_id",
                )
                .bind(name(&a.value)?)
                .bind(home)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
            }
            "invite" => {
                require(manages)?;
                invitation = Uuid::new_v4().simple().to_string();
                sqlx::query(
                    "INSERT INTO identity.invites(code_hash,household_id,mode,expires_at,issuer)
                     VALUES($1,$2,$3,clock_timestamp()+interval '24 hours',$4)",
                )
                .bind(Sha256::digest(invitation.as_bytes()).to_vec())
                .bind(home)
                .bind(mode)
                .bind(actor.user_id)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
            }
            "history" => {
                require(!a.enabled || home.is_some())?;
                sqlx::query("UPDATE identity.accounts SET shared_history=$1 WHERE user_id=$2")
                    .bind(a.enabled)
                    .bind(actor.user_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db)?;
            }
            "defaults" => {
                let (query, target) = match a.target.as_str() {
                    "household" => {
                        require(manages && home.is_some())?;
                        (
                            "UPDATE identity.households SET defaults=$1 WHERE id=$2",
                            home,
                        )
                    }
                    "user" => (
                        "UPDATE identity.accounts SET defaults=$1 WHERE user_id=$2",
                        Some(actor.user_id),
                    ),
                    "device" => (
                        "UPDATE identity.devices SET defaults=$1 WHERE id=$2",
                        Some(actor.device_id),
                    ),
                    _ => return Err(Status::invalid_argument("invalid settings scope")),
                };
                sqlx::query(query)
                    .bind(settings::encode(a.settings)?)
                    .bind(target)
                    .execute(&mut *tx)
                    .await
                    .map_err(db)?;
            }
            "admin" | "manager" | "enabled" | "move" | "name" => {
                let target = id(&a.target)?;
                let own = target == actor.user_id;
                let (other_home, is_admin, is_manager, enabled) =
                    sqlx::query_as::<_, (Option<Uuid>, bool, bool, bool)>(
                        "SELECT a.household_id,a.admin,a.manager,u.state='enabled'
                    FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id
                    WHERE a.user_id=$1 AND a.mode=$2 FOR UPDATE OF a,u",
                    )
                    .bind(target)
                    .bind(mode)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db)?
                    .ok_or_else(|| Status::permission_denied("account operation unavailable"))?;
                let local_manager = manager && home.is_some() && home == other_home && !is_admin;
                match a.operation.as_str() {
                    "name" => {
                        require(own || admin)?;
                        sqlx::query("UPDATE identity.users SET display_name=$1 WHERE id=$2")
                            .bind(name(&a.value)?)
                            .bind(target)
                            .execute(&mut *tx)
                            .await
                            .map_err(db)?;
                    }
                    "move" => {
                        let dest = (!a.value.is_empty()).then(|| id(&a.value)).transpose()?;
                        require(
                            admin || (dest.is_none() && (own || (local_manager && !is_manager))),
                        )?;
                        require(!own || !shared)?;
                        if let Some(dest) = dest {
                            require(sqlx::query_scalar("SELECT EXISTS(SELECT FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id WHERE a.household_id=$1 AND a.mode=$2 AND a.manager AND u.state='enabled')")
                                .bind(dest).bind(mode).fetch_one(&mut *tx).await.map_err(db)?)?;
                        }
                        if dest != other_home {
                            protect_manager(
                                &mut tx,
                                target,
                                other_home,
                                is_manager && enabled,
                                false,
                            )
                            .await?;
                            sqlx::query("UPDATE identity.accounts SET household_id=$1,manager=false,shared_history=false WHERE user_id=$2")
                                .bind(dest).bind(target).execute(&mut *tx).await.map_err(db)?;
                            reset_devices(&mut tx, target, own.then_some(actor.device_id)).await?;
                            revoke_invites(&mut tx, target).await?;
                        }
                    }
                    operation => {
                        require(admin || (operation == "manager" && local_manager))?;
                        if operation == "manager" {
                            require(other_home.is_some())?;
                        }
                        if operation == "enabled" {
                            require(!own || a.enabled)?;
                            if a.enabled && !enabled && !is_manager && other_home.is_some() {
                                protect_manager(&mut tx, target, other_home, true, true).await?;
                            }
                        }
                        if !a.enabled && enabled {
                            if is_admin && operation != "manager" {
                                let another:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM identity.accounts a
                                    JOIN identity.users u ON u.id=a.user_id WHERE a.mode=$1 AND a.admin
                                    AND u.state='enabled' AND a.user_id<>$2)")
                                    .bind(mode).bind(target).fetch_one(&mut *tx).await.map_err(db)?;
                                if !another {
                                    return Err(Status::failed_precondition(
                                        "last server administrator",
                                    ));
                                }
                            }
                            protect_manager(
                                &mut tx,
                                target,
                                other_home,
                                is_manager && operation != "admin",
                                operation == "manager",
                            )
                            .await?;
                        }
                        let query=match operation {
                            "admin"=>"UPDATE identity.accounts SET admin=$1 WHERE user_id=$2",
                            "manager"=>"UPDATE identity.accounts SET manager=$1 WHERE user_id=$2",
                            _=>"UPDATE identity.users SET state=CASE WHEN $1 THEN 'enabled' ELSE 'disabled' END,
                                updated_at=clock_timestamp() WHERE id=$2",
                        };
                        sqlx::query(query)
                            .bind(a.enabled)
                            .bind(target)
                            .execute(&mut *tx)
                            .await
                            .map_err(db)?;
                        if !a.enabled {
                            revoke_invites(&mut tx, target).await?;
                            if operation == "enabled" {
                                reset_devices(&mut tx, target, None).await?;
                            }
                        }
                    }
                }
            }
            _ => return Err(Status::invalid_argument("invalid account operation")),
        }
    }
    let result = view(&mut tx, actor, mode, invitation).await?;
    tx.commit().await.map_err(db)?;
    Ok(result)
}

fn expired() -> Status {
    Status::unauthenticated("session expired")
}

async fn protect_manager(
    c: &mut PgConnection,
    target: Uuid,
    home: Option<Uuid>,
    losing: bool,
    staying: bool,
) -> Result<(), Status> {
    if losing
        && sqlx::query_scalar::<_, bool>(
            "SELECT ($3 OR count(*)>0) AND NOT coalesce(bool_or(a.manager),false)
        FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id
        WHERE a.household_id=$1 AND a.user_id<>$2 AND u.state='enabled'",
        )
        .bind(home)
        .bind(target)
        .bind(staying)
        .fetch_one(c)
        .await
        .map_err(db)?
    {
        return Err(Status::failed_precondition(
            "assign another household manager first",
        ));
    }
    Ok(())
}

async fn revoke_invites(c: &mut PgConnection, target: Uuid) -> Result<(), Status> {
    sqlx::query("DELETE FROM identity.invites WHERE issuer=$1")
        .bind(target)
        .execute(c)
        .await
        .map_err(db)?;
    Ok(())
}

async fn reset_devices(
    c: &mut PgConnection,
    target: Uuid,
    keep: Option<Uuid>,
) -> Result<(), Status> {
    sqlx::query(
        "UPDATE identity.devices SET shared=false,allow_control=false,
        expires_at=CASE WHEN id=$2 THEN expires_at ELSE least(expires_at,clock_timestamp()) END
        WHERE user_id=$1",
    )
    .bind(target)
    .bind(keep)
    .execute(c)
    .await
    .map_err(db)?;
    Ok(())
}

async fn view(
    c: &mut PgConnection,
    actor: &Principal,
    mode: &str,
    invitation: String,
) -> Result<AccountView, Status> {
    let (admin,home,household,shared_user,shared_history,h,u,d)=sqlx::query_as::<_,(bool,Option<Uuid>,Option<String>,Option<Uuid>,bool,Option<Value>,Value,Value)>(
        "SELECT a.admin,a.household_id,h.name,h.shared_user_id,a.shared_history,h.defaults,a.defaults,d.defaults
        FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id
        JOIN identity.devices d ON d.user_id=a.user_id LEFT JOIN identity.households h ON h.id=a.household_id
        WHERE a.user_id=$1 AND d.id=$2 AND a.mode=$3 AND u.state='enabled' AND d.expires_at>clock_timestamp()")
        .bind(actor.user_id).bind(actor.device_id).bind(mode).fetch_optional(&mut *c).await.map_err(db)?.ok_or_else(expired)?;
    let effective = if shared_history {
        shared_user.ok_or_else(expired)?
    } else {
        actor.user_id
    };
    let profile_revision = sqlx::query_scalar(
        "SELECT encode(sha256(uuid_send(id) || timestamptz_send(updated_at)), 'hex')
         FROM identity.users WHERE id=$1 AND state='enabled'",
    )
    .bind(effective)
    .fetch_optional(&mut *c)
    .await
    .map_err(db)?
    .ok_or_else(expired)?;
    let mut result = AccountView {
        profile_revision,
        household: household.unwrap_or_default(),
        shared_user_id: shared_user.map(|x| x.to_string()).unwrap_or_default(),
        device_id: actor.device_id.to_string(),
        invitation,
        shared_history,
        ..Default::default()
    };
    settings::apply(&mut result, h.unwrap_or_default(), u, d);
    for (id, name, is_admin, manager, enabled, household_id) in
        sqlx::query_as::<_, (Uuid, String, bool, bool, bool, Option<Uuid>)>(
            "SELECT a.user_id,u.display_name,a.admin,a.manager,u.state='enabled',a.household_id
         FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id WHERE a.mode=$1
         AND ($2 OR a.user_id=$3 OR a.household_id=$4) ORDER BY u.display_name,u.id",
        )
        .bind(mode)
        .bind(admin)
        .bind(actor.user_id)
        .bind(home)
        .fetch_all(&mut *c)
        .await
        .map_err(db)?
    {
        let member = AccountMember {
            id: id.to_string(),
            name,
            admin: is_admin,
            manager,
            enabled,
            household_id: household_id.map(|x| x.to_string()).unwrap_or_default(),
        };
        if id == actor.user_id {
            result.me = Some(member.clone());
        }
        if home.is_some() && household_id == home {
            result.members.push(member.clone());
        }
        if admin {
            result.users.push(member);
        }
    }
    if admin {
        for (id, display_name) in sqlx::query_as::<_, (String, String)>(
            "SELECT id::text,name FROM identity.households WHERE mode=$1 ORDER BY name,id",
        )
        .bind(mode)
        .fetch_all(&mut *c)
        .await
        .map_err(db)?
        {
            result.households.push(User { id, display_name });
        }
    }
    for (id,name,status,last_sync) in sqlx::query_as::<_,(String,String,String,Option<chrono::DateTime<chrono::Utc>>)>(
        "SELECT public_id,title,CASE WHEN source_state='disabled' OR library_state='disabled' THEN 'disabled'
        ELSE coalesce(sync_state,'pending') END,finished_at FROM identity.library_status
        WHERE $1 OR (source_state='enabled' AND library_state='enabled') ORDER BY title,public_id")
        .bind(admin).fetch_all(c).await.map_err(db)? {
        result.libraries.push(LibraryStatus{id,name,status,last_sync:last_sync.map(|x|x.to_rfc3339()).unwrap_or_default()});
    }
    Ok(result)
}
