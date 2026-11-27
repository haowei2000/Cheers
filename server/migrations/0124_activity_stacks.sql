-- Activity Stacks: typed, human + AI collaborative workstreams with custom metadata
-- and cross-stack node links. Replaces the flat UI episode feed while keeping
-- channel.activity.read intact for connector reconnect sync.

CREATE TABLE IF NOT EXISTS activity_stack_types (
    id VARCHAR(36) PRIMARY KEY,
    channel_id VARCHAR(36) NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    key VARCHAR(64) NOT NULL,
    label VARCHAR(128) NOT NULL,
    color_tone VARCHAR(32) NOT NULL DEFAULT 'neutral',
    icon VARCHAR(64) NOT NULL DEFAULT 'layers',
    recommended_meta_keys JSONB NOT NULL DEFAULT '["owner","priority","tags","summary"]'::jsonb,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    created_by VARCHAR(36) NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (channel_id, key)
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_activity_stack_types_global_key
    ON activity_stack_types (key)
    WHERE channel_id IS NULL;

CREATE INDEX IF NOT EXISTS idx_activity_stack_types_channel
    ON activity_stack_types (channel_id);

-- Seed system default stack types (idempotent).
INSERT INTO activity_stack_types (id, channel_id, key, label, color_tone, icon, recommended_meta_keys, is_default)
VALUES
    ('00000000-0000-4000-8000-000000000101', NULL, 'requirement', 'Requirement', 'accent', 'clipboard-list', '["owner","priority","tags","summary","target_release"]'::jsonb, TRUE),
    ('00000000-0000-4000-8000-000000000102', NULL, 'development', 'Development', 'success', 'code-2', '["owner","priority","branch","pr","summary"]'::jsonb, TRUE),
    ('00000000-0000-4000-8000-000000000103', NULL, 'discussion', 'Discussion', 'neutral', 'message-square', '["owner","topic","decision","participants"]'::jsonb, TRUE),
    ('00000000-0000-4000-8000-000000000104', NULL, 'review', 'Review', 'warning', 'shield-check', '["reviewer","status","findings","summary"]'::jsonb, TRUE),
    ('00000000-0000-4000-8000-000000000105', NULL, 'incident', 'Incident', 'danger', 'alert-triangle', '["owner","severity","root_cause","mitigation"]'::jsonb, TRUE)
ON CONFLICT DO NOTHING;

CREATE TABLE IF NOT EXISTS activity_stacks (
    id VARCHAR(36) PRIMARY KEY,
    channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    type_key VARCHAR(64) NOT NULL,
    title VARCHAR(256) NOT NULL,
    status VARCHAR(32) NOT NULL DEFAULT 'active',
    meta JSONB NOT NULL DEFAULT '{}'::jsonb,
    revision BIGINT NOT NULL DEFAULT 1,
    created_by VARCHAR(36) NOT NULL,
    created_by_type VARCHAR(16) NOT NULL DEFAULT 'human',
    updated_by VARCHAR(36) NOT NULL,
    updated_by_type VARCHAR(16) NOT NULL DEFAULT 'human',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_activity_stacks_channel_updated
    ON activity_stacks (channel_id, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_activity_stacks_channel_type_status
    ON activity_stacks (channel_id, type_key, status);

CREATE TABLE IF NOT EXISTS activity_stack_items (
    id VARCHAR(36) PRIMARY KEY,
    stack_id VARCHAR(36) NOT NULL REFERENCES activity_stacks(id) ON DELETE CASCADE,
    channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    node_kind VARCHAR(32) NOT NULL,
    target_id VARCHAR(128) NOT NULL,
    title_override VARCHAR(256) NULL,
    meta JSONB NOT NULL DEFAULT '{}'::jsonb,
    attribution_source VARCHAR(16) NOT NULL DEFAULT 'manual',
    position INTEGER NOT NULL DEFAULT 0,
    created_by VARCHAR(36) NOT NULL,
    created_by_type VARCHAR(16) NOT NULL DEFAULT 'human',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (stack_id, node_kind, target_id)
);

CREATE INDEX IF NOT EXISTS idx_activity_stack_items_stack_pos
    ON activity_stack_items (stack_id, position ASC, created_at ASC);

CREATE INDEX IF NOT EXISTS idx_activity_stack_items_channel_target
    ON activity_stack_items (channel_id, node_kind, target_id);

CREATE TABLE IF NOT EXISTS activity_stack_links (
    id VARCHAR(36) PRIMARY KEY,
    channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    source_item_id VARCHAR(36) NOT NULL REFERENCES activity_stack_items(id) ON DELETE CASCADE,
    target_item_id VARCHAR(36) NOT NULL REFERENCES activity_stack_items(id) ON DELETE CASCADE,
    relation VARCHAR(64) NOT NULL DEFAULT 'references',
    meta JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_by VARCHAR(36) NOT NULL,
    created_by_type VARCHAR(16) NOT NULL DEFAULT 'human',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (source_item_id, target_item_id, relation),
    CHECK (source_item_id <> target_item_id)
);

CREATE INDEX IF NOT EXISTS idx_activity_stack_links_channel
    ON activity_stack_links (channel_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_activity_stack_links_source
    ON activity_stack_links (source_item_id);

CREATE INDEX IF NOT EXISTS idx_activity_stack_links_target
    ON activity_stack_links (target_item_id);
