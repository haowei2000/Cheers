use chrono::Utc;
use serde_json::{json, Value};
use sqlx::{Executor, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::errors::AppError;

const PROVIDER: &str = "acp";
const PROVIDER_AGENT_ID: &str = "main";

pub use super::types::{
    ActivityState, RuntimeSessionStatus, SessionCloseReason, SessionRole, SessionScopeType,
};

fn scope_columns(scope_type: SessionScopeType, scope_id: &str) -> (Option<String>, Option<String>) {
    let scope_id = scope_id.to_string();
    match scope_type {
        SessionScopeType::Channel => (Some(scope_id), None),
        SessionScopeType::Task => (None, Some(scope_id)),
        SessionScopeType::Workspace | SessionScopeType::Global | SessionScopeType::User => {
            (None, None)
        }
    }
}

fn fallback_task_id(
    scope_type: SessionScopeType,
    scope_id: &str,
    provided: Option<&str>,
) -> Option<String> {
    match scope_type {
        SessionScopeType::Task => Some(scope_id.to_string()),
        _ => provided.filter(|v| !v.is_empty()).map(str::to_string),
    }
}

#[derive(Debug)]
pub struct SessionHandle {
    pub session_id: Uuid,
    /// The connector resume key for this session (scope-derived for the primary,
    /// `cheers:session:{id}` for an "other" session).
    pub provider_session_key: String,
}

/// 依据 provider 维度创建/复用 session，并绑定当前 scope。
#[allow(
    clippy::too_many_arguments,
    reason = "session identity and scope components are explicit persistence keys"
)]
pub async fn acquire_scope_session(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    provider_session_key: &str,
    scope_type: SessionScopeType,
    scope_id: &str,
    task_id: Option<&str>,
) -> Result<SessionHandle, AppError> {
    let scope_id = scope_id.trim();
    if scope_id.is_empty() {
        return Err(AppError::BadRequest("scope_id can not be empty".into()));
    }
    let provider_account_id = provider_account_id.trim();
    if provider_account_id.is_empty() {
        return Err(AppError::BadRequest(
            "provider_account_id can not be empty".into(),
        ));
    }

    let mut tx = db.begin().await?;
    let now = Utc::now();
    let session_id: String = sqlx::query_scalar!(
        "INSERT INTO agent_sessions (
            session_id, bot_id, provider, provider_account_id, provider_agent_id,
            provider_session_key, provider_session_id, current_scope_type, current_scope_id,
            status, metadata, last_used_at, created_at, updated_at, state, state_updated_at
        ) VALUES (
            $1, $2, $3, $4, $5, $6, NULL, $7, $8, $9, '{}'::jsonb, $10, $10, $10, $11, $10
        )
        ON CONFLICT (provider, provider_account_id, provider_session_key)
        DO UPDATE SET
            bot_id = EXCLUDED.bot_id,
            current_scope_type = EXCLUDED.current_scope_type,
            current_scope_id = EXCLUDED.current_scope_id,
            status = EXCLUDED.status, state = EXCLUDED.state, state_updated_at = EXCLUDED.state_updated_at,
            updated_at = EXCLUDED.updated_at,
            last_used_at = EXCLUDED.last_used_at
        WHERE agent_sessions.closed_at IS NULL AND agent_sessions.bot_id = EXCLUDED.bot_id
        RETURNING session_id",
        Uuid::new_v4().to_string(),
        bot_id.to_string(),
        PROVIDER,
        provider_account_id,
        PROVIDER_AGENT_ID,
        provider_session_key,
        scope_type as SessionScopeType,
        scope_id,
        RuntimeSessionStatus::Busy as RuntimeSessionStatus,
        now,
        ActivityState::Running as ActivityState,
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    let session_uuid = Uuid::parse_str(&session_id)
        .map_err(|_| AppError::Internal("invalid session_id".into()))?;
    upsert_session_binding(
        &mut *tx,
        &session_uuid,
        bot_id,
        provider_account_id,
        scope_type,
        scope_id,
        fallback_task_id(scope_type, scope_id, task_id),
    )
    .await?;

    tx.commit().await?;
    Ok(SessionHandle {
        session_id: session_uuid,
        provider_session_key: provider_session_key.to_string(),
    })
}

