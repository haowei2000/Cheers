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
/// can seed the request. Subsequent message edits never change its authority.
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
         FROM messages WHERE msg_id=$1 AND sender_type='bot'",
        msg.to_string(), source as InteractionSource,kind as InteractionKind,
        ttl_secs as f64,connection.map(|id|id.to_string())
    ).execute(&mut **tx).await?;
    sqlx::query_scalar!(
        r#"SELECT card AS "card!" FROM interaction_cards WHERE msg_id=$1"#,
        msg.to_string()
    )
    .fetch_one(&mut **tx)
    .await
}

/// A decision wins once. The database clock and the exact execution must
/// still permit it, even if the sweeper or a terminal event is delayed.
pub(crate) async fn resolve(
    db: &PgPool,
    pending: &PendingPermission,
    actor: Uuid,
    decision: Option<ApprovalDecision>,
    response: &Value,
) -> Result<bool, sqlx::Error> {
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
        return Ok(true);
    }
    // The sweep interval can be much longer than an HTTP response. Settle a
    // missed deadline immediately, without overwriting a competing decision.
    sqlx::query!("UPDATE interactions SET state='expired',resolved_at=clock_timestamp(),updated_at=clock_timestamp(),
        response=jsonb_build_object('resolved_kind','expired','status','expired','resolved_reason','deadline','chosen_action','cancel')
        WHERE msg_id=$1 AND state='pending' AND expires_at<=clock_timestamp()", pending.msg_id.to_string())
        .execute(db).await?;
    Ok(false)
}

pub(crate) async fn end(
    db: &PgPool,
    msg: Uuid,
    state: InteractionState,
    reason: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let status = match state {
        InteractionState::Cancelled => "cancelled",
        InteractionState::Expired => "expired",
        _ => {
            return Err(sqlx::Error::Protocol(
                "invalid interaction termination".into(),
            ))
        }
    };
    let patch = json!({
        "resolved":true, "interaction_state":state, "resolved_at":chrono::Utc::now(),
        "status":status, "resolved_kind":status, "resolved_reason":reason, "chosen_action":"cancel"
    });
    let row = sqlx::query!(
        "UPDATE interactions SET state=$2,response=$3,resolved_at=clock_timestamp(),updated_at=clock_timestamp()
         WHERE msg_id=$1 AND state='pending'",
         msg.to_string(),state as InteractionState,patch
    ).execute(db).await?;
    if row.rows_affected() == 0 {
        return Ok(None);
    }
    Ok(Some(patch))
}

/// Called inside both normal completion and abandoned-turn recovery.
pub(crate) async fn cancel_turn(
    tx: &mut Transaction<'_, Postgres>,
    turn: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE interactions SET state='cancelled',resolved_at=clock_timestamp(),updated_at=clock_timestamp(),
         response=jsonb_build_object('resolved_kind','cancelled','status','cancelled','resolved_reason','turn_ended')
         WHERE turn_id=$1 AND state='pending'",turn
    ).execute(&mut **tx).await?;
    Ok(())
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
