//! Unattended sync: automatic starts, recovery, missing images and concurrent image work.
use screenroom_backend::{
    Uuid, db::MIGRATOR, indexing::Configuration, ingest::IngestRepository, sqlx,
};
use screenroom_index_worker::Step;
use serde_json::{Value, json};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
#[path = "support/http.rs"]
mod http;
use http::{Fixture, Http, drain, ready};

const BACKGROUND_SYNC: i64 = 202612260024;

async fn count(f: &Fixture, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&f.pool).await.unwrap()
}
fn images(http: &Http) -> Vec<String> {
    http.state
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.contains("/Images/"))
        .cloned()
        .collect()
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn portraits_publish_once_per_person_and_refresh_on_tag_change() {
    let http = Http::new().await;
    let f = Fixture::new(&http).await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    let policy = f.policy("incremental", true, false, "all").await;
    for (tag, downloads) in [(1, 1), (1, 1), (2, 2)] {
        http.state.portrait.store(tag, Ordering::SeqCst);
        f.start(&policy).await;
        drain(&w).await;
        let requests = images(&http);
        assert_eq!(requests.len(), downloads);
        assert!(
            requests
                .last()
                .unwrap()
                .contains(&format!("/Items/shared/Images/Primary?tag={tag}"))
        );
        assert_eq!(count(&f, "SELECT count(*) FROM catalog.people").await, 1);
        assert_eq!(count(&f, "SELECT count(*) FROM catalog.credits").await, 12);
        assert_eq!(
            count(&f, "SELECT count(*) FROM media.item_artwork").await,
            0
        );
        assert_eq!(count(&f,"SELECT count(*) FROM media.person_artwork pa JOIN media.artwork a ON a.id=pa.artwork_id JOIN media.variants v ON v.artwork_id=a.id AND v.revision=a.revision WHERE pa.role='portrait' AND a.state='enabled'").await,2);
    }
    f.cleanup().await;
}

