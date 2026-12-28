-- Read-only on 0146. Each result must be empty before 0147.
-- Activity, status and close reason already have CHECK constraints in 0146.
SELECT 'session' AS source, session_id, current_scope_type AS scope_type, current_scope_id AS scope_id
FROM agent_sessions
WHERE current_scope_type::text NOT IN ('channel','dm','task','workspace','user','global')
UNION ALL
SELECT 'binding', session_id, scope_type, scope_id
FROM agent_session_bindings
WHERE scope_type::text NOT IN ('channel','dm','task','workspace','user','global');

-- The binding key covers detached rows too. Do not silently drop either history.
SELECT session_id, scope_id, array_agg(binding_id ORDER BY created_at, binding_id) AS bindings
FROM agent_session_bindings
WHERE scope_type::text IN ('dm','channel')
GROUP BY session_id, scope_id
HAVING count(*) > 1;
