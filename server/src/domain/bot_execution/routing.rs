//! Shared channel projection and scope-local binding mutations.
use super::types::{ActivityState, RuntimeSessionStatus, SessionRole};
use crate::errors::AppError;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(super) async fn lock_live_session(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: Uuid,
    session_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query!(
        "SELECT session_id FROM agent_sessions
         WHERE session_id=$1 AND bot_id=$2 AND closed_at IS NULL FOR UPDATE",
        session_id.to_string(),
        bot_id.to_string(),
    )
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(())
}

pub enum BindingChange {
    Priority(i32),
    Detach,
    Rebind,
}

/// Rebinding only restores an existing association in the authorized channel.
/// It cannot import a provider context by guessing a session ID.
pub async fn change_binding(
    db: &PgPool,
    bot_id: Uuid,
    channel: &str,
    session_id: Uuid,
    change: BindingChange,
) -> Result<(), AppError> {
    let (priority, detach, restore) = match change {
        BindingChange::Priority(n) if n < 0 => {
            return Err(AppError::BadRequest("priority must be nonnegative".into()))
        }
        BindingChange::Priority(n) => (Some(n), false, false),
        BindingChange::Detach => (None, true, false),
        BindingChange::Rebind => (None, false, true),
    };
    let mut tx = db.begin().await?;
    lock_live_session(&mut tx, bot_id, session_id).await?;
    sqlx::query!(
        "UPDATE agent_session_bindings
         SET priority=COALESCE($4,priority), detached_at=CASE WHEN $5 THEN NOW() END, updated_at=NOW()
         WHERE session_id=$1 AND bot_id=$2 AND scope_type='channel' AND scope_id=$3
           AND (detached_at IS NOT NULL)=$6 RETURNING binding_id",
        session_id.to_string(), bot_id.to_string(), channel, priority, detach, restore,
    ).fetch_optional(&mut *tx).await?.ok_or(AppError::NotFound)?;
    tx.commit().await?;
    Ok(())
}

/// Keep the one-click promotion API. Preserve all other priorities unless
/// zero is already taken, in which case renumber in stable routing order.
pub async fn set_primary_session(
    db: &PgPool,
    bot_id: Uuid,
    channel: &str,
    session_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    lock_live_session(&mut tx, bot_id, session_id).await?;
    let rows = sqlx::query!(
        "SELECT binding_id, session_id, priority FROM agent_session_bindings
         WHERE bot_id=$1 AND scope_type='channel' AND scope_id=$2 AND detached_at IS NULL
         ORDER BY binding_id FOR UPDATE",
        bot_id.to_string(),
        channel,
    )
    .fetch_all(&mut *tx)
    .await?;
    let id = session_id.to_string();
    if !rows.iter().any(|r| r.session_id == id) {
        return Err(AppError::NotFound);
    }
    sqlx::query!(
        "WITH ranked AS (
            SELECT binding_id, session_id,
                row_number() OVER (ORDER BY (session_id=$3) DESC, priority, created_at, binding_id) AS pos,
                min(priority) OVER () AS lowest, bool_or(is_primary AND session_id=$3) OVER () AS already
            FROM agent_session_routes
            WHERE bot_id=$1 AND scope_type='channel' AND scope_id=$2
         )
         UPDATE agent_session_bindings b
            SET priority=CASE WHEN ranked.lowest=0 THEN ranked.pos*10 ELSE ranked.lowest-1 END,
                updated_at=NOW()
         FROM ranked WHERE b.binding_id=ranked.binding_id AND NOT ranked.already
           AND (ranked.lowest=0 OR ranked.session_id=$3)",
        bot_id.to_string(),channel,id,
    ).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn detached_session_ids(
    db: &PgPool,
    bot_id: Uuid,
    channel: &str,
) -> Result<Vec<String>, AppError> {
    Ok(sqlx::query_scalar!(
        "SELECT s.session_id FROM agent_session_bindings b JOIN agent_sessions s
            ON s.session_id=b.session_id AND s.bot_id=b.bot_id
         WHERE b.bot_id=$1 AND b.scope_type='channel' AND b.scope_id=$2
           AND b.detached_at IS NOT NULL AND s.closed_at IS NULL ORDER BY b.detached_at DESC",
        bot_id.to_string(),
        channel,
    )
    .fetch_all(db)
    .await?)
}

