-- When a title came out and when its source got it, for the recent rows on Home.
ALTER TABLE catalog.source_items ADD COLUMN released_on date, ADD COLUMN added_at timestamptz;
-- Changed-titles syncs skip the titles already here, so the next one reads everything.
UPDATE ingest.indexing_progress SET next_reconcile_at=LEAST(next_reconcile_at,clock_timestamp());