/// Build the `metadata` jsonb for a new session: `{}` when no workspace is pinned,
/// else `{"workspace": {"cwd", "additional_dirs"}}` — the per-session ACP root set
/// (`[cwd, ...additional_dirs]`). Paths are stored verbatim; the connector
/// re-validates them against its local `allowed_roots`.
pub fn workspace_metadata(cwd: Option<&str>, additional_dirs: &[String]) -> Value {
    if cwd.is_none() && additional_dirs.is_empty() {
        return json!({});
    }
    json!({
        "workspace": {
            "cwd": cwd,
            "additional_dirs": additional_dirs,
        }
    })
}

/// Create an independently addressable session at the end of the routing order.
pub async fn create_channel_session(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    channel_id: &str,
    cwd: Option<&str>,
    additional_dirs: &[String],
) -> Result<SessionHandle, AppError> {
    let provider_account_id = provider_account_id.trim();
    if provider_account_id.is_empty() {
        return Err(AppError::BadRequest(
            "provider_account_id can not be empty".into(),
        ));
    }
    let channel_id = channel_id.trim();
    if channel_id.is_empty() {
        return Err(AppError::BadRequest("channel_id can not be empty".into()));
    }
    let session_uuid = Uuid::new_v4();
    let provider_session_key = format!("cheers:session:{session_uuid}");
    let mut tx = db.begin().await?;
    let now = Utc::now();
    let metadata = workspace_metadata(cwd, additional_dirs);
    sqlx::query!(
        "INSERT INTO agent_sessions (
            session_id, bot_id, provider, provider_account_id, provider_agent_id,
            provider_session_key, provider_session_id, current_scope_type, current_scope_id,
            status, metadata, last_used_at, created_at, updated_at, state, state_updated_at
        ) VALUES ($1, $2, $3, $4, $5, $6, NULL, $7, $8, $9, $11::jsonb, $10, $10, $10, $12, $10)",
        session_uuid.to_string(),
        bot_id.to_string(),
        PROVIDER,
        provider_account_id,
        PROVIDER_AGENT_ID,
        &provider_session_key,
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
        RuntimeSessionStatus::Idle as RuntimeSessionStatus,
        now,
        metadata,
        ActivityState::Idle as ActivityState,
    )
    .execute(&mut *tx)
    .await
    .map_err(AppError::Db)?;

    upsert_session_binding(
        &mut *tx,
        &session_uuid,
        bot_id,
        provider_account_id,
        SessionScopeType::Channel,
        channel_id,
        None,
    )
    .await?;

    tx.commit().await?;
    Ok(SessionHandle {
        session_id: session_uuid,
        provider_session_key,
    })
}

/// The scope-derived provider session key for a channel's PRIMARY session — stable
/// across turns so the lazy (first-message) and eager (invite-time) paths converge
/// on the same row via `ON CONFLICT`. Mirrors the key used in `messages`/`chains`.
pub fn primary_provider_session_key(channel_id: &str, bot_id: Uuid) -> String {
    format!("cheers:channel:{channel_id}:bot:{bot_id}")
}

/// Eagerly ensure a channel's PRIMARY session exists for a bot, pinning its ACP
/// workspace (`metadata.workspace`) when the row is created here. Inviting a bot
/// into a channel = creating its primary session
/// (docs/arch/SESSION_WORKDIR_ROOTSET.md). **Idempotent**: if the primary already
/// exists (lazily created on first message, or a prior invite), the workspace is
/// LEFT UNCHANGED — `cwd` is immutable for a session's lifetime (ACP). Returns the
/// primary's handle either way.
pub async fn ensure_primary_session_workspace(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    channel_id: &str,
    cwd: Option<&str>,
    additional_dirs: &[String],
) -> Result<SessionHandle, AppError> {
    let mut tx = db.begin().await.map_err(AppError::Db)?;
    let handle = ensure_primary_session_workspace_tx(
        &mut tx,
        bot_id,
        provider_account_id,
        channel_id,
        cwd,
        additional_dirs,
    )
    .await?;
    tx.commit().await.map_err(AppError::Db)?;
    Ok(handle)
}

