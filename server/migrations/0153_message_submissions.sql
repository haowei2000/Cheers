-- Message-owned, atomic receipts. Independent of 24-hour resource-call receipts.
CREATE TABLE IF NOT EXISTS message_submissions (
    account_id VARCHAR(36) NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    submission_id VARCHAR(36) NOT NULL,
    channel_id VARCHAR(36) NOT NULL,
    request_hash CHAR(64) NOT NULL,
    message_id VARCHAR(36) REFERENCES messages(msg_id) ON DELETE SET NULL,
    receipt JSONB,
    accepted_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    deleted_at TIMESTAMPTZ,
    PRIMARY KEY (account_id, submission_id),
    UNIQUE (message_id),
    CHECK ((deleted_at IS NULL AND message_id IS NOT NULL AND receipt IS NOT NULL)
        OR (deleted_at IS NOT NULL AND message_id IS NULL AND receipt IS NULL))
);
CREATE INDEX IF NOT EXISTS ix_message_submissions_deleted
    ON message_submissions(deleted_at) WHERE deleted_at IS NOT NULL;

-- First logical deletion starts retention, including deletion through other APIs.
CREATE OR REPLACE FUNCTION retire_message_submission() RETURNS TRIGGER AS $$
BEGIN
    IF TG_OP = 'DELETE' OR (NEW.is_deleted AND NOT OLD.is_deleted) THEN
        UPDATE message_submissions
        SET deleted_at = COALESCE(deleted_at, clock_timestamp()), message_id = NULL, receipt = NULL
        WHERE message_id = OLD.msg_id;
    END IF;
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
DROP TRIGGER IF EXISTS message_submission_deletion ON messages;
CREATE TRIGGER message_submission_deletion
    BEFORE DELETE OR UPDATE OF is_deleted ON messages
    FOR EACH ROW EXECUTE FUNCTION retire_message_submission();
