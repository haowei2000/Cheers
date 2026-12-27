//! Durable Turn identity. A task may be offered repeatedly, an execution
//! belongs to one Turn, and an ACP run_id can span several Turns.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "turn_origin", rename_all = "snake_case")]
pub enum TurnOrigin {
    User,
    Bot,
    Scheduled,
    Autonomous,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "turn_state", rename_all = "snake_case")]
pub enum TurnState {
    Queued,
    Accepted,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "bot_run_status", rename_all = "snake_case")]
pub enum RunStatus {
    PlaceholderCreated,
    Pending,
    Prepared,
    Accepted,
    Completed,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub(crate) fn awaiting_offer(self) -> bool {
        matches!(self, Self::Pending | Self::Prepared)
    }
}

#[derive(Serialize)]
pub struct Turn {
    pub turn_id: String,
    pub task_id: String,
    pub bot_id: String,
    pub channel_id: String,
    pub session_id: Option<String>,
    pub execution_id: Option<String>,
    pub host_id: Option<String>,
    pub chain_id: Option<String>,
    pub trigger_msg_id: String,
    pub placeholder_msg_id: String,
    pub initiator_user_id: Option<String>,
    pub origin: TurnOrigin,
    pub state: TurnState,
    pub accepted_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub terminal_committed_at: Option<DateTime<Utc>>,
    pub stop_reason: Option<String>,
}

pub async fn get(db: &PgPool, bot: Uuid, turn: Uuid) -> Result<Option<Turn>, sqlx::Error> {
    sqlx::query_as!(Turn,
        r#"SELECT bot_run_id AS turn_id, task_id, bot_id, channel_id, session_id,
               execution_id, host_id, chain_id, trigger_msg_id, placeholder_msg_id,
               initiator_user_id, origin AS "origin!: TurnOrigin", turn_state AS "state!: TurnState",
               accepted_at, started_at, terminal_committed_at, stop_reason
           FROM bot_runs WHERE bot_id=$1 AND bot_run_id=$2"#,
        bot.to_string(), turn.to_string()
    ).fetch_optional(db).await
}

pub(crate) struct Identity {
    pub turn_id: String,
    pub session_id: Option<String>,
    pub execution_id: String,
    pub task_id: String,
    pub placeholder_msg_id: String,
}

impl Identity {
    pub fn stamp(&self, data: &mut Value) {
        data["turn_id"] = json!(self.turn_id);
        data["execution_id"] = json!(self.execution_id);
        data["session_id"] = json!(self.session_id);
        data["task_id"] = json!(self.task_id);
        data["source_msg_id"] = json!(self.placeholder_msg_id);
    }
}

pub(crate) fn matches_id(frame: &Value, key: &str, expected: Option<&str>) -> bool {
    match frame.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => Some(value.as_str()) == expected,
        _ => false,
    }
}

/// Older Bridge frames name just the placeholder. Check every additional
/// claim before touching the run. Never infer ownership from a channel's
/// primary session. A late trace may describe an already committed result.
pub(crate) async fn activity(
    db: &PgPool,
    bot: Uuid,
    channel: Uuid,
    frame: &Value,
    kind: Activity,
) -> Result<Option<Identity>, &'static str> {
    let Some(msg) = frame.get("msg_id").and_then(Value::as_str) else {
        if ["msg_id", "task_id", "execution_id", "turn_id", "execution"]
            .iter()
            .any(|k| !frame[k].is_null())
        {
            return Err("missing turn placeholder");
        }
        return Ok(None);
    };
    let row = sqlx::query!(
        r#"SELECT bot_run_id, session_id, execution_id, task_id, channel_id, bot_id, initiator_user_id, trigger_msg_id,
                  turn_state AS "state!: TurnState"
           FROM bot_runs r WHERE placeholder_msg_id=$1
             AND ($2 OR EXISTS (
                 SELECT 1 FROM messages m WHERE m.msg_id=r.placeholder_msg_id
                   AND m.channel_id=r.channel_id AND m.sender_id=r.bot_id AND m.sender_type='bot'
                   AND m.is_partial AND NOT m.is_deleted AND m.channel_seq IS NULL
                   AND (m.turn_id IS NULL OR (m.turn_id=r.bot_run_id AND m.session_id=r.session_id))
             ))"#, msg, matches!(kind, Activity::Trace)
    ).fetch_optional(db).await.map_err(activity_error)?
        .ok_or("unknown turn placeholder")?;
    let execution_id = row.execution_id.ok_or("turn has no execution grant")?;
    if row.bot_id != bot.to_string()
        || row.channel_id != channel.to_string()
        || !matches_id(
            frame,
            "initiating_user_id",
            row.initiator_user_id.as_deref(),
        )
        || !matches_id(frame, "origin_msg_id", Some(&row.trigger_msg_id))
        || (!frame["execution"].is_null() && !frame["execution"].is_object())
        || [frame, &frame["execution"]].iter().any(|f| {
            !matches_id(f, "task_id", Some(&row.task_id))
                || !matches_id(f, "turn_id", Some(&row.bot_run_id))
                || !matches_id(f, "channel_id", Some(&row.channel_id))
                || !matches_id(f, "execution_id", Some(&execution_id))
                || !matches_id(f, "session_id", row.session_id.as_deref())
        })
    {
        return Err("turn identity mismatch");
    }
    let trace = matches!(kind, Activity::Trace);
    let active = matches!(row.state, TurnState::Accepted | TurnState::Running);
    if !active && !trace {
        return Err("turn is no longer active");
    }
    let phase = frame["phase"].as_str();
    let reason = if trace && phase == Some("prompt_finished") {
        frame["message"]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 128)
    } else {
        None
    };
    if (row.state == TurnState::Accepted && !(trace && phase == Some("turn_queued")))
        || reason.is_some()
    {
        let changed = sqlx::query!(
            "UPDATE bot_runs SET started_at=CASE WHEN status='accepted' THEN COALESCE(started_at,clock_timestamp()) ELSE started_at END,
                    stop_reason=COALESCE(stop_reason,$2),updated_at=clock_timestamp()
             WHERE bot_run_id=$1 AND ((status='accepted' AND terminal_committed_at IS NULL) OR ($2::text IS NOT NULL AND stop_reason IS NULL))",
            row.bot_run_id, reason
        ).execute(db).await.map_err(activity_error)?;
        if !trace && changed.rows_affected() == 0 {
            return Err("turn is no longer active");
        }
    }
    Ok(Some(Identity {
        turn_id: row.bot_run_id,
        task_id: row.task_id,
        session_id: row.session_id,
        execution_id,
        placeholder_msg_id: msg.to_owned(),
    }))
}

