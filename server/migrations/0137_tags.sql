-- Universal cross-entity tags/labels backed by CheersUri (`target_uri`).
-- Lets users and agents group channels, messages, artifacts, bots, hosts,
-- workspaces, sessions, and any future entity without duplicating data.

CREATE TABLE IF NOT EXISTS tags (
    tag_id        VARCHAR(36) PRIMARY KEY,
    owner_user_id VARCHAR(36) NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    workspace_id  VARCHAR(36) REFERENCES workspaces(workspace_id) ON DELETE CASCADE,
    name          VARCHAR(64) NOT NULL,
    color         VARCHAR(32) NOT NULL DEFAULT 'neutral',
    description   TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS ix_tags_owner
    ON tags (owner_user_id, created_at DESC);

CREATE INDEX IF NOT EXISTS ix_tags_workspace
    ON tags (workspace_id, name)
    WHERE workspace_id IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_tags_owner_personal_name
    ON tags (owner_user_id, LOWER(name))
    WHERE workspace_id IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_tags_workspace_name
    ON tags (workspace_id, LOWER(name))
    WHERE workspace_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS tag_links (
    link_id    VARCHAR(36) PRIMARY KEY,
    tag_id     VARCHAR(36) NOT NULL REFERENCES tags(tag_id) ON DELETE CASCADE,
    target_uri TEXT        NOT NULL,
    created_by VARCHAR(36) REFERENCES users(user_id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (tag_id, target_uri)
);

CREATE INDEX IF NOT EXISTS ix_tag_links_target
    ON tag_links (target_uri, created_at DESC);

CREATE INDEX IF NOT EXISTS ix_tag_links_tag
    ON tag_links (tag_id, created_at DESC);
