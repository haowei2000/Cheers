-- A message is a projection. Only this ledger can authorize a response.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='interaction_source') THEN
        CREATE TYPE interaction_source AS ENUM ('acp','mcp','cheers');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='interaction_kind') THEN
        CREATE TYPE interaction_kind AS ENUM ('permission','approval','elicitation','confirmation');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='interaction_state') THEN
        CREATE TYPE interaction_state AS ENUM ('pending','resolved','cancelled','expired');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='approval_decision') THEN
        CREATE TYPE approval_decision AS ENUM ('allow','reject');
    END IF;
    IF NOT EXISTS (SELECT FROM pg_type WHERE typname='delivery_state') THEN
        CREATE TYPE delivery_state AS ENUM ('pending','delivered','failed');
    END IF;
END $$;

CREATE TABLE IF NOT EXISTS interactions (
    interaction_id VARCHAR(36) PRIMARY KEY DEFAULT gen_random_uuid()::text,
    source interaction_source NOT NULL,
    kind interaction_kind NOT NULL,
    state interaction_state NOT NULL DEFAULT 'pending',
    external_request_id VARCHAR(64) UNIQUE,
    bot_id VARCHAR(36) NOT NULL,
    channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,
    session_id VARCHAR(36),
    turn_id VARCHAR(36),
    execution_id VARCHAR(36),
    tool_call_id TEXT,
    msg_id VARCHAR(36) UNIQUE NOT NULL REFERENCES messages(msg_id) ON DELETE CASCADE,
    approver_user_id VARCHAR(36),
    operation_kind TEXT,
    resource TEXT,
    args_hash TEXT,
    request JSONB NOT NULL,
    response JSONB,
    decision approval_decision,
    resolved_by VARCHAR(36),
    resolved_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ,
    data_connection_id VARCHAR(36),
    delivery_state delivery_state,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (state <> 'pending' OR (external_request_id IS NOT NULL AND decision IS NULL AND resolved_at IS NULL)),
    CHECK (delivery_state IS NULL OR (source='acp' AND state='resolved')),
    CHECK (decision IS NULL OR state='resolved')
);
CREATE INDEX IF NOT EXISTS ix_interactions_pending ON interactions(expires_at) WHERE state='pending';
CREATE INDEX IF NOT EXISTS ix_interactions_turn ON interactions(turn_id) WHERE state='pending';
CREATE INDEX IF NOT EXISTS ix_interactions_channel ON interactions(channel_id,created_at DESC) WHERE state='pending';
ALTER TABLE audit_approvals ADD COLUMN IF NOT EXISTS interaction_id VARCHAR(36);
CREATE INDEX IF NOT EXISTS ix_audit_interaction ON audit_approvals(interaction_id);

-- Do not replay an old answer or guess the original connection after upgrade.
-- Historical outcomes stay visible. A legacy grant has no authenticated live
-- execution binding in this ledger and can never be spent.
CREATE OR REPLACE FUNCTION pg_temp.interaction_time(raw text) RETURNS timestamptz
LANGUAGE plpgsql STRICT AS $$
BEGIN
    RETURN raw::timestamptz;
EXCEPTION WHEN data_exception THEN RETURN NULL;
END $$;
WITH old AS (
    SELECT m.*, m.content_data AS d, count(*) OVER (PARTITION BY m.content_data->>'request_id') AS copies
    FROM messages m WHERE m.sender_type='bot' AND m.sender_id IS NOT NULL
      AND m.msg_type IN ('permission','elicitation','auth_required')
      AND jsonb_typeof(m.content_data)='object'
      AND NOT EXISTS (SELECT FROM interactions i WHERE i.msg_id=m.msg_id)
)
INSERT INTO interactions(source,kind,state,external_request_id,bot_id,channel_id,session_id,turn_id,msg_id,
    request,response,decision,resolved_by,resolved_at,created_at,expires_at,consumed_at)
