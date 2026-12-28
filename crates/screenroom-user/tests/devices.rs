mod support;

use screenroom_backend::{Uuid, access, connections::ConnectionRepository, sqlx};
use screenroom_proto::user::v1::{account_service_server::AccountService, *};
use screenroom_user::{UserService, repository::Repository};
use sha2::{Digest, Sha256};
use tonic::{Code, Request, Status};

async fn account(f: &support::Fixture, house: Option<Uuid>, manager: bool) -> (Uuid, Uuid, String) {
    let id = Uuid::new_v4();
    let token = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO identity.users(id,public_id,display_name) VALUES ($1,$2,'Member')")
        .bind(id)
        .bind(id.to_string())
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO identity.accounts(user_id,mode,household_id,manager) VALUES ($1,$2,$3,$4)",
    )
    .bind(id)
    .bind(access::mode().unwrap())
    .bind(house)
    .bind(manager)
    .execute(&f.pool)
    .await
    .unwrap();
    let device = sqlx::query_scalar(
        "INSERT INTO identity.devices(user_id,token_hash,expires_at)
        VALUES ($1,$2,now()+interval '1 hour') RETURNING id",
    )
    .bind(id)
    .bind(Sha256::digest(token.as_bytes()).to_vec())
    .fetch_one(&f.pool)
    .await
    .unwrap();
    (id, device, token)
}

async fn call(s: &UserService, token: &str, a: DeviceAction) -> Result<DeviceView, Status> {
    let mut req = Request::new(ConnectRequest { action: Some(a) });
    req.metadata_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    Ok(s.connect(req).await?.into_inner().result.unwrap())
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_TEST_DATABASE_URL"]
async fn devices_authority_delivery_history_and_expiry() {
    let f = support::Fixture::new().await;
    let managed = support::managed(&f.pool, "test", "http://127.0.0.1:1", "indexer").await;
    let s = UserService {
        repository: Repository::new(f.user.clone()),
        connections: ConnectionRepository::new(f.user.clone(), Some(managed.directory.clone())),
    };
    let house:Uuid=sqlx::query_scalar("WITH shared AS (INSERT INTO identity.users(public_id,display_name)
        VALUES ('shared','Shared') RETURNING id) INSERT INTO identity.households(name,shared_user_id,mode)
        SELECT 'House',id,$1 FROM shared RETURNING id").bind(access::mode().unwrap()).fetch_one(&f.pool).await.unwrap();
    let (owner, device, token) = account(&f, Some(house), false).await;
    let (manager_id, _, manager) = account(&f, Some(house), true).await;
    let (_, _, member) = account(&f, Some(house), false).await;
    let (_, _, outside) = account(&f, None, false).await;
    let session = Uuid::new_v4();
    sqlx::query("WITH item AS (INSERT INTO catalog.items(public_id,kind) VALUES ('movie','movie') RETURNING id),
        source_item AS (INSERT INTO catalog.source_items(source_id,item_id,external_id,metadata,content_hash)
        SELECT s.id,i.id,'private','{\"title\":\"Movie\"}',sha256('test') FROM catalog.sources s,item i RETURNING id,source_id),
        library AS (INSERT INTO catalog.libraries(source_id,public_id,external_id,title)
        SELECT id,'lib','lib','Library' FROM catalog.sources RETURNING id),
        link AS (INSERT INTO catalog.library_items(library_id,source_item_id,source_id,last_seen_run_id)
        SELECT l.id,i.id,i.source_id,gen_random_uuid() FROM library l,source_item i)
        INSERT INTO playback.sessions(id,user_id,public_item_id,source_item_id,source_id,source_key,scope,external_item_id,
        connection_id,connection_generation,binding_revision,remote_profile_id,device_id,credential_ref,replay_ref,control_hash,state,capabilities)
        SELECT $1,$2,'movie',i.id,i.source_id,'test','{}','private',c.id,1,'revision','profile','provider',
        gen_random_uuid(),gen_random_uuid(),sha256('test'),'playing',jsonb_build_object('app_device',$3::uuid) FROM source_item i,connections.jellyfin c")
        .bind(session).bind(owner).bind(device).execute(&f.pool).await.unwrap();
    let action = |op: &str| DeviceAction {
        operation: op.into(),
        target: device.to_string(),
        ..Default::default()
    };
    let pulse = DeviceAction {
        name: "TV".into(),
        state: "playing".into(),
        item_id: "movie".into(),
        title: "Spoof".into(),
        session_id: session.to_string(),
        duration_ms: 5000,
        ..action("pulse")
    };
    let stop = DeviceAction {
        message: "Dinner".into(),
        session_id: session.to_string(),
        ..action("stop")
    };
    let play = DeviceAction {
        item_id: "movie".into(),
        ..action("play")
    };
    assert_eq!(
        call(&s, &manager, pulse.clone()).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    call(&s, &token, pulse.clone()).await.unwrap();
    let listed = call(&s, &manager, action("list")).await.unwrap();
    assert_eq!(listed.history[0].title, "Movie");
    assert!(listed.devices[0].can_stop && !listed.devices[0].can_control);
    assert!(
        call(&s, &member, action("list"))
            .await
            .unwrap()
            .devices
            .is_empty()
    );
    assert_eq!(
        call(&s, &manager, play.clone()).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    call(&s, &manager, stop.clone()).await.unwrap();
    let (a, b) = tokio::join!(
        call(&s, &token, pulse.clone()),
        call(&s, &token, pulse.clone())
    );
    let commands: Vec<_> = [a.unwrap(), b.unwrap()]
        .into_iter()
        .filter_map(|v| v.command)
        .collect();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].message, "Dinner");
    call(&s, &manager, stop.clone()).await.unwrap();
    sqlx::query("UPDATE identity.accounts SET manager=false WHERE user_id=$1")
        .bind(manager_id)
        .execute(&f.pool)
        .await
        .unwrap();
    assert!(
        call(&s, &token, pulse.clone())
            .await
            .unwrap()
            .command
            .is_none()
    );
    call(
        &s,
        &token,
        DeviceAction {
            state: "on".into(),
            ..action("allow")
        },
    )
    .await
    .unwrap();
    assert_eq!(
        call(&s, &outside, play.clone()).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    assert!(
        call(&s, &member, action("list"))
            .await
            .unwrap()
            .history
            .is_empty()
    );
    call(&s, &member, play.clone()).await.unwrap();
    assert_eq!(
        call(&s, &token, pulse.clone())
            .await
            .unwrap()
            .command
            .unwrap()
            .item_id,
        "movie"
    );
    call(&s, &member, stop.clone()).await.unwrap();
    sqlx::query("UPDATE identity.device_commands SET expires_at=now()")
        .execute(&f.pool)
        .await
        .unwrap();
    assert!(
        call(&s, &token, pulse.clone())
            .await
            .unwrap()
            .command
            .is_none()
    );
    call(&s, &member, stop).await.unwrap();
    assert!(
        call(
            &s,
            &token,
            DeviceAction {
                name: "TV".into(),
                state: "idle".into(),
                ..action("pulse")
            }
        )
        .await
        .unwrap()
        .command
        .is_none()
    );
    sqlx::query("UPDATE identity.devices SET pulse_at=now()-interval '31 seconds'")
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        call(&s, &member, play).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    call(&s, &token, action("revoke")).await.unwrap();
    assert_eq!(
        call(&s, &token, pulse).await.unwrap_err().code(),
        Code::Unauthenticated
    );
    f.cleanup().await;
}
