use crate::Uuid;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tonic::{Status, codegen::http::HeaderMap};

#[derive(Clone, Copy, Debug, sqlx::FromRow)]
pub struct Principal {
    pub user_id: Uuid,
    pub device_id: Uuid,
    pub effective_id: Uuid,
    pub household_id: Option<Uuid>,
    pub admin: bool,
    pub manager: bool,
}

pub fn mode() -> Result<&'static str, ()> {
    match std::env::var("SCREENROOM_AUTH_MODE").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("local") => Ok("local"),
        Ok("passkey") => Ok("passkey"),
        Ok("oidc") => Ok("oidc"),
        _ => Err(()),
    }
}

pub fn required() -> Status {
    Status::unauthenticated("Sign in to continue")
}

pub async fn authorize(pool: &PgPool, headers: &HeaderMap) -> Result<Principal, Status> {
    let method = mode().map_err(|_| Status::unavailable("Invalid access configuration"))?;
    let mut values = headers.get_all("authorization").iter();
    let value = values.next().ok_or_else(required)?;
    let token = value
        .to_str()
        .ok()
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| !v.is_empty() && v.len() <= 512 && values.next().is_none())
        .ok_or_else(required)?;
    let actor = sqlx::query_as::<_, Principal>("SELECT * FROM identity.resolve_session($1,$2)")
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(method)
        .fetch_optional(pool)
        .await
        .map_err(|_| Status::unavailable("Sign-in service unavailable"))?
        .ok_or_else(required)?;
    Ok(actor)
}

pub async fn bind(pool: &PgPool, headers: &mut HeaderMap) -> Result<Principal, Status> {
    let actor = authorize(pool, headers).await?;
    headers.insert(
        "x-screenroom-user-id",
        actor.effective_id.to_string().parse().unwrap(),
    );
    Ok(actor)
}
