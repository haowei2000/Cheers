-- Multiple workflow canvases per channel. Existing stacks are moved into a
-- channel-scoped default canvas so this remains backwards compatible.

CREATE TABLE IF NOT EXISTS activity_stack_canvases (
    id VARCHAR(36) PRIMARY KEY,
    channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    title VARCHAR(256) NOT NULL,
    meta JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_by VARCHAR(36) NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (channel_id, id)
);

CREATE INDEX IF NOT EXISTS idx_activity_stack_canvases_channel_updated
    ON activity_stack_canvases (channel_id, updated_at DESC, created_at ASC);

ALTER TABLE activity_stacks
    ADD COLUMN IF NOT EXISTS canvas_id VARCHAR(36) NULL;

INSERT INTO activity_stack_canvases (id, channel_id, title, created_by)
SELECT
    '00000000-0000-4000-8000-' || SUBSTRING(MD5(c.channel_id) FROM 1 FOR 12),
    c.channel_id,
    'Default canvas',
    cm.member_id
FROM channels c
LEFT JOIN LATERAL (
    SELECT member_id
    FROM channel_memberships
    WHERE channel_id = c.channel_id AND member_type = 'user'
    ORDER BY joined_at ASC
    LIMIT 1
) cm ON TRUE
WHERE NOT EXISTS (
    SELECT 1 FROM activity_stack_canvases sc WHERE sc.channel_id = c.channel_id
);

UPDATE activity_stacks s
SET canvas_id = sc.id
FROM activity_stack_canvases sc
WHERE sc.channel_id = s.channel_id AND s.canvas_id IS NULL;

CREATE INDEX IF NOT EXISTS idx_activity_stacks_channel_canvas_updated
    ON activity_stacks (channel_id, canvas_id, updated_at DESC);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'fk_activity_stacks_canvas'
    ) THEN
        ALTER TABLE activity_stacks
            ADD CONSTRAINT fk_activity_stacks_canvas
            FOREIGN KEY (channel_id, canvas_id)
            REFERENCES activity_stack_canvases (channel_id, id);
    END IF;
END $$;
