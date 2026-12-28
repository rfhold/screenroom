CREATE TABLE identity.households (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 name text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
 shared_user_id uuid UNIQUE NOT NULL REFERENCES identity.users,
 defaults jsonb NOT NULL DEFAULT '{}'
);
CREATE TABLE identity.accounts (
 user_id uuid PRIMARY KEY REFERENCES identity.users,
 mode text NOT NULL CHECK (mode IN ('local','passkey','oidc')),
 admin boolean NOT NULL DEFAULT false,
 household_id uuid REFERENCES identity.households,
 manager boolean NOT NULL DEFAULT false,
 shared_history boolean NOT NULL DEFAULT false,
 defaults jsonb NOT NULL DEFAULT '{}',
 CHECK (household_id IS NOT NULL OR NOT (manager OR shared_history))
);
CREATE INDEX accounts_household ON identity.accounts(household_id);
CREATE TABLE identity.devices (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 user_id uuid NOT NULL REFERENCES identity.accounts,
 token_hash bytea UNIQUE NOT NULL CHECK (octet_length(token_hash)=32),
 expires_at timestamptz NOT NULL,
 name text NOT NULL DEFAULT 'Screenroom',
 shared boolean NOT NULL DEFAULT false,
 allow_control boolean NOT NULL DEFAULT false,
 defaults jsonb NOT NULL DEFAULT '{}',
 updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX devices_user ON identity.devices(user_id);
CREATE TABLE identity.invites (
 code_hash bytea PRIMARY KEY CHECK (octet_length(code_hash)=32),
 household_id uuid REFERENCES identity.households,
 mode text NOT NULL CHECK (mode IN ('local','passkey','oidc')),
 expires_at timestamptz NOT NULL
);
GRANT SELECT,INSERT,UPDATE,DELETE ON identity.households,identity.accounts,identity.devices,identity.invites TO screenroom_user;

CREATE FUNCTION identity.resolve_session(digest bytea, method text)
RETURNS TABLE (user_id uuid, device_id uuid, effective_id uuid, household_id uuid, admin boolean, manager boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
 SELECT a.user_id,d.id,CASE WHEN a.shared_history THEN h.shared_user_id ELSE a.user_id END,
        a.household_id,a.admin,a.manager
 FROM identity.devices d JOIN identity.accounts a ON a.user_id=d.user_id
 JOIN identity.users u ON u.id=a.user_id
 LEFT JOIN identity.households h ON h.id=a.household_id
 WHERE d.token_hash=digest AND d.expires_at>now() AND u.state='enabled' AND a.mode=method
$$;
REVOKE ALL ON FUNCTION identity.resolve_session(bytea,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION identity.resolve_session(bytea,text) TO screenroom_user,screenroom_catalog,screenroom_playback,screenroom_operator;
