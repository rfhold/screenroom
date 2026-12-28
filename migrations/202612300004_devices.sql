ALTER TABLE identity.devices
 ADD COLUMN pulse_at timestamptz,
 ADD COLUMN session_id uuid,
 ADD COLUMN playback_state text NOT NULL DEFAULT 'idle' CHECK(playback_state IN ('idle','playing','paused'));

CREATE TABLE identity.device_history (
 session_id uuid PRIMARY KEY,
 device_id uuid NOT NULL,
 device_name text NOT NULL,
 user_id uuid NOT NULL REFERENCES identity.accounts(user_id) ON DELETE CASCADE,
 household_id uuid,
 item_id text NOT NULL,
 title text NOT NULL,
 position_ms bigint NOT NULL,
 duration_ms bigint NOT NULL,
 updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX device_history_user ON identity.device_history(user_id,updated_at DESC);
CREATE INDEX device_history_household ON identity.device_history(household_id,updated_at DESC);

CREATE TABLE identity.device_commands (
 target uuid PRIMARY KEY REFERENCES identity.devices(id) ON DELETE CASCADE,
 sender uuid NOT NULL REFERENCES identity.devices(id) ON DELETE CASCADE,
 operation text NOT NULL CHECK(operation IN ('play','stop','pause','resume','seek')),
 session_id uuid,
 item_id text NOT NULL,
 message text NOT NULL,
 position_ms bigint NOT NULL,
 expires_at timestamptz NOT NULL DEFAULT clock_timestamp()+interval '15 seconds',
 CHECK((operation='play')=(session_id IS NULL))
);

-- Only expose public metadata for live gateway sessions.
CREATE VIEW identity.live_playback AS
 SELECT p.id,p.user_id,p.public_item_id AS item_id,coalesce(si.metadata->>'title','') AS title,
 p.capabilities->>'app_device' AS app_device
 FROM playback.sessions p
 JOIN catalog.source_items si ON si.id=p.source_item_id
 JOIN identity.users u ON u.id=p.user_id
 WHERE p.state IN ('ready','playing','paused') AND p.lease_until>clock_timestamp()
 AND p.absolute_until>clock_timestamp() AND u.state='enabled';

CREATE VIEW identity.online_devices AS
 SELECT d.id,d.name,d.user_id,u.display_name,d.shared,d.allow_control,d.pulse_at,
 a.mode,a.household_id,p.id AS session_id,p.item_id,p.title,h.position_ms,h.duration_ms,
 CASE WHEN p.id IS NULL THEN 'idle' ELSE d.playback_state END AS state
 FROM identity.devices d
 JOIN identity.accounts a ON a.user_id=d.user_id
 JOIN identity.users u ON u.id=a.user_id
 LEFT JOIN identity.households g ON g.id=a.household_id
 LEFT JOIN identity.device_history h ON h.session_id=d.session_id AND h.device_id=d.id
 AND h.household_id IS NOT DISTINCT FROM a.household_id
 LEFT JOIN identity.live_playback p ON p.id=h.session_id AND p.app_device=d.id::text
 AND p.user_id=CASE WHEN a.shared_history THEN g.shared_user_id ELSE a.user_id END
 WHERE d.pulse_at>clock_timestamp()-interval '30 seconds'
 AND d.expires_at>clock_timestamp() AND u.state='enabled';

GRANT SELECT ON identity.online_devices,identity.live_playback TO screenroom_user;
GRANT SELECT,INSERT,UPDATE ON identity.device_history TO screenroom_user;
GRANT SELECT,INSERT,UPDATE,DELETE ON identity.device_commands TO screenroom_user;
