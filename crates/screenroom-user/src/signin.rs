use screenroom_backend::{
    Uuid,
    access::{self, Principal},
    sqlx::{self, PgConnection, PgPool},
};
use screenroom_proto::user::v1::{SignInAction, SignInResult, User};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tonic::Status;
use webauthn_rs::prelude::Url;

mod oidc;
mod passkey;
#[cfg(test)]
mod tests;

fn unavailable<T>(_: T) -> Status {
    Status::unavailable("Sign-in service unavailable")
}
fn denied() -> Status {
    Status::unauthenticated("Sign-in failed or expired")
}
fn config() -> Status {
    Status::failed_precondition("Sign-in is not configured")
}
fn env(key: &str) -> Result<String, Status> {
    std::env::var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(config)
}
fn origin() -> Result<Url, Status> {
    parse_origin(&env("SCREENROOM_PUBLIC_URL")?)
}
fn parse_origin(s: &str) -> Result<Url, Status> {
    let u = Url::parse(s).map_err(|_| config())?;
    if u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path() != "/"
        || !(u.scheme() == "https"
            || u.scheme() == "http"
                && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err(config());
    }
    Ok(u)
}
fn hash(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
fn secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
fn name(s: &str) -> Result<&str, Status> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 100 || s.chars().any(char::is_control) {
        return Err(Status::invalid_argument("Invalid name"));
    }
    Ok(s)
}

#[derive(Serialize, Deserialize)]
enum Grant {
    First,
    Invite(Vec<u8>),
    Provider,
}
async fn fresh(db: &mut PgConnection, mode: &str) -> Result<bool, Status> {
    sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM identity.accounts WHERE mode=$1)")
        .bind(mode)
        .fetch_one(db)
        .await
        .map_err(unavailable)
}
async fn grant(pool: &PgPool, mode: &str, code: &str) -> Result<Grant, Status> {
    let mut db = pool.acquire().await.map_err(unavailable)?;
    if fresh(&mut db, mode).await? {
        if !bool::from(hash(code).ct_eq(&hash(&env("SCREENROOM_ADMIN_CLAIM")?))) {
            return Err(denied());
        }
        Ok(Grant::First)
    } else if mode == "oidc" && code.is_empty() {
        Ok(Grant::Provider)
    } else {
        let digest = hash(code);
        sqlx::query(
            "SELECT FROM identity.invites WHERE mode=$1 AND code_hash=$2 AND expires_at>now()",
        )
        .bind(mode)
        .bind(&digest)
        .fetch_optional(&mut *db)
        .await
        .map_err(unavailable)?
        .ok_or_else(denied)?;
        Ok(Grant::Invite(digest))
    }
}

async fn lock_registration(db: &mut PgConnection) -> Result<(), Status> {
    sqlx::query("SELECT pg_advisory_xact_lock(612300002)")
        .execute(db)
        .await
        .map_err(unavailable)?;
    Ok(())
}