/// Transactional variant used when adding a bot and materializing its primary
/// session must commit atomically with the channel membership.
pub async fn ensure_primary_session_workspace_tx(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: Uuid,
    provider_account_id: &str,
    channel_id: &str,
    cwd: Option<&str>,
    additional_dirs: &[String],
) -> Result<SessionHandle, AppError> {
    let provider_account_id = provider_account_id.trim();
    if provider_account_id.is_empty() {
        return Err(AppError::BadRequest(
            "provider_account_id can not be empty".into(),
        ));
    }
    let channel_id = channel_id.trim();
    if channel_id.is_empty() {
        return Err(AppError::BadRequest("channel_id can not be empty".into()));
    }
    if let Some(selected) = resolve_primary_session_tx(tx, bot_id, channel_id).await? {
        return Ok(selected);
    }
    let provider_session_key = primary_provider_session_key(channel_id, bot_id);
    let now = Utc::now();
    let metadata = workspace_metadata(cwd, additional_dirs);
    // Insert-if-absent, pinning the workspace on creation. On conflict, a no-op
    // touch of `updated_at` so we still get the existing session_id back WITHOUT
    // overwriting the immutable `metadata.workspace`.
    let session_id: String = sqlx::query_scalar!(
        "INSERT INTO agent_sessions (
            session_id, bot_id, provider, provider_account_id, provider_agent_id,
            provider_session_key, provider_session_id, current_scope_type, current_scope_id,
            status, metadata, last_used_at, created_at, updated_at, state, state_updated_at
        ) VALUES ($1, $2, $3, $4, $5, $6, NULL, $7, $8, $9, $11::jsonb, $10, $10, $10, $12, $10)
        ON CONFLICT (provider, provider_account_id, provider_session_key)
        DO UPDATE SET updated_at = EXCLUDED.updated_at
        WHERE agent_sessions.closed_at IS NULL AND agent_sessions.bot_id = EXCLUDED.bot_id
        RETURNING session_id",
        Uuid::new_v4().to_string(),
        bot_id.to_string(),
        PROVIDER,
        provider_account_id,
        PROVIDER_AGENT_ID,
        &provider_session_key,
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
        RuntimeSessionStatus::Idle as RuntimeSessionStatus,
        now,
        metadata,
        ActivityState::Idle as ActivityState,
    )
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound)?;

    let session_uuid = Uuid::parse_str(&session_id)
        .map_err(|_| AppError::Internal("invalid session_id".into()))?;
    upsert_session_binding(
        &mut **tx,
        &session_uuid,
        bot_id,
        provider_account_id,
        SessionScopeType::Channel,
        channel_id,
        None,
    )
    .await?;
    resolve_primary_session_tx(tx, bot_id, channel_id)
        .await?
        .ok_or_else(|| AppError::Conflict("no live session binding".into()))
}

