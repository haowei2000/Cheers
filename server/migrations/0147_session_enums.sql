-- SQLx runs the conversion and the replacement route view in one transaction.
-- Reject unrecognized legacy labels instead of silently changing their meaning.
DO $$
BEGIN
    IF to_regtype('activity_state') IS NULL THEN
        CREATE TYPE activity_state AS ENUM ('unknown', 'idle', 'running', 'requires_action');
    END IF;
    IF to_regtype('session_close_reason') IS NULL THEN
        CREATE TYPE session_close_reason AS ENUM ('closed', 'revoked', 'expired');
    END IF;
    IF to_regtype('runtime_session_status') IS NULL THEN
        CREATE TYPE runtime_session_status AS ENUM (
            'active', 'busy', 'idle', 'paused', 'terminated', 'revoked', 'expired', 'error'
        );
    END IF;
    IF to_regtype('session_scope_type') IS NULL THEN
        CREATE TYPE session_scope_type AS ENUM ('channel', 'task', 'workspace', 'user', 'global');
    END IF;
END $$;

DO $$
BEGIN
    IF EXISTS (
        SELECT FROM pg_attribute
        WHERE attrelid = 'agent_sessions'::regclass
          AND attname IN ('state', 'status', 'close_reason', 'current_scope_type')
          AND atttypid = 'varchar'::regtype
    ) THEN
        ALTER TABLE agent_sessions
            DROP CONSTRAINT IF EXISTS agent_sessions_state_check,
            DROP CONSTRAINT IF EXISTS agent_sessions_close_reason_check,
            DROP CONSTRAINT IF EXISTS chk_cheers_sessions_status,
            DROP CONSTRAINT IF EXISTS ck_agent_sessions_closure,
            ALTER COLUMN state DROP DEFAULT,
            ALTER COLUMN status DROP DEFAULT,
            ALTER COLUMN current_scope_type DROP DEFAULT;

        ALTER TABLE agent_sessions
            ALTER COLUMN state TYPE activity_state USING state::text::activity_state,
            ALTER COLUMN status TYPE runtime_session_status USING status::text::runtime_session_status,
            ALTER COLUMN close_reason TYPE session_close_reason USING close_reason::text::session_close_reason,
            ALTER COLUMN current_scope_type TYPE session_scope_type USING
                (CASE current_scope_type::text WHEN 'dm' THEN 'channel' ELSE current_scope_type::text END)::session_scope_type;

        ALTER TABLE agent_sessions
            ALTER COLUMN state SET DEFAULT 'unknown',
            ALTER COLUMN status SET DEFAULT 'active',
            ALTER COLUMN current_scope_type SET DEFAULT 'global';
    END IF;

    IF NOT EXISTS (SELECT FROM pg_constraint WHERE conrelid = 'agent_sessions'::regclass
                   AND conname = 'ck_agent_sessions_closure') THEN
        ALTER TABLE agent_sessions ADD CONSTRAINT ck_agent_sessions_closure
            CHECK ((closed_at IS NULL) = (close_reason IS NULL)
                   AND (closed_at IS NULL OR state = 'unknown'));
    END IF;

    IF EXISTS (
        SELECT FROM pg_attribute WHERE attrelid = 'agent_session_bindings'::regclass
          AND attname = 'scope_type' AND atttypid = 'varchar'::regtype
    ) THEN
        -- A DM is a channel. The existing unique key rejects ambiguous DM/channel pairs.
        DROP VIEW IF EXISTS agent_session_routes;
        ALTER TABLE agent_session_bindings
            ALTER COLUMN scope_type TYPE session_scope_type USING
                (CASE scope_type::text WHEN 'dm' THEN 'channel' ELSE scope_type::text END)::session_scope_type;
    END IF;
END $$;

CREATE OR REPLACE VIEW agent_session_routes AS
SELECT b.binding_id, b.bot_id, b.session_id, b.scope_type, b.scope_id,
       b.priority, b.created_at,
       row_number() OVER (
           PARTITION BY b.bot_id, b.scope_type, b.scope_id
           ORDER BY b.priority, b.created_at, b.binding_id
       ) = 1 AS is_primary
FROM agent_session_bindings b
JOIN agent_sessions s ON s.session_id = b.session_id AND s.bot_id = b.bot_id
WHERE b.detached_at IS NULL AND s.closed_at IS NULL;
