-- Establish the ownership boundary between user-owned Hosts and Cheers-owned Bots:
--   User -> user_hosts (cheers:host/<host_id>) <-> bot_host_bindings <-> bot_accounts (cheers:bot/<bot_id>)
--
-- Keeps existing `connector_hosts` intact and backward-compatible during transition
-- while backfilling valid host ownership and bindings idempotently.

ALTER TABLE connector_hosts
    ADD COLUMN IF NOT EXISTS owner_user_id VARCHAR(36)
    REFERENCES users(user_id) ON DELETE SET NULL;

UPDATE connector_hosts ch
SET owner_user_id = u.user_id
FROM bot_accounts b
JOIN users u ON u.user_id = b.created_by
WHERE ch.bot_id = b.bot_id
  AND ch.owner_user_id IS NULL;

CREATE INDEX IF NOT EXISTS ix_connector_hosts_owner
    ON connector_hosts (owner_user_id, created_at DESC)
    WHERE owner_user_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS user_hosts (
    host_id               VARCHAR(36)  PRIMARY KEY,
    owner_user_id         VARCHAR(36)  NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    device_name           VARCHAR(128) NOT NULL,
    credential_hash       VARCHAR(64)  UNIQUE,
    credential_prefix     VARCHAR(16),
    status                VARCHAR(16)  NOT NULL DEFAULT 'pending'
                          CHECK (status IN ('pending', 'active', 'disabled')),
    connector_version     VARCHAR(64),
    capabilities          JSONB,
    -- Read-only snapshot reported by the host connector so Web UI can display
    -- authorized directories transparently without being able to widen them.
    allowed_roots         JSONB        NOT NULL DEFAULT '[]'::jsonb,
    last_seen_at          TIMESTAMPTZ,
    connected_at          TIMESTAMPTZ,
    credential_rotated_at TIMESTAMPTZ  NOT NULL DEFAULT NOW(),
    created_at            TIMESTAMPTZ  NOT NULL DEFAULT NOW(),
    updated_at            TIMESTAMPTZ  NOT NULL DEFAULT NOW(),
    revoked_at            TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS ix_user_hosts_owner
    ON user_hosts (owner_user_id, created_at DESC);

CREATE TABLE IF NOT EXISTS bot_host_bindings (
    binding_id   VARCHAR(36) PRIMARY KEY,
    bot_id       VARCHAR(36) NOT NULL REFERENCES bot_accounts(bot_id) ON DELETE CASCADE,
    host_id      VARCHAR(36) NOT NULL REFERENCES user_hosts(host_id) ON DELETE CASCADE,
    agent_type   VARCHAR(64) NOT NULL DEFAULT 'generic',
    status       VARCHAR(16) NOT NULL DEFAULT 'standby'
                 CHECK (status IN ('active', 'standby', 'disabled')),
    -- Optional narrowed subset of the host's allowed_roots for least privilege.
    root_scope   JSONB,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    revoked_at   TIMESTAMPTZ,
    UNIQUE (bot_id, host_id)
);

CREATE INDEX IF NOT EXISTS ix_bot_host_bindings_bot
    ON bot_host_bindings (bot_id, created_at DESC);

CREATE INDEX IF NOT EXISTS ix_bot_host_bindings_host
    ON bot_host_bindings (host_id, created_at DESC);

-- v1 keeps one active binding per bot; multiple bots may still share one user host.
CREATE UNIQUE INDEX IF NOT EXISTS uq_bot_host_bindings_one_active_per_bot
    ON bot_host_bindings (bot_id)
    WHERE status = 'active' AND revoked_at IS NULL;

-- Idempotent backfill from legacy connector_hosts rows with a known owner.
INSERT INTO user_hosts (
    host_id,
    owner_user_id,
    device_name,
    credential_hash,
    credential_prefix,
    status,
    connector_version,
    capabilities,
    last_seen_at,
    connected_at,
    credential_rotated_at,
    created_at,
    updated_at,
    revoked_at
)
SELECT
    ch.host_id,
    ch.owner_user_id,
    ch.device_name,
    ch.credential_hash,
    ch.credential_prefix,
    CASE WHEN ch.status = 'standby' THEN 'active' ELSE ch.status END,
    ch.connector_version,
    ch.capabilities,
    ch.last_seen_at,
    ch.connected_at,
    ch.credential_rotated_at,
    ch.created_at,
    ch.updated_at,
    ch.revoked_at
FROM connector_hosts ch
WHERE ch.owner_user_id IS NOT NULL
ON CONFLICT (host_id) DO NOTHING;

INSERT INTO bot_host_bindings (
    binding_id,
    bot_id,
    host_id,
    agent_type,
    status,
    created_at,
    updated_at,
    revoked_at
)
SELECT
    ch.host_id,
    ch.bot_id,
    ch.host_id,
    ch.agent_type,
    CASE WHEN ch.status = 'pending' THEN 'standby' ELSE ch.status END,
    ch.created_at,
    ch.updated_at,
    ch.revoked_at
FROM connector_hosts ch
WHERE ch.owner_user_id IS NOT NULL
ON CONFLICT (bot_id, host_id) DO NOTHING;
