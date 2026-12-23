-- One completed timeline import per attached Cheers session. The marker and
-- its message rows commit together, so a replayed connector frame is harmless.
CREATE TABLE IF NOT EXISTS imported_session_histories (
    session_id VARCHAR(36) PRIMARY KEY,
    channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    bot_id VARCHAR(36) NOT NULL,
    provider_session_id TEXT NOT NULL,
    imported_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
