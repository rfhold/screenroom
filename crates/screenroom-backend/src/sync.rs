//! Unattended catalog sync: missing images, recovery, history and its plain-language view.
use crate::{
    Error, Result, Uuid,
    indexing::{self, IndexingRepository, StartRequest},
    ingest::{IngestRepository, Run, lock_policy_source, note_ended, requirements},
    queue::{self, BatchJob, RetryPolicy},
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, Transaction};

const HISTORY: i64 = 20;
const PRUNE_ROWS: i64 = 5000;
const OPEN_JOBS: &str = "EXISTS(SELECT FROM queue.jobs j WHERE j.scope_id=r.id AND j.kind IN ('ingest','embedding','artwork') AND j.state IN ('ready','leased'))";
/// One policy speaks for a source: the enabled, automatic traversal first.
const SYNC_POLICY: &str = "SELECT q.* FROM ingest.policies q WHERE q.source_id=s.id AND q.selection_json ? 'indexing' AND q.selection_json->>'mode'<>'repair' ORDER BY q.enabled DESC,q.automatic_runs DESC,q.id LIMIT 1";
/// Provider images as stored with each title.
const PROVIDER_IMAGES: &str = "jsonb_array_elements(CASE WHEN jsonb_typeof(si.metadata->'provider_artwork_inputs')='array' THEN si.metadata->'provider_artwork_inputs' ELSE '[]'::jsonb END)";

/// Queues every image that is not saved yet. With `observed`, only title posters of
/// those items, so posters are fetched while the scan is still running.
pub(crate) async fn enqueue_missing(
    tx: &mut Transaction<'_, Postgres>,
    run: &Run,
    observed: Option<&[&str]>,
) -> Result<u64> {
    let libraries = crate::ingest::selected_library_ids(&run.selection_snapshot)?;
    let sql = format!(
        r#"WITH provider AS (
          SELECT si.external_id,i.kind AS item_kind,input.value AS input,
            'live:'||encode(sha256(convert_to((input.value->>'item_id')||':'||(input.value->>'kind'),'UTF8')),'hex') AS key
          FROM catalog.source_items si JOIN catalog.items i ON i.id=si.item_id
          CROSS JOIN LATERAL {PROVIDER_IMAGES} input(value)
          WHERE si.source_id=$1 AND si.state='enabled' AND ($3::text[] IS NULL OR si.external_id=ANY($3))
          AND ($3::text[] IS NULL OR (input.value->>'kind'='Primary' AND i.kind IN ('movie','series','collection')))
          AND EXISTS(SELECT FROM catalog.library_items li JOIN catalog.libraries l ON l.id=li.library_id
            WHERE li.source_item_id=si.id AND li.state='enabled' AND l.state='enabled' AND l.public_id=ANY($4))
          AND ($3::text[] IS NOT NULL
            OR EXISTS(SELECT FROM ingest.indexing_runs ir WHERE ir.run_id=$2 AND ir.mode='incremental' AND ir.fallback_reason IS NULL)
            OR EXISTS(SELECT FROM ingest.item_observations o WHERE o.run_id=$2 AND o.source_id=si.source_id AND o.external_id=si.external_id))
        ), missing AS (
          SELECT p.*,CASE WHEN p.input->>'kind'='Primary' AND p.item_kind IN ('movie','series','collection') THEN -1
            WHEN p.input->>'kind'='Primary' AND p.item_kind='season' THEN -2
            WHEN p.item_kind IN ('movie','series','collection') THEN -3 ELSE -4 END AS priority
          FROM provider p WHERE NOT EXISTS(
            SELECT FROM media.artwork a JOIN media.artwork_generations g ON g.artwork_id=a.id AND g.revision=a.current_generation
            JOIN media.variants v ON v.artwork_id=g.artwork_id AND v.revision=g.revision AND v.variant='native'
            JOIN media.objects o ON o.id=v.object_id
            WHERE a.source_id=$1 AND a.source_artwork_id=p.key AND a.state='enabled' AND g.state='published'
            AND o.state='ready' AND g.rights->'provider_input'=p.input)
          AND NOT EXISTS(SELECT FROM queue.jobs j WHERE j.scope_id=$2 AND j.dedupe_key='image:'||p.key||':'||(p.input->>'tag'))
          AND NOT EXISTS(SELECT FROM media.artwork a JOIN media.artwork_generations g ON g.artwork_id=a.id AND g.revision=a.current_generation
            JOIN queue.jobs j ON j.scope_id=$2 AND j.dedupe_key IN
              ('art:'||a.id::text||':'||g.revision::text||':original','art:'||a.id::text||':'||g.revision::text||':native')
            WHERE a.source_id=$1 AND a.source_artwork_id=p.key AND g.rights->'provider_input'=p.input)
        )
        SELECT DISTINCT ON (key) key,input,priority FROM missing ORDER BY key,priority DESC,external_id"#
    );
    let missing: Vec<(String, Value, i32)> = sqlx::query_as(&sql)
        .bind(run.source_id)
        .bind(run.id)
        .bind(observed)
        .bind(libraries)
        .fetch_all(&mut **tx)
        .await?;
    if missing.is_empty() {
        return Ok(0);
    }
    let source_key: String =
        sqlx::query_scalar("SELECT source_key FROM catalog.sources WHERE id=$1")
            .bind(run.source_id)
            .fetch_one(&mut **tx)
            .await?;
    let (requirements, _) = requirements(tx, run.id).await?;
    // A snapshot that never chose a retry policy gets the patient one.
    let retry = indexing::configuration(run)?
        .map(|c| c.limits.retry)
        .filter(|retry| *retry != RetryPolicy::default())
        .unwrap_or(indexing::PATIENT_RETRY);
    let mut queued = 0;
    for chunk in missing.chunks(2000) {
        let jobs: Vec<BatchJob> = chunk
            .iter()
            .map(|(key, input, priority)| BatchJob {
                dedupe_key: format!("image:{key}:{}", input["tag"].as_str().unwrap_or_default()),
                input: json!({"fetch":1,"source_key":source_key,"source_artwork_id":key,"provider_input":input}),
                priority: *priority as i16,
            })
            .collect();
        queued += queue::enqueue_batch(
            tx,
            "indexing",
            run.id,
            "artwork",
            &requirements,
            retry,
            &jobs,
        )
        .await?;
    }
    sqlx::query("UPDATE ingest.indexing_runs SET artwork_queued=artwork_queued+$2 WHERE run_id=$1")
        .bind(run.id)
        .bind(queued as i64)
        .execute(&mut **tx)
        .await?;
    Ok(queued)
}

