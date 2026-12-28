CREATE TABLE identity.passkeys (
 credential_id bytea PRIMARY KEY,
 user_id uuid NOT NULL REFERENCES identity.accounts,
 credential jsonb NOT NULL
);
CREATE TABLE identity.oidc_subjects (
 issuer text NOT NULL,
 subject text NOT NULL,
 user_id uuid UNIQUE NOT NULL REFERENCES identity.accounts,
 PRIMARY KEY (issuer,subject)
);
CREATE TABLE identity.signins (
 transaction_hash bytea PRIMARY KEY CHECK (octet_length(transaction_hash)=32),
 mode text NOT NULL,
 challenge jsonb,
 device_name text,
 code_hash bytea UNIQUE,
 approved_by uuid REFERENCES identity.devices ON DELETE CASCADE,
 expires_at timestamptz NOT NULL DEFAULT now()+interval '5 minutes',
 CHECK ((challenge IS NULL) = (code_hash IS NOT NULL)),
 CHECK ((device_name IS NULL) = (code_hash IS NULL))
);
CREATE INDEX signins_expiry ON identity.signins(expires_at);
GRANT SELECT,INSERT,UPDATE,DELETE ON identity.passkeys,identity.oidc_subjects,identity.signins TO screenroom_user;
