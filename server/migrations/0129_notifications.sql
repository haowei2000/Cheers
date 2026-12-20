-- Lightweight notification delivery/read-state index table.
-- Stores only routing + target CheersUri + read_at; never duplicates business
-- content or approval/invite status as a second source of truth.

CREATE TABLE IF NOT EXISTS notifications (
    notification_id VARCHAR(36) PRIMARY KEY,
    user_id         VARCHAR(36) NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    kind            VARCHAR(32) NOT NULL,
    target_uri      TEXT        NOT NULL,
    actor_uri       TEXT,
    read_at         TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS ix_notifications_user_created
    ON notifications (user_id, created_at DESC, notification_id DESC);

CREATE INDEX IF NOT EXISTS ix_notifications_user_unread
    ON notifications (user_id, created_at DESC)
    WHERE read_at IS NULL;