#[derive(Debug, Serialize)]
pub struct Sync {
    pub as_of: DateTime<Utc>,
    pub jobs: Vec<SyncJob>,
}
#[derive(Debug, Serialize)]
pub struct SyncJob {
    pub source_id: Uuid,
    pub connection_name: String,
    pub server_version: Option<String>,
    pub state: &'static str,
    pub interval_seconds: i32,
    pub next_run_at: Option<DateTime<Utc>>,
    pub libraries: Vec<SyncLibrary>,
    pub current: Option<SyncRun>,
    pub history: Vec<SyncRun>,
}
#[derive(Debug, Serialize, FromRow)]
pub struct SyncLibrary {
    pub id: String,
    pub title: String,
    pub kind: Option<String>,
    pub titles: i64,
    pub posters: i64,
    pub missing_posters: i64,
}
#[derive(Debug, Clone, Serialize)]
pub struct SyncRun {
    pub id: Uuid,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub result: &'static str,
    pub trigger: Option<String>,
    pub phase: Option<&'static str>,
    pub done: Option<i64>,
    pub total: Option<i64>,
    pub titles: i64,
    pub artwork_saved: i64,
    pub problems: i64,
    pub reason: Option<String>,
    pub message: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct SyncLog {
    pub items: Vec<SyncLogEntry>,
    pub next_after: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct SyncLogEntry {
    pub id: String,
    pub at: DateTime<Utc>,
    pub level: &'static str,
    pub event: String,
    pub code: Option<String>,
    pub title: Option<String>,
    pub attempt: Option<i64>,
    pub message: String,
}

#[derive(FromRow)]
struct JobRow {
    source_id: Uuid,
    name: String,
    server_version: Option<String>,
    source_enabled: bool,
    enabled: bool,
    automatic_runs: bool,
    incremental_seconds: i32,
    next_due_at: DateTime<Utc>,
    selection_json: Value,
}
#[derive(FromRow)]
struct RunRow {
    id: Uuid,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    state: String,
    trigger: Option<String>,
    titles: i64,
    artwork_queued: i64,
    artwork_saved: i64,
    traversed: bool,
    terminal_reason: Option<String>,
    open: i64,
    lost: i64,
    omissions: i64,
    image_code: Option<String>,
    scan_code: Option<String>,
    throttled: bool,
    images_waiting: bool,
}
impl RunRow {
    fn active(&self) -> bool {
        matches!(self.state.as_str(), "running" | "paused")
            || self.state == "complete" && self.open > 0
    }
}

/// Plain sentence for a stable code. Never contains URLs, keys or payloads.
fn explain(code: &str) -> &'static str {
    match code {
        "paused" => "The sync is paused and will continue on its own at the next sync time.",
        "throttled" => "Jellyfin asked for a break. The sync will continue on its own.",
        "image_missing" => "Jellyfin no longer has this image. Refresh the title in Jellyfin.",
        "image_invalid" => {
            "The image is damaged or in a format that cannot be shown. Replace it in Jellyfin."
        }
        "image_unavailable" => "Jellyfin could not supply this image. The next sync tries again.",
        "image_too_large" => "The image is too large. Use a smaller one in Jellyfin.",
        "storage_unavailable" => {
            "The image store did not answer. Check that it is running; the sync tries again on its own."
        }
        "jellyfin_unavailable" | "full_request_retry" | "artwork_fetch_retry" => {
            "Jellyfin did not answer in time. Check that it is running; the sync tries again on its own."
        }
        "jellyfin_refused" => {
            "Jellyfin refused the saved key. Check the key in Jellyfin's dashboard."
        }
        "connection_identity" => {
            "Jellyfin refused the saved key or is now a different server. Check the connection."
        }
        "connection_unavailable" => {
            "The saved connection could not be read. Check the credential store."
        }
        "deadline_expired" => {
            "The sync took too long and was stopped. The next sync picks up what is missing."
        }
        "superseded" => "The settings changed, so a newer sync replaced this one.",
        "attempts_exhausted" => {
            "The worker stopped several times on this step. The next sync tries it again."
        }
        "lease_expired" => "The worker stopped before this step was done. It was started again.",
        "database_unavailable" => "The database did not answer. The sync tries again on its own.",
        "embedding_retry" => "The search model did not answer. The sync tries again on its own.",
        "invalid_input" | "incompatible_input" => {
            "Jellyfin sent something unexpected. Check that the chosen libraries still exist."
        }
        "source_busy" => "Another job is using this library. The sync tries again on its own.",
        "dependency_unavailable" | "upstream_unavailable" => {
            "A service the sync needs did not answer. The sync tries again on its own."
        }
        _ => "Something went wrong. The next sync tries it again.",
    }
}
fn problem_message(problems: i64, code: Option<&str>) -> String {
    let count = if problems == 1 {
        "1 item could not be saved".to_owned()
    } else {
        format!("{problems} items could not be saved")
    };
    match code {
        Some("storage_unavailable" | "upstream_unavailable") => {
            format!("{count} because the image store did not answer. The next sync tries again.")
        }
        Some("jellyfin_unavailable") => {
            format!("{count} because Jellyfin did not answer. The next sync tries again.")
        }
        Some("deadline_expired") => format!("{count} in time. The next sync tries again."),
        _ => format!("{count}. The next sync tries again; the log lists each one."),
    }
}

#[derive(Clone)]
pub struct SyncRepository {
    pool: PgPool,
}
impl SyncRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    async fn jobs(&self, source: Option<Uuid>) -> Result<Vec<JobRow>> {
        Ok(sqlx::query_as(&format!("SELECT s.id AS source_id,COALESCE(c.server_name,s.source_key) AS name,c.server_version,s.state='enabled' AS source_enabled,p.enabled,p.automatic_runs,p.incremental_seconds,p.next_due_at,p.selection_json FROM catalog.sources s JOIN LATERAL ({SYNC_POLICY}) p ON true LEFT JOIN connections.jellyfin c ON c.source_id=s.id WHERE ($1::uuid IS NULL OR s.id=$1) ORDER BY 2,1 LIMIT 100"))
            .bind(source).fetch_all(&self.pool).await?)
    }
    pub async fn get(&self) -> Result<Sync> {
        let as_of = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&self.pool)
            .await?;
        let mut jobs = Vec::new();
        for job in self.jobs(None).await? {
            let mut current = None;
            let mut history = Vec::new();
            let mut paused = false;
            for row in self.run_rows(job.source_id, None).await? {
                if row.active() && current.is_none() {
                    paused = row.state == "paused";
                    current = Some(self.describe(row).await?);
                } else if (history.len() as i64) < HISTORY {
                    history.push(self.describe(row).await?);
                }
            }
            let on = job.source_enabled && job.enabled && job.automatic_runs;
            jobs.push(SyncJob {
                libraries: self.libraries(job.source_id, &job.selection_json).await?,
                source_id: job.source_id,
                connection_name: job.name,
                server_version: job.server_version,
                state: match (&current, on) {
                    (Some(_), _) if !paused => "running",
                    (_, true) => "waiting",
                    _ => "off",
                },
                interval_seconds: job.incremental_seconds,
                next_run_at: on.then_some(job.next_due_at),
                current,
                history,
            });
        }
        Ok(Sync { as_of, jobs })
    }
    async fn libraries(&self, source: Uuid, selection: &Value) -> Result<Vec<SyncLibrary>> {
        let selected: Vec<String> =
            serde_json::from_value(selection["scope"]["library_ids"].clone())
                .map_err(|_| Error::Invalid("library selection"))?;
        Ok(sqlx::query_as(&format!(r#"WITH titles AS (
              SELECT li.library_id,poster.key,EXISTS(SELECT FROM media.artwork a
                WHERE a.source_id=$1 AND a.source_artwork_id=poster.key AND a.state='enabled') AS saved
              FROM catalog.libraries l JOIN catalog.library_items li ON li.library_id=l.id AND li.state='enabled'
              JOIN catalog.source_items si ON si.id=li.source_item_id AND si.state='enabled'
              JOIN catalog.items i ON i.id=si.item_id AND i.kind IN ('movie','series','collection')
              LEFT JOIN LATERAL (SELECT 'live:'||encode(sha256(convert_to((input.value->>'item_id')||':Primary','UTF8')),'hex') AS key
                FROM {PROVIDER_IMAGES} input(value) WHERE input.value->>'kind'='Primary' LIMIT 1) poster ON true
              WHERE l.source_id=$1 AND l.public_id=ANY($2)
            ), counted AS (
              SELECT library_id,count(*) AS titles,count(*) FILTER(WHERE key IS NOT NULL AND saved) AS posters,
                count(*) FILTER(WHERE key IS NOT NULL AND NOT saved) AS missing_posters FROM titles GROUP BY library_id
            )
            SELECT l.public_id AS id,l.title,l.kind,COALESCE(c.titles,0) AS titles,COALESCE(c.posters,0) AS posters,
              COALESCE(c.missing_posters,0) AS missing_posters
            FROM catalog.libraries l LEFT JOIN counted c ON c.library_id=l.id
            WHERE l.source_id=$1 AND l.public_id=ANY($2) AND l.state='enabled' ORDER BY l.title,l.public_id"#))
            .bind(source).bind(selected).fetch_all(&self.pool).await?)
    }
    async fn run_rows(&self, source: Uuid, only: Option<Uuid>) -> Result<Vec<RunRow>> {
        Ok(sqlx::query_as(&format!(r#"SELECT r.id,r.started_at,COALESCE(ir.ended_at,r.finished_at) AS ended_at,r.state,ir.trigger,
              ir.titles,ir.artwork_queued,ir.artwork_saved,COALESCE(r.coverage->>'metadata_traversed'='true',false) AS traversed,
              r.coverage->>'terminal_reason' AS terminal_reason,jobs.open,jobs.lost,
              (SELECT count(*) FROM ingest.artwork_omissions o WHERE o.run_id=r.id) AS omissions,
              (SELECT j.error_code FROM queue.jobs j WHERE j.scope_id=r.id AND j.kind IN ('artwork','embedding')
                AND j.state IN ('ready','leased','failed') AND j.error_code IS NOT NULL
                GROUP BY j.error_code ORDER BY count(*) DESC,j.error_code LIMIT 1) AS image_code,
              (SELECT j.error_code FROM queue.jobs j WHERE j.scope_id=r.id AND j.kind='ingest'
                AND j.state IN ('ready','leased','failed') AND j.error_code IS NOT NULL LIMIT 1) AS scan_code,
              COALESCE(sc.until_at>clock_timestamp(),false) AS throttled,
              COALESCE(sc.artwork_until_at>clock_timestamp(),false) AS images_waiting
            FROM (SELECT recent.* FROM ingest.runs recent JOIN ingest.indexing_runs kept ON kept.run_id=recent.id
              WHERE recent.source_id=$1 AND kept.mode<>'repair' AND ($2::uuid IS NULL OR recent.id=$2)
              ORDER BY recent.started_at DESC,recent.id LIMIT {limit}) r
            JOIN ingest.indexing_runs ir ON ir.run_id=r.id LEFT JOIN ingest.source_cooldowns sc ON sc.source_id=r.source_id
            CROSS JOIN LATERAL (SELECT count(*) FILTER(WHERE j.state IN ('ready','leased')) AS open,
              count(*) FILTER(WHERE j.state IN ('failed','cancelled')) AS lost FROM queue.jobs j
              WHERE j.scope_id=r.id AND j.kind IN ('artwork','embedding') AND j.state IN ('ready','leased','failed','cancelled')) jobs
            ORDER BY r.started_at DESC,r.id"#, limit = HISTORY + 1))
            .bind(source).bind(only).fetch_all(&self.pool).await?)
    }
    async fn describe(&self, row: RunRow) -> Result<SyncRun> {
        let active = row.active();
        let scanned = row.traversed || row.state == "complete";
        let problems = if active {
            // Open jobs may still succeed; only final failures count.
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM queue.jobs WHERE scope_id=$1 AND kind IN ('artwork','embedding') AND state='failed'")
                .bind(row.id).fetch_one(&self.pool).await? + row.omissions
        } else {
            row.lost + row.omissions
        };
        let mut run = SyncRun {
            id: row.id,
            started_at: row.started_at,
            finished_at: if active { None } else { row.ended_at },
            result: match row.state.as_str() {
                _ if active => "running",
                "cancelled" => "cancelled",
                _ if !scanned => "failed",
                _ if problems > 0 => "partial",
                _ => "succeeded",
            },
            trigger: row.trigger.clone(),
            phase: None,
            done: None,
            total: None,
            titles: row.titles,
            artwork_saved: row.artwork_saved,
            problems,
            reason: None,
            message: None,
        };
        if active {
            self.progress(&row, &mut run).await?;
            run.reason = if row.state == "paused" {
                Some("paused".into())
            } else if row.throttled {
                Some("throttled".into())
            } else if row.images_waiting {
                Some(row.image_code.unwrap_or("dependency_unavailable".into()))
            } else {
                row.scan_code
            };
        } else {
            run.reason = match run.result {
                "cancelled" => row.terminal_reason,
                "failed" => row
                    .terminal_reason
                    .or(row.scan_code)
                    .or(Some("dependency_unavailable".into())),
                "partial" => row
                    .terminal_reason
                    .or(row.image_code)
                    .or(Some("image_missing".into())),
                _ => None,
            };
        }
        run.message = match (run.result, run.reason.as_deref()) {
            ("partial", code) => Some(problem_message(problems, code)),
            ("cancelled", None) => Some("The sync was stopped by hand.".into()),
            (_, Some(code)) => Some(explain(code).into()),
            _ => None,
        };
        Ok(run)
    }
    async fn progress(&self, row: &RunRow, run: &mut SyncRun) -> Result<()> {
        let images = (
            Some((row.artwork_queued - row.open).max(0)),
            Some(row.artwork_queued.max(row.open)),
        );
        if row.state == "complete" {
            run.phase = Some("artwork");
            (run.done, run.total) = images;
            return Ok(());
        }
        type Position = (Option<i32>, bool, Option<i64>, Option<i64>);
        let cursor: Option<Position> = sqlx::query_as("SELECT (cursor->>'phase')::int,jsonb_typeof(cursor->'roots')='array',(cursor->>'scanned')::bigint,(cursor->>'expected')::bigint FROM ingest.checkpoints WHERE observed_run_id=$1 ORDER BY updated_at DESC LIMIT 1")
            .bind(row.id).fetch_optional(&self.pool).await?;
        let Some((phase, true, scanned, expected)) = cursor else {
            run.phase = Some("libraries");
            return Ok(());
        };
        match phase.unwrap_or(0) {
            0 => {
                run.phase = Some("titles");
                run.done = scanned;
                run.total = expected.map(|e| e.max(scanned.unwrap_or(0)));
            }
            1 | 2 => run.phase = Some("collections"),
            3 => {
                run.phase = Some("artwork");
                (run.done, run.total) = images;
            }
            _ => run.phase = Some("finishing"),
        }
        Ok(())
    }
    async fn one(&self, source: Uuid, run: Uuid) -> Result<SyncRun> {
        let row = self
            .run_rows(source, Some(run))
            .await?
            .pop()
            .ok_or(Error::NotFound)?;
        self.describe(row).await
    }
    async fn active(&self, source: Uuid) -> Result<Option<Uuid>> {
        Ok(sqlx::query_scalar(&format!("SELECT r.id FROM ingest.runs r JOIN ingest.indexing_runs ir ON ir.run_id=r.id WHERE r.source_id=$1 AND ir.mode<>'repair' AND (r.state IN ('running','paused') OR (r.state='complete' AND {OPEN_JOBS})) ORDER BY r.started_at DESC,r.id LIMIT 1"))
            .bind(source).fetch_optional(&self.pool).await?)
    }
    /// Starts a sync, or returns the one in progress after waking anything that waits.
    pub async fn run_now(&self, source: Uuid) -> Result<SyncRun> {
        let job = self
            .jobs(Some(source))
            .await?
            .pop()
            .ok_or(Error::NotFound)?;
        if !job.source_enabled || !job.enabled {
            return Err(Error::Stale);
        }
        self.recover(Some(source)).await?;
        if let Some(run) = self.active(source).await? {
            sqlx::query("UPDATE ingest.source_cooldowns SET artwork_until_at='-infinity',artwork_failures=0 WHERE source_id=$1 AND artwork_failures>0")
                .bind(source).execute(&self.pool).await?;
            sqlx::query("UPDATE queue.jobs SET available_at=clock_timestamp() WHERE id IN (SELECT id FROM queue.jobs WHERE scope_id=$1 AND state='ready' AND available_at>clock_timestamp() ORDER BY id FOR UPDATE SKIP LOCKED)")
                .bind(run).execute(&self.pool).await?;
            return self.one(source, run).await;
        }
        let (policy_id, policy_version): (Uuid, i64) = sqlx::query_as(&format!(
            "SELECT p.id,p.version FROM catalog.sources s JOIN LATERAL ({SYNC_POLICY}) p ON true WHERE s.id=$1"
        ))
        .bind(source)
        .fetch_one(&self.pool)
        .await?;
        let run = IndexingRepository::new(self.pool.clone())
            .start(&StartRequest {
                request_id: Uuid::new_v4(),
                policy_id,
                policy_version,
                scope: None,
            })
            .await?;
        self.one(source, run.id).await
    }
    /// Resumes paused syncs that are due and replaces those that can never continue.
    /// With a source, its paused sync resumes at once.
    pub async fn recover(&self, source: Option<Uuid>) -> Result<()> {
        const STUCK: &str = "(NOT EXISTS(SELECT FROM ingest.indexing_runs ir WHERE ir.run_id=r.id AND ir.source_configuration=s.configuration) OR NOT p.enabled OR p.version<>r.policy_version OR (r.state='running' AND NOT EXISTS(SELECT FROM queue.jobs j WHERE j.scope_id=r.id AND j.kind='ingest' AND j.state IN ('ready','leased'))))";
        let rows: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(&format!("SELECT r.id,r.policy_id,{STUCK} FROM ingest.runs r JOIN ingest.policies p ON p.id=r.policy_id JOIN catalog.sources s ON s.id=r.source_id WHERE r.state IN ('running','paused') AND ($1::uuid IS NULL OR r.source_id=$1) AND ({STUCK} OR (r.state='paused' AND ($1::uuid IS NOT NULL OR p.next_due_at<=clock_timestamp()))) ORDER BY r.id LIMIT 32"))
            .bind(source).fetch_all(&self.pool).await?;
        let ingest = IngestRepository::new(self.pool.clone());
        for (run, policy, stuck) in rows {
            if !stuck {
                match ingest.resume(run).await {
                    Ok(()) => continue,
                    Err(Error::Stale) => {}
                    Err(error) => return Err(error),
                }
            }
            let mut tx = self.pool.begin().await?;
            lock_policy_source(&mut tx, policy).await?;
            let replaced = sqlx::query(&format!("UPDATE ingest.runs u SET state='cancelled',finished_at=clock_timestamp(),coverage=u.coverage||'{{\"terminal_reason\":\"superseded\"}}'::jsonb FROM ingest.runs r JOIN ingest.policies p ON p.id=r.policy_id JOIN catalog.sources s ON s.id=r.source_id WHERE u.id=$1 AND r.id=u.id AND r.state IN ('running','paused') AND ({STUCK} OR r.state='paused')"))
                .bind(run).execute(&mut *tx).await?.rows_affected();
            if replaced == 1 {
                queue::cancel_scope(&mut tx, "indexing", run, false).await?;
                note_ended(&mut tx, run).await?;
                sqlx::query("UPDATE ingest.policies SET next_due_at=LEAST(next_due_at,clock_timestamp()) WHERE source_id=(SELECT source_id FROM ingest.runs WHERE id=$1) AND enabled AND automatic_runs")
                    .bind(run).execute(&mut *tx).await?;
                tracing::warn!(%run, "sync could not continue and is replaced");
            }
            tx.commit().await?;
        }
        Ok(())
    }
    /// Removes routine rows of finished syncs in small batches. Failures and retries of
    /// the newest runs stay readable. Returns the number of removed jobs.
    pub async fn prune(&self) -> Result<u64> {
        let runs: Vec<(Uuid, bool)> = sqlx::query_as(&format!("SELECT id,old FROM (SELECT r.id,ir.pruned_at,row_number() OVER(PARTITION BY r.source_id ORDER BY r.started_at DESC,r.id)>$1 AS old FROM ingest.runs r JOIN ingest.indexing_runs ir ON ir.run_id=r.id WHERE r.state IN ('complete','failed','cancelled') AND NOT {OPEN_JOBS}) finished WHERE CASE WHEN old THEN EXISTS(SELECT FROM queue.jobs j WHERE j.scope_id=finished.id AND j.kind IN ('artwork','embedding')) OR EXISTS(SELECT FROM ingest.item_observations o WHERE o.run_id=finished.id) ELSE pruned_at IS NULL END ORDER BY id LIMIT 4"))
            .bind(HISTORY).fetch_all(&self.pool).await?;
        let mut removed = 0;
        for (run, old) in runs {
            let mut tx = self.pool.begin().await?;
            let policy: Uuid =
                sqlx::query_scalar("SELECT policy_id FROM ingest.runs WHERE id=$1 FOR UPDATE")
                    .bind(run)
                    .fetch_one(&mut *tx)
                    .await?;
            let ids: Vec<Uuid> = sqlx::query_scalar("SELECT j.id FROM queue.jobs j WHERE j.scope_id=$1 AND j.kind IN ('artwork','embedding') AND ($2 OR (j.state='complete' AND NOT EXISTS(SELECT FROM queue.redrives d WHERE d.job_id=j.id) AND NOT EXISTS(SELECT FROM queue.attempts a WHERE a.job_id=j.id AND a.outcome NOT IN ('running','complete','released')))) AND NOT EXISTS(SELECT FROM ingest.request_receipts rr JOIN catalog.collection_members m ON m.observation_receipt_id=rr.id WHERE rr.job_id=j.id) LIMIT $3")
                .bind(run).bind(old).bind(PRUNE_ROWS).fetch_all(&mut *tx).await?;
            for sql in [
                "DELETE FROM ingest.request_resolutions WHERE receipt_id IN (SELECT id FROM ingest.request_receipts WHERE job_id=ANY($1))",
                "DELETE FROM ingest.request_receipts WHERE job_id=ANY($1)",
                "DELETE FROM ingest.request_work_units WHERE job_id=ANY($1)",
                "DELETE FROM ingest.run_redrives WHERE request_id IN (SELECT request_id FROM queue.redrives WHERE job_id=ANY($1))",
                "DELETE FROM queue.redrives WHERE job_id=ANY($1)",
                "DELETE FROM queue.attempts WHERE job_id=ANY($1)",
                "DELETE FROM queue.jobs WHERE id=ANY($1)",
            ] {
                sqlx::query(sql).bind(&ids).execute(&mut *tx).await?;
            }
            if (ids.len() as i64) < PRUNE_ROWS {
                // The traversal job stays; its routine receipts and attempts go.
                sqlx::query("DELETE FROM queue.attempts a USING queue.jobs j WHERE j.scope_id=$1 AND a.job_id=j.id AND a.outcome='released'")
                    .bind(run).execute(&mut *tx).await?;
                const ROUTINE: &str = "SELECT rr.id FROM ingest.request_receipts rr WHERE rr.run_id=$1 AND rr.outcome='success' AND NOT EXISTS(SELECT FROM catalog.collection_members m WHERE m.observation_receipt_id=rr.id)";
                sqlx::query(&format!(
                    "DELETE FROM ingest.request_resolutions WHERE receipt_id IN ({ROUTINE})"
                ))
                .bind(run)
                .execute(&mut *tx)
                .await?;
                sqlx::query(&format!(
                    "DELETE FROM ingest.request_receipts WHERE id IN ({ROUTINE})"
                ))
                .bind(run)
                .execute(&mut *tx)
                .await?;
                if old {
                    for sql in [
                        "DELETE FROM ingest.primary_receipts WHERE run_id=$1",
                        "DELETE FROM ingest.item_observations WHERE run_id=$1",
                        "DELETE FROM ingest.artwork_omissions WHERE run_id=$1",
                    ] {
                        sqlx::query(sql).bind(run).execute(&mut *tx).await?;
                    }
                }
                sqlx::query(
                    "UPDATE ingest.indexing_runs SET pruned_at=clock_timestamp() WHERE run_id=$1",
                )
                .bind(run)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            tracing::debug!(%run, %policy, removed = ids.len(), "finished sync rows removed");
            removed += ids.len() as u64;
        }
        Ok(removed)
    }
    pub async fn log(
        &self,
        source: Uuid,
        run: Uuid,
        after: Option<&str>,
        limit: u32,
    ) -> Result<SyncLog> {
        if !(1..=200).contains(&limit) {
            return Err(Error::Invalid("page"));
        }
        let cursor: Option<(i64, &str)> = after
            .map(|after| {
                let (at, id) = after.split_once('.')?;
                Some((at.parse().ok()?, id))
            })
            .map(|parsed| parsed.ok_or(Error::Invalid("log cursor")))
            .transpose()?;
        let summary = self.one(source, run).await?;
        #[derive(FromRow)]
        struct Row {
            id: String,
            at: DateTime<Utc>,
            event: String,
            code: Option<String>,
            title: Option<String>,
            attempt: Option<i64>,
        }
        let rows: Vec<Row> = sqlx::query_as(r#"WITH entries AS (
              SELECT 'attempt:'||a.job_id::text||':'||a.fence::text AS id,COALESCE(a.finished_at,a.started_at) AS at,
                CASE WHEN a.outcome IN ('permanent','exhausted') THEN 'failed' ELSE 'retry' END||':'||j.kind AS event,
                COALESCE(a.error_code,a.outcome) AS code,
                COALESCE(j.input->'provider_input'->>'item_id',j.input->>'external_id',
                  (SELECT g.rights->'provider_input'->>'item_id' FROM media.artwork a2 JOIN media.artwork_generations g ON g.artwork_id=a2.id AND g.revision=a2.current_generation
                    WHERE a2.source_id=$2 AND a2.source_artwork_id=j.input->>'source_artwork_id')) AS item,
                (SELECT count(*) FROM queue.attempts earlier WHERE earlier.job_id=a.job_id AND earlier.fence<=a.fence
                  AND earlier.outcome NOT IN ('released','complete')) AS attempt
              FROM queue.jobs j JOIN queue.attempts a ON a.job_id=j.id
              WHERE j.scope_id=$1 AND a.outcome IN ('permanent','exhausted','retryable','throttled','lease_expired')
              UNION ALL
              SELECT 'image:'||o.source_artwork_id,o.observed_at,'failed:artwork','image_'||o.code,
                (SELECT g.rights->'provider_input'->>'item_id' FROM media.artwork a JOIN media.artwork_generations g ON g.artwork_id=a.id AND g.revision=a.current_generation
                  WHERE a.source_id=$2 AND a.source_artwork_id=o.source_artwork_id),NULL
              FROM ingest.artwork_omissions o WHERE o.run_id=$1
              UNION ALL
              SELECT 'member:'||rr.id::text,rr.reserved_at,'skipped:member','outside_libraries',NULL,NULL
              FROM ingest.request_receipts rr WHERE rr.run_id=$1 AND rr.operation='collection' AND NOT rr.is_request
                AND rr.outcome IN ('skipped','unresolved') AND rr.operation_key LIKE 'member:%'
              UNION ALL
              SELECT 'run:started',r.started_at,'started',NULL,NULL,NULL FROM ingest.runs r WHERE r.id=$1
              UNION ALL
              SELECT 'run:scanned',r.finished_at,'scanned',NULL,NULL,NULL FROM ingest.runs r WHERE r.id=$1 AND r.state='complete' AND r.finished_at IS NOT NULL
              UNION ALL
              SELECT 'run:finished',$3::timestamptz,'finished',NULL,NULL,NULL WHERE $3::timestamptz IS NOT NULL
            )
            SELECT e.id,e.at,e.event,e.code,e.attempt,
              (SELECT si.metadata->>'title' FROM catalog.source_items si WHERE si.source_id=$2 AND si.external_id=e.item) AS title
            FROM (SELECT * FROM entries WHERE $4::bigint IS NULL OR ((extract(epoch FROM at)*1000000)::bigint,id COLLATE "C")<($4,$5 COLLATE "C")
              ORDER BY (extract(epoch FROM at)*1000000)::bigint DESC,id COLLATE "C" DESC LIMIT $6) e
            ORDER BY (extract(epoch FROM e.at)*1000000)::bigint DESC,e.id COLLATE "C" DESC"#)
            .bind(run).bind(source).bind(summary.finished_at).bind(cursor.map(|c| c.0)).bind(cursor.map(|c| c.1))
            .bind(i64::from(limit)).fetch_all(&self.pool).await?;
        let next_after = (rows.len() == limit as usize)
            .then(|| rows.last())
            .flatten()
            .map(|row| format!("{}.{}", row.at.timestamp_micros(), row.id));
        let items = rows
            .into_iter()
            .map(|row| {
                let (event, _) = row.event.split_once(':').unwrap_or((&row.event, ""));
                let (level, code, message) = match event {
                    "failed" => (
                        "error",
                        row.code.clone(),
                        explain(row.code.as_deref().unwrap_or_default()).to_owned(),
                    ),
                    "retry" => (
                        "warning",
                        row.code.clone(),
                        explain(row.code.as_deref().unwrap_or_default()).to_owned(),
                    ),
                    "skipped" => (
                        "info",
                        row.code.clone(),
                        "A collection includes a title outside the chosen libraries, so it was left out."
                            .into(),
                    ),
                    "started" => (
                        "info",
                        None,
                        match summary.trigger.as_deref() {
                            Some("manual") => "Sync started by hand.",
                            Some(_) => "Sync started automatically.",
                            None => "Sync started.",
                        }
                        .into(),
                    ),
                    "scanned" => (
                        "info",
                        None,
                        format!("Checked {} titles.", summary.titles),
                    ),
                    _ => (
                        match summary.result {
                            "succeeded" | "cancelled" => "info",
                            "partial" => "warning",
                            _ => "error",
                        },
                        summary.reason.clone(),
                        format!(
                            "Sync ended: {} titles checked, {} images saved, {} problems.",
                            summary.titles, summary.artwork_saved, summary.problems
                        ),
                    ),
                };
                SyncLogEntry {
                    id: row.id,
                    at: row.at,
                    level,
                    event: row.event.replace(':', "_"),
                    code,
                    title: row.title,
                    attempt: row.attempt,
                    message,
                }
            })
            .collect();
        Ok(SyncLog { items, next_after })
    }
}
