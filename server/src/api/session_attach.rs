//! Attach a session that started in another app (docs: SESSION_MODEL.md).
//!
//! The pasted string is parsed by the shared `session_ref` parser, routed to
//! the caller's online bots whose Agent can load that app's sessions, and
//! looked up by each connector in the Agent's own `session/list`; attach then
//! binds it to a new "other" session and has the connector `session/load` it.

use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    Extension, Json,
};
use cheers_bridge_protocol as proto;
use cheers_bridge_protocol::session_ref::{
    parse_session_ref, AttachMode, SessionRef, SessionRefError, SessionSource,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    api::{middleware::Claims, session_control::ensure_channel_member},
    app_state::AppState,
    domain::{channel_seq, sessions, two_factor},
    errors::AppError,
    gateway::bridge_frames::runtime_session_control_frame,
    gateway::realtime::frame::WireFrame,
};

/// `session/load` replays the whole history before answering, so a long
/// thread can take a while; past this the attach is abandoned and undone.
const ATTACH_ACK_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Default, Deserialize)]
pub struct ListHostSessionsQuery {
    cursor: Option<String>,
}

/// A bot has one active host. Only its owner may browse that Agent's session
/// metadata; the connector applies the same load-policy gate as attach.
pub async fn list_host_sessions(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bot_id): Path<Uuid>,
    Query(query): Query<ListHostSessionsQuery>,
) -> Result<Json<Value>, AppError> {
    crate::api::bots::ensure_bot_owner_or_admin(&state, &claims, &bot_id.to_string()).await?;
    two_factor::ensure_2fa_for_remote_agent_access(
        &state.db,
        &claims.sub,
        state.config.require_2fa_for_remote_agent_access,
    )
    .await?;
    if query
        .cursor
        .as_ref()
        .is_some_and(|cursor| cursor.len() > 4096)
    {
        return Err(AppError::BadRequest("session cursor is too long".into()));
    }
    let mut page = crate::api::workspace::workspace_call(
        &state,
        bot_id,
        "session_list",
        "",
        None,
        json!({ "cursor": query.cursor }),
        None,
        &[],
    )
    .await?;
    if let Some(items) = page.get_mut("sessions").and_then(Value::as_array_mut) {
        for item in items {
            let Some(native_id) = item.get("session_id").and_then(Value::as_str) else {
                continue;
            };
            let attached = sessions::find_live_session_by_provider_id(&state.db, bot_id, native_id)
                .await?
                .is_some();
            item["already_attached"] = json!(attached);
        }
    }
    Ok(Json(page))
}

#[derive(Deserialize)]
pub struct ResolveSessionRequest {
    /// The pasted reference, e.g. `codex://threads/<uuid>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Names the app for a bare id: the bot whose Agent the user means.
    #[serde(default)]
    pub bot_id: Option<Uuid>,
}

/// Sources a bot's connector advertised in `ready`
/// (`connector_control.capabilities.session_attach.sources`).
fn advertised_sources(binding_config: Option<&Value>) -> Vec<SessionSource> {
    binding_config
        .and_then(|config| config.pointer("/connector_control/capabilities/session_attach/sources"))
        .and_then(|sources| serde_json::from_value(sources.clone()).ok())
        .unwrap_or_default()
}

async fn bot_sources(state: &AppState, bot_id: &str) -> Result<Vec<SessionSource>, AppError> {
    let binding_config = sqlx::query!("SELECT binding_config FROM bots WHERE bot_id = $1", bot_id,)
        .fetch_optional(&state.db)
        .await?
        .and_then(|row| row.binding_config);
    Ok(advertised_sources(binding_config.as_ref()))
}

/// Parse a pasted reference that must name a live (loadable) session.
fn live_reference(raw: &str, hint: Option<SessionSource>) -> Result<SessionRef, AppError> {
    let reference = parse_session_ref(raw, hint)
        .map_err(|error: SessionRefError| AppError::BadRequest(error.to_string()))?;
    if reference.mode == AttachMode::Import {
        return Err(AppError::BadRequest(
            "importing a transcript from this app is not supported yet".into(),
        ));
    }
    Ok(reference)
}