/// A session's ACP root set as a flat list `[cwd?, ...additional_dirs]` — for
/// passing to the connector to scope remote workspace operations to the session's roots.
/// Empty when the session has no pinned workspace (the connector then falls back to
/// its `default_cwd`). Best-effort: a DB error yields an empty list.
pub async fn session_root_set(db: &PgPool, provider_session_key: &str) -> Vec<String> {
    let ws: Option<Value> = sqlx::query_scalar!(
        "SELECT metadata->'workspace' FROM agent_sessions WHERE provider_session_key = $1 LIMIT 1",
        provider_session_key,
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .flatten();
    let mut out = Vec::new();
    if let Some(ws) = ws {
        if let Some(cwd) = ws.get("cwd").and_then(|v| v.as_str()) {
            out.push(cwd.to_string());
        }
        if let Some(dirs) = ws.get("additional_dirs").and_then(|v| v.as_array()) {
            out.extend(dirs.iter().filter_map(|d| d.as_str().map(str::to_string)));
        }
    }
    out
}

/// Distinct workspace `cwd`s of the sessions bound to a channel for a bot, most-
/// recently-used first, each paired with the session that owns it. Feeds the remote-
/// workspace root picker so it can offer the folders this channel's sessions actually
/// work in — and browsing one scopes to that session's root set (so the connector
/// accepts it as a `root`). Deduped by path (keeps the most-recent session per path);
/// entries without a pinned `cwd` are skipped. Best-effort: a DB error yields `[]`.
pub async fn channel_session_workdirs(
    db: &PgPool,
    channel_id: Uuid,
    bot_id: Uuid,
) -> Vec<(String, String)> {
    let rows = sqlx::query!(
        "SELECT s.session_id, s.metadata->'workspace'->>'cwd' AS cwd
           FROM agent_sessions s
           JOIN agent_session_bindings b ON b.session_id = s.session_id
          WHERE b.channel_id = $1 AND s.bot_id = $2
            AND s.closed_at IS NULL AND b.detached_at IS NULL AND s.bot_id = b.bot_id
          ORDER BY s.last_used_at DESC",
        channel_id.to_string(),
        bot_id.to_string(),
    )
    .map(|row| (row.session_id, row.cwd))
    .fetch_all(db)
    .await
    .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (session_id, cwd) in rows {
        if let Some(cwd) = cwd {
            if cwd.is_empty() || !seen.insert(cwd.clone()) {
                continue;
            }
            out.push((cwd, session_id));
        }
    }
    out
}

/// Update **only** `metadata.workspace.additional_dirs` for a session, preserving
/// the immutable `cwd`. This is the mutable lever of the ACP root set: extra
/// accessible roots may change across loads while `cwd` stays fixed. Takes effect
/// on the session's next task/load (which resends the full `additionalDirectories`
/// list). Returns `NotFound` if the session doesn't belong to `bot_id`.
pub async fn set_session_additional_dirs(
    db: &PgPool,
    bot_id: Uuid,
    session_id: Uuid,
    additional_dirs: &[String],
) -> Result<(), AppError> {
    let dirs = serde_json::to_value(additional_dirs)
        .map_err(|e| AppError::Internal(format!("serialize additional_dirs: {e}")))?;
    // Shallow-merge a rebuilt `workspace` object so `cwd` (and any other keys)
    // survive: keep the existing workspace, overwrite only `additional_dirs`.
    let updated: Option<String> = sqlx::query_scalar!(
        "UPDATE agent_sessions
         SET metadata = COALESCE(metadata, '{}'::jsonb) || jsonb_build_object(
                 'workspace',
                 COALESCE(metadata->'workspace', '{}'::jsonb)
                     || jsonb_build_object('additional_dirs', $1::jsonb)),
             updated_at = now()
         WHERE session_id = $2 AND bot_id = $3
         RETURNING session_id",
        dirs,
        session_id.to_string(),
        bot_id.to_string(),
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?;
    updated.map(|_| ()).ok_or(AppError::NotFound)
}

/// All automatic selection uses the same ranked live routes as the switcher.
pub async fn resolve_primary_session(
    db: &PgPool,
    bot_id: Uuid,
    channel_id: &str,
) -> Result<Option<(Uuid, String)>, AppError> {
    let row = sqlx::query!(
        "SELECT s.session_id, s.provider_session_key
         FROM agent_session_routes b
         JOIN agent_sessions s ON s.session_id = b.session_id
         WHERE b.bot_id = $1 AND b.scope_type = $2 AND b.scope_id = $3
           AND b.is_primary AND s.closed_at IS NULL
         LIMIT 1",
        bot_id.to_string(),
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?;
    Ok(row.and_then(|r| {
        let sid = Uuid::parse_str(&r.session_id).ok()?;
        Some((sid, r.provider_session_key))
    }))
}

/// Select the authoritative primary while preparing a durable dispatch. Keep
/// the selected binding and session live until the enclosing message commits;
/// promoting another primary later cannot retarget the persisted intent.
pub async fn resolve_primary_session_tx(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: Uuid,
    channel_id: &str,
) -> Result<Option<SessionHandle>, AppError> {
    let row = sqlx::query!(
        r#"SELECT b.binding_id AS "binding_id!", s.session_id, s.provider_session_key
         FROM agent_session_routes b
         JOIN agent_sessions s ON s.session_id = b.session_id
         WHERE b.bot_id = $1 AND b.scope_type = $2 AND b.scope_id = $3
           AND b.is_primary AND s.closed_at IS NULL
         LIMIT 1 FOR SHARE OF s"#,
        bot_id.to_string(),
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
    )
    .fetch_optional(&mut **tx)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    // Offering/finalizing a turn locks its session before its bindings. Lock
    // only the session above, then revalidate the exact selected binding; a
    // concurrent promotion must abort admission rather than silently retarget it.
    let binding = sqlx::query!(
        "SELECT binding_id FROM agent_session_bindings
         WHERE binding_id=$1 AND session_id=$2 AND bot_id=$3
           AND scope_type=$4 AND scope_id=$5 AND detached_at IS NULL
           AND EXISTS (SELECT FROM agent_session_routes r WHERE r.bot_id=$3
               AND r.scope_type=$4 AND r.scope_id=$5 AND r.binding_id=$1 AND r.is_primary)
         FOR SHARE",
        row.binding_id,
        row.session_id,
        bot_id.to_string(),
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
    )
    .fetch_optional(&mut **tx)
    .await?;
    if binding.is_none() {
        return Err(AppError::Conflict(
            "primary session changed during admission".into(),
        ));
    }
    Ok(Some(SessionHandle {
        session_id: Uuid::parse_str(&row.session_id)
            .map_err(|_| AppError::Internal("invalid primary session_id".into()))?,
        provider_session_key: row.provider_session_key,
    }))
}

/// The dispatch fallback may create an idle primary, but must not promote a
/// closed deterministic session merely to discover afterward that it is dead.
/// Callers treat `None` as a permanent unavailable destination.
pub(crate) async fn ensure_live_dispatch_primary_tx(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: Uuid,
    provider_account_id: &str,
    channel_id: &str,
) -> Result<Option<SessionHandle>, AppError> {
    // Never recreate an explicitly empty route during automatic dispatch.
    let history = sqlx::query!(
        "SELECT binding_id FROM agent_session_bindings
         WHERE bot_id=$1 AND scope_type='channel' AND scope_id=$2 LIMIT 1",
        bot_id.to_string(),
        channel_id,
    )
    .fetch_optional(&mut **tx)
    .await?;
    if history.is_some() {
        return resolve_primary_session_tx(tx, bot_id, channel_id).await;
    }
    ensure_primary_session_workspace_tx(tx, bot_id, provider_account_id, channel_id, None, &[])
        .await?;
    resolve_primary_session_tx(tx, bot_id, channel_id).await
}

pub use super::routing::{
    change_binding, list_channel_sessions, set_primary_session, BindingChange,
};

/// The live Cheers session (with its channel, when bound to one) that already
/// holds this bot's Agent session `provider_session_id`. Attach refuses a second
/// one: two Cheers sessions driving one Agent session would interleave turns.
pub async fn find_live_session_by_provider_id(
    db: &PgPool,
    bot_id: Uuid,
    provider_session_id: &str,
) -> Result<Option<(Uuid, Option<String>)>, AppError> {
    let row = sqlx::query!(
        r#"SELECT s.session_id, b.scope_id AS "channel_id?"
         FROM agent_sessions s
         LEFT JOIN agent_session_bindings b
                ON b.session_id = s.session_id AND b.scope_type = $3 AND b.detached_at IS NULL AND s.bot_id=b.bot_id
         WHERE s.bot_id = $1 AND s.provider_session_id = $2
           AND s.closed_at IS NULL
         LIMIT 1"#,
        bot_id.to_string(),
        provider_session_id,
        SessionScopeType::Channel as SessionScopeType,
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?;
    Ok(row.and_then(|row| {
        Uuid::parse_str(&row.session_id)
            .ok()
            .map(|id| (id, row.channel_id))
    }))
}

pub async fn resolve_channel_session(
    db: &PgPool,
    channel_id: &str,
    session_id: Uuid,
) -> Result<(Uuid, String), AppError> {
    let row = sqlx::query!(
        "SELECT s.bot_id, s.provider_session_key
         FROM agent_session_bindings b
         JOIN agent_sessions s ON s.session_id = b.session_id
         WHERE b.scope_type = $1 AND b.scope_id = $2
           AND b.session_id = $3
           AND s.closed_at IS NULL AND b.detached_at IS NULL AND s.bot_id = b.bot_id
         LIMIT 1",
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
        session_id.to_string(),
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?
    .ok_or(AppError::NotFound)?;
    let bot_id = Some(row.bot_id.clone())
        .and_then(|v| Uuid::parse_str(&v).ok())
        .ok_or(AppError::NotFound)?;
    let key = row.provider_session_key.clone();
    Ok((bot_id, key))
}

/// Revalidate a specifically targeted channel session and freeze its exact key
/// in the same transaction as the human message and pending execution intent.
pub async fn resolve_channel_session_tx(
    tx: &mut Transaction<'_, Postgres>,
    channel_id: &str,
    session_id: Uuid,
) -> Result<(Uuid, String), AppError> {
    let row = sqlx::query!(
        "SELECT b.binding_id, s.bot_id, s.provider_session_key
         FROM agent_session_bindings b
         JOIN agent_sessions s ON s.session_id = b.session_id
         WHERE b.scope_type = $1 AND b.scope_id = $2 AND b.session_id = $3
           AND s.closed_at IS NULL AND b.detached_at IS NULL AND s.bot_id = b.bot_id
         LIMIT 1 FOR SHARE OF s",
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
        session_id.to_string(),
    )
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let binding = sqlx::query!(
        "SELECT binding_id FROM agent_session_bindings
         WHERE binding_id=$1 AND session_id=$2 AND scope_type=$3 AND scope_id=$4 AND detached_at IS NULL FOR SHARE",
        row.binding_id,
        session_id.to_string(),
        SessionScopeType::Channel as SessionScopeType,
        channel_id,
    )
    .fetch_optional(&mut **tx)
    .await?;
    if binding.is_none() {
        return Err(AppError::NotFound);
    }
    let bot_id = Uuid::parse_str(&row.bot_id)
        .map_err(|_| AppError::Internal("invalid session bot_id".into()))?;
    Ok((bot_id, row.provider_session_key))
}

/// Close only the live session addressed by this channel and authorized bot.
pub async fn close_channel_session(
    db: &PgPool,
    bot_id: Uuid,
    channel_id: &str,
    session_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    let now = Utc::now();
    // Check the binding in a fresh snapshot after any concurrent detach.
    super::routing::lock_live_session(&mut tx, bot_id, session_id).await?;
    let closed = sqlx::query!(
        "UPDATE agent_sessions s
         SET status = $5, state = $6, state_updated_at = $1,
             closed_at = $1, close_reason = $7, updated_at = $1
         WHERE s.session_id = $2 AND s.bot_id = $3 AND s.closed_at IS NULL
           AND EXISTS (SELECT FROM agent_session_bindings b
                       WHERE b.session_id = s.session_id AND b.bot_id = s.bot_id
                         AND b.scope_type = 'channel' AND b.scope_id = $4
                         AND b.detached_at IS NULL)",
        now,
        session_id.to_string(),
        bot_id.to_string(),
        channel_id,
        RuntimeSessionStatus::Terminated as RuntimeSessionStatus,
        ActivityState::Unknown as ActivityState,
        SessionCloseReason::Closed as SessionCloseReason,
    )
    .execute(&mut *tx)
    .await?;
    if closed.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    detach_closed_session(&mut tx, session_id, now).await?;
    tx.commit().await?;
    Ok(())
}

async fn detach_closed_session(
    tx: &mut Transaction<'_, Postgres>,
    session_id: Uuid,
    now: chrono::DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query!(
        "UPDATE agent_session_bindings
         SET detached_at = COALESCE(detached_at, $1), updated_at = $1
         WHERE session_id = $2",
        now,
        session_id.to_string(),
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "binding identity and scope components map directly to the unique database key"
)]
async fn upsert_session_binding<'e, E>(
    db: E,
    session_id: &Uuid,
    bot_id: Uuid,
    provider_account_id: &str,
    scope_type: SessionScopeType,
    scope_id: &str,
    task_id: Option<String>,
) -> Result<(), AppError>
where
    E: Executor<'e, Database = Postgres>,
{
    let (channel_id, binding_task_id) = scope_columns(scope_type, scope_id);
    // Re-acquiring a provider key must preserve priorities and explicit detaches.
    sqlx::query!(
        "INSERT INTO agent_session_bindings (
            binding_id, session_id, bot_id, provider, provider_account_id, provider_agent_id,
            scope_type, scope_id, channel_id, task_id, created_at, priority
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW(),
            (SELECT LEAST(COALESCE(MAX(priority), 0)::bigint + 10, 2147483647)::int
             FROM agent_session_bindings
             WHERE bot_id=$3::varchar AND scope_type=$7::session_scope_type AND scope_id=$8::varchar
               AND detached_at IS NULL)
        )
        ON CONFLICT (session_id, scope_type, scope_id) DO NOTHING",
        Uuid::new_v4().to_string(),
        session_id.to_string(),
        bot_id.to_string(),
        PROVIDER,
        provider_account_id,
        PROVIDER_AGENT_ID,
        scope_type as SessionScopeType,
        scope_id,
        channel_id,
        binding_task_id.or(task_id),
    )
    .execute(db)
    .await
    .map_err(AppError::Db)?;

    Ok(())
}

pub async fn touch_session(db: &PgPool, session_id: Uuid) -> Result<(), AppError> {
    touch_session_with_executor(db, session_id).await
}

/// Mark BUSY only when a pending dispatch is actually offered, atomically with
/// its run-state transition. Admission itself leaves session status unchanged.
pub(crate) async fn touch_session_tx(
    tx: &mut Transaction<'_, Postgres>,
    session_id: Uuid,
) -> Result<(), AppError> {
    touch_session_with_executor(&mut **tx, session_id).await
}

async fn touch_session_with_executor<'a, E>(executor: E, session_id: Uuid) -> Result<(), AppError>
where
    E: Executor<'a, Database = Postgres>,
{
    let now = Utc::now();
    sqlx::query!(
        "UPDATE agent_sessions
         SET status = $1, state = $4, state_updated_at = $2, last_used_at = $2, updated_at = $2
         WHERE session_id = $3 AND closed_at IS NULL",
        RuntimeSessionStatus::Busy as RuntimeSessionStatus,
        now,
        session_id.to_string(),
        ActivityState::Running as ActivityState,
    )
    .execute(executor)
    .await
    .map_err(AppError::Db)?;

    Ok(())
}

/// Complete standalone session bookkeeping with the same active-turn fence as
/// terminal commits and canceled offers.
pub async fn finalize_session(db: &PgPool, session_id: Uuid) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    finalize_session_without_active_turns_tx(&mut tx, session_id).await?;
    tx.commit().await?;
    Ok(())
}

/// Canceling an offered intent must not leave its session BUSY, or make a
/// different pending/running turn appear idle. Session selection and offering
/// take this same row lock, so check remaining turns after acquiring it.
pub(crate) async fn finalize_session_without_active_turns_tx(
    tx: &mut Transaction<'_, Postgres>,
    session_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query!(
        "SELECT session_id FROM agent_sessions WHERE session_id=$1 FOR UPDATE",
        session_id.to_string(),
    )
    .fetch_optional(&mut **tx)
    .await?;
    let now = Utc::now();
    sqlx::query!(
        "UPDATE agent_sessions s
         SET status=$1,state=$4,state_updated_at=$2,last_used_at=$2,updated_at=$2
         WHERE s.session_id=$3 AND s.closed_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM messages m
               WHERE m.sender_type='bot' AND m.is_partial=TRUE AND m.channel_seq IS NULL
                 AND m.is_deleted=FALSE AND m.content_data->>'session_id'=s.session_id
           )",
        RuntimeSessionStatus::Idle as RuntimeSessionStatus,
        now,
        session_id.to_string(),
        ActivityState::Idle as ActivityState,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn resolve_session_id_by_key(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    provider_session_key: &str,
) -> Result<Uuid, AppError> {
    sqlx::query!(
        "SELECT session_id FROM agent_sessions
         WHERE provider = $1
           AND provider_account_id = $2
           AND bot_id = $3
           AND provider_session_key = $4
         LIMIT 1",
        PROVIDER,
        provider_account_id,
        bot_id.to_string(),
        provider_session_key,
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?
    .and_then(|row| Some(row.session_id.clone()))
    .and_then(|value| Uuid::parse_str(&value).ok())
    .ok_or_else(|| AppError::NotFound)
}

pub async fn resolve_session_id_by_provider_id(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    provider_session_id: &str,
) -> Result<Uuid, AppError> {
    sqlx::query!(
        "SELECT session_id FROM agent_sessions
         WHERE provider = $1
           AND provider_account_id = $2
           AND bot_id = $3
           AND provider_session_id = $4
         ORDER BY updated_at DESC
         LIMIT 1",
        PROVIDER,
        provider_account_id,
        bot_id.to_string(),
        provider_session_id,
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?
    .and_then(|row| Some(row.session_id.clone()))
    .and_then(|value| Uuid::parse_str(&value).ok())
    .ok_or_else(|| AppError::NotFound)
}

async fn resolve_session_id(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    provider_session_key: Option<&str>,
    provider_session_id: Option<&str>,
) -> Result<Uuid, AppError> {
    if let Some(provider_session_key) = provider_session_key {
        if let Ok(session_id) =
            resolve_session_id_by_key(db, bot_id, provider_account_id, provider_session_key).await
        {
            return Ok(session_id);
        }
    }
    if let Some(provider_session_id) = provider_session_id {
        resolve_session_id_by_provider_id(db, bot_id, provider_account_id, provider_session_id)
            .await
    } else {
        Err(AppError::NotFound)
    }
}

pub async fn apply_session_update(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    provider_session_key: Option<&str>,
    provider_session_id: Option<String>,
    metadata: Option<Value>,
) -> Result<Uuid, AppError> {
    let session_id = resolve_session_id(
        db,
        bot_id,
        provider_account_id,
        provider_session_key,
        provider_session_id.as_deref(),
    )
    .await?;
    let now = Utc::now();
    let metadata_json = metadata.map(|value| value.to_string());

    let updated: String = sqlx::query_scalar!(
        "UPDATE agent_sessions
         SET provider_session_id = COALESCE($1, provider_session_id),
             metadata = CASE
                WHEN $2::text IS NULL THEN metadata
                WHEN jsonb_typeof($2::jsonb) = 'object' THEN COALESCE(metadata, '{}'::jsonb) || $2::jsonb
                ELSE metadata
             END,
             status = $3, state = $6, state_updated_at = $4,
             last_used_at = $4,
             updated_at = $4
         WHERE session_id = $5 AND closed_at IS NULL
         RETURNING session_id",
        provider_session_id,
        metadata_json,
        RuntimeSessionStatus::Busy as RuntimeSessionStatus,
        now,
        session_id.to_string(),
        ActivityState::Running as ActivityState,
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Db)?
    .ok_or_else(|| AppError::NotFound)?;

    Uuid::parse_str(&updated).map_err(|_| AppError::Internal("invalid session_id".into()))
}

#[allow(
    clippy::too_many_arguments,
    reason = "runtime acknowledgements expose optional connector identifiers without an ambiguous bag"
)]
pub async fn apply_runtime_session_ack(
    db: &PgPool,
    bot_id: Uuid,
    provider_account_id: &str,
    session_id: Option<Uuid>,
    provider_session_key: Option<&str>,
    provider_session_id: Option<String>,
    status: RuntimeSessionStatus,
    metadata: Option<Value>,
) -> Result<Uuid, AppError> {
    let session_id = if let Some(session_id) = session_id {
        session_id
    } else {
        resolve_session_id(
            db,
            bot_id,
            provider_account_id,
            provider_session_key,
            provider_session_id.as_deref(),
        )
        .await?
    };
    let now = Utc::now();
    let metadata_json = metadata.map(|value| value.to_string());

    let mut tx = db.begin().await?;
    let (state, close_reason) = status.lifecycle();
    let updated: String = sqlx::query_scalar!(
        "UPDATE agent_sessions
         SET provider_session_id = COALESCE($1, provider_session_id),
             provider_session_key = COALESCE($2, provider_session_key),
             metadata = CASE
                WHEN $3::text IS NULL THEN metadata
                WHEN jsonb_typeof($3::jsonb) = 'object' THEN COALESCE(metadata, '{}'::jsonb) || $3::jsonb
                ELSE metadata
             END,
             status = $4,
             state = $11,
             state_updated_at = $5,
             close_reason = $10::session_close_reason,
             closed_at = CASE WHEN $10::session_close_reason IS NOT NULL THEN $5::timestamptz END,
             last_used_at = $5,
             updated_at = $5
         WHERE session_id = $6 AND closed_at IS NULL
           AND bot_id = $7
           AND provider = $8
           AND provider_account_id = $9
         RETURNING session_id",
        provider_session_id,
        provider_session_key,
        metadata_json,
        status as RuntimeSessionStatus,
        now,
        session_id.to_string(),
        bot_id.to_string(),
        PROVIDER,
        provider_account_id,
        close_reason as Option<SessionCloseReason>,
        state as ActivityState,
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(AppError::Db)?
    .ok_or_else(|| AppError::NotFound)?;

    if close_reason.is_some() {
        detach_closed_session(&mut tx, session_id, now).await?;
    }
    tx.commit().await?;
    Uuid::parse_str(&updated).map_err(|_| AppError::Internal("invalid session_id".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_metadata_empty_when_no_root_set() {
        assert_eq!(workspace_metadata(None, &[]), json!({}));
    }

    #[test]
    fn workspace_metadata_carries_cwd_and_additional_dirs() {
        let dirs = vec!["/repo/shared".to_string(), "/repo/docs".to_string()];
        assert_eq!(
            workspace_metadata(Some("/repo/service"), &dirs),
            json!({
                "workspace": {
                    "cwd": "/repo/service",
                    "additional_dirs": ["/repo/shared", "/repo/docs"],
                }
            })
        );
    }

    #[test]
    fn workspace_metadata_carries_additional_dirs_without_cwd() {
        // additionalDirectories may be set even when cwd falls back to the default.
        let dirs = vec!["/repo/shared".to_string()];
        assert_eq!(
            workspace_metadata(None, &dirs),
            json!({ "workspace": { "cwd": Value::Null, "additional_dirs": ["/repo/shared"] } })
        );
    }
}
