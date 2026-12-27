-- A missing key inherits the registry default. A bot can never opt out of
-- the human principal carried by a delegated execution.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='permission_effect') THEN
        CREATE TYPE permission_effect AS ENUM ('deny','ask','allow');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='bot_permission') THEN
        CREATE TYPE bot_permission AS ENUM (
            'channel.read','channel.write','messages.write','files.read','files.write',
            'files.delete','workspace.read','membership.write','profile.write'
        );
    END IF;
END $$;

CREATE OR REPLACE FUNCTION valid_bot_permissions(policy jsonb) RETURNS boolean
LANGUAGE sql STABLE STRICT AS $$
    SELECT CASE WHEN jsonb_typeof(policy) = 'object' THEN NOT EXISTS (
        SELECT FROM jsonb_each_text(policy)
        WHERE value IS NULL OR key <> ALL(enum_range(NULL::bot_permission)::text[])
           OR value <> ALL(enum_range(NULL::permission_effect)::text[])
           OR (value='ask' AND key NOT IN ('files.write','files.delete','messages.write'))
    ) ELSE false END
$$;

ALTER TABLE bots
    ADD COLUMN IF NOT EXISTS permissions jsonb NOT NULL DEFAULT '{}' CHECK (valid_bot_permissions(permissions)),
    DROP COLUMN IF EXISTS mcp_narrow_to_sender;

CREATE INDEX IF NOT EXISTS ix_bot_runs_delegated ON bot_runs (bot_id, channel_id)
    WHERE status='accepted' AND terminal_committed_at IS NULL
        AND (origin IN ('user','bot') OR initiator_user_id IS NOT NULL);
