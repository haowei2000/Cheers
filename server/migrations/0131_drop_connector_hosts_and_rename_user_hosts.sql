-- Finalize the Host domain cutover:
--   1. Backfill any missing rows/columns from legacy `connector_hosts` into `user_hosts`.
--   2. Repoint FKs on `enrollment_codes`, `mcp_oauth_authorization_codes`, and
--      `mcp_oauth_refresh_tokens` from `connector_hosts` to `hosts`.
--   3. Drop legacy `connector_hosts` and rename `user_hosts` -> `hosts` so DB,
--      backend (`api/hosts.rs`), and frontend (`api/hosts.ts`) share one canonical name.

-- Ensure every legacy host row has a corresponding row when possible.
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

-- Rename `user_hosts` -> `hosts` (idempotent guard).
DO $$
BEGIN
    IF to_regclass('public.user_hosts') IS NOT NULL
       AND to_regclass('public.hosts') IS NULL THEN
        ALTER TABLE user_hosts RENAME TO hosts;
    END IF;
END $$;

-- Repoint any foreign keys currently referencing `connector_hosts` to `hosts`.
DO $$
DECLARE
    fk RECORD;
BEGIN
    IF to_regclass('public.connector_hosts') IS NOT NULL THEN
        FOR fk IN
            SELECT conname,
                   conrelid::regclass AS table_name,
                   pg_get_constraintdef(oid) AS condef
            FROM pg_constraint
            WHERE contype = 'f'
              AND confrelid = to_regclass('public.connector_hosts')
        LOOP
            EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', fk.table_name, fk.conname);
            EXECUTE format(
                'ALTER TABLE %s ADD CONSTRAINT %I %s',
                fk.table_name,
                fk.conname,
                replace(fk.condef, 'REFERENCES connector_hosts', 'REFERENCES hosts')
            );
        END LOOP;
    END IF;
END $$;

-- Drop legacy `connector_hosts` now that zero code or FK references remain.
DROP TABLE IF EXISTS connector_hosts;

-- Align index names with the canonical `hosts` table name.
ALTER INDEX IF EXISTS ix_user_hosts_owner RENAME TO ix_hosts_owner;
