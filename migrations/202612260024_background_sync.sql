-- Queue: ordered claims, scoped counts and cheap history lookups.
ALTER TABLE queue.jobs ADD COLUMN priority smallint NOT NULL DEFAULT 0;
DROP INDEX queue.ready_jobs;
CREATE INDEX ready_jobs ON queue.jobs(priority DESC,available_at,id) WHERE state IN ('ready','leased');
CREATE INDEX leased_jobs ON queue.jobs(scope_id,lease_until) WHERE state='leased';
CREATE INDEX jobs_scope_state ON queue.jobs(scope_id,kind,state);
CREATE INDEX jobs_scope_key ON queue.jobs(scope_id,dedupe_key);
CREATE INDEX request_receipts_job ON ingest.request_receipts(job_id);
CREATE INDEX collection_members_receipt ON catalog.collection_members(observation_receipt_id);

ALTER TABLE ingest.indexing_runs
 ADD COLUMN trigger text CHECK(trigger IN ('automatic','manual')),
 ADD COLUMN titles bigint NOT NULL DEFAULT 0 CHECK(titles>=0),
 ADD COLUMN artwork_queued bigint NOT NULL DEFAULT 0 CHECK(artwork_queued>=0),
 ADD COLUMN artwork_saved bigint NOT NULL DEFAULT 0 CHECK(artwork_saved>=0),
 ADD COLUMN ended_at timestamptz,
 ADD COLUMN pruned_at timestamptz;
CREATE INDEX runs_source_started ON ingest.runs(source_id,started_at DESC,id);

ALTER TABLE ingest.source_cooldowns
 ADD COLUMN artwork_until_at timestamptz NOT NULL DEFAULT '-infinity',
 ADD COLUMN artwork_failures integer NOT NULL DEFAULT 0 CHECK(artwork_failures>=0);

ALTER TABLE catalog.libraries ADD COLUMN kind text CHECK(kind IN ('movies','television','collections'));
UPDATE catalog.libraries l SET kind=root.value->>'kind'
FROM ingest.checkpoints c
CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(c.cursor->'roots')='array' THEN c.cursor->'roots' ELSE '[]'::jsonb END) root(value)
WHERE c.source_id=l.source_id AND root.value->>'external_id'=l.external_id
 AND root.value->>'kind' IN ('movies','television','collections');

-- Saved-image totals of earlier runs; two variant jobs made one image.
UPDATE ingest.indexing_runs ir SET
 titles=(SELECT count(DISTINCT o.external_id) FROM ingest.item_observations o
  JOIN catalog.source_items si ON si.source_id=o.source_id AND si.external_id=o.external_id
  JOIN catalog.items i ON i.id=si.item_id
  WHERE o.run_id=ir.run_id AND i.kind IN ('movie','series','collection')),
 artwork_queued=(SELECT count(DISTINCT j.input->>'source_artwork_id') FROM queue.jobs j WHERE j.scope_id=ir.run_id AND j.kind='artwork'),
 artwork_saved=(SELECT count(DISTINCT j.input->>'source_artwork_id') FROM queue.jobs j WHERE j.scope_id=ir.run_id AND j.kind='artwork' AND j.state='complete'
  AND NOT EXISTS(SELECT FROM queue.jobs other WHERE other.scope_id=j.scope_id AND other.kind='artwork' AND other.state<>'complete' AND other.dedupe_key=
   CASE WHEN j.dedupe_key LIKE '%:native' THEN left(j.dedupe_key,-6)||'original' ELSE left(j.dedupe_key,-8)||'native' END));
UPDATE ingest.indexing_runs ir SET ended_at=r.finished_at FROM ingest.runs r
WHERE r.id=ir.run_id AND r.state IN ('complete','failed','cancelled')
 AND NOT EXISTS(SELECT FROM queue.jobs j WHERE j.scope_id=r.id AND j.state IN ('ready','leased'));