pub async fn list_channel_sessions(
    db: &PgPool,
    bot_id: Uuid,
    channel_id: &str,
) -> Result<Vec<Value>, AppError> {
    Ok(channel_sessions(db, channel_id, Some(bot_id)).await?)
}

/// Project attention only for an unresolved card linked to a live foreground
/// placeholder. A stale card from an earlier turn cannot block a new one.
pub async fn channel_sessions(
    db: &PgPool,
    channel_id: &str,
    bot: Option<Uuid>,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT s.session_id, s.bot_id, r.priority AS "priority!", r.is_primary AS "is_primary!",
              s.status AS "status!: RuntimeSessionStatus", s.last_used_at, s.created_at, s.metadata,
              COALESCE(ba.display_name, ba.username) AS bot_name,
              CASE WHEN EXISTS (
                 SELECT FROM messages c
                 JOIN messages m ON m.channel_id=c.channel_id AND m.sender_id=c.sender_id
                 LEFT JOIN bot_runs t ON t.placeholder_msg_id=m.msg_id
                 WHERE c.channel_id=$1 AND c.sender_id=s.bot_id AND c.sender_type='bot'
                   AND NOT c.is_deleted AND c.msg_type IN ('permission','elicitation')
                   AND c.content_data->>'resolved'='false'
                   AND m.sender_type='bot' AND m.is_partial AND NOT m.is_deleted AND m.channel_seq IS NULL
                   AND m.content_data->>'session_id'=s.session_id
                   AND (c.content_data->>'session_id' IS NULL OR c.content_data->>'session_id'=s.session_id)
                   AND (c.content_data->>'source_msg_id'=m.msg_id
                     OR (c.content_data->>'source_msg_id' IS NULL AND c.content_data->>'task_id'=m.task_id)
                     OR (c.content_data->>'kind'='mcp_approval' AND c.content_data->>'task'=t.execution_id))
              ) THEN $3::activity_state ELSE s.state END AS "state!: ActivityState"
         FROM agent_session_routes r JOIN agent_sessions s ON s.session_id=r.session_id
         JOIN bots ba ON ba.bot_id=s.bot_id
         WHERE r.scope_type='channel' AND r.scope_id=$1 AND ($2::varchar IS NULL OR r.bot_id=$2)
         ORDER BY r.bot_id,r.priority,r.created_at,r.binding_id"#,
        channel_id, bot.map(|b| b.to_string()), ActivityState::RequiresAction as ActivityState,
    ).fetch_all(db).await?;
    let sessions: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let metadata = r.metadata;
            // Per-session mode/config override (set via set_mode / set_config_option).
            let session_config = metadata
                .as_ref()
                .and_then(|m| m.get("session_config").cloned())
                .unwrap_or_else(|| json!({}));
            // Per-session ACP root set (cwd + additional_dirs + optional branch).
            // Fall back to top-level `cwd`/`branch` reported by older connectors.
            let mut workspace = metadata
                .as_ref()
                .and_then(|m| m.get("workspace").cloned())
                .unwrap_or_else(|| json!({}));
            if let Some(obj) = workspace.as_object_mut() {
                if obj.get("cwd").and_then(Value::as_str).is_none() {
                    if let Some(cwd) = metadata.as_ref().and_then(|m| m.get("cwd")).cloned() {
                        obj.insert("cwd".into(), cwd);
                    }
                }
                if obj.get("branch").and_then(Value::as_str).is_none() {
                    if let Some(branch) = metadata.as_ref().and_then(|m| m.get("branch")).cloned() {
                        obj.insert("branch".into(), branch);
                    }
                }
            }
            json!({
                "session_id": r.session_id.clone(),
                "bot_id": r.bot_id.clone(),
                "bot_name": r.bot_name.clone(),
                "role": SessionRole::from_primary(r.is_primary),
                "priority": r.priority,
                "state": r.state,
                "is_primary": r.is_primary,
                "status": r.status,
                "created_at": r.created_at.to_rfc3339(),
                "last_used_at": r.last_used_at.to_rfc3339(),
                "session_config": session_config,
                "workspace": workspace,
            })
        })
        .collect();

    Ok(sessions)
}
