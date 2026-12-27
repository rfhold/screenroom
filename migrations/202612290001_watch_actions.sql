CREATE VIEW personal.watch_targets AS
 SELECT i.id,i.parent_id,i.public_id,i.kind,si.source_id,si.id AS source_item,si.external_id,lib.public_id AS library
 FROM catalog.items i JOIN catalog.source_items si ON si.item_id=i.id
 JOIN catalog.library_items li ON li.source_item_id=si.id
 JOIN catalog.libraries lib ON lib.id=li.library_id
 WHERE si.state='enabled' AND li.state='enabled' AND lib.state='enabled';
GRANT SELECT ON personal.watch_targets TO screenroom_user;
GRANT INSERT,UPDATE ON playback.freshness TO screenroom_user;

-- A lost acknowledgement leaves the remote profile fenced, including after relinking.
CREATE TABLE personal.watch_effects (
 id uuid PRIMARY KEY,
 source_id uuid NOT NULL REFERENCES catalog.sources(id),
 remote_profile_id text NOT NULL,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 UNIQUE(source_id,remote_profile_id)
);
GRANT SELECT,INSERT,DELETE ON personal.watch_effects TO screenroom_user;
GRANT SELECT ON personal.watch_effects TO screenroom_playback;
GRANT USAGE ON SCHEMA personal TO screenroom_playback;

CREATE OR REPLACE FUNCTION playback.has_pending_effect(target_user uuid,target_source uuid,target_revision text) RETURNS boolean
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH profiles AS (
  SELECT l.jellyfin_user_id FROM identity.jellyfin_user_links l JOIN catalog.sources s ON s.source_key=l.source_id
   WHERE l.user_id=target_user AND s.id=target_source
 )
 SELECT EXISTS(SELECT FROM playback.effects e WHERE e.source_id=target_source AND e.status IN ('pending','unknown')
  AND (e.user_id=target_user AND e.binding_revision=target_revision OR e.remote_profile_id IN (SELECT * FROM profiles)))
 OR EXISTS(SELECT FROM personal.watch_effects e WHERE e.source_id=target_source AND e.remote_profile_id IN (SELECT * FROM profiles))
$$;

-- Point confirmations are not complete snapshots. A later complete acquisition supersedes them.
CREATE TABLE personal.watch_confirmations (
 user_id uuid NOT NULL REFERENCES identity.users(id),
 source_id uuid NOT NULL REFERENCES catalog.sources(id),
 binding_revision text NOT NULL,
 playback_epoch bigint NOT NULL,
 source_item_id uuid NOT NULL,
 watched boolean NOT NULL,
 fetched_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(user_id,source_id,source_item_id),
 FOREIGN KEY(source_item_id,source_id) REFERENCES catalog.source_items(id,source_id)
);
GRANT SELECT ON personal.watch_confirmations TO screenroom_user,screenroom_catalog;
GRANT INSERT,UPDATE,DELETE ON personal.watch_confirmations TO screenroom_user;
GRANT UPDATE(playback_epoch) ON personal.watched_snapshots TO screenroom_user;