-- One traversal lease per source is guaranteed by the single active run and its
-- single traversal job. This caps parallel image work across worker processes.
CREATE OR REPLACE FUNCTION ingest.indexing_source_available(run_id uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
 SELECT NOT EXISTS(SELECT FROM ingest.indexing_runs ir WHERE ir.run_id=$1)
 OR (
  SELECT count(*) FROM queue.jobs j JOIN ingest.runs busy ON busy.id=j.scope_id
  JOIN ingest.runs current ON current.source_id=busy.source_id
  WHERE current.id=$1 AND j.state='leased' AND j.lease_until>statement_timestamp()
 )<17
$$;

-- No sync may hold its source for longer than two days, whatever its snapshot says.
CREATE OR REPLACE FUNCTION ingest.indexing_deadline_valid(run_id uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
 SELECT NOT EXISTS(
  SELECT FROM ingest.indexing_runs ir JOIN ingest.runs r ON r.id=ir.run_id
  WHERE r.id=$1 AND r.started_at+make_interval(secs=>LEAST((r.policy_snapshot->'selection_json'->'limits'->>'deadline_seconds')::integer,172800))<=statement_timestamp()
 )
$$;

-- Existing enabled syncs become automatic. The version stays, so a run in
-- progress keeps going. An already automatic policy keeps its own cadence.
UPDATE ingest.policies p SET
 selection_json=p.selection_json
  ||CASE WHEN p.selection_json->>'mode'='full' THEN '{"mode":"incremental"}'::jsonb ELSE '{}'::jsonb END
  ||jsonb_build_object('automatic_runs',true,'cadence_seconds',CASE WHEN p.automatic_runs THEN p.incremental_seconds ELSE 21600 END)
  ||jsonb_build_object('limits',(p.selection_json->'limits')||jsonb_build_object(
    'work_requests',GREATEST((p.selection_json->'limits'->>'work_requests')::integer,400),
    'work_records',GREATEST((p.selection_json->'limits'->>'work_records')::integer,400),
    'deadline_seconds',LEAST((p.selection_json->'limits'->>'deadline_seconds')::integer,86400),
    'retry','{"max_attempts":12,"base_seconds":60,"cap_seconds":3600,"jitter_percent":25}'::jsonb)),
 incremental_seconds=CASE WHEN p.automatic_runs THEN p.incremental_seconds ELSE 21600 END,
 automatic_runs=true,
 next_due_at=LEAST(p.next_due_at,clock_timestamp())
WHERE p.enabled AND p.selection_json ? 'indexing' AND p.selection_json->>'mode'<>'repair'
 AND jsonb_typeof(p.selection_json->'limits')='object'
 AND p.id=(SELECT q.id FROM ingest.policies q WHERE q.source_id=p.source_id AND q.enabled
  AND q.selection_json ? 'indexing' AND q.selection_json->>'mode'<>'repair'
  ORDER BY q.automatic_runs DESC,q.id LIMIT 1);

-- Work already queued for those syncs gets the same patience with outages.
UPDATE queue.jobs j SET max_attempts=GREATEST(j.max_attempts,12),retry_base_seconds=GREATEST(j.retry_base_seconds,60),
 retry_cap_seconds=GREATEST(j.retry_cap_seconds,3600)
FROM ingest.runs r JOIN ingest.policies p ON p.id=r.policy_id
WHERE j.scope_id=r.id AND j.queue_name='indexing' AND j.state IN ('ready','leased')
 AND r.state IN ('running','paused','complete') AND p.enabled AND p.automatic_runs
 AND p.selection_json ? 'indexing' AND p.selection_json->>'mode'<>'repair';

GRANT DELETE ON queue.jobs,queue.attempts,queue.redrives,ingest.run_redrives,ingest.request_receipts,
 ingest.request_resolutions,ingest.request_work_units,ingest.primary_receipts,ingest.item_observations TO screenroom_worker;
GRANT SELECT(server_version) ON connections.jellyfin TO screenroom_worker;
