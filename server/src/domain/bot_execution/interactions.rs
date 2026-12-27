//! Durable one-shot decisions. Card writes and audit events are projections
//! of the winning row change inside the same database transaction.
use crate::{app_state::AppState, domain::approval::PendingPermission};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

macro_rules! interaction_enum {
    ($name:ident, $db:literal, $($value:ident),+) => {
        #[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize,sqlx::Type)]
        #[serde(rename_all="snake_case")]
        #[sqlx(type_name=$db,rename_all="snake_case")]
        pub enum $name { $($value),+ }
    };
}

interaction_enum!(InteractionSource, "interaction_source", Acp, Mcp, Cheers);
interaction_enum!(
    InteractionKind,
    "interaction_kind",
    Permission,
    Approval,
    Elicitation,
    Confirmation
);
interaction_enum!(
    InteractionState,
    "interaction_state",
    Pending,
    Resolved,
    Cancelled,
    Expired
);
interaction_enum!(ApprovalDecision, "approval_decision", Allow, Reject);
interaction_enum!(DeliveryState, "delivery_state", Pending, Delivered, Failed);

/// Only a freshly inserted, server-built card in the caller's transaction
/// can seed the request. The channel sequence has already been allocated.
/// Hold the exact run through commit. If termination wins the lock first,
/// the missing INSERT rolls the caller's card and sequence allocation back.
pub(crate) async fn open(
    tx: &mut Transaction<'_, Postgres>,
    msg: Uuid,
    kind: InteractionKind,
    connection: Option<Uuid>,
    ttl_secs: u64,
) -> Result<Value, sqlx::Error> {
    let source = if kind == InteractionKind::Approval {
        InteractionSource::Mcp
    } else {
        InteractionSource::Acp
    };
    sqlx::query!(
        "INSERT INTO interactions(source,kind,external_request_id,bot_id,channel_id,session_id,turn_id,
             execution_id,tool_call_id,msg_id,approver_user_id,operation_kind,resource,args_hash,
             request,expires_at,data_connection_id)
         SELECT $2,$3,NULLIF(content_data->>'request_id',''),sender_id,channel_id,session_id,turn_id,
             content_data->>'execution_id',COALESCE(content_data->>'tool_call_id',content_data#>>'{tool,tool_call_id}'),
             msg_id,NULLIF(COALESCE(content_data->>'approver_user_id',content_data->>'initiating_user_id'),''),
             content_data#>>'{tool,kind}',content_data->>'resource',content_data->>'args_hash',
             content_data,created_at+make_interval(secs=>$4),$5
         FROM messages m WHERE msg_id=$1 AND sender_type='bot'
           AND ((m.turn_id IS NULL AND (m.content_data->>'execution_id') IS NULL AND $2::interaction_source='acp')
             OR EXISTS (SELECT FROM bot_runs r
                 WHERE r.bot_run_id=m.turn_id AND r.execution_id=m.content_data->>'execution_id'
                   AND r.bot_id=m.sender_id AND r.channel_id=m.channel_id
                   AND r.session_id IS NOT DISTINCT FROM m.session_id
                   AND r.status='accepted' AND r.terminal_committed_at IS NULL FOR SHARE))
         RETURNING msg_id",
        msg.to_string(), source as InteractionSource,kind as InteractionKind,
        ttl_secs as f64,connection.map(|id|id.to_string())
    ).fetch_one(&mut **tx).await?;
    sqlx::query_scalar!(
        r#"SELECT card AS "card!" FROM interaction_cards WHERE msg_id=$1"#,
        msg.to_string()
    )
    .fetch_one(&mut **tx)
    .await
}

pub(crate) enum Resolution {
    Resolved,
    Conflict,
    Expired(PendingPermission),
}

/// A decision wins once. The database clock and the exact execution must
/// still permit it, even if the sweeper or a terminal event is delayed.
pub(crate) async fn resolve(
    db: &PgPool,
    pending: &PendingPermission,
    actor: Uuid,
    decision: Option<ApprovalDecision>,
    response: &Value,
) -> Result<Resolution, sqlx::Error> {
    let won = sqlx::query!(
        "UPDATE interactions i SET state='resolved',resolved_by=$2,decision=$3,
             response=$4,resolved_at=clock_timestamp(),updated_at=clock_timestamp(),
             delivery_state=CASE WHEN source='acp' THEN 'pending'::delivery_state END
         WHERE msg_id=$1 AND state='pending' AND expires_at>clock_timestamp()
           AND (approver_user_id IS NULL OR approver_user_id=$2)
           AND (source<>'mcp' OR (kind='approval' AND approver_user_id=$2 AND execution_id IS NOT NULL))
           AND EXISTS (SELECT FROM messages m WHERE m.msg_id=i.msg_id AND NOT m.is_deleted)
           AND (turn_id IS NULL OR EXISTS (SELECT FROM bot_runs r
               WHERE r.bot_run_id=i.turn_id AND r.execution_id=i.execution_id
                AND r.bot_id=i.bot_id AND r.channel_id=i.channel_id
                AND r.status='accepted' AND r.terminal_committed_at IS NULL FOR SHARE))",
         pending.msg_id.to_string(),actor.to_string(),decision as Option<ApprovalDecision>,response
    ).execute(db).await?;
    if won.rows_affected() == 1 {
        return Ok(Resolution::Resolved);
    }
    // A competing response and an unauthorized actor must never close a
    // still-live interaction. Only the deadline winner publishes an expiry.
    Ok(
        match end(db, pending.msg_id, Termination::Deadline).await? {
            Some(card) => Resolution::Expired(card),
            None => Resolution::Conflict,
        },
    )
}

