use super::*;
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest,
};
use serde_json::Value;

type Client = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

#[derive(Serialize, Deserialize)]
struct State {
    issuer: String,
    client_id: String,
    csrf: String,
    nonce: String,
    grant: Grant,
}

async fn provider(issuer: &str, id: &str) -> Result<(Client, reqwest::Client), Status> {
    let issuer = IssuerUrl::new(issuer.into()).map_err(|_| config())?;
    if issuer.url().scheme() != "https"
        || issuer.url().query().is_some()
        || issuer.url().fragment().is_some()
    {
        return Err(config());
    }
    let http = reqwest::ClientBuilder::new()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .https_only(true)
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(unavailable)?;
    let metadata = CoreProviderMetadata::discover_async(issuer, &http)
        .await
        .map_err(unavailable)?;
    if metadata.authorization_endpoint().url().scheme() != "https"
        || metadata
            .token_endpoint()
            .is_none_or(|e| e.url().scheme() != "https")
    {
        return Err(config());
    }
    let secret = std::env::var("SCREENROOM_OIDC_CLIENT_SECRET")
        .ok()
        .filter(|s| !s.is_empty())
        .map(ClientSecret::new);
    let callback = origin()?.join("/signin").map_err(unavailable)?;
    let client = CoreClient::from_provider_metadata(metadata, ClientId::new(id.into()), secret)
        .set_redirect_uri(RedirectUrl::new(callback.into()).map_err(unavailable)?);
    Ok((client, http))
}

pub(super) async fn begin(
    pool: &PgPool,
    out: &mut SignInResult,
    a: &SignInAction,
) -> Result<Value, Status> {
    let grant = grant(pool, &out.mode, &a.code).await?;
    let issuer = env("SCREENROOM_OIDC_ISSUER")?;
    let client_id = env("SCREENROOM_OIDC_CLIENT_ID")?;
    let (client, _) = provider(&issuer, &client_id).await?;
    // Keep the verifier in browser session storage; only its digest is persisted.
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    out.transaction = verifier.secret().clone();
    let (url, csrf, nonce) = client
        .authorize_url(
            CoreAuthenticationFlow::AuthorizationCode,
            CsrfToken::new_random,
            Nonce::new_random,
        )
        .add_scope(Scope::new("profile".into()))
        .set_pkce_challenge(challenge)
        .url();
    out.url = url.into();
    serde_json::to_value(State {
        issuer,
        client_id,
        csrf: csrf.secret().clone(),
        nonce: nonce.secret().clone(),
        grant,
    })
    .map_err(unavailable)
}

fn callback(query: &str, state: &State) -> Result<AuthorizationCode, Status> {
    let mut url = Url::parse("https://localhost/").map_err(unavailable)?;
    url.set_query(Some(query.strip_prefix('?').unwrap_or(query)));
    let mut code = None;
    let mut csrf = None;
    let mut iss = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "error" => return Err(denied()),
            "state" if csrf.is_none() => csrf = Some(value),
            "code" if code.is_none() && !value.is_empty() => code = Some(value),
            "iss" if iss.is_none() => iss = Some(value),
            "state" | "code" | "iss" => return Err(denied()),
            _ => {}
        }
    }
    if csrf.as_deref() != Some(&state.csrf) || iss.is_some_and(|s| s != state.issuer) {
        return Err(denied());
    }
    Ok(AuthorizationCode::new(
        code.ok_or_else(denied)?.into_owned(),
    ))
}

pub(super) async fn finish(
    pool: &PgPool,
    out: &mut SignInResult,
    state: Value,
    a: &SignInAction,
) -> Result<(), Status> {
    let state: State = serde_json::from_value(state).map_err(unavailable)?;
    let code = callback(&a.credential, &state)?;
    if state.issuer != env("SCREENROOM_OIDC_ISSUER")?
        || state.client_id != env("SCREENROOM_OIDC_CLIENT_ID")?
    {
        return Err(denied());
    }
    let (client, http) = provider(&state.issuer, &state.client_id).await?;
    let response = client
        .exchange_code(code)
        .map_err(unavailable)?
        .set_pkce_verifier(PkceCodeVerifier::new(a.transaction.clone()))
        .request_async(&http)
        .await
        .map_err(|_| denied())?;
    let claims = response
        .id_token()
        .ok_or_else(denied)?
        .claims(&client.id_token_verifier(), &Nonce::new(state.nonce))
        .map_err(|_| denied())?;
    let subject = claims.subject().as_str();
    if subject.is_empty()
        || subject.len() > 255
        || claims
            .authorized_party()
            .is_some_and(|azp| azp.as_str() != state.client_id)
    {
        return Err(denied());
    }
    let display = claims
        .name()
        .and_then(|n| n.get(None))
        .and_then(|s| name(s.as_str()).ok())
        .unwrap_or("Screenroom user");
    let mut tx = pool.begin().await.map_err(unavailable)?;
    lock_registration(&mut tx).await?;
    let existing = sqlx::query_scalar(
        "SELECT user_id FROM identity.oidc_subjects WHERE issuer=$1 AND subject=$2",
    )
    .bind(&state.issuer)
    .bind(subject)
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    let user = if let Some(user) = existing {
        user
    } else {
        let user = Uuid::new_v4();
        create(&mut tx, &out.mode, user, display, state.grant).await?;
        sqlx::query("INSERT INTO identity.oidc_subjects(issuer,subject,user_id) VALUES ($1,$2,$3)")
            .bind(state.issuer)
            .bind(subject)
            .bind(user)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        user
    };
    issue(&mut tx, out, user, "Browser").await?;
    tx.commit().await.map_err(unavailable)
}

#[test]
fn signin_callback_requires_unique_state_and_code() {
    let state = State {
        issuer: "https://example.com".into(),
        client_id: "id".into(),
        csrf: "foo".into(),
        nonce: "bar".into(),
        grant: Grant::First,
    };
    assert_eq!(
        callback("?code=a%2Bb&state=foo", &state).unwrap().secret(),
        "a+b"
    );
    for bad in [
        "code=x",
        "state=foo",
        "state=bar&code=x",
        "state=foo&code=x&state=foo",
        "state=foo&code=x&code=y",
        "state=foo&code=x&iss=fake",
        "state=foo&code=x&error=denied",
    ] {
        assert!(callback(bad, &state).is_err());
    }
}
