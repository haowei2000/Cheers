-- Expand the session model while existing API readers still use status and role.
-- The old gateway must be drained before this migration (see BOT_EXECUTION.md).
ALTER TABLE agent_sessions
    ADD COLUMN IF NOT EXISTS state VARCHAR(24)
        CHECK (state IN ('unknown', 'idle', 'running', 'requires_action')),
    ADD COLUMN IF NOT EXISTS state_updated_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS closed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS close_reason VARCHAR(16)
        CHECK (close_reason IN ('closed', 'revoked', 'expired'));

-- updated_at is the best available historical estimate of closure. No reliable
-- last observation exists for the old runtime, so leave state_updated_at NULL.
UPDATE agent_sessions
SET state = CASE status WHEN 'busy' THEN 'running' WHEN 'idle' THEN 'idle' ELSE 'unknown' END,
    closed_at = CASE WHEN status IN ('terminated', 'revoked', 'expired') THEN updated_at END,
    close_reason = CASE status WHEN 'terminated' THEN 'closed'
                               WHEN 'revoked' THEN 'revoked' WHEN 'expired' THEN 'expired' END
WHERE state IS NULL;

ALTER TABLE agent_sessions
    ALTER COLUMN state SET DEFAULT 'unknown',
    ALTER COLUMN state SET NOT NULL;

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_constraint WHERE conrelid = 'agent_sessions'::regclass
                   AND conname = 'ck_agent_sessions_closure') THEN
        ALTER TABLE agent_sessions ADD CONSTRAINT ck_agent_sessions_closure
            CHECK ((closed_at IS NULL) = (close_reason IS NULL)
                   AND (closed_at IS NULL OR state = 'unknown'));
    END IF;
END $$;

ALTER TABLE agent_session_bindings
    ADD COLUMN IF NOT EXISTS priority INTEGER CHECK (priority >= 0),
    ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ;

-- 0144 set detached_at on ordinary turn completion. Its live-session readers
-- ignored that timestamp even after another dispatch changed an idle status.
-- Restore those routes exactly once. Never clear a later explicit detach on rerun.
-- Keep the old primary first, then the switcher's last-used order with stable ties.
WITH ranked AS (
    SELECT b.binding_id, s.closed_at,
           row_number() OVER (
               PARTITION BY b.bot_id, b.scope_type, b.scope_id
               ORDER BY (s.closed_at IS NULL) DESC, (b.role = 'primary') DESC,
                        s.last_used_at DESC, b.created_at, b.binding_id
           ) AS position
    FROM agent_session_bindings b
    JOIN agent_sessions s ON s.session_id = b.session_id
)
UPDATE agent_session_bindings b
SET priority = ranked.position * 10,
    updated_at = GREATEST(b.created_at, b.detached_at, ranked.closed_at),
    detached_at = CASE WHEN ranked.closed_at IS NOT NULL
                       THEN COALESCE(b.detached_at, ranked.closed_at) END,
    role = CASE WHEN ranked.closed_at IS NOT NULL THEN 'other' ELSE b.role END
FROM ranked
WHERE b.binding_id = ranked.binding_id AND b.priority IS NULL;

ALTER TABLE agent_session_bindings
    ALTER COLUMN priority SET NOT NULL,
    ALTER COLUMN updated_at SET DEFAULT NOW(),
    ALTER COLUMN updated_at SET NOT NULL;

CREATE INDEX IF NOT EXISTS ix_agent_session_bindings_route
    ON agent_session_bindings (bot_id, scope_type, scope_id, priority, created_at, binding_id)
    WHERE detached_at IS NULL;
