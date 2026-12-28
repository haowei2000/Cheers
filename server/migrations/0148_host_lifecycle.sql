-- Installation URLs already identify the future host and binding. Keep these
-- reservations on the code until the credential and both rows commit together.
ALTER TABLE host_pairing_codes
    ADD COLUMN IF NOT EXISTS reserved_host_id VARCHAR(36),
    ADD COLUMN IF NOT EXISTS reserved_binding_id VARCHAR(36),
    ADD COLUMN IF NOT EXISTS device_name VARCHAR(128);
ALTER TABLE hosts
    ADD COLUMN IF NOT EXISTS is_disabled BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS disconnected_at TIMESTAMPTZ;

DO $$
BEGIN
    IF EXISTS (SELECT FROM information_schema.columns WHERE table_schema = current_schema()
               AND table_name = 'hosts' AND column_name = 'status') THEN
        UPDATE host_pairing_codes c
        SET reserved_host_id = h.host_id, reserved_binding_id = b.binding_id,
            device_name = h.device_name, host_id = NULL,
            revoked = c.revoked OR h.revoked_at IS NOT NULL OR b.revoked_at IS NOT NULL
                      OR b.status = 'disabled' OR h.owner_user_id <> c.created_by
        FROM hosts h JOIN bot_host_bindings b USING (host_id)
        WHERE c.host_id = h.host_id AND c.bot_id = b.bot_id
          AND h.status = 'pending' AND h.credential_hash IS NULL AND c.redeemed_at IS NULL;

        -- A legacy code without a valid reservation must never mint a second device.
        UPDATE host_pairing_codes SET revoked = TRUE
        WHERE redeemed_at IS NULL AND reserved_host_id IS NULL AND NOT revoked;
        DELETE FROM hosts WHERE status = 'pending' AND credential_hash IS NULL;
        UPDATE hosts SET is_disabled = TRUE WHERE status <> 'active' AND revoked_at IS NULL;
        ALTER TABLE hosts DROP COLUMN IF EXISTS status;
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname = 'bot_host_binding_status') THEN
        CREATE TYPE bot_host_binding_status AS ENUM ('active', 'standby', 'disabled');
    END IF;
    IF EXISTS (SELECT FROM information_schema.columns WHERE table_schema = current_schema()
               AND table_name = 'bot_host_bindings' AND column_name = 'status'
               AND udt_name <> 'bot_host_binding_status') THEN
        DROP INDEX IF EXISTS uq_bot_host_bindings_one_active_per_bot;
        ALTER TABLE bot_host_bindings DROP CONSTRAINT IF EXISTS bot_host_bindings_status_check,
            ALTER COLUMN status DROP DEFAULT;
        ALTER TABLE bot_host_bindings ALTER COLUMN status TYPE bot_host_binding_status
            USING status::text::bot_host_binding_status;
        ALTER TABLE bot_host_bindings ALTER COLUMN status SET DEFAULT 'standby';
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS uq_bot_host_bindings_one_active_per_bot
    ON bot_host_bindings (bot_id) WHERE status = 'active' AND revoked_at IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS uq_pairing_reserved_host
    ON host_pairing_codes (reserved_host_id) WHERE reserved_host_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS uq_pairing_reserved_binding
    ON host_pairing_codes (reserved_binding_id) WHERE reserved_binding_id IS NOT NULL;