/// Ask `bot_id`'s connector to find `reference` in its Agent's session list.
async fn resolve_on_bot(
    state: &AppState,
    bot_id: Uuid,
    reference: &SessionRef,
) -> Result<Value, AppError> {
    crate::api::workspace::workspace_call(
        state,
        bot_id,
        "session_resolve",
        "",
        None,
        json!({ "session_ref": reference }),
        None,
        &[],
    )
    .await
}

// ── POST /api/v1/channels/:channel_id/sessions/resolve ─────────────────────────

/// Steps 1–4: parse the reference, pick the channel's online bots that the
/// caller owns and whose Agent can load that app's sessions (one active host
/// each), and ask each connector to find the session. Read-only: returns
/// metadata (cwd, title, last activity), never transcript content.
pub async fn resolve_session(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Json(req): Json<ResolveSessionRequest>,
) -> Result<Json<Value>, AppError> {
    ensure_channel_member(&state, channel_id, &claims).await?;

    let hint = match req.bot_id {
        Some(bot_id) => bot_sources(&state, &bot_id.to_string())
            .await?
            .into_iter()
            .next(),
        None => None,
    };
    let reference = live_reference(&req.reference, hint)?;

    let rows = sqlx::query!("SELECT b.bot_id, b.username, b.display_name, uh.device_name AS \"device_name?\", uh.host_id AS \"host_id?\"
             FROM channel_memberships m
             JOIN bots b ON b.bot_id = m.member_id
             LEFT JOIN bot_host_bindings bhb
                    ON bhb.bot_id = b.bot_id
                   AND bhb.status = 'active'
                   AND bhb.revoked_at IS NULL
             LEFT JOIN hosts uh
                    ON uh.host_id = bhb.host_id
                   AND uh.status = 'active'
                   AND uh.revoked_at IS NULL
             WHERE m.channel_id = $1 AND m.member_type = 'bot'
             ORDER BY b.username", channel_id.to_string())
    .fetch_all(&state.db)
    .await
    .map_err(AppError::Db)?;

    let mut checked = 0usize;
    let mut matches = Vec::new();
    for row in rows {
        let (bot_id, username, display_name, device_name, host_id) = (
            row.bot_id,
            row.username,
            row.display_name,
            row.device_name,
            row.host_id,
        );
        let Ok(parsed) = Uuid::parse_str(&bot_id) else {
            continue;
        };
        if req.bot_id.is_some_and(|wanted| wanted != parsed) {
            continue;
        }
        // Attaching exposes everything the owner did in a terminal on that
        // machine, so only the bot's owner (or an admin) may look sessions up.
        if crate::api::bots::ensure_bot_owner_or_admin(&state, &claims, &bot_id)
            .await
            .is_err()
            || !state.bot_locator.is_online(parsed).await
            || !bot_sources(&state, &bot_id)
                .await?
                .contains(&reference.source)
        {
            continue;
        }
        checked += 1;
        match resolve_on_bot(&state, parsed, &reference).await {
            Ok(session) => matches.push(json!({
                "bot_id": bot_id,
                "username": username,
                "display_name": display_name,
                "host_id": host_id,
                "device_name": device_name,
                "session": session,
            })),
            Err(error) => {
                tracing::debug!(%bot_id, %error, "session_resolve found no match on this bot");
            }
        }
    }

    if checked == 0 {
        return Err(AppError::BadRequest(
            "none of your online bots in this channel can attach sessions from this app".into(),
        ));
    }
    if matches.is_empty() {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({
        "ref": reference,
        "created_at_ms": reference.created_at_ms(),
        "checked": checked,
        "matches": matches,
    })))
}

#[derive(Deserialize)]
pub struct AttachSessionRequest {
    /// The pasted reference, e.g. `codex://threads/<uuid>`.
    #[serde(rename = "ref")]
    pub reference: String,
}

// ── POST /api/v1/channels/:channel_id/bots/:bot_id/sessions/attach ─────────────

