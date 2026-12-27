//! Large first sync: queue portraits in bounded batches without downloading them.
#[path = "support/http.rs"]
#[allow(dead_code)]
mod http;
use http::{Fixture, Http};
use screenroom_backend::sqlx;
use screenroom_index_worker::Step;

#[tokio::test]
#[ignore = "requires task-owned SCREENROOM_W_TEST_DATABASE_URL"]
async fn large_portrait_sweep_finishes_in_one_work_window() {
    let http = Http::new().await;
    let fixture = Fixture::new(&http).await;
    let worker = http.worker(fixture.pool.clone(), false, "unused").await;
    let policy = fixture.policy("full", true, false, "all").await;
    let run = fixture.start(&policy).await;
    let mut seeded = false;
    for _ in 0..50 {
        let step = worker.lane_step(&["ingest"]).await.unwrap();
        if step == Step::Idle {
            break;
        }
        assert_eq!(step, Step::Committed);
        if !seeded {
            let inserted = sqlx::query(
                "WITH first_title AS (SELECT id,source_id FROM catalog.source_items LIMIT 1),
                  people AS (INSERT INTO catalog.people(source_id,external_id,name,metadata)
                  SELECT source_id,'actor'||n,'Person '||n,jsonb_build_object('portrait_tag','photo')
                  FROM first_title CROSS JOIN generate_series(1,50000) n RETURNING id)
                  INSERT INTO catalog.credits(source_item_id,person_id,source_id,department,role,ordinal)
                  SELECT t.id,p.id,t.source_id,'Cast','Actor',1 FROM first_title t CROSS JOIN people p",
            ).execute(&fixture.pool).await.unwrap().rows_affected();
            seeded = inserted > 0;
        }
    }
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM queue.jobs WHERE scope_id=$1 AND input->'provider_input'->>'kind'='Portrait'")
        .bind(run.id).fetch_one(&fixture.pool).await.unwrap();
    assert_eq!(jobs, 50000);
    fixture.cleanup().await;
}