// Caller holds the registration lock through session issuance and commit.
async fn create(
    db: &mut PgConnection,
    mode: &str,
    id: Uuid,
    display: &str,
    grant: Grant,
) -> Result<(), Status> {
    let first = fresh(db, mode).await?;
    let household: Option<Uuid> = match (first, grant) {
        (true, Grant::First) => None,
        (false, Grant::Invite(digest)) => sqlx::query_scalar(
            "DELETE FROM identity.invites
         WHERE code_hash=$1 AND mode=$2 AND expires_at>clock_timestamp() RETURNING household_id",
        )
        .bind(digest)
        .bind(mode)
        .fetch_optional(&mut *db)
        .await
        .map_err(unavailable)?
        .ok_or_else(denied)?,
        (false, Grant::Provider) if mode == "oidc" => None,
        _ => return Err(denied()),
    };
    sqlx::query("INSERT INTO identity.users(id,public_id,display_name) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(Uuid::new_v4().to_string())
        .bind(name(display)?)
        .execute(&mut *db)
        .await
        .map_err(unavailable)?;
    sqlx::query(
        "INSERT INTO identity.accounts(user_id,mode,admin,household_id) VALUES ($1,$2,$3,$4)",
    )
    .bind(id)
    .bind(mode)
    .bind(first)
    .bind(household)
    .execute(db)
    .await
    .map_err(unavailable)?;
    Ok(())
}

async fn issue(
    db: &mut PgConnection,
    out: &mut SignInResult,
    user: Uuid,
    device: &str,
) -> Result<(), Status> {
    sqlx::query(
        "SELECT FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id
      WHERE a.user_id=$1 AND a.mode=$2 AND u.state='enabled' FOR UPDATE OF a,u",
    )
    .bind(user)
    .bind(&out.mode)
    .fetch_optional(&mut *db)
    .await
    .map_err(unavailable)?
    .ok_or_else(denied)?;
    out.token = secret();
    out.user_id = user.to_string();
    out.expires_in = 90 * 86400;
    sqlx::query(
        "INSERT INTO identity.devices(user_id,name,token_hash,expires_at)
       VALUES ($1,$2,$3,now()+interval '90 days')",
    )
    .bind(user)
    .bind(device)
    .bind(hash(&out.token))
    .execute(db)
    .await
    .map_err(unavailable)?;
    Ok(())
}

async fn active(db: &mut PgConnection, device: Uuid, mode: &str) -> Result<Uuid, Status> {
    sqlx::query_scalar(
        "SELECT a.user_id FROM identity.devices d JOIN identity.accounts a USING(user_id)
     JOIN identity.users u ON u.id=a.user_id WHERE d.id=$1 AND d.expires_at>clock_timestamp()
     AND a.mode=$2 AND u.state='enabled' FOR UPDATE OF a,u,d",
    )
    .bind(device)
    .bind(mode)
    .fetch_optional(db)
    .await
    .map_err(unavailable)?
    .ok_or_else(denied)
}

async fn pair(pool: &PgPool, out: &mut SignInResult, device: &str) -> Result<(), Status> {
    out.url = origin()?.join("/signin").map_err(unavailable)?.into();
    out.transaction = secret();
    let digits = Uuid::new_v4().simple().to_string().to_uppercase();
    out.code = format!("{}-{}", &digits[..4], &digits[4..8]);
    out.expires_in = 300;
    sqlx::query(
        "INSERT INTO identity.signins(transaction_hash,mode,device_name,code_hash)
         VALUES ($1,$2,$3,$4)",
    )
    .bind(hash(&out.transaction))
    .bind(&out.mode)
    .bind(name(device)?)
    .bind(hash(&digits[..8]))
    .execute(pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}

async fn approve(pool: &PgPool, mode: &str, actor: &Principal, code: &str) -> Result<(), Status> {
    let code = code.trim().replace('-', "").to_ascii_uppercase();
    let mut tx = pool.begin().await.map_err(unavailable)?;
    if active(&mut tx, actor.device_id, mode).await? != actor.user_id {
        return Err(denied());
    }
    sqlx::query(
        "UPDATE identity.signins SET approved_by=$1 WHERE mode=$2 AND code_hash=$3
      AND approved_by IS NULL AND expires_at>clock_timestamp() RETURNING 1",
    )
    .bind(actor.device_id)
    .bind(mode)
    .bind(hash(&code))
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?
    .ok_or_else(denied)?;
    tx.commit().await.map_err(unavailable)
}

async fn poll(pool: &PgPool, out: &mut SignInResult, key: &str) -> Result<(), Status> {
    let mut tx = pool.begin().await.map_err(unavailable)?;
    let (device, approved): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT device_name,approved_by FROM identity.signins
         WHERE mode=$1 AND transaction_hash=$2 AND code_hash IS NOT NULL AND expires_at>clock_timestamp()",
    )
    .bind(&out.mode)
    .bind(hash(key))
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?
    .ok_or_else(denied)?;
    if let Some(by) = approved {
        let user = active(&mut tx, by, &out.mode).await?;
        sqlx::query(
            "DELETE FROM identity.signins WHERE transaction_hash=$1 AND approved_by=$2
             AND expires_at>clock_timestamp() RETURNING 1",
        )
        .bind(hash(key))
        .bind(by)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or_else(denied)?;
        issue(&mut tx, out, user, &device).await?;
    }
    tx.commit().await.map_err(unavailable)
}

pub(crate) async fn sign_in(
    pool: &PgPool,
    actor: Option<&Principal>,
    a: SignInAction,
) -> Result<SignInResult, Status> {
    let mode = access::mode().map_err(|_| config())?;
    let mut out = SignInResult {
        mode: mode.into(),
        ..Default::default()
    };
    if matches!(a.operation.as_str(), "register" | "login" | "pair") {
        sqlx::query("DELETE FROM identity.signins WHERE expires_at<=now()")
            .execute(pool)
            .await
            .map_err(unavailable)?;
    }
    match a.operation.as_str() {
        "status" => {
            let mut db = pool.acquire().await.map_err(unavailable)?;
            out.needs_admin = fresh(&mut db, mode).await?;
            if mode == "local" {
                out.users = sqlx::query_as::<_, (Uuid, String)>(
                    "SELECT u.id,u.display_name FROM identity.users u
                     JOIN identity.accounts a ON a.user_id=u.id
                     WHERE a.mode='local' AND u.state='enabled' ORDER BY u.display_name,u.id",
                )
                .fetch_all(&mut *db)
                .await
                .map_err(unavailable)?
                .into_iter()
                .map(|(id, display_name)| User {
                    id: id.to_string(),
                    display_name,
                })
                .collect();
            }
        }
        "select" if mode == "local" => {
            let mut tx = pool.begin().await.map_err(unavailable)?;
            issue(
                &mut tx,
                &mut out,
                a.code.parse().map_err(|_| denied())?,
                "Screenroom",
            )
            .await?;
            tx.commit().await.map_err(unavailable)?;
        }
        "register" if mode == "local" => {
            let grant = grant(pool, mode, &a.code).await?;
            let id = Uuid::new_v4();
            let mut tx = pool.begin().await.map_err(unavailable)?;
            lock_registration(&mut tx).await?;
            create(&mut tx, mode, id, &a.name, grant).await?;
            issue(&mut tx, &mut out, id, "Screenroom").await?;
            tx.commit().await.map_err(unavailable)?;
        }
        "register" | "login" if mode == "passkey" || mode == "oidc" && a.operation == "login" => {
            out.transaction = secret();
            out.expires_in = 300;
            let state = if mode == "passkey" {
                passkey::begin(pool, &mut out, &a).await?
            } else {
                oidc::begin(pool, &mut out, &a).await?
            };
            sqlx::query(
                "INSERT INTO identity.signins(transaction_hash,mode,challenge) VALUES ($1,$2,$3)",
            )
            .bind(hash(&out.transaction))
            .bind(mode)
            .bind(state)
            .execute(pool)
            .await
            .map_err(unavailable)?;
        }
        "finish" if mode != "local" => {
            // Consume before verification, including failed attempts.
            let state = sqlx::query_scalar(
                "DELETE FROM identity.signins WHERE transaction_hash=$1 AND mode=$2
             AND challenge IS NOT NULL AND expires_at>now() RETURNING challenge",
            )
            .bind(hash(&a.transaction))
            .bind(mode)
            .fetch_optional(pool)
            .await
            .map_err(unavailable)?
            .ok_or_else(denied)?;
            if mode == "passkey" {
                passkey::finish(pool, &mut out, state, &a.credential).await?
            } else {
                oidc::finish(pool, &mut out, state, &a).await?
            }
        }
        "pair" => pair(pool, &mut out, &a.name).await?,
        "approve" => approve(pool, mode, actor.ok_or_else(denied)?, &a.code).await?,
        "poll" => poll(pool, &mut out, &a.transaction).await?,
        "logout" => {
            let actor = actor.ok_or_else(denied)?;
            sqlx::query("DELETE FROM identity.devices WHERE id=$1 AND user_id=$2")
                .bind(actor.device_id)
                .bind(actor.user_id)
                .execute(pool)
                .await
                .map_err(unavailable)?;
        }
        _ => return Err(Status::invalid_argument("Invalid sign-in operation")),
    }
    Ok(out)
}
