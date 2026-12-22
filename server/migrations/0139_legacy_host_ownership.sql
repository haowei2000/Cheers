-- Gateway startup ALSO executes this block between 0130 and 0131. After 0131
-- the source no longer exists, so never guess identities from surviving grants.
DO $$
BEGIN
    IF to_regclass('public.connector_hosts') IS NULL THEN
        RETURN;
    END IF;

    -- 0125 only copied bots with a live creator. Prefer explicit ownership,
    -- then the unique pairing record for this exact host and bot.
    INSERT INTO user_hosts (
        host_id, owner_user_id, device_name, credential_hash, credential_prefix,
        status, connector_version, capabilities, last_seen_at, connected_at,
        credential_rotated_at, created_at, updated_at, revoked_at
    )
    SELECT ch.host_id, u.user_id, ch.device_name, ch.credential_hash, ch.credential_prefix,
           CASE WHEN ch.status = 'standby' THEN 'active' ELSE ch.status END,
           ch.connector_version, ch.capabilities, ch.last_seen_at, ch.connected_at,
           ch.credential_rotated_at, ch.created_at, ch.updated_at, ch.revoked_at
    FROM connector_hosts ch
    JOIN bot_accounts b ON b.bot_id = ch.bot_id
    LEFT JOIN enrollment_codes e ON e.host_id = ch.host_id AND e.bot_id = ch.bot_id
    JOIN users u ON u.user_id = COALESCE(ch.owner_user_id, b.owner_user_id, e.created_by)
    ON CONFLICT (host_id) DO NOTHING;

    INSERT INTO bot_host_bindings (
        binding_id, bot_id, host_id, agent_type, status, created_at, updated_at, revoked_at
    )
    SELECT ch.host_id, ch.bot_id, ch.host_id, ch.agent_type,
           CASE WHEN ch.status = 'pending' THEN 'standby' ELSE ch.status END,
           ch.created_at, ch.updated_at, ch.revoked_at
    FROM connector_hosts ch JOIN user_hosts h USING (host_id)
    ON CONFLICT (bot_id, host_id) DO NOTHING;

    -- Keep genuinely unowned devices for operator review without transferring
    -- credentials to an arbitrary admin or leaving an orphan OAuth grant live.
    IF EXISTS (SELECT FROM connector_hosts ch LEFT JOIN user_hosts h USING (host_id)
               WHERE h.host_id IS NULL) THEN
        CREATE TABLE IF NOT EXISTS unowned_legacy_hosts (
            host_id VARCHAR(36) PRIMARY KEY,
            bot_id VARCHAR(36) NOT NULL,
            device_name VARCHAR(128) NOT NULL,
            agent_type VARCHAR(64) NOT NULL,
            created_at TIMESTAMPTZ NOT NULL,
            archived_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        INSERT INTO unowned_legacy_hosts (host_id, bot_id, device_name, agent_type, created_at)
        SELECT ch.host_id, ch.bot_id, ch.device_name, ch.agent_type, ch.created_at
        FROM connector_hosts ch LEFT JOIN user_hosts h USING (host_id)
        WHERE h.host_id IS NULL
        ON CONFLICT (host_id) DO NOTHING;
        -- The legacy FKs cascade to enrollment codes, authorization codes and
        -- refresh families before 0131 repoints those FKs.
        DELETE FROM connector_hosts ch
        WHERE NOT EXISTS (SELECT FROM user_hosts h WHERE h.host_id = ch.host_id);
    END IF;
END $$;
