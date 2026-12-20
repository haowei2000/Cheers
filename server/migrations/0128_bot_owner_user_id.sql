-- Separate durable ownership (`owner_user_id`) from historical creation (`created_by`)
-- on `bot_accounts`, matching `workspaces`, `user_hosts`, and `bot_channel_invites`.

ALTER TABLE bot_accounts
    ADD COLUMN IF NOT EXISTS owner_user_id VARCHAR(36)
    REFERENCES users(user_id) ON DELETE SET NULL;

UPDATE bot_accounts b
SET owner_user_id = u.user_id
FROM users u
WHERE u.user_id = b.created_by
  AND b.owner_user_id IS NULL;

CREATE INDEX IF NOT EXISTS ix_bot_accounts_owner
    ON bot_accounts (owner_user_id, created_at DESC)
    WHERE owner_user_id IS NOT NULL;
