use super::*;
use serde_json::Value;
use webauthn_rs::prelude::{
    DiscoverableAuthentication, Passkey, PasskeyRegistration, Webauthn, WebauthnBuilder,
};

#[derive(Serialize, Deserialize)]
enum State {
    Register {
        user: Uuid,
        display: String,
        grant: Grant,
        state: PasskeyRegistration,
    },
    Login(DiscoverableAuthentication),
}

fn relying_party(url: &Url) -> Result<Webauthn, Status> {
    WebauthnBuilder::new(url.domain().ok_or_else(config)?, url)
        .and_then(|b| b.rp_name("Screenroom").build())
        .map_err(|_| config())
}

fn registration(
    rp: &Webauthn,
    user: Uuid,
    display: &str,
) -> Result<(Value, PasskeyRegistration), Status> {
    let (challenge, state) = rp
        .start_passkey_registration(user, &user.to_string(), display, None)
        .map_err(unavailable)?;
    let mut options = serde_json::to_value(challenge).map_err(unavailable)?;
    let selection = &mut options["publicKey"]["authenticatorSelection"];
    selection["residentKey"] = "required".into();
    selection["requireResidentKey"] = true.into();
    Ok((options, state))
}

pub(super) async fn begin(
    pool: &PgPool,
    out: &mut SignInResult,
    a: &SignInAction,
) -> Result<Value, Status> {
    let rp = relying_party(&origin()?)?;
    let state = if a.operation == "register" {
        let grant = grant(pool, &out.mode, &a.code).await?;
        let display = name(&a.name)?.to_string();
        let user = Uuid::new_v4();
        let (challenge, state) = registration(&rp, user, &display)?;
        out.options = challenge.to_string();
        State::Register {
            user,
            display,
            grant,
            state,
        }
    } else {
        let (mut challenge, state) = rp
            .start_discoverable_authentication()
            .map_err(unavailable)?;
        challenge.mediation = None;
        out.options = serde_json::to_string(&challenge).map_err(unavailable)?;
        State::Login(state)
    };
    serde_json::to_value(state).map_err(unavailable)
}

pub(super) async fn finish(
    pool: &PgPool,
    out: &mut SignInResult,
    state: Value,
    response: &str,
) -> Result<(), Status> {
    let rp = relying_party(&origin()?)?;
    let mut tx = pool.begin().await.map_err(unavailable)?;
    let user = match serde_json::from_value(state).map_err(unavailable)? {
        State::Register {
            user,
            display,
            grant,
            state,
        } => {
            let answer = serde_json::from_str(response).map_err(|_| denied())?;
            let key = rp
                .finish_passkey_registration(&answer, &state)
                .map_err(|_| denied())?;
            lock_registration(&mut tx).await?;
            create(&mut tx, &out.mode, user, &display, grant).await?;
            sqlx::query(
                "INSERT INTO identity.passkeys(credential_id,user_id,credential) VALUES ($1,$2,$3)
             ON CONFLICT DO NOTHING RETURNING 1",
            )
            .bind(key.cred_id().as_slice())
            .bind(user)
            .bind(sqlx::types::Json(&key))
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?
            .ok_or_else(denied)?;
            user
        }
        State::Login(state) => {
            let answer = serde_json::from_str(response).map_err(|_| denied())?;
            let (user, id) = rp
                .identify_discoverable_authentication(&answer)
                .map_err(|_| denied())?;
            let sqlx::types::Json(mut key):sqlx::types::Json<Passkey>=sqlx::query_scalar(
             "SELECT credential FROM identity.passkeys WHERE user_id=$1 AND credential_id=$2 FOR UPDATE")
             .bind(user).bind(id).fetch_optional(&mut *tx).await.map_err(unavailable)?.ok_or_else(denied)?;
            let result = rp
                .finish_discoverable_authentication_v2(&answer, state, &key)
                .map_err(|_| denied())?;
            if !result.user_verified() {
                return Err(denied());
            }
            if key.update_credential(&result).ok_or_else(denied)? {
                sqlx::query("UPDATE identity.passkeys SET credential=$1 WHERE credential_id=$2")
                    .bind(sqlx::types::Json(key))
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(unavailable)?;
            }
            user
        }
    };
    issue(&mut tx, out, user, "Browser").await?;
    tx.commit().await.map_err(unavailable)
}

#[test]
fn signin_discoverable_verification_required() {
    let rp = relying_party(&parse_origin("https://screenroom.example").unwrap()).unwrap();
    let (challenge, _) = registration(&rp, Uuid::new_v4(), "Someone").unwrap();
    let selection = &challenge["publicKey"]["authenticatorSelection"];
    assert_eq!(selection["residentKey"], "required");
    assert_eq!(selection["userVerification"], "required");
    let (challenge, state) = rp.start_discoverable_authentication().unwrap();
    let options = serde_json::to_value(challenge).unwrap();
    assert_eq!(options["publicKey"]["userVerification"], "required");
    let state = serde_json::to_value(State::Login(state)).unwrap();
    assert!(serde_json::from_value::<State>(state).is_ok());
}
