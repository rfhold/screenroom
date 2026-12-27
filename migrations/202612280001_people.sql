CREATE INDEX people_name_trgm ON catalog.people USING gin (name gin_trgm_ops);
-- Unchanged titles need their credits and portraits on the next reconciliation.
UPDATE ingest.indexing_progress SET next_reconcile_at=LEAST(next_reconcile_at,clock_timestamp());
