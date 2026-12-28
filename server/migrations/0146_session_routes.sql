-- 0145 has copied the old primary preference into priority. Drain older
-- writers before cutting over. A route is independent of connector activity.
ALTER TABLE agent_session_bindings DROP COLUMN IF EXISTS role;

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

CREATE INDEX IF NOT EXISTS ix_messages_pending_session_requests
    ON messages (channel_id, sender_id)
    WHERE sender_type = 'bot' AND NOT is_deleted
      AND msg_type IN ('permission', 'elicitation') AND content_data->>'resolved' = 'false';
