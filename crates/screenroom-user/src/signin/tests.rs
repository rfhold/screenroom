use super::*;

#[test]
fn public_url_is_an_origin() {
    for good in [
        "https://example.org",
        "https://example.org:9443/",
        "http://localhost:3000",
    ] {
        assert!(parse_origin(good).is_ok());
    }
    for bad in [
        "https://user@example.org",
        "https://example.org/path",
        "http://example.org",
        "https://example.org?x",
        "file:///",
        "https://example.org/#foo",
    ] {
        assert!(parse_origin(bad).is_err());
    }
}

fn action(op: &str) -> SignInAction {
    SignInAction {
        operation: op.into(),
        name: "Test".into(),
        ..Default::default()
    }
}

async fn principal(pool: &PgPool, token: &str) -> Option<Principal> {
    sqlx::query_as("SELECT * FROM identity.resolve_session($1,'local')")
        .bind(hash(token))
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "empty migrated SCREENROOM_TEST_DATABASE_URL, local mode, SCREENROOM_ADMIN_CLAIM, SCREENROOM_PUBLIC_URL"]
async fn signin_registration_pairing_and_revocation() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .after_connect(|c, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE screenroom_user").execute(c).await?;
                Ok(())
            })
        })
        .connect(&env("SCREENROOM_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    assert_eq!(access::mode(), Ok("local"));
    let status = sign_in(&pool, None, action("status")).await.unwrap();
    assert!(status.needs_admin && status.users.is_empty());
    let legacy: Uuid = sqlx::query_scalar(
        "INSERT INTO identity.users(public_id,display_name)
        VALUES(gen_random_uuid()::text,'Test') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut select = action("select");
    select.code = legacy.to_string();
    assert!(sign_in(&pool, None, select.clone()).await.is_err());

    let mut register = action("register");
    assert!(sign_in(&pool, None, register.clone()).await.is_err());
    register.code = env("SCREENROOM_ADMIN_CLAIM").unwrap();
    let (one, two) = tokio::join!(
        sign_in(&pool, None, register.clone()),
        sign_in(&pool, None, register.clone())
    );
    assert_ne!(one.is_ok(), two.is_ok());
    let session = one.or(two).unwrap();
    let actor = principal(&pool, &session.token).await.unwrap();
    assert!(actor.admin);
    assert_ne!(actor.user_id, legacy);
    assert!(sign_in(&pool, None, register.clone()).await.is_err());
    let status = sign_in(&pool, None, action("status")).await.unwrap();
    assert!(!status.needs_admin);
    assert_eq!(status.users.len(), 1);
    assert_eq!(status.users[0].id, session.user_id);

    register.code = secret();
    sqlx::query(
        "INSERT INTO identity.invites(code_hash,mode,expires_at,issuer)
     VALUES ($1,'local',now()+interval '1 hour',$2)",
    )
    .bind(hash(&register.code))
    .bind(actor.user_id)
    .execute(&pool)
    .await
    .unwrap();
    let (one, two) = tokio::join!(
        sign_in(&pool, None, register.clone()),
        sign_in(&pool, None, register)
    );
    assert_ne!(one.is_ok(), two.is_ok());
    let member = one.or(two).unwrap();
    assert!(!principal(&pool, &member.token).await.unwrap().admin);
    select.code = member.user_id.clone();
    assert_eq!(
        sign_in(&pool, None, select.clone()).await.unwrap().user_id,
        member.user_id
    );

    let pair = sign_in(&pool, None, action("pair")).await.unwrap();
    let mut poll = action("poll");
    poll.transaction = pair.transaction;
    assert!(
        sign_in(&pool, None, poll.clone())
            .await
            .unwrap()
            .token
            .is_empty()
    );
    let mut approve = action("approve");
    approve.code = pair.code;
    assert!(sign_in(&pool, None, approve.clone()).await.is_err());
    sign_in(&pool, Some(&actor), approve.clone()).await.unwrap();
    assert!(sign_in(&pool, Some(&actor), approve.clone()).await.is_err());
    let (one, two) = tokio::join!(
        sign_in(&pool, None, poll.clone()),
        sign_in(&pool, None, poll.clone())
    );
    assert_ne!(one.is_ok(), two.is_ok());
    let paired = one.or(two).unwrap();
    assert_eq!(paired.user_id, session.user_id);
    assert_ne!(paired.token, session.token);

    let pending = sign_in(&pool, None, action("pair")).await.unwrap();
    poll.transaction = pending.transaction;
    approve.code = pending.code;
    sign_in(&pool, Some(&actor), approve).await.unwrap();
    sign_in(&pool, Some(&actor), action("logout"))
        .await
        .unwrap();
    assert!(principal(&pool, &session.token).await.is_none());
    assert!(sign_in(&pool, None, poll).await.is_err());
    assert!(principal(&pool, &paired.token).await.is_some());

    sqlx::query("UPDATE identity.users SET state='disabled' WHERE id=$1")
        .bind(member.user_id.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert!(principal(&pool, &member.token).await.is_none());
    assert!(sign_in(&pool, None, select).await.is_err());
}
