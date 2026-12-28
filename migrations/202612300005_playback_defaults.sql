CREATE FUNCTION identity.playback_defaults(device uuid, account uuid, effective uuid, method text)
RETURNS TABLE (household_defaults jsonb, account_defaults jsonb, device_defaults jsonb)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
 SELECT h.defaults, a.defaults, d.defaults
 FROM identity.devices d
 JOIN identity.accounts a ON a.user_id=d.user_id
 JOIN identity.users u ON u.id=a.user_id
 LEFT JOIN identity.households h ON h.id=a.household_id
 WHERE d.id=device AND a.user_id=account AND a.mode=method
   AND d.expires_at>now() AND u.state='enabled'
   AND effective=CASE WHEN a.shared_history THEN h.shared_user_id ELSE a.user_id END
$$;
REVOKE ALL ON FUNCTION identity.playback_defaults(uuid,uuid,uuid,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION identity.playback_defaults(uuid,uuid,uuid,text) TO screenroom_playback;

-- Returning to an earlier profile must not reactivate its signed URLs.
ALTER TABLE identity.accounts ADD COLUMN playback_generation bigint NOT NULL DEFAULT 1;

CREATE FUNCTION identity.active_history(subject uuid, method text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
 SELECT EXISTS (SELECT FROM identity.accounts WHERE user_id=subject AND mode=method)
     OR EXISTS (SELECT FROM identity.households WHERE shared_user_id=subject AND mode=method)
$$;
REVOKE ALL ON FUNCTION identity.active_history(uuid,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION identity.active_history(uuid,text) TO screenroom_user,screenroom_playback;

CREATE OR REPLACE VIEW identity.live_playback AS
 SELECT p.id,p.user_id,p.public_item_id AS item_id,coalesce(si.metadata->>'title','') AS title,
 p.capabilities->>'app_device' AS app_device
 FROM playback.sessions p
 JOIN catalog.source_items si ON si.id=p.source_item_id
 JOIN identity.users u ON u.id=p.user_id
 JOIN identity.devices d ON d.id::text=p.capabilities->>'app_device'
 JOIN identity.accounts a ON a.user_id=d.user_id
 WHERE p.state IN ('ready','playing','paused') AND p.lease_until>clock_timestamp()
 AND p.absolute_until>clock_timestamp() AND u.state='enabled'
 AND d.expires_at>clock_timestamp() AND a.playback_generation::text=p.capabilities->>'app_generation';
CREATE FUNCTION identity.advance_playback_generation() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
 NEW.playback_generation := OLD.playback_generation + 1;
 RETURN NEW;
END;
$$;
REVOKE ALL ON FUNCTION identity.advance_playback_generation() FROM PUBLIC;
CREATE TRIGGER advance_playback_generation BEFORE UPDATE OF shared_history,household_id ON identity.accounts
 FOR EACH ROW WHEN (OLD.shared_history IS DISTINCT FROM NEW.shared_history
                     OR OLD.household_id IS DISTINCT FROM NEW.household_id)
 EXECUTE FUNCTION identity.advance_playback_generation();

CREATE FUNCTION identity.playback_device_valid(device uuid, effective uuid, method text, generation bigint)
RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
 SELECT EXISTS (
   SELECT FROM identity.devices d
   JOIN identity.accounts a ON a.user_id=d.user_id
   JOIN identity.users u ON u.id=a.user_id
   LEFT JOIN identity.households h ON h.id=a.household_id
   WHERE d.id=device AND d.expires_at>clock_timestamp() AND u.state='enabled'
     AND a.mode=method AND a.playback_generation=generation
     AND effective=CASE WHEN a.shared_history THEN h.shared_user_id ELSE a.user_id END
 )
$$;
REVOKE ALL ON FUNCTION identity.playback_device_valid(uuid,uuid,text,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION identity.playback_device_valid(uuid,uuid,text,bigint) TO screenroom_playback;

-- Admission can wait for a previous session to close. Fence revocation at insert too.
CREATE FUNCTION identity.check_playback_device() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE generation bigint;
BEGIN
 SELECT a.playback_generation INTO generation FROM identity.devices d
 JOIN identity.accounts a ON a.user_id=d.user_id
 JOIN identity.users u ON u.id=a.user_id
 LEFT JOIN identity.households h ON h.id=a.household_id
 WHERE d.id=(NEW.capabilities->>'app_device')::uuid
   AND d.expires_at>clock_timestamp() AND u.state='enabled'
   AND NEW.user_id=CASE WHEN a.shared_history THEN h.shared_user_id ELSE a.user_id END
 FOR SHARE OF d,a,u;
 IF NOT FOUND THEN
   RAISE EXCEPTION 'invalid playback device' USING ERRCODE='42501';
 END IF;
 NEW.capabilities := jsonb_set(NEW.capabilities,'{app_generation}',to_jsonb(generation));
 RETURN NEW;
END;
$$;
REVOKE ALL ON FUNCTION identity.check_playback_device() FROM PUBLIC;
CREATE TRIGGER check_playback_device BEFORE INSERT ON playback.sessions
 FOR EACH ROW
 EXECUTE FUNCTION identity.check_playback_device();
