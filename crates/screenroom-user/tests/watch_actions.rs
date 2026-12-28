mod support;
use screenroom_backend::{
    Uuid, connections::ConnectionRepository, sqlx, watched::WatchedRepository,
};
use screenroom_proto::{
    common::v1::SourceLibraryScope,
    user::v1::{user_service_server::UserService as _, *},
};
use screenroom_user::{UserService, repository::Repository};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tonic::Request;

fn selected<T>(user: Uuid, body: T) -> Request<T> {
    let mut request = Request::new(body);
    request.metadata_mut().insert(
        "authorization",
        format!("Bearer fixture-{user}").parse().unwrap(),
    );
    request
}

fn plan(user: Uuid, id: &str) -> Request<WatchPlanRequest> {
    selected(
        user,
        WatchPlanRequest {
            id: id.into(),
            scope: Some(SourceLibraryScope {
                source_id: "source".into(),
                library_id: "library".into(),
            }),
        },
    )
}

fn change(user: Uuid, id: &str, token: &str, watched: bool) -> Request<SetWatchedRequest> {
    selected(
        user,
        SetWatchedRequest {
            id: id.into(),
            scope: plan(user, id).into_inner().scope,
            token: token.into(),
            watched,
        },
    )
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_TEST_DATABASE_URL"]
async fn scoped_watch_actions_revalidate_targets_and_publish_only_confirmed_items() {
    let fixture = support::Fixture::new().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let managed = support::managed(
        &fixture.pool,
        "source",
        &format!("http://{}", listener.local_addr().unwrap()),
        "indexer",
    )
    .await;
    let writes = Arc::new(Mutex::new(Vec::new()));
    let observed = writes.clone();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (notify, wait) = (entered.clone(), release.clone());
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let request = std::str::from_utf8(&buf[..n])
                .unwrap()
                .lines()
                .next()
                .unwrap();
            let (status, body) = match request {
                "GET /System/Info HTTP/1.1" => (
                    200,
                    r#"{"Id":"user-test","ServerName":"Test","Version":"10.11.0"}"#,
                ),
                "GET /Users HTTP/1.1" => (
                    200,
                    r#"[{"Id":"personal","Name":"Viewer","Policy":{"IsDisabled":false,"IsHidden":false}}]"#,
                ),
                _ => {
                    observed.lock().unwrap().push(request.to_owned());
                    assert!(request.contains("?userId=personal "));
                    if request.contains("/uncertain?") {
                        notify.notify_one();
                        wait.notified().await;
                        (503, "{}")
                    } else if request.contains("/second?") {
                        (404, "{}")
                    } else if request.starts_with("POST ") {
                        (200, r#"{"Played":true}"#)
                    } else {
                        (200, r#"{"Played":false}"#)
                    }
                }
            };
            socket.write_all(format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        }
    });
    let service = UserService {
        repository: Repository::new(fixture.user.clone()),
        connections: ConnectionRepository::new(
            fixture.user.clone(),
            Some(managed.directory.clone()),
        ),
    };
    let (user, other, alias) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    for (id, profile) in [(user, "personal"), (other, "other"), (alias, "personal")] {
        service.repository.init_user(id, "Viewer").await.unwrap();
        support::account(&fixture.pool, id).await;
        support::set_link(&fixture.pool, id, "source", profile)
            .await
            .unwrap();
    }
    let inactive = Uuid::new_v4();
    service
        .repository
        .init_user(inactive, "Inactive")
        .await
        .unwrap();
    support::set_link(&fixture.pool, inactive, "source", "personal")
        .await
        .unwrap();
    let source: Uuid =
        sqlx::query_scalar("SELECT id FROM catalog.sources WHERE source_key='source'")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    let library:Uuid=sqlx::query_scalar("INSERT INTO catalog.libraries(source_id,public_id,external_id,title) VALUES($1,'library','lib','Library') RETURNING id").bind(source).fetch_one(&fixture.pool).await.unwrap();
    let mut rows = Vec::new();
    for (id, kind, parent) in [
        ("show", "series", ""),
        ("season", "season", "show"),
        ("first", "episode", "season"),
        ("second", "episode", "season"),
        ("movie", "movie", ""),
        ("uncertain", "movie", ""),
    ] {
        let item:Uuid=sqlx::query_scalar("INSERT INTO catalog.items(public_id,kind,parent_id) VALUES($1,$2,(SELECT id FROM catalog.items WHERE public_id=$3)) RETURNING id").bind(id).bind(kind).bind(parent).fetch_one(&fixture.pool).await.unwrap();
        let row:Uuid=sqlx::query_scalar("INSERT INTO catalog.source_items(source_id,item_id,external_id,metadata,content_hash) VALUES($1,$2,$3,'{}',decode(repeat('00',32),'hex')) RETURNING id").bind(source).bind(item).bind(id).fetch_one(&fixture.pool).await.unwrap();
        sqlx::query("INSERT INTO catalog.library_items(library_id,source_item_id,source_id,last_seen_run_id) VALUES($1,$2,$3,$4)").bind(library).bind(row).bind(source).bind(Uuid::new_v4()).execute(&fixture.pool).await.unwrap();
        rows.push(row);
    }
    let show = service
        .watch_plan(plan(user, "show"))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(show.count, 2);
    assert_eq!(
        service
            .watch_plan(plan(user, "season"))
            .await
            .unwrap()
            .into_inner()
            .count,
        2
    );
    assert!(
        service
            .set_watched(change(other, "show", &show.token, true))
            .await
            .is_err()
    );
    sqlx::query("UPDATE catalog.library_items SET state='absent' WHERE source_item_id=$1")
        .bind(rows[3])
        .execute(&fixture.pool)
        .await
        .unwrap();
    assert!(
        service
            .set_watched(change(user, "show", &show.token, true))
            .await
            .is_err()
    );
    sqlx::query("UPDATE catalog.library_items SET state='enabled' WHERE source_item_id=$1")
        .bind(rows[3])
        .execute(&fixture.pool)
        .await
        .unwrap();
    support::set_link(&fixture.pool, user, "source", "other")
        .await
        .unwrap();
    assert!(
        service
            .set_watched(change(user, "show", &show.token, true))
            .await
            .is_err()
    );
    assert!(writes.lock().unwrap().is_empty());
    support::set_link(&fixture.pool, user, "source", "personal")
        .await
        .unwrap();
    for (id, watched, expected) in [
        ("show", true, (1, 1)),
        ("movie", true, (1, 0)),
        ("first", false, (1, 0)),
    ] {
        let confirmation = service
            .watch_plan(plan(user, id))
            .await
            .unwrap()
            .into_inner();
        let result = service
            .set_watched(change(user, id, &confirmation.token, watched))
            .await
            .unwrap()
            .into_inner();
        assert_eq!((result.updated, result.failed), expected);
        assert!(
            service
                .set_watched(change(user, id, &confirmation.token, watched))
                .await
                .is_err()
        );
    }
    assert_eq!(writes.lock().unwrap().len(), 4);
    let repo = WatchedRepository::new(fixture.pool.clone());
    for id in [user, alias] {
        let values = repo.read(id, &rows).await.unwrap();
        assert_eq!(values.len(), 2);
        assert!(!values[&rows[2]]);
        assert!(values[&rows[4]]);
    }
    assert!(repo.read(other, &rows).await.unwrap().is_empty());
    assert!(repo.read(inactive, &rows).await.unwrap().is_empty());
    let token = service
        .watch_plan(plan(user, "uncertain"))
        .await
        .unwrap()
        .into_inner()
        .token;
    let pending = service.clone();
    let dispatch = tokio::spawn(async move {
        pending
            .set_watched(change(user, "uncertain", &token, true))
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    let batch:Uuid=sqlx::query_scalar("SELECT id FROM personal.watch_effects WHERE source_id=$1 AND watched AND user_id=$2 AND targets->0->>1='uncertain' AND dispatch_claim IS NOT NULL")
        .bind(source).bind(user).fetch_one(&fixture.pool).await.unwrap();
    for query in [
        "SELECT id FROM catalog.sources WHERE id=$1 FOR NO KEY UPDATE NOWAIT",
        "SELECT id FROM connections.jellyfin WHERE source_id=$1 FOR NO KEY UPDATE NOWAIT",
    ] {
        let error = sqlx::query(query)
            .bind(source)
            .execute(&fixture.pool)
            .await
            .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("55P03")
        );
    }
    let resolve = "SELECT personal.resolve_watch_effect($1,$2,$3)";
    let error = sqlx::query(resolve)
        .bind(batch)
        .bind("controlled_quiescence")
        .bind("premature")
        .execute(&fixture.pool)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("55P03")
    );
    release.notify_one();
    let failed = dispatch.await.unwrap().unwrap().into_inner();
    assert_eq!((failed.updated, failed.failed), (0, 1));
    assert!(repo.read(alias, &rows).await.unwrap().is_empty());
    let token = service
        .watch_plan(plan(alias, "movie"))
        .await
        .unwrap()
        .into_inner()
        .token;
    assert!(
        service
            .set_watched(change(alias, "movie", &token, false))
            .await
            .is_err()
    );
    assert_eq!(writes.lock().unwrap().len(), 5);
    let uncertain: Vec<Uuid> = sqlx::query_scalar(
        "SELECT uncertain_items FROM personal.watch_effects WHERE id=$1 AND dispatch_claim IS NULL",
    )
    .bind(batch)
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(uncertain, vec![rows[5]]);
    for (pool, evidence, reference) in [
        (&fixture.user, "remote_completion", "test"),
        (&fixture.pool, "timeout", "test"),
        (&fixture.pool, "remote_completion", ""),
    ] {
        assert!(
            sqlx::query(resolve)
                .bind(batch)
                .bind(evidence)
                .bind(reference)
                .execute(pool)
                .await
                .is_err()
        );
    }
    assert!(
        sqlx::query("DELETE FROM personal.watch_effects WHERE id=$1")
            .bind(batch)
            .execute(&fixture.user)
            .await
            .is_err()
    );
    let epochs = "SELECT epoch FROM playback.freshness WHERE source_id=$1 AND user_id=ANY($2) ORDER BY user_id";
    let before: Vec<i64> = sqlx::query_scalar(epochs)
        .bind(source)
        .bind(vec![user, alias])
        .fetch_all(&fixture.pool)
        .await
        .unwrap();
    sqlx::query(resolve)
        .bind(batch)
        .bind("remote_completion")
        .bind("fixture-log-503")
        .execute(&fixture.pool)
        .await
        .unwrap();
    let after: Vec<i64> = sqlx::query_scalar(epochs)
        .bind(source)
        .bind(vec![user, alias])
        .fetch_all(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(
        after,
        before.iter().map(|value| value + 1).collect::<Vec<_>>()
    );
    assert_eq!(after.len(), 2);
    assert!(
        sqlx::query(resolve)
            .bind(batch)
            .bind("remote_completion")
            .bind("duplicate")
            .execute(&fixture.pool)
            .await
            .is_err()
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT evidence_ref FROM personal.watch_reconciliations WHERE batch_id=$1"
        )
        .bind(batch)
        .fetch_one(&fixture.pool)
        .await
        .unwrap(),
        "fixture-log-503"
    );
    assert!(repo.read(alias, &rows).await.unwrap().is_empty());
    assert!(
        service
            .set_watched(change(alias, "movie", &token, false))
            .await
            .is_err()
    );
    let interrupted = Uuid::new_v4();
    sqlx::query("INSERT INTO personal.watch_effects(id,source_id,remote_profile_id) VALUES($1,$2,'personal')").bind(interrupted).bind(source).execute(&fixture.pool).await.unwrap();
    assert!(
        sqlx::query(resolve)
            .bind(interrupted)
            .bind("remote_completion")
            .bind("incomplete")
            .execute(&fixture.pool)
            .await
            .is_err()
    );
    sqlx::query(resolve)
        .bind(interrupted)
        .bind("controlled_quiescence")
        .bind("fixture-quiescence")
        .execute(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(writes.lock().unwrap().len(), 5);
    let token = service
        .watch_plan(plan(alias, "movie"))
        .await
        .unwrap()
        .into_inner()
        .token;
    assert_eq!(
        service
            .set_watched(change(alias, "movie", &token, false))
            .await
            .unwrap()
            .into_inner()
            .updated,
        1
    );
    assert_eq!(writes.lock().unwrap().len(), 6);
    server.abort();
    fixture.cleanup().await;
}