#[derive(Clone, Copy)]
pub(crate) enum Activity {
    Delta,
    Trace,
    Interaction,
}

/// Lock after allocating the channel sequence, in the same order as terminal
/// commit. A card must never be attached to a different or finished execution.
pub(crate) async fn lock_execution(
    tx: &mut Transaction<'_, Postgres>,
    bot: Uuid,
    channel: Uuid,
    execution: &str,
) -> Result<Identity, sqlx::Error> {
    sqlx::query_as!(
        Identity,
        r#"SELECT bot_run_id AS turn_id, task_id, session_id, placeholder_msg_id,
                  execution_id AS "execution_id!"
           FROM bot_runs WHERE bot_id=$1 AND channel_id=$2 AND execution_id=$3
             AND status='accepted' AND terminal_committed_at IS NULL FOR SHARE"#,
        bot.to_string(),
        channel.to_string(),
        execution
    )
    .fetch_one(&mut **tx)
    .await
}

fn activity_error(err: sqlx::Error) -> &'static str {
    tracing::error!(%err,"turn activity lookup or update failed");
    "turn unavailable"
}

pub(crate) struct RunningExecution {
    pub on_behalf_of: Option<String>,
}

/// The initiator was captured during admission, including the root user for
/// child turns. Changing primary session or deleting the trigger cannot widen
/// a task token. Older grants may not identify the original device.
pub(crate) async fn running_execution(
    db: &PgPool,
    bot_id: &str,
    channel_id: &str,
    execution_id: &str,
    host_id: &str,
) -> Result<Option<RunningExecution>, sqlx::Error> {
    sqlx::query_as!(
        RunningExecution,
        r#"SELECT CASE WHEN b.mcp_narrow_to_sender THEN r.initiator_user_id END AS "on_behalf_of?"
           FROM bot_runs r JOIN bots b ON b.bot_id=r.bot_id
           WHERE r.execution_id=$1 AND r.bot_id=$2 AND r.channel_id=$3
             AND (r.host_id IS NULL OR r.host_id=$4)
             AND r.status='accepted' AND r.terminal_committed_at IS NULL"#,
        execution_id,
        bot_id,
        channel_id,
        host_id
    )
    .fetch_optional(db)
    .await
}

/// Upload tickets are already bound to the execution. Bearer tokens must
/// additionally match the issuing device when the grant identifies one.
pub(crate) async fn execution_is_running(
    db: &PgPool,
    bot_id: &str,
    channel_id: &str,
    execution_id: &str,
    host_id: Option<&str>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(
            SELECT 1 FROM bot_runs
            WHERE execution_id=$1 AND bot_id=$2 AND channel_id=$3
              AND ($4::varchar IS NULL OR host_id IS NULL OR host_id=$4)
              AND status='accepted' AND terminal_committed_at IS NULL
         ) AS "value!" "#,
        execution_id,
        bot_id,
        channel_id,
        host_id
    )
    .fetch_one(db)
    .await
}

/// A tool invocation is evidence of execution even with Bridge tracing off.
/// Minting a token and listing tools alone do not start a Turn.
pub(crate) async fn record_tool_call(
    db: &PgPool,
    bot: Uuid,
    channel: Uuid,
    execution: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE bot_runs SET started_at=clock_timestamp(),updated_at=clock_timestamp()
         WHERE execution_id=$1 AND bot_id=$2 AND channel_id=$3 AND started_at IS NULL
           AND status='accepted' AND terminal_committed_at IS NULL",
        execution,
        bot.to_string(),
        channel.to_string()
    )
    .execute(db)
    .await?;
    Ok(())
}