SELECT (CASE WHEN d->>'kind'='mcp_approval' THEN 'mcp' ELSE 'acp' END)::interaction_source,
       (CASE WHEN d->>'kind'='mcp_approval' THEN 'approval' WHEN msg_type='auth_required' THEN 'confirmation'
             ELSE msg_type END)::interaction_kind,
       (CASE WHEN d->>'resolved_kind'='expired' OR d->>'chosen_kind'='expired' THEN 'expired'
             WHEN d->>'status'='cancelled' OR d->>'resolved' IS DISTINCT FROM 'true' THEN 'cancelled'
             ELSE 'resolved' END)::interaction_state,
       CASE WHEN copies=1 AND length(d->>'request_id') BETWEEN 1 AND 64 THEN d->>'request_id' END,
       sender_id,channel_id,session_id,turn_id,msg_id,
       d - ARRAY['content','chosen_kind','chosen_option_id','resolved_by','resolved_at','consumed_at','resolved','chosen_action'],
       CASE WHEN d->>'resolved'='true' THEN jsonb_strip_nulls(jsonb_build_object(
           'chosen_kind',d->'chosen_kind','chosen_option_id',d->'chosen_option_id','chosen_action',d->'chosen_action'))
           ELSE '{"resolved_kind":"cancelled","resolved_reason":"gateway_upgrade"}'::jsonb END,
       CASE WHEN d->>'resolved'='true' AND d->>'resolved_kind' IS DISTINCT FROM 'expired' AND d->>'status' IS DISTINCT FROM 'cancelled'
           THEN CASE WHEN d->>'chosen_kind' LIKE 'allow%' THEN 'allow'::approval_decision
                     WHEN d->>'chosen_kind' LIKE 'reject%' THEN 'reject'::approval_decision END END,
       CASE WHEN length(d->>'resolved_by')<=36 THEN d->>'resolved_by' END,
       CASE WHEN d->>'resolved'='true' THEN pg_temp.interaction_time(d->>'resolved_at') ELSE NOW() END,
       created_at,created_at + interval '10 minutes',pg_temp.interaction_time(d->>'consumed_at')
FROM old ON CONFLICT DO NOTHING;

UPDATE messages m SET content_data=m.content_data || jsonb_build_object('interaction_id',i.interaction_id,
    'interaction_state',i.state) || CASE WHEN i.state='cancelled' AND m.content_data->>'resolved' IS DISTINCT FROM 'true'
    THEN i.response || '{"resolved":true,"status":"cancelled"}'::jsonb ELSE '{}'::jsonb END
FROM interactions i WHERE i.msg_id=m.msg_id AND NOT (m.content_data ? 'interaction_id');
UPDATE audit_approvals a SET interaction_id=i.interaction_id
FROM interactions i WHERE a.msg_id=i.msg_id AND a.interaction_id IS NULL;

CREATE OR REPLACE VIEW interaction_cards AS
SELECT i.*, m.channel_seq, m.content, m.msg_type, m.is_deleted,
    i.request || COALESCE(i.response,'{}') || jsonb_strip_nulls(jsonb_build_object(
      'interaction_id',i.interaction_id,'interaction_state',i.state,'resolved',i.state<>'pending',
      'resolved_at',i.resolved_at,'resolved_by',i.resolved_by,'delivery_state',i.delivery_state,
      'expires_at',i.expires_at,'consumed_at',i.consumed_at)) AS card
FROM interactions i JOIN messages m ON m.msg_id=i.msg_id;

-- Keep the display projection and append-only audit in the same commit as
-- the winning transition, including expiry, terminal cleanup and consumption.
CREATE OR REPLACE FUNCTION project_interaction() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    event TEXT;
BEGIN
    UPDATE messages m SET content_data=c.card FROM interaction_cards c
        WHERE c.interaction_id=NEW.interaction_id AND m.msg_id=c.msg_id;
    IF TG_OP='INSERT' THEN event:='requested';
    ELSIF NEW.state IS DISTINCT FROM OLD.state THEN
        event:=CASE WHEN NEW.state='expired' THEN 'timeout' ELSE NEW.state::text END;
    ELSIF NEW.consumed_at IS DISTINCT FROM OLD.consumed_at THEN event:='consumed';
    ELSIF NEW.delivery_state IS DISTINCT FROM OLD.delivery_state THEN event:='delivery_' || NEW.delivery_state::text;
    END IF;
    IF event IS NOT NULL THEN
        INSERT INTO audit_approvals(id,interaction_id,event_type,bot_id,channel_id,request_id,msg_id,
            actor_id,decision,option_id,detail)
        VALUES(gen_random_uuid()::text,NEW.interaction_id,event,NEW.bot_id,NEW.channel_id,NEW.external_request_id,NEW.msg_id,
            NEW.resolved_by,left(COALESCE(NEW.response->>'chosen_kind',NEW.decision::text),32),left(NEW.response->>'chosen_option_id',128),
            jsonb_strip_nulls(jsonb_build_object('kind',NEW.kind,'source',NEW.source,'operation',NEW.operation_kind,
                'resource',NEW.resource,'via',NEW.response->>'resolved_reason')));
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER IF EXISTS project_interaction ON interactions;
CREATE TRIGGER project_interaction AFTER INSERT OR UPDATE ON interactions
    FOR EACH ROW EXECUTE FUNCTION project_interaction();
