use super::*;
use screenroom_proto::user::v1::PlaybackDefaults;
use serde_json::json;
use tonic::Code;

#[test]
fn precedence_is_per_field() {
    let mut view = AccountView::default();
    settings::apply(
        &mut view,
        json!({"audio":"fr","subtitles":"es","autoplay":"on","bitrate_kbps":5000}),
        json!({"audio":"en","subtitles":"off","bitrate_kbps":4000}),
        json!({"audio":"auto","subtitles":"","bitrate_kbps":0}),
    );
    assert_eq!(
        view.effective.unwrap(),
        PlaybackDefaults {
            audio: "auto".into(),
            subtitles: "off".into(),
            autoplay: "on".into(),
            bitrate_kbps: 4000
        }
    );
}

#[test]
fn validates_inputs() {
    assert_eq!(name("  André  ").unwrap(), "André");
    for invalid in ["\t", "bad\nname", &"a".repeat(101)] {
        assert!(name(invalid).is_err());
    }
    let mut s = PlaybackDefaults {
        audio: "zh-Hant-TW".into(),
        subtitles: "off".into(),
        autoplay: "off".into(),
        bitrate_kbps: 0,
    };
    assert!(settings::encode(Some(s.clone())).is_ok());
    for invalid in ["off", "12", "eng_US", "es--MX", "english"] {
        s.audio = invalid.into();
        assert!(settings::encode(Some(s.clone())).is_err());
    }
    s.audio.clear();
    s.autoplay = "yes".into();
    assert!(settings::encode(Some(s)).is_err());
}

async fn account(pool: &PgPool, admin: bool) -> Principal {
    let (user_id,device_id)=sqlx::query_as::<_,(Uuid,Uuid)>(
        "WITH u AS (INSERT INTO identity.users(public_id,display_name) VALUES(gen_random_uuid()::text,'Household test') RETURNING id),
         a AS (INSERT INTO identity.accounts(user_id,mode,admin) SELECT id,$1,$2 FROM u RETURNING user_id)
         INSERT INTO identity.devices(user_id,token_hash,expires_at)
         SELECT user_id,sha256(uuid_send(gen_random_uuid())),now()+interval '1 hour' FROM a RETURNING user_id,id")
        .bind(mode().unwrap()).bind(admin).fetch_one(pool).await.unwrap();
    Principal {
        user_id,
        device_id,
        effective_id: user_id,
        household_id: None,
        admin,
        manager: false,
    }
}

fn action(operation: &str, target: &str, value: &str) -> AccountAction {
    AccountAction {
        operation: operation.into(),
        target: target.into(),
        value: value.into(),
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "requires freshly migrated, empty disposable SCREENROOM_TEST_DATABASE_URL"]
async fn household_roles_revocation_and_concurrency() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .after_connect(|c, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE screenroom_user").execute(c).await?;
                Ok(())
            })
        })
        .connect(&std::env::var("SCREENROOM_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    assert!(
        !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM identity.accounts WHERE admin AND mode=$1)"
        )
        .bind(mode().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        "requires empty disposable database"
    );
    let first = account(&pool, true).await;
    let second = account(&pool, true).await;
    let mut member = account(&pool, false).await;
    let id1 = first.user_id.to_string();
    let id2 = second.user_id.to_string();
    let (a, b) = tokio::join!(
        manage(&pool, &first, action("admin", &id1, "")),
        manage(&pool, &second, action("admin", &id2, ""))
    );
    let (admin, stale) = match (a, b) {
        (Ok(_), Err(e)) | (Err(e), Ok(_)) if e.code() != Code::FailedPrecondition => panic!("{e}"),
        (Ok(_), Err(_)) => (second, first),
        (Err(_), Ok(_)) => (first, second),
        _ => panic!("exactly one demotion must succeed"),
    };
    assert_eq!(
        manage(&pool, &stale, action("invite", "", ""))
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    let created = manage(&pool, &member, action("create", "", "Family"))
        .await
        .unwrap();
    assert_ne!(created.shared_user_id, member.user_id.to_string());
    assert!(created.users.is_empty() && created.households.is_empty());
    let me = created.me.unwrap();
    assert!(me.manager && !me.admin);
    member.household_id = Some(id(&me.household_id).unwrap());
    let renamed = manage(&pool, &member, action("rename", "", "New name"))
        .await
        .unwrap();
    assert_eq!(renamed.household, "New name");
    assert_eq!(renamed.members.len(), 1);
    let outsider = manage(&pool, &stale, action("view", "", "")).await.unwrap();
    assert!(
        outsider.members.is_empty() && outsider.users.is_empty() && outsider.households.is_empty()
    );
    assert_eq!(
        manage(
            &pool,
            &stale,
            action("move", &stale.user_id.to_string(), &me.household_id)
        )
        .await
        .unwrap_err()
        .code(),
        Code::PermissionDenied
    );
    assert_eq!(
        manage(&pool, &member, action("manager", &me.id, ""))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    let defaults = AccountAction {
        settings: Some(PlaybackDefaults {
            audio: "fr".into(),
            ..Default::default()
        }),
        ..action("defaults", "household", "")
    };
    assert_eq!(
        manage(&pool, &member, defaults)
            .await
            .unwrap()
            .effective
            .unwrap()
            .audio,
        "fr"
    );
    let invitation = manage(&pool, &member, action("invite", "", ""))
        .await
        .unwrap()
        .invitation;
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM identity.invites WHERE code_hash=$1 AND household_id=$2)"
        )
        .bind(Sha256::digest(invitation.as_bytes()).to_vec())
        .bind(member.household_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    );
    let promote = AccountAction {
        enabled: true,
        ..action("admin", &me.id, "")
    };
    assert_eq!(
        manage(&pool, &member, promote).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    let history = AccountAction {
        enabled: true,
        ..action("history", "", "")
    };
    assert!(
        manage(&pool, &member, history)
            .await
            .unwrap()
            .shared_history
    );
    sqlx::query("UPDATE identity.devices SET shared=true,allow_control=true WHERE id=$1")
        .bind(member.device_id)
        .execute(&pool)
        .await
        .unwrap();
    let inactive = account(&pool, false).await.user_id.to_string();
    manage(&pool, &admin, action("move", &inactive, &me.household_id))
        .await
        .unwrap();
    manage(&pool, &admin, action("enabled", &inactive, ""))
        .await
        .unwrap();
    manage(&pool, &admin, action("move", &me.id, ""))
        .await
        .unwrap();
    let restore = AccountAction {
        enabled: true,
        ..action("enabled", &inactive, "")
    };
    assert_eq!(
        manage(&pool, &admin, restore).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        manage(&pool, &member, action("view", "", ""))
            .await
            .unwrap_err()
            .code(),
        Code::Unauthenticated
    );
    assert!(sqlx::query_scalar::<_,bool>("SELECT NOT a.manager AND NOT a.shared_history AND a.household_id IS NULL
        AND NOT d.shared AND NOT d.allow_control AND NOT EXISTS(SELECT FROM identity.invites WHERE issuer=a.user_id)
        FROM identity.accounts a JOIN identity.devices d ON d.user_id=a.user_id WHERE d.id=$1")
        .bind(member.device_id).fetch_one(&pool).await.unwrap());
}
