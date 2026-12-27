-- Read only. Capture output on the 0144 database before the gateway upgrade.
-- 0144 allowed multiple primaries across different providers, and idle
-- finalization set detached_at even when the binding remained addressable.
WITH live AS (
    SELECT b.bot_id, b.scope_type, b.scope_id, b.binding_id, b.session_id,
           b.role, b.detached_at, s.status, s.last_used_at, b.created_at,
           count(*) FILTER (WHERE b.role = 'primary') OVER (
               PARTITION BY b.bot_id, b.scope_type, b.scope_id
           ) AS primary_count
    FROM agent_session_bindings b
    JOIN agent_sessions s USING (session_id)
    WHERE s.status NOT IN ('terminated', 'revoked', 'expired')
)
SELECT bot_id, scope_type, scope_id, binding_id, session_id, status, role,
       detached_at, primary_count
FROM live
WHERE detached_at IS NOT NULL OR primary_count <> 1
ORDER BY bot_id, scope_type, scope_id, (role = 'primary') DESC,
         last_used_at DESC, created_at, binding_id;