pub(crate) enum Termination<'a> {
    Deadline,
    Expired(&'a str),
    Cancelled(&'a str),
}

pub(crate) async fn end(
    db: &PgPool,
    msg: Uuid,
    termination: Termination<'_>,
) -> Result<Option<PendingPermission>, sqlx::Error> {
    let (state, reason) = match termination {
        Termination::Deadline => (InteractionState::Expired, "deadline"),
        Termination::Expired(reason) => (InteractionState::Expired, reason),
        Termination::Cancelled(reason) => (InteractionState::Cancelled, reason),
    };
    let patch = json!({
        "status":state, "resolved_kind":state, "resolved_reason":reason, "chosen_action":"cancel"
    });
    let mut tx = db.begin().await?;
    let ids = sqlx::query_scalar!(
        "UPDATE interactions SET state=$2,response=$3,resolved_at=clock_timestamp(),updated_at=clock_timestamp()
         WHERE msg_id=$1 AND state='pending' AND (NOT $4 OR expires_at<=clock_timestamp())
         RETURNING msg_id",
         msg.to_string(),state as InteractionState,patch,matches!(termination, Termination::Deadline)
    ).fetch_all(&mut *tx).await?;
    let card = terminal_cards(&mut tx, &ids).await?.pop();
    tx.commit().await?;
    Ok(card)
}

pub(crate) async fn cancel_turn(
    tx: &mut Transaction<'_, Postgres>,
    turn: &str,
) -> Result<Vec<PendingPermission>, sqlx::Error> {
    let ids = sqlx::query_scalar!(
        "UPDATE interactions SET state='cancelled',resolved_at=clock_timestamp(),updated_at=clock_timestamp(),
         response=jsonb_build_object('resolved_kind','cancelled','status','cancelled','resolved_reason','turn_ended','chosen_action','cancel')
         WHERE turn_id=$1 AND state='pending' RETURNING msg_id",turn
    ).fetch_all(&mut **tx).await?;
    terminal_cards(tx, &ids).await
}

// Read the trigger's projection in the same transaction, after the UPDATE.
// Only the winning rows are eligible for publication after commit.
async fn terminal_cards(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[String],
) -> Result<Vec<PendingPermission>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as!(
        crate::infra::db::query_rows::PermissionRow,
        r#"SELECT msg_id AS "msg_id!",channel_id AS "channel_id!",bot_id AS "sender_id!",channel_seq,
           content AS "content!",card AS "content_data?",data_connection_id,msg_type AS "msg_type!"
           FROM interaction_cards WHERE msg_id=ANY($1) AND NOT is_deleted ORDER BY channel_seq"#,
        ids
    ).fetch_all(&mut **tx).await?;
    Ok(rows
        .into_iter()
        .filter_map(crate::domain::approval::row_to_pending)
        .collect())
}

/// Delivery means accepted by the original Bridge control queue. Never replay
/// an uncertain send after restart. A disconnected peer needs a new request.
pub(crate) async fn deliver(
    state: &AppState,
    pending: &PendingPermission,
    frame: Value,
) -> Result<DeliveryState, sqlx::Error> {
    let sent = match pending.data_connection_id {
        Some(id) => {
            state
                .bot_locator
                .dispatch_interaction(pending.bot_id, id, frame)
                .await
        }
        None => false,
    };
    let result = if sent {
        DeliveryState::Delivered
    } else {
        DeliveryState::Failed
    };
    sqlx::query!(
        "UPDATE interactions SET delivery_state=$2,updated_at=clock_timestamp()
         WHERE msg_id=$1 AND state='resolved' AND delivery_state='pending' RETURNING interaction_id",
         pending.msg_id.to_string(),result as DeliveryState
    ).fetch_one(&state.db).await?;
    Ok(result)
}

/// No value submitted by an elicitation form belongs in the durable card.
pub(crate) async fn complete_url(
    db: &PgPool,
    bot: Uuid,
    connection: Uuid,
    elicitation_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE interactions SET response=response || jsonb_build_object('status','completed'),updated_at=clock_timestamp()
         WHERE interaction_id=(SELECT min(interaction_id) FROM interactions
           WHERE bot_id=$1 AND data_connection_id=$2 AND kind='elicitation'
             AND request->>'mode'='url' AND request->>'elicitation_id'=$3 HAVING count(*)=1)
           AND state='resolved' AND response->>'status'='accept'
         RETURNING external_request_id AS \"id!\"",
         bot.to_string(),connection.to_string(),elicitation_id
    ).fetch_optional(db).await
}
