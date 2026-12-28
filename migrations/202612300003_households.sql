ALTER TABLE identity.households ADD COLUMN mode text NOT NULL DEFAULT 'local'
 CHECK (mode IN ('local','passkey','oidc')), ADD UNIQUE(id,mode);
ALTER TABLE identity.accounts ADD FOREIGN KEY (household_id,mode) REFERENCES identity.households(id,mode);
ALTER TABLE identity.invites ADD COLUMN issuer uuid REFERENCES identity.accounts(user_id),
 ADD FOREIGN KEY (household_id,mode) REFERENCES identity.households(id,mode);

-- Indexing runs cover a whole source. Keep private run inputs out of the user role.
CREATE VIEW identity.library_status AS
 SELECT l.public_id,l.title,l.state AS library_state,s.state AS source_state,
   latest.state AS sync_state,last_success.finished_at
 FROM catalog.sources s JOIN catalog.libraries l ON l.source_id=s.id
 LEFT JOIN LATERAL (
    SELECT r.state FROM ingest.runs r JOIN ingest.indexing_runs i ON i.run_id=r.id
    WHERE r.source_id=s.id ORDER BY r.started_at DESC,r.id LIMIT 1
 ) latest ON true
 LEFT JOIN LATERAL (
    SELECT r.finished_at FROM ingest.runs r JOIN ingest.indexing_runs i ON i.run_id=r.id
    WHERE r.source_id=s.id AND r.state='complete' AND r.finished_at IS NOT NULL
    ORDER BY r.finished_at DESC LIMIT 1
 ) last_success ON true
 WHERE s.state<>'deleted' AND l.state<>'absent';
GRANT SELECT ON identity.library_status TO screenroom_user;
