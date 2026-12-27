-- Read-only inventory for 0149, 0150 or 0151 before upgrading to 0152.
-- One snapshot. Counts can overlap. Never print card bodies, URLs, request IDs
-- or credentials. Include soft-deleted cards because 0152 imports them too.
WITH schema_version AS (
    SELECT max(version) AS version, bool_and(success) AS clean FROM _sqlx_migrations
), cards AS (
    SELECT sender_id AS bot_id, created_at, content_data AS d,
           content_data->>'request_id' AS request_id,
           jsonb_typeof(content_data) = 'object' AS importable
    FROM messages
    WHERE sender_type = 'bot' AND sender_id IS NOT NULL
      AND msg_type IN ('permission','elicitation','auth_required')
), imported AS (
    SELECT *, count(*) OVER (PARTITION BY request_id) AS copies
    FROM cards WHERE importable
), findings AS (
    -- The column is dropped by 0150. Read it by name only on 0149.
    SELECT bot_id, 'delegation_opt_out' AS finding, 1::bigint AS affected
    FROM bots b
    WHERE (SELECT version FROM schema_version) = 149
      AND to_jsonb(b)->>'mcp_narrow_to_sender' = 'false'
    UNION ALL
    SELECT bot_id, 'active_turns', count(*) FROM bot_runs
    WHERE status = 'accepted' AND terminal_committed_at IS NULL
    GROUP BY bot_id
    UNION ALL
    SELECT bot_id, 'missing_initiator', count(*) FROM bot_runs
    WHERE status = 'accepted' AND terminal_committed_at IS NULL
      AND origin IN ('user','bot') AND initiator_user_id IS NULL
    GROUP BY bot_id
    UNION ALL
    SELECT bot_id, 'skipped_cards', count(*) FROM cards
    WHERE importable IS NOT TRUE GROUP BY bot_id
    UNION ALL
    SELECT bot_id, 'pending_cards', count(*) FROM imported
    WHERE d->>'resolved' IS DISTINCT FROM 'true'
      AND d->>'status' IS DISTINCT FROM 'cancelled'
      AND d->>'resolved_kind' IS DISTINCT FROM 'expired'
      AND d->>'chosen_kind' IS DISTINCT FROM 'expired'
    GROUP BY bot_id
    UNION ALL
    SELECT bot_id, 'unlinked_request_ids', count(*) FROM imported
    WHERE copies > 1 OR request_id IS NULL OR length(request_id) NOT BETWEEN 1 AND 64
    GROUP BY bot_id
    UNION ALL
    SELECT bot_id, 'unspent_mcp_approvals', count(*) FROM imported
    WHERE d->>'kind' = 'mcp_approval' AND d->>'resolved' = 'true'
      AND d->>'chosen_kind' LIKE 'allow%' AND d->>'consumed_at' IS NULL
      AND created_at > now() - interval '10 minutes'
      AND d->>'status' IS DISTINCT FROM 'cancelled'
      AND d->>'resolved_kind' IS DISTINCT FROM 'expired'
    GROUP BY bot_id
)
SELECT v.version, f.bot_id,
       CASE WHEN v.clean IS NOT TRUE OR v.version NOT BETWEEN 149 AND 151
            THEN 'unsupported_schema' ELSE coalesce(f.finding, 'no_findings') END AS finding,
       coalesce(f.affected, 0) AS affected
FROM schema_version v LEFT JOIN findings f ON v.clean AND v.version BETWEEN 149 AND 151
ORDER BY f.bot_id, finding;
