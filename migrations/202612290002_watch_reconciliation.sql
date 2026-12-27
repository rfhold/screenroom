-- Before I/O the whole batch is potentially dispatched. On a clean drain only
-- requests without a definitive response need completion evidence.
ALTER TABLE personal.watch_effects
 ADD COLUMN user_id uuid,
 ADD COLUMN binding_revision text,
 ADD COLUMN connection_id uuid,
 ADD COLUMN connection_generation bigint,
 ADD COLUMN watched boolean,
 ADD COLUMN targets jsonb,
 ADD COLUMN uncertain_items uuid[],
 ADD COLUMN dispatch_claim bytea;
REVOKE DELETE ON personal.watch_effects FROM screenroom_user;

CREATE FUNCTION personal.lock_watch_dispatch(batch uuid,claim uuid) RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE effect personal.watch_effects;
BEGIN
 SELECT * INTO STRICT effect FROM personal.watch_effects
  WHERE id=batch AND dispatch_claim=sha256(uuid_send(claim)) FOR UPDATE;
 PERFORM 1 FROM catalog.sources s JOIN connections.jellyfin c ON c.source_id=s.id
  WHERE s.id=effect.source_id AND s.state='enabled' AND s.provider='jellyfin'
   AND c.id=effect.connection_id AND c.generation=effect.connection_generation
   AND s.configuration->>'connection_id'=c.id::text
   AND s.configuration->>'connection_generation'=c.generation::text
   AND s.configuration->>'locator_revision'=c.revision
  FOR SHARE OF s,c;
 RETURN FOUND;
END $$;
REVOKE ALL ON FUNCTION personal.lock_watch_dispatch(uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION personal.lock_watch_dispatch(uuid,uuid) TO screenroom_user;

CREATE FUNCTION personal.finish_watch_dispatch(batch uuid,claim uuid,uncertain uuid[]) RETURNS void
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 IF cardinality(uncertain)=0 THEN
  DELETE FROM personal.watch_effects WHERE id=batch AND dispatch_claim=sha256(uuid_send(claim));
 ELSE
  UPDATE personal.watch_effects SET uncertain_items=uncertain,dispatch_claim=NULL
   WHERE id=batch AND dispatch_claim=sha256(uuid_send(claim));
 END IF;
 IF NOT FOUND THEN RAISE EXCEPTION 'stale watch dispatch'; END IF;
END $$;
REVOKE ALL ON FUNCTION personal.finish_watch_dispatch(uuid,uuid,uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION personal.finish_watch_dispatch(uuid,uuid,uuid[]) TO screenroom_user;

CREATE TABLE personal.watch_reconciliations (
 batch_id uuid PRIMARY KEY,
 effect jsonb NOT NULL,
 evidence text NOT NULL CHECK(evidence IN ('remote_completion','controlled_quiescence')),
 evidence_ref text NOT NULL CHECK(length(evidence_ref)<=256 AND evidence_ref ~ '[^[:space:]]'),
 resolved_by text NOT NULL DEFAULT session_user,
 resolved_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

-- Owner-only. Evidence must cover every uncertain request. Interrupted batches
-- and legacy rows have no final accounting and require controlled quiescence.
CREATE FUNCTION personal.resolve_watch_effect(batch uuid,proof text,proof_ref text) RETURNS void
 LANGUAGE plpgsql SECURITY INVOKER SET search_path=pg_catalog AS $$
DECLARE effect personal.watch_effects;
BEGIN
 SELECT * INTO STRICT effect FROM personal.watch_effects WHERE id=batch FOR UPDATE NOWAIT;
 IF effect.uncertain_items IS NULL AND proof IS DISTINCT FROM 'controlled_quiescence' THEN
  RAISE EXCEPTION 'controlled quiescence required for interrupted dispatch';
 END IF;
 INSERT INTO personal.watch_reconciliations(batch_id,effect,evidence,evidence_ref)
  VALUES(batch,to_jsonb(effect)-'dispatch_claim',proof,proof_ref);
 PERFORM 1 FROM identity.users u JOIN identity.jellyfin_user_links l ON l.user_id=u.id
  JOIN catalog.sources s ON s.source_key=l.source_id
  WHERE s.id=effect.source_id AND l.jellyfin_user_id=effect.remote_profile_id
  ORDER BY u.id FOR UPDATE OF u;
 INSERT INTO playback.freshness(user_id,source_id,binding_revision,epoch)
  SELECT u.id,s.id,u.updated_at::text,1 FROM identity.users u JOIN identity.jellyfin_user_links l ON l.user_id=u.id
   JOIN catalog.sources s ON s.source_key=l.source_id
   WHERE s.id=effect.source_id AND l.jellyfin_user_id=effect.remote_profile_id
  ON CONFLICT(user_id,source_id,binding_revision) DO UPDATE
   SET epoch=playback.freshness.epoch+1,updated_at=clock_timestamp();
 DELETE FROM personal.watch_effects WHERE id=batch;
END $$;
REVOKE ALL ON FUNCTION personal.resolve_watch_effect(uuid,text,text) FROM PUBLIC;
