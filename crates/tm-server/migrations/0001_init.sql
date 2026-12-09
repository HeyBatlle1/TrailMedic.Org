-- tm-server initial schema.
--
-- Columns ending in _ct hold AES-256-GCM ciphertext sealed with the owning
-- account's data key (see src/crypto.rs). Nothing medical, no location and no
-- contact detail is stored in plaintext. Plaintext columns are ids, revisions,
-- timestamps, the pack hash and the engine version string.

-- One global counter for the sync cursor. Every write to a synced row takes
-- the next value, so "give me everything after N" is a single index scan.
CREATE SEQUENCE sync_change_seq;

CREATE TABLE accounts (
    id           uuid PRIMARY KEY,
    -- The account's random data key, encrypted with the key-encryption key
    -- derived from TM_MASTER_KEY. kek_version allows a future master-key rotation.
    wrapped_dek  bytea       NOT NULL,
    kek_version  smallint    NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now()
);

-- WebAuthn public-key credentials. A credential id may belong to one account only.
CREATE TABLE passkeys (
    cred_id       bytea PRIMARY KEY,
    account_id    uuid        NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    passkey       jsonb       NOT NULL, -- public key + signature counter; not secret
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_used_at  timestamptz
);
CREATE INDEX passkeys_account_idx ON passkeys(account_id);

-- In-flight WebAuthn ceremonies (challenge state). Single use, short lived.
CREATE TABLE webauthn_ceremonies (
    id          uuid PRIMARY KEY,
    kind        text        NOT NULL CHECK (kind IN ('register', 'add_passkey', 'authenticate')),
    account_id  uuid,
    state       jsonb       NOT NULL,
    expires_at  timestamptz NOT NULL
);
CREATE INDEX webauthn_ceremonies_expiry_idx ON webauthn_ceremonies(expires_at);

-- Signed-in devices. The access token names one of these rows; revoking the
-- row kills the access token on its next use. Only SHA-256 hashes of refresh
-- tokens are stored.
CREATE TABLE auth_sessions (
    id                     uuid PRIMARY KEY,
    account_id             uuid        NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    refresh_hash           bytea       NOT NULL UNIQUE,
    previous_refresh_hash  bytea       UNIQUE,
    created_at             timestamptz NOT NULL DEFAULT now(),
    last_used_at           timestamptz NOT NULL DEFAULT now(),
    expires_at             timestamptz NOT NULL,
    revoked_at             timestamptz,
    revoked_reason         text
);
CREATE INDEX auth_sessions_account_idx ON auth_sessions(account_id);

-- Synced engine sessions. The primary key includes account_id, so two accounts
-- can never collide on (or probe for) each other's client-generated UUIDs.
CREATE TABLE sync_sessions (
    account_id      uuid        NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    id              uuid        NOT NULL,
    revision        bigint      NOT NULL,
    change_seq      bigint      NOT NULL,
    pack_hash       text,
    engine_version  text,
    body_mac        bytea,
    event_log_ct    bytea,
    client_view_ct  bytea,
    server_view_ct  bytea,
    location_ct     bytea,
    replay_status   text        NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    deleted_at      timestamptz,
    PRIMARY KEY (account_id, id)
);
CREATE INDEX sync_sessions_cursor_idx ON sync_sessions(account_id, change_seq);

CREATE TABLE emergency_contacts (
    account_id  uuid        NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    id          uuid        NOT NULL,
    revision    bigint      NOT NULL,
    change_seq  bigint      NOT NULL,
    body_mac    bytea,
    contact_ct  bytea,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    deleted_at  timestamptz,
    PRIMARY KEY (account_id, id)
);
CREATE INDEX emergency_contacts_cursor_idx ON emergency_contacts(account_id, change_seq);

-- Bug signal: the server replayed an uploaded session and got a different View
-- than the phone did. Holds only the names of the differing View fields, never
-- their values.
CREATE TABLE engine_divergences (
    id                     bigserial PRIMARY KEY,
    account_id             uuid        NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    session_id             uuid        NOT NULL,
    revision               bigint      NOT NULL,
    pack_hash              text,
    client_engine_version  text,
    server_engine_version  text,
    differing_keys         text[]      NOT NULL,
    created_at             timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX engine_divergences_created_idx ON engine_divergences(created_at);