/// Step 5: re-resolve the reference on this bot (never trusting a client cwd),
/// create an "other" session, and have the connector bind and `session/load`
/// the Agent's existing session. Waits for the connector's ack; on any failure
/// the new session is closed, so an unattached session can never silently
/// start a fresh Agent context on its first message.
pub async fn attach_session(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, bot_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<AttachSessionRequest>,
) -> Result<Json<Value>, AppError> {
    ensure_channel_member(&state, channel_id, &claims).await?;
    two_factor::ensure_2fa_for_remote_agent_access(
        &state.db,
        &claims.sub,
        state.config.require_2fa_for_remote_agent_access,
    )
    .await?;
    // Owner-only, like the resolve candidates: the session holds whatever the
    // owner did on that machine.
    crate::api::bots::ensure_bot_owner_or_admin(&state, &claims, &bot_id.to_string()).await?;

    let sources = bot_sources(&state, &bot_id.to_string()).await?;
    let reference = live_reference(&req.reference, sources.first().copied())?;
    if !sources.contains(&reference.source) {
        return Err(AppError::BadRequest(
            "this bot's agent cannot attach sessions from that app".into(),
        ));
    }
    let found = resolve_on_bot(&state, bot_id, &reference).await?;
    if let Some((_, attached_in)) =
        sessions::find_live_session_by_provider_id(&state.db, bot_id, &reference.native_id).await?
    {
        let place = if attached_in.as_deref() == Some(channel_id.to_string().as_str()) {
            "in this channel"
        } else {
            "in another channel"
        };
        return Err(AppError::Conflict(format!(
            "this session is already attached {place}; close that session first"
        )));
    }
    if found.get("cwd_allowed").and_then(Value::as_bool) != Some(true) {
        let reason = found
            .get("cwd_error")
            .and_then(Value::as_str)
            .unwrap_or("the session's folder is not allowed on this host");
        return Err(AppError::BadRequest(format!(
            "cannot attach this session: {reason}"
        )));
    }
    let cwd = found
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let additional_dirs: Vec<String> = found
        .get("additional_directories")
        .and_then(Value::as_array)
        .map(|dirs| {
            dirs.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let provider_account_id =
        crate::domain::messages::resolve_provider_account_id_for_bot(&state.db, bot_id)
            .await
            .unwrap_or_else(|_| bot_id.to_string());
    let handle = sessions::create_channel_session(
        &state.db,
        bot_id,
        &provider_account_id,
        &channel_id.to_string(),
        Some(&cwd),
        &additional_dirs,
    )
    .await?;
    let control_session = proto::RuntimeSessionControlSession {
        id: handle.session_id.to_string(),
        provider_session_key: handle.provider_session_key.clone(),
        primary_scope_type: Some(sessions::SessionScopeType::Channel.as_str().to_owned()),
        primary_scope_id: Some(channel_id.to_string()),
        task_scope_id: None,
        cwd: Some(cwd.clone()),
        additional_dirs: additional_dirs.clone(),
        session_config: None,
        provider_session_id: Some(reference.native_id.clone()),
        extra: Default::default(),
    };

    let request_id = Uuid::new_v4().to_string();
    let ack_rx = state.session_control_acks.register(request_id.clone());
    let frame = runtime_session_control_frame(&request_id, "attach", control_session.clone(), None);
    let ack = if state.bot_locator.dispatch_task(bot_id, frame).await {
        tokio::time::timeout(ATTACH_ACK_TIMEOUT, ack_rx)
            .await
            .ok()
            .and_then(Result::ok)
    } else {
        None
    };
    state.session_control_acks.cancel(&request_id);

    if ack
        .as_ref()
        .and_then(|ack| ack.get("ok"))
        .and_then(Value::as_bool)
        != Some(true)
    {
        if ack.is_none() {
            // A late success would still bind the connector's key; terminate
            // queues behind the attach on the connector's control loop.
            let terminate = runtime_session_control_frame(
                &Uuid::new_v4().to_string(),
                "terminate",
                control_session,
                Some("attach timed out"),
            );
            state.bot_locator.dispatch_task(bot_id, terminate).await;
        }
        sessions::close_channel_session(
            &state.db,
            bot_id,
            &channel_id.to_string(),
            handle.session_id,
        )
        .await?;
        let reason = ack
            .as_ref()
            .and_then(|ack| ack.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("the connector did not confirm the attach in time");
        return Err(AppError::BadRequest(format!(
            "could not attach the session: {reason}"
        )));
    }

    let is_primary = sessions::resolve_primary_session(&state.db, bot_id, &channel_id.to_string())
        .await?
        .is_some_and(|(id, _)| id == handle.session_id);
    Ok(Json(json!({
        "session_id": handle.session_id.to_string(),
        "provider_session_key": handle.provider_session_key,
        "provider_session_id": reference.native_id,
        "role": sessions::SessionRole::from_primary(is_primary),
        "is_primary": is_primary,
        "cwd": cwd,
        "additional_dirs": additional_dirs,
        "title": found.get("title").cloned().unwrap_or(Value::Null),
    })))
}

/// Upper bound accepted for an imported transcript; the connector already
/// trims to 4 MiB, this guards against a misbehaving one.
const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_HISTORY_ENTRIES: usize = 2000;

async fn persist_history_entries(
    db: &PgPool,
    channel_id: &str,
    session_id: Uuid,
    bot_id: Uuid,
    provider_session_id: &str,
    entries: &[proto::SessionHistoryEntry],
) -> Result<Vec<Value>, AppError> {
    let channel_uuid = Uuid::parse_str(channel_id)
        .map_err(|_| AppError::BadRequest("invalid channel_id".into()))?;
    let session_id_text = session_id.to_string();
    let bot_id_text = bot_id.to_string();
    let mut tx = db.begin().await?;
    let mut published = Vec::new();
    let inserted = sqlx::query!(
        "INSERT INTO imported_session_histories
         (session_id, channel_id, bot_id, provider_session_id)
         VALUES ($1, $2, $3, $4) ON CONFLICT (session_id) DO NOTHING",
        &session_id_text,
        channel_id,
        &bot_id_text,
        provider_session_id,
    )
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() != 0 {
        let imported_at = chrono::Utc::now();
        for (index, entry) in entries.iter().enumerate() {
            if entry.content.trim().is_empty() {
                continue;
            }
            let seq = channel_seq::allocate(&mut tx, channel_uuid).await?;
            let created_at = imported_at + chrono::Duration::microseconds(index as i64);
            let source = json!({ "imported_session": {
                "session_id": session_id.to_string(),
                "provider_session_id": provider_session_id,
                "role": entry.role,
                "message_id": entry.message_id,
            }});
            let msg_id = Uuid::new_v4().to_string();
            sqlx::query!(
                "INSERT INTO messages
                 (msg_id, channel_id, sender_type, sender_id, content, msg_type,
                  is_partial, is_deleted, created_at, channel_seq, content_data)
                 VALUES ($1, $2, 'external', $3, $4, 'imported', FALSE, FALSE, $5, $6, $7)",
                &msg_id,
                channel_id,
                &bot_id_text,
                &entry.content,
                created_at,
                seq,
                &source,
            )
            .execute(&mut *tx)
            .await?;
            published.push(json!({
                "msg_id": msg_id, "channel_id": channel_id,
                "channel_seq": seq, "sender_type": "external", "sender_id": bot_id.to_string(),
                "content": entry.content, "msg_type": "imported", "content_data": source,
                "created_at": created_at, "is_partial": false, "is_deleted": false,
            }));
        }
    }
    tx.commit().await?;
    Ok(published)
}

/// Store the transcript a connector captured while attaching (`session_history`
/// data frame) as a channel file delivered by the bot. Only for a live session
/// of this bot bound to the named channel; the write itself goes through the
/// same channel-write authorization as the agent's own file delivery.
pub(crate) async fn store_session_history(
    state: &AppState,
    bot_id: Uuid,
    frame: &Value,
) -> Result<Value, AppError> {
    let proto::DataOutbound::SessionHistory {
        session_id,
        channel_id,
        provider_session_key,
        provider_session_id,
        filename,
        markdown,
        entries,
        ..
    } = serde_json::from_value(frame.clone())
        .map_err(|error| AppError::BadRequest(format!("invalid session_history: {error}")))?
    else {
        return Err(AppError::BadRequest("not a session_history frame".into()));
    };
    if markdown.len() > MAX_HISTORY_BYTES {
        return Err(AppError::PayloadTooLarge(
            "session history too large".into(),
        ));
    }
    if entries.len() > MAX_HISTORY_ENTRIES
        || entries
            .iter()
            .map(|entry| entry.content.len())
            .sum::<usize>()
            > MAX_HISTORY_BYTES
        || entries
            .iter()
            .any(|entry| !matches!(entry.role.as_str(), "user" | "agent"))
    {
        return Err(AppError::BadRequest(
            "invalid session history entries".into(),
        ));
    }
    let session_id: Uuid = session_id
        .parse()
        .map_err(|_| AppError::BadRequest("invalid session_id".into()))?;
    let (owner, key) =
        sessions::resolve_channel_session(&state.db, &channel_id, session_id).await?;
    if owner != bot_id || key != provider_session_key {
        return Err(AppError::Forbidden(
            "session history does not belong to this bot's session".into(),
        ));
    }
    let principal = crate::resource::Principal {
        principal_type: crate::resource::PrincipalType::Bot,
        principal_id: bot_id,
        on_behalf_of: None,
        task: None,
    };
    let channel_uuid = Uuid::parse_str(&channel_id)
        .map_err(|_| AppError::BadRequest("invalid channel_id".into()))?;
    crate::resource::authorize_channel_write(&state.db, &principal, channel_uuid)
        .await
        .map_err(|(code, message)| AppError::Forbidden(format!("{code}: {message}")))?;
    if !entries.is_empty() {
        let published = persist_history_entries(
            &state.db,
            &channel_id,
            session_id,
            bot_id,
            &provider_session_id,
            &entries,
        )
        .await?;
        for message in published {
            state
                .fanout
                .broadcast_channel(
                    channel_uuid,
                    WireFrame::channel(channel_uuid, "message", message),
                )
                .await;
        }
    }
    use base64::Engine as _;
    let params = json!({
        "channel_id": channel_id,
        "filename": filename,
        "content_type": "text/markdown",
        "data_b64": base64::engine::general_purpose::STANDARD.encode(markdown.as_bytes()),
    });
    crate::resource::artifacts::handle_deliver(&state.db, &principal, &params)
        .await
        .map_err(|(code, message)| AppError::BadRequest(format!("{code}: {message}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test]
    async fn history_import_commits_once_with_channel_sequence(db: PgPool) {
        let workspace = Uuid::new_v4();
        let channel = Uuid::new_v4();
        let bot = Uuid::new_v4();
        let session = Uuid::new_v4();
        let workspace_id = workspace.to_string();
        let channel_id = channel.to_string();
        sqlx::query!(
            "INSERT INTO workspaces (workspace_id, name) VALUES ($1, 'test')",
            workspace_id
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO channels (channel_id, workspace_id, name) VALUES ($1, $2, 'test')",
            channel_id,
            workspace_id,
        )
        .execute(&db)
        .await
        .unwrap();
        let entries = vec![
            proto::SessionHistoryEntry {
                role: "user".into(),
                content: "question".into(),
                message_id: Some("one".into()),
            },
            proto::SessionHistoryEntry {
                role: "agent".into(),
                content: "answer".into(),
                message_id: Some("two".into()),
            },
        ];
        let first = persist_history_entries(&db, &channel_id, session, bot, "native-1", &entries)
            .await
            .unwrap();
        let replay = persist_history_entries(&db, &channel_id, session, bot, "native-1", &entries)
            .await
            .unwrap();
        assert_eq!(first.len(), 2);
        assert!(replay.is_empty());
        let rows = sqlx::query!(
            "SELECT sender_type, msg_type, channel_seq FROM messages WHERE channel_id=$1 ORDER BY channel_seq",
            channel_id,
        ).fetch_all(&db).await.unwrap();
        let rows: Vec<(String, String, Option<i64>)> = rows
            .into_iter()
            .map(|row| (row.sender_type, row.msg_type, row.channel_seq))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("external".into(), "imported".into(), Some(1)),
                ("external".into(), "imported".into(), Some(2)),
            ]
        );
    }

    #[test]
    fn session_history_fixture_parses_as_the_stored_frame() {
        let path = crate::gateway::bridge_frames::fixture::fixtures_root()
            .join("data/to_gateway/session_history.json");
        let frame: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let proto::DataOutbound::SessionHistory {
            filename, markdown, ..
        } = serde_json::from_value(frame).unwrap()
        else {
            panic!("expected session_history");
        };
        assert_eq!(filename, "session-history-01a1422e.md");
        assert!(markdown.starts_with("# Imported session history"));
    }

    #[test]
    fn advertised_sources_reads_the_ready_capability() {
        let config = json!({"connector_control": {"capabilities": {
            "session_attach": {"sources": ["codex", "claude_code"]}
        }}});
        assert_eq!(
            advertised_sources(Some(&config)),
            vec![SessionSource::Codex, SessionSource::ClaudeCode]
        );
        // Older connectors advertise nothing: never a candidate.
        assert!(advertised_sources(Some(&json!({}))).is_empty());
        assert!(advertised_sources(None).is_empty());
    }
}
