-- Mirror MCP connection state, check evidence, and direct-delivery refresh
-- verdict columns onto `user_hosts` so MCP and Fleet paths can cut over from
-- legacy `connector_hosts`.

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_connection_state VARCHAR(24) NOT NULL DEFAULT 'unconfigured'
    CHECK (mcp_connection_state IN (
        'unconfigured', 'action_required', 'authorizing', 'connected',
        'refresh_failed', 'revoked'
    ));

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_state_updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW();

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_connected_at TIMESTAMPTZ;

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_last_seen_at TIMESTAMPTZ;

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_token_issued_at TIMESTAMPTZ;

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_protocol_version VARCHAR(16);

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_client_name VARCHAR(128);

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_client_version VARCHAR(64);

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_rejected_at TIMESTAMPTZ;

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_rejection VARCHAR(255);

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_header_refresh BOOLEAN;

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_header_refresh_agent VARCHAR(160);

ALTER TABLE user_hosts
    ADD COLUMN IF NOT EXISTS mcp_header_refresh_at TIMESTAMPTZ;

-- Idempotent backfill from legacy connector_hosts.
UPDATE user_hosts uh
SET mcp_connection_state     = ch.mcp_connection_state,
    mcp_state_updated_at     = ch.mcp_state_updated_at,
    mcp_connected_at         = ch.mcp_connected_at,
    mcp_last_seen_at         = ch.mcp_last_seen_at,
    mcp_token_issued_at      = ch.mcp_token_issued_at,
    mcp_protocol_version     = ch.mcp_protocol_version,
    mcp_client_name          = ch.mcp_client_name,
    mcp_client_version       = ch.mcp_client_version,
    mcp_rejected_at          = ch.mcp_rejected_at,
    mcp_rejection            = ch.mcp_rejection,
    mcp_header_refresh       = ch.mcp_header_refresh,
    mcp_header_refresh_agent = ch.mcp_header_refresh_agent,
    mcp_header_refresh_at    = ch.mcp_header_refresh_at
FROM connector_hosts ch
WHERE ch.host_id = uh.host_id;
