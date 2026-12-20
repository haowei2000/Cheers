-- Remaining database schema polish:
--   1. Rename singular `resource_service_identity` -> `resource_service_identities`
--      to match the plural convention across all entity tables.
--   2. Link `agent_sessions` explicitly to `hosts(host_id)` (nullable,
--      backfilled from each bot's active `bot_host_bindings`) so session state
--      and host connectivity share one explicit foreign key.
--
-- Note: `resource_revisions` is intentionally kept until legacy `context_files`
-- Desk reads in `api/resources.rs` are retired.

DO $$
BEGIN
    IF to_regclass('public.resource_service_identity') IS NOT NULL
       AND to_regclass('public.resource_service_identities') IS NULL THEN
        ALTER TABLE resource_service_identity RENAME TO resource_service_identities;
    END IF;
END $$;

ALTER TABLE agent_sessions
    ADD COLUMN IF NOT EXISTS host_id VARCHAR(36)
    REFERENCES hosts(host_id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS ix_agent_sessions_host
    ON agent_sessions (host_id)
    WHERE host_id IS NOT NULL;

UPDATE agent_sessions s
SET host_id = bhb.host_id
FROM bot_host_bindings bhb
WHERE bhb.bot_id = s.bot_id
  AND bhb.status = 'active'
  AND bhb.revoked_at IS NULL
  AND s.host_id IS NULL;
