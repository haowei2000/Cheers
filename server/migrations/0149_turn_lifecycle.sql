-- Keep dispatch recovery separate from the public lifecycle. A frozen offer
-- is still queued and an execution grant alone does not prove that it ran.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='bot_run_status') THEN
        CREATE TYPE bot_run_status AS ENUM
            ('placeholder_created','pending','prepared','accepted','completed','failed','cancelled');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='turn_origin') THEN
        CREATE TYPE turn_origin AS ENUM ('user','bot','scheduled','autonomous','system');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='turn_state') THEN
        CREATE TYPE turn_state AS ENUM ('queued','accepted','running','completed','failed','cancelled');
    END IF;
    IF EXISTS (SELECT FROM information_schema.columns WHERE table_schema=current_schema()
               AND table_name='bot_runs' AND column_name='status' AND udt_name <> 'bot_run_status') THEN
        DROP INDEX IF EXISTS ix_bot_runs_due_human_dispatch;
        ALTER TABLE bot_runs ALTER COLUMN status DROP DEFAULT;
        ALTER TABLE bot_runs ALTER COLUMN status TYPE bot_run_status USING status::text::bot_run_status;
        ALTER TABLE bot_runs ALTER COLUMN status SET DEFAULT 'placeholder_created';
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS ix_bot_runs_due_human_dispatch
    ON bot_runs (next_offer_at, created_at, bot_run_id)
    WHERE dispatch_input IS NOT NULL AND status IN ('pending','prepared') AND execution_id IS NULL;

-- Fail the upgrade on ambiguous grants. Never renumber an execution that
-- may already have outstanding tokens or signed terminal receipts.
CREATE UNIQUE INDEX IF NOT EXISTS uq_bot_runs_execution_id
    ON bot_runs (execution_id) WHERE execution_id IS NOT NULL;

ALTER TABLE bot_runs
    ADD COLUMN IF NOT EXISTS session_id VARCHAR(36),
    ADD COLUMN IF NOT EXISTS host_id VARCHAR(36),
    ADD COLUMN IF NOT EXISTS initiator_user_id VARCHAR(36),
    ADD COLUMN IF NOT EXISTS origin turn_origin,
    ADD COLUMN IF NOT EXISTS started_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS stop_reason TEXT;

ALTER TABLE bot_runs ADD COLUMN IF NOT EXISTS turn_state turn_state GENERATED ALWAYS AS (
    CASE status
        WHEN 'accepted' THEN CASE WHEN started_at IS NULL THEN 'accepted'::turn_state ELSE 'running'::turn_state END
        WHEN 'completed' THEN 'completed'::turn_state
        WHEN 'failed' THEN 'failed'::turn_state
        WHEN 'cancelled' THEN 'cancelled'::turn_state
        ELSE 'queued'::turn_state
    END
) STORED NOT NULL;

ALTER TABLE messages
    ADD COLUMN IF NOT EXISTS session_id VARCHAR(36),
    ADD COLUMN IF NOT EXISTS turn_id VARCHAR(36);

-- Only persisted evidence identifies a historical session. In particular,
-- neither today's primary binding nor today's active host proves ownership.
WITH history AS (
    SELECT r.bot_run_id,
        COALESCE(r.dispatch_input #>> '{params,session_id}', p.content_data->>'session_id') AS sid,
        CASE WHEN r.dispatch_input #>> '{actor,type}' IN ('bot','bot_message')
                  OR m.sender_type='bot' THEN 'bot'::turn_origin
             WHEN m.sender_type='user' OR r.dispatch_input #>> '{actor,type}' IN ('human','task_claim')
                  OR p.content_data ? 'task_claim_id' THEN 'user'::turn_origin
             ELSE 'system'::turn_origin END AS origin,
        COALESCE(r.dispatch_input #>> '{actor,author_id}', r.dispatch_input #>> '{actor,requester_id}',
                 CASE WHEN m.sender_type='user' THEN m.sender_id END,
                 CASE WHEN root.sender_type='user' THEN root.sender_id END) AS initiator
    FROM bot_runs r
    LEFT JOIN messages p ON p.msg_id=r.placeholder_msg_id AND p.channel_id=r.channel_id
        AND p.sender_type='bot' AND p.sender_id=r.bot_id
    LEFT JOIN messages m ON m.msg_id=r.trigger_msg_id AND m.channel_id=r.channel_id
    LEFT JOIN task_chains c ON c.chain_id=r.chain_id
    LEFT JOIN messages root ON root.msg_id=c.root_msg_id
    WHERE r.origin IS NULL
)
UPDATE bot_runs r SET session_id=h.sid, origin=h.origin, initiator_user_id=h.initiator
FROM history h WHERE h.bot_run_id=r.bot_run_id;
ALTER TABLE bot_runs ALTER COLUMN origin SET NOT NULL, ALTER COLUMN origin SET DEFAULT 'system';

UPDATE messages m SET turn_id=r.bot_run_id, session_id=r.session_id
FROM bot_runs r WHERE m.msg_id=r.placeholder_msg_id AND m.turn_id IS NULL
    AND m.channel_id=r.channel_id AND m.sender_id=r.bot_id AND m.sender_type='bot';

CREATE INDEX IF NOT EXISTS ix_bot_runs_session ON bot_runs (session_id, created_at);
CREATE INDEX IF NOT EXISTS ix_messages_turn ON messages (turn_id) WHERE turn_id IS NOT NULL;