async fn pending_portrait(http: &Http, f: &Fixture, w: &screenroom_index_worker::Worker) -> Uuid {
    http.state.portrait.store(1, Ordering::SeqCst);
    let policy = f.policy("full", true, false, "all").await;
    let run = f.start(&policy).await;
    for _ in 0..32 {
        match w.lane_step(&["ingest"]).await.unwrap() {
            Step::Committed => continue,
            Step::Idle => break,
            step => panic!("unexpected traversal result: {step:?}"),
        }
    }
    assert_eq!(count(f,"SELECT count(*) FROM queue.jobs WHERE kind='artwork' AND state='ready' AND input->'provider_input'->>'kind'='Portrait'").await, 1);
    http.state.requests.lock().unwrap().clear();
    run.id
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn missing_portrait_keeps_diagnostics_without_blocking_watermark() {
    let http = Http::new().await;
    let f = Fixture::new(&http).await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    pending_portrait(&http, &f, &w).await;
    http.state.provider_status.store(404, Ordering::SeqCst);
    assert_eq!(w.lane_step(&["artwork"]).await.unwrap(), Step::Failed);
    assert_eq!(
        count(
            &f,
            "SELECT count(*) FROM ingest.request_receipts WHERE outcome='permanent'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &f,
            "SELECT count(*) FROM ingest.indexing_progress WHERE watermark IS NOT NULL"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &f,
            "SELECT count(*) FROM ingest.indexing_runs WHERE settled_at IS NOT NULL"
        )
        .await,
        1
    );
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn portrait_exhaustion_blocks_identity_image_and_partial_storage_uploads() {
    for (remaining, cold) in [(0_i64, true), (0, false), (3, false)] {
        let http = Http::new().await;
        let f = Fixture::new(&http).await;
        let mut w = http.worker(f.pool.clone(), false, "unused").await;
        let run = pending_portrait(&http, &f, &w).await;
        if cold {
            w = http.worker(f.pool.clone(), false, "unused").await;
        }
        let limit: i64 = sqlx::query_scalar("UPDATE ingest.runs r SET requests=p.max_requests-$2::bigint FROM ingest.policies p WHERE r.id=$1 AND p.id=r.policy_id RETURNING p.max_requests")
            .bind(run)
            .bind(remaining)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(w.lane_step(&["artwork"]).await.unwrap(), Step::Failed);
        let requests = http.state.requests.lock().unwrap().clone();
        if remaining == 0 {
            assert!(requests.is_empty(), "{requests:?}");
        } else {
            assert_eq!(requests, ["GET /Items/shared/Images/Primary?tag=1"]);
        }
        assert_eq!(count(&f, "SELECT requests FROM ingest.runs").await, limit);
        assert_eq!(count(&f, "SELECT count(*) FROM ingest.request_receipts WHERE outcome='skipped' AND operation='artwork'").await, (remaining - 1).max(0));
        assert_eq!(
            count(
                &f,
                "SELECT count(*) FROM ingest.request_receipts WHERE outcome='unknown'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&f, "SELECT count(*) FROM media.person_artwork").await,
            0
        );
        f.cleanup().await;
    }
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn portrait_retries_charge_each_attempt_and_reuse_the_verified_provider() {
    let http = Http::new().await;
    let f = Fixture::new(&http).await;
    let scanner = http.worker(f.pool.clone(), false, "unused").await;
    let run = pending_portrait(&http, &f, &scanner).await;
    let before = count(&f, "SELECT requests FROM ingest.runs").await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    http.state.storage_status.store(503, Ordering::SeqCst);
    assert_eq!(w.lane_step(&["artwork"]).await.unwrap(), Step::Deferred);
    assert_eq!(
        count(&f, "SELECT requests FROM ingest.runs").await,
        before + 5
    );
    ready(&f.pool, run).await;
    http.state.storage_status.store(0, Ordering::SeqCst);
    http.state.provider_status.store(429, Ordering::SeqCst);
    assert_eq!(w.lane_step(&["artwork"]).await.unwrap(), Step::Deferred);
    assert_eq!(
        count(&f, "SELECT requests FROM ingest.runs").await,
        before + 6
    );
    assert_eq!(count(&f, "SELECT count(*) FROM ingest.request_receipts WHERE error_class='throttled' AND outcome='retryable'").await, 1);
    assert_eq!(
        count(
            &f,
            "SELECT window_requests FROM queue.jobs WHERE kind='artwork'"
        )
        .await,
        6
    );
    ready(&f.pool, run).await;
    http.state.provider_status.store(0, Ordering::SeqCst);
    assert_eq!(w.lane_step(&["artwork"]).await.unwrap(), Step::Committed);
    assert_eq!(
        count(&f, "SELECT requests FROM ingest.runs").await,
        before + 10
    );
    assert_eq!(count(&f, "SELECT count(*) FROM ingest.request_receipts rr JOIN queue.jobs j ON j.id=rr.job_id WHERE j.kind='artwork' AND rr.is_request AND rr.outcome='success'").await, 6);
    assert_eq!(count(&f, "SELECT count(*) FROM ingest.request_receipts rr JOIN ingest.request_resolutions r ON r.receipt_id=rr.id WHERE rr.outcome='retryable'").await, 4);
    assert_eq!(
        http.state
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.as_str() == "GET /System/Info")
            .count(),
        1
    );
    assert_eq!(images(&http).len(), 3);
    assert_eq!(
        count(&f, "SELECT count(*) FROM media.person_artwork").await,
        1
    );
    f.cleanup().await;
}

/// What the previous release left behind: a manual policy and its run in progress.
async fn earlier_release(f: &Fixture) -> (Uuid, Uuid) {
    let mut configuration =
        Configuration::from_value(&f.policy("full", true, false, "all").await.selection_json)
            .unwrap();
    configuration.cadence_seconds = 3600;
    configuration.limits.work_records = 100;
    configuration.limits.deadline_seconds = 2_592_000;
    let policy: Uuid = sqlx::query_scalar("UPDATE ingest.policies SET automatic_runs=false,incremental_seconds=3600,next_due_at=clock_timestamp()+interval '1 hour',selection_json=$1 RETURNING id")
        .bind(json!(configuration)).fetch_one(&f.pool).await.unwrap();
    let selection = json!({"full_index":1,"library_ids":configuration.scope.library_ids,"operator_profile_id":"profile","work_budget":{"mode":"per_work_commit","max_requests":100,"max_records":100}});
    let run: Uuid = sqlx::query_scalar("INSERT INTO ingest.runs(policy_id,policy_version,policy_snapshot,selection_snapshot,source_id) SELECT id,version,to_jsonb(p),$1,source_id FROM ingest.policies p RETURNING id")
        .bind(selection).fetch_one(&f.pool).await.unwrap();
    sqlx::query("INSERT INTO ingest.indexing_runs(run_id,source_configuration,mode) SELECT $1,configuration,'full' FROM catalog.sources")
        .bind(run).execute(&f.pool).await.unwrap();
    sqlx::query("INSERT INTO queue.jobs(queue_name,scope_id,kind,dedupe_key,input,requirements) VALUES('indexing',$1,'ingest','run:'||$1::text,'{}',ARRAY['adapter:jellyfin'])")
        .bind(run).execute(&f.pool).await.unwrap();
    (policy, run)
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn manual_policy_of_an_earlier_release_becomes_automatic_and_its_run_continues() {
    let http = Http::new().await;
    let f = Fixture::before(&http, BACKGROUND_SYNC).await;
    let (policy, run) = earlier_release(&f).await;
    MIGRATOR.run(&f.pool).await.unwrap();
    let (automatic, seconds, version, saved): (bool, i32, i64, Value) = sqlx::query_as(
        "SELECT automatic_runs,incremental_seconds,version,selection_json FROM ingest.policies WHERE id=$1",
    )
    .bind(policy)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!((automatic, seconds, version), (true, 21600, 1));
    let saved = Configuration::from_value(&saved).unwrap();
    assert!(saved.automatic_runs);
    assert_eq!(saved.limits.deadline_seconds, 86400);
    assert_eq!(saved.limits.retry.max_attempts, 12);
    let w = http.worker(f.pool.clone(), false, "unused").await;
    w.maintain().await.unwrap();
    // The run in progress keeps its place; nothing else starts beside it.
    assert_eq!(count(&f, "SELECT count(*) FROM ingest.runs").await, 1);
    drain(&w).await;
    let sync = w.sync().get().await.unwrap();
    assert_eq!(sync.jobs[0].history[0].id, run);
    assert_eq!(sync.jobs[0].history[0].result, "succeeded");
    assert_eq!(sync.jobs[0].history[0].artwork_saved, 6);
    assert_eq!(sync.jobs[0].state, "waiting");
    // The next one starts by itself.
    sqlx::query("UPDATE ingest.policies SET next_due_at=clock_timestamp()")
        .execute(&f.pool)
        .await
        .unwrap();
    w.maintain().await.unwrap();
    let sync = w.sync().get().await.unwrap();
    let current = sync.jobs[0].current.as_ref().unwrap();
    assert_ne!(current.id, run);
    assert_eq!(current.trigger.as_deref(), Some("automatic"));
    drain(&w).await;
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn paused_and_stranded_runs_never_block_the_next_sync() {
    let http = Http::new().await;
    let f = Fixture::new(&http).await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    let policy = f.policy("full", true, false, "all").await;
    sqlx::query("UPDATE ingest.policies SET automatic_runs=true")
        .execute(&f.pool)
        .await
        .unwrap();
    let ingest = IngestRepository::new(f.pool.clone());
    let run = f.start(&policy).await;
    assert_eq!(w.step().await.unwrap(), Step::Committed);
    ingest.pause(run.id).await.unwrap();
    w.maintain().await.unwrap();
    assert_eq!(ingest.run(run.id).await.unwrap().unwrap().state, "paused");
    let paused = w.sync().get().await.unwrap();
    assert_eq!(paused.jobs[0].state, "waiting");
    assert_eq!(
        paused.jobs[0].current.as_ref().unwrap().reason.as_deref(),
        Some("paused")
    );
    // Due again: the same run goes on.
    let due = "UPDATE ingest.policies SET next_due_at=clock_timestamp()";
    sqlx::query(due).execute(&f.pool).await.unwrap();
    w.maintain().await.unwrap();
    drain(&w).await;
    assert_eq!(ingest.run(run.id).await.unwrap().unwrap().state, "complete");
    // A run whose policy moved on, and one without a job left, are replaced at once.
    for strand in [
        "UPDATE ingest.policies SET version=version+1",
        "UPDATE queue.jobs SET state='cancelled',lease_owner=NULL,lease_until=NULL WHERE kind='ingest' AND state='ready'",
    ] {
        sqlx::query("UPDATE ingest.indexing_progress SET policy_version=(SELECT version FROM ingest.policies)")
            .execute(&f.pool).await.unwrap();
        sqlx::query(due).execute(&f.pool).await.unwrap();
        w.maintain().await.unwrap();
        let stranded: Uuid = sqlx::query_scalar("SELECT id FROM ingest.runs WHERE state='running'")
            .fetch_one(&f.pool)
            .await
            .unwrap();
        sqlx::query(strand).execute(&f.pool).await.unwrap();
        sqlx::query("UPDATE ingest.indexing_progress SET policy_version=(SELECT version FROM ingest.policies)")
            .execute(&f.pool).await.unwrap();
        w.maintain().await.unwrap();
        assert_eq!(
            ingest.run(stranded).await.unwrap().unwrap().state,
            "cancelled"
        );
        let next: Uuid = sqlx::query_scalar("SELECT id FROM ingest.runs WHERE state='running'")
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_ne!(next, stranded);
        drain(&w).await;
    }
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn long_storage_outage_recovers_and_the_next_sync_retries_what_failed() {
    let http = Http::new().await;
    let f = Fixture::new(&http).await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    let policy = f.policy("full", true, false, "all").await;
    let run = f.start(&policy).await;
    http.state.storage_status.store(503, Ordering::SeqCst);
    let mut cooled = false;
    // More rounds than the five attempts an image used to have.
    for _ in 0..8 {
        while w.step().await.unwrap() != Step::Idle {}
        cooled |= count(
            &f,
            "SELECT count(*) FROM ingest.source_cooldowns WHERE artwork_until_at>clock_timestamp()",
        )
        .await
            > 0;
        assert_eq!(
            count(&f, "SELECT count(*) FROM queue.jobs WHERE state='failed'").await,
            0
        );
        ready(&f.pool, run.id).await;
    }
    assert!(cooled, "an outage must pause image work");
    assert_eq!(
        count(&f, "SELECT count(*) FROM queue.jobs WHERE state='ready' AND retry_cap_seconds=3600 AND max_attempts=12").await,
        6
    );
    http.state.storage_status.store(0, Ordering::SeqCst);
    drain(&w).await;
    let sync = w.sync().get().await.unwrap();
    assert_eq!(sync.jobs[0].history[0].result, "succeeded");
    assert_eq!(sync.jobs[0].libraries[0].posters, 6);

    // One image is gone for good, and an outage outlasts every attempt.
    http.state.tag.store(1, Ordering::SeqCst);
    http.state.image.store(1, Ordering::SeqCst);
    http.state.gone_image.store(1, Ordering::SeqCst);
    http.state.storage_status.store(503, Ordering::SeqCst);
    let failed = f.start(&policy).await;
    // Each pause lets one image try the store, so an outage spends attempts slowly.
    let mut rounds = 0;
    while count(
        &f,
        "SELECT count(*) FROM ingest.indexing_runs WHERE ended_at IS NULL",
    )
    .await
        > 0
    {
        while w.step().await.unwrap() != Step::Idle {}
        ready(&f.pool, failed.id).await;
        rounds += 1;
        assert!(rounds < 100);
    }
    assert!(rounds > 12);
    let sync = w.sync().get().await.unwrap();
    let partial = &sync.jobs[0].history[0];
    assert_eq!(
        (partial.id, partial.result, partial.problems),
        (failed.id, "partial", 6)
    );
    assert_eq!(partial.reason.as_deref(), Some("storage_unavailable"));
    // Failures stay readable after routine rows are removed.
    while w.sync().prune().await.unwrap() > 0 {}
    let log = w.sync().log(f.source, failed.id, None, 200).await.unwrap();
    let gone = log
        .items
        .iter()
        .find(|e| e.code.as_deref() == Some("image_missing"))
        .unwrap();
    assert_eq!(
        (gone.level, gone.event.as_str()),
        ("error", "failed_artwork")
    );
    assert_eq!(gone.title.as_deref(), Some("Item movie0"));
    assert_eq!(
        log.items
            .iter()
            .filter(|e| e.level == "warning" && e.event == "retry_artwork")
            .count(),
        5 * 11
    );
    assert!(
        log.items
            .iter()
            .all(|e| !e.message.contains("http") && !e.message.contains("private"))
    );
    let mut paged = Vec::new();
    let mut after = None;
    loop {
        let page = w
            .sync()
            .log(f.source, failed.id, after.as_deref(), 7)
            .await
            .unwrap();
        paged.extend(page.items.into_iter().map(|e| e.id));
        after = page.next_after;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(
        paged,
        log.items.iter().map(|e| e.id.clone()).collect::<Vec<_>>()
    );

    http.state.storage_status.store(0, Ordering::SeqCst);
    http.state.gone_image.store(0, Ordering::SeqCst);
    f.start(&policy).await;
    drain(&w).await;
    let sync = w.sync().get().await.unwrap();
    assert_eq!(sync.jobs[0].history[0].result, "succeeded");
    assert_eq!(sync.jobs[0].history[0].artwork_saved, 6);
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn only_missing_images_are_fetched_with_posters_first() {
    let http = Http::new().await;
    http.state.extra_art.store(1, Ordering::SeqCst);
    let f = Fixture::new(&http).await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    let policy = f.policy("full", true, false, "all").await;
    f.start(&policy).await;
    drain(&w).await;
    let order = images(&http);
    assert_eq!(order.len(), 18, "each image is downloaded once");
    assert!(order[..6].iter().all(|r| r.contains("/Images/Primary")));
    assert!(order[6..].iter().all(|r| !r.contains("/Images/Primary")));

    // Two posters and one logo get lost; nothing else is looked at again.
    sqlx::query("UPDATE media.artwork SET state='absent' WHERE id IN (SELECT id FROM media.artwork WHERE kind='poster' ORDER BY id LIMIT 2) OR id=(SELECT id FROM media.artwork WHERE kind='logo' ORDER BY id LIMIT 1)")
        .execute(&f.pool).await.unwrap();
    let sync = w.sync().get().await.unwrap();
    let library = &sync.jobs[0].libraries[0];
    assert_eq!(
        (library.titles, library.posters, library.missing_posters),
        (6, 4, 2)
    );
    http.state.requests.lock().unwrap().clear();
    f.start(&policy).await;
    drain(&w).await;
    let order = images(&http);
    assert_eq!(order.len(), 3);
    assert!(order[..2].iter().all(|r| r.contains("/Images/Primary")));
    let heads = http
        .state
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.starts_with("HEAD"))
        .count();
    assert_eq!(heads, 3, "saved images are not checked against the store");
    assert_eq!(
        w.sync().get().await.unwrap().jobs[0].libraries[0].missing_posters,
        0
    );
    f.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn concurrent_image_lanes_keep_run_state_exact() {
    let http = Http::new().await;
    http.state.extra_art.store(1, Ordering::SeqCst);
    http.state.count.store(60, Ordering::SeqCst);
    http.state.latency.store(10, Ordering::SeqCst);
    let f = Fixture::new(&http).await;
    let policy = f.policy("full", true, false, "all").await;
    let run = f.start(&policy).await;
    let workers = [
        Arc::new(http.worker(f.pool.clone(), false, "unused").await),
        Arc::new(http.worker(f.pool.clone(), false, "unused").await),
    ];
    let (stop, _) = tokio::sync::broadcast::channel::<()>(1);
    let tasks: Vec<_> = workers
        .iter()
        .map(|w| {
            let mut stopped = stop.subscribe();
            tokio::spawn(w.clone().serve(8, async move {
                let _ = stopped.recv().await;
            }))
        })
        .collect();
    let mut busiest = 0;
    tokio::time::timeout(Duration::from_secs(60), async {
        while count(
            &f,
            "SELECT count(*) FROM ingest.indexing_runs WHERE ended_at IS NULL",
        )
        .await
            > 0
        {
            busiest = busiest.max(
                count(
                    &f,
                    "SELECT count(*) FROM queue.jobs WHERE kind='artwork' AND state='leased'",
                )
                .await,
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    for task in tasks {
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
    assert!((2..=17).contains(&busiest), "busiest {busiest}");
    let mut unique = images(&http);
    assert_eq!(unique.len(), 180);
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 180);
    let sync = workers[0].sync().get().await.unwrap();
    let finished = &sync.jobs[0].history[0];
    assert_eq!(finished.id, run.id);
    assert_eq!(
        (
            finished.result,
            finished.titles,
            finished.artwork_saved,
            finished.problems
        ),
        ("succeeded", 60, 180, 0)
    );
    assert_eq!(count(&f, "SELECT count(*) FROM media.artwork WHERE state='enabled' AND revision=current_generation").await, 180);
    assert_eq!(
        count(&f, "SELECT count(*) FROM queue.jobs WHERE state='leased'").await,
        0
    );
    assert_eq!(
        count(
            &f,
            "SELECT count(*) FROM ingest.indexing_runs WHERE settled_at IS NOT NULL"
        )
        .await,
        1
    );
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn finished_rows_are_removed_and_the_last_twenty_runs_stay_readable() {
    let http = Http::new().await;
    http.state.count.store(3, Ordering::SeqCst);
    http.state.gone_image.store(1, Ordering::SeqCst);
    let f = Fixture::new(&http).await;
    let w = http.worker(f.pool.clone(), false, "unused").await;
    let policy = f.policy("full", true, false, "all").await;
    let mut runs = Vec::new();
    for _ in 0..22 {
        runs.push(f.start(&policy).await.id);
        while w.step().await.unwrap() != Step::Idle {}
        for _ in 0..10 {
            w.sync().prune().await.unwrap();
        }
    }
    assert_eq!(
        count(
            &f,
            "SELECT count(*) FROM queue.jobs WHERE kind='artwork' AND state='complete'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &f,
            "SELECT count(*) FROM queue.jobs WHERE kind='artwork' AND state='failed'"
        )
        .await,
        20
    );
    let sync = w.sync().get().await.unwrap();
    assert_eq!(sync.jobs[0].history.len(), 20);
    assert!(sync.jobs[0].history.iter().all(|r| r.problems == 1));
    assert_eq!(sync.jobs[0].history[19].id, runs[2]);
    let log = w.sync().log(f.source, runs[2], None, 200).await.unwrap();
    assert!(log.items.iter().any(|e| e.level == "error"));
    assert_eq!(
        count(
            &f,
            "SELECT count(DISTINCT run_id) FROM ingest.item_observations"
        )
        .await,
        20
    );
    f.cleanup().await;
}
