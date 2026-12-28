-- A session can carry many independent grants. Capture the ceiling once per turn.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='turn_profile') THEN
        CREATE TYPE turn_profile AS ENUM ('default','read_only','edit','custom');
    END IF;
END $$;

ALTER TABLE bot_runs
    ADD COLUMN IF NOT EXISTS profile turn_profile NOT NULL DEFAULT 'default',
    ADD COLUMN IF NOT EXISTS permissions jsonb CHECK (valid_bot_permissions(permissions));

-- Pre-upgrade turns have no recorded request. Freeze the current bot policy
-- once. Missing bots and any future omitted permission fail closed.
UPDATE bot_runs r SET permissions =
    '{"channel.read":"allow","channel.write":"allow","messages.write":"allow",
      "files.read":"allow","files.write":"allow","files.delete":"ask",
      "workspace.read":"allow","membership.write":"allow","profile.write":"allow"}'::jsonb
    || b.permissions
FROM bots b WHERE r.bot_id=b.bot_id AND r.permissions IS NULL;
UPDATE bot_runs SET permissions='{}' WHERE permissions IS NULL;
ALTER TABLE bot_runs ALTER COLUMN permissions SET DEFAULT '{}',
    ALTER COLUMN permissions SET NOT NULL;

CREATE INDEX IF NOT EXISTS ix_bot_runs_active_channel ON bot_runs (bot_id, channel_id)
    WHERE status='accepted' AND terminal_committed_at IS NULL;
DROP INDEX IF EXISTS ix_bot_runs_delegated;
