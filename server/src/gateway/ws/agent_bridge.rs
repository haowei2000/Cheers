#[derive(Debug)]
struct ElicitationRow {
    msg_id: String,
    channel_id: String,
    channel_seq: Option<i64>,
    content: String,
    content_data: Option<serde_json::Value>,
}
/// Agent Bridge WebSocket 处理器。
///
/// 两个端点：
///   /ws/agent-bridge/control  —— 生命周期、task 派发
///   /ws/agent-bridge/data     —— delta/done/workspace_res 等数据帧
use crate::domain::bot_execution::turns::{self, Activity};
use axum::{
    extract::{
        ws::{Message, WebSocket},
        State, WebSocketUpgrade,
    },
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
};
use serde_json::{json, Value};

use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    domain::{
        acp_capability,
        bot_execution::{host_bindings, hosts},
        channel_seq, sessions,
    },
    errors::AppError,
    gateway::{
        realtime::frame::WireFrame,
        stream::{
            handle_delta, handle_done, handle_send, handle_session_update, DeltaCapabilityUse,
            DeltaRefund,
        },
        task_results::{self, TerminalError, TerminalOutcome},
    },
    infra::crypto::hash_host_credential,
    infra::db::models::MESSAGE_SCHEMA_VERSION,
};
use sqlx::PgPool;

// ── 关闭码（与 WIRE_PROTOCOL 对齐；共享常量在 cheers-bridge-protocol）─────────
use cheers_bridge_protocol as proto;
use cheers_bridge_protocol::{
    WS_CLOSE_AUTH_FAIL as CLOSE_AUTH_FAIL, WS_CLOSE_BOT_UNAVAILABLE as CLOSE_BOT_UNAVAILABLE,
    WS_CLOSE_SUPERSEDED as CLOSE_SUPERSEDED, WS_CLOSE_UNSUPPORTED_PROTOCOL as CLOSE_PROTOCOL_ERROR,
};
/// Heartbeat idle close (WIRE_PROTOCOL §10.1): a connector whose process died
/// without a clean TCP FIN would otherwise stay "online" until the OS notices.
/// Gateway-local (connectors treat it as retryable), so not in the shared crate.
const CLOSE_IDLE_TIMEOUT: u16 = 4409;
/// A connector that keeps sending unparseable frames is buggy/hostile — close it
/// with a protocol-error code after this many CONSECUTIVE malformed frames so it
/// can't spin the read loop / hammer logs. A good frame resets the counter.
const MAX_MALFORMED_FRAMES: u32 = 20;
use crate::gateway::bridge_frames::{
    self, bridge_error, delta_capability_error, file_upload_ack_err, file_upload_ack_ok,
    send_ack_err, send_ack_ok, terminal_ack_err, terminal_ack_ok, BRIDGE_PROTOCOL_VERSION,
};

/// Gateway-side liveness: probe with a WS ping every PROBE_INTERVAL (the peer's
/// WS stack auto-pongs, so this needs no connector cooperation), reap after
/// IDLE_TIMEOUT with no inbound traffic (= 3 missed probes; the connector's own
/// 25s app-level heartbeat also resets the timer).
const IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);
const PROBE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

/// bot 连接的元信息（从 DB 查出来后到处用）。
#[derive(Debug, Clone)]
struct BotInfo {
    bot_id: Uuid,
    host_id: Uuid,
    binding_id: Uuid,
    credential_hash: String,
    provider_account_id: String,
    username: String,
    display_name: Option<String>,
    require_capability: bool,
    /// 可选的 ACP 安全配置快照（目前仅回显，不强制加解密）。
    acp_security: Option<Value>,
    /// connector 控制配置快照（来自 binding_config.connector_control）。
    connector_config: Option<Value>,
    owner_id: Option<String>,
}

fn cleanup_control_connection(state: &AppState, bot_id: Uuid, connection_id: Uuid) {
    state
        .bot_registry
        .unbind_if_connection(bot_id, connection_id);
    // Kick also uses the supersede signal. Always schedule against this control
    // identity; a genuine reconnect changes the generation and cancels recovery.
    crate::gateway::reclaimer::spawn_disconnect_sweep(
        state.db.clone(),
        state.stream_registry.clone(),
        state.fanout.clone(),
        state.bot_locator.clone(),
        bot_id,
        connection_id,
    );
}

// ── Control WS ────────────────────────────────────────────────────────────────

#[derive(serde::Deserialize)]
pub struct BridgeTarget {
    binding_id: Option<String>,
}

/// GET /ws/agent-bridge/control
pub async fn control_handler(
    ws: WebSocketUpgrade,
    axum::extract::Query(target): axum::extract::Query<BridgeTarget>,
    headers: HeaderMap,
    connect_info: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    State(state): State<AppState>,
) -> Response {
    let client = connect_key(&headers, connect_info, &state);
    if let Some(retry_after_secs) = connect_limiter().retry_after(&client) {
        return AppError::TooManyRequests { retry_after_secs }.into_response();
    }
    let header_token = bearer_token(&headers);
    ws.on_upgrade(move |socket| handle_control(socket, state, header_token, target, client))
}

async fn handle_control(
    mut socket: WebSocket,
    state: AppState,
    header_token: Option<String>,
    target: BridgeTarget,
    client: String,
) {
    // ── 1. 鉴权：优先 Authorization: Bearer，缺省时等待首帧 auth ─────────────
    let bot = match auth_bot(
        &mut socket,
        &state,
        header_token,
        target.binding_id.as_deref(),
    )
    .await
    {
        Some(b) => {
            connect_limiter().reset(&client);
            b
        }
        None => {
            connect_limiter().record_failure(&client);
            return;
        }
    };

    // ── 2. 注册 control 连接（supersede 旧连接）────────────────────────────
    let connection_id = Uuid::new_v4();
    let (task_tx, mut task_rx) = mpsc::channel::<Value>(64);

    // A replacement control connection supersedes the old runtime.
    let mut supersede_rx =
        state
            .bot_registry
            .bind_control(bot.bot_id, bot.host_id, connection_id, task_tx);
    if !still_authorized(&state, &bot).await {
        cleanup_control_connection(&state, bot.bot_id, connection_id);
        close(&mut socket, CLOSE_AUTH_FAIL, "host authorization changed").await;
        return;
    }

    // ── 3. 发 hello 帧（membership snapshot）─────────────────────────────
    let memberships = load_memberships(&state.db, bot.bot_id).await;
    let hello = bridge_frames::control_hello_frame(
        bot.bot_id,
        bot.host_id,
        bot.binding_id,
        &bot.username,
        bot.display_name.as_deref(),
        connection_id,
        Value::Array(memberships),
        bot.connector_config.as_ref(),
        server_capabilities(&state),
        &state.config.mcp_resource_url(),
        bot.acp_security.as_ref(),
    );
    if ws_send(&mut socket, &hello).await.is_err() {
        cleanup_control_connection(&state, bot.bot_id, connection_id);
        crate::gateway::presence::broadcast_bot_presence(&state, bot.bot_id).await;
        return;
    }

    // Connect-sync the persisted L1 posture mode (Axis A): a reconnecting connector
    // boots from its TOML default, so re-push any owner override made while it was
    // offline. The connector re-clamps via L0 (both gates) — we only transport it.
    if let Some(mode) = bot
        .connector_config
        .as_ref()
        .and_then(|c| c.get("agentNativePermissionMode"))
        .and_then(Value::as_str)
    {
        let cfg =
            bridge_frames::config_update_frame(cheers_bridge_protocol::ConnectorControlSettings {
                agent_native_permission_mode: Some(mode.to_string()),
                ..Default::default()
            });
        let _ = ws_send(&mut socket, &cfg).await;
    }

    // Connect-sync the owner's desired ACP config options too (same rationale as
    // posture): a reconnecting connector boots from its TOML default, so re-push
    // any overrides. The connector re-clamps via L0 allowed_config_options.
    if let Some(opts) = bot
        .connector_config
        .as_ref()
        .and_then(|c| c.get("configOptions"))
        .filter(|v| v.as_object().is_some_and(|m| !m.is_empty()))
    {
        let cfg =
            bridge_frames::config_update_frame(cheers_bridge_protocol::ConnectorControlSettings {
                config_options: Some(opts.clone()),
                ..Default::default()
            });
        let _ = ws_send(&mut socket, &cfg).await;
    }

    tracing::info!(bot_id = %bot.bot_id, host_id = %bot.host_id, "control connected");
    crate::domain::bot_events::record_bg(
        &state.db,
        bot.bot_id,
        "control",
        crate::domain::bot_events::EVENT_CONNECTED,
        None,
        connection_id,
    );

    // bot 在线状态可能刚翻转（is_online = control + data 均在线）→ 向其频道广播 presence。
    crate::gateway::presence::broadcast_bot_presence(&state, bot.bot_id).await;

    // ── 4. 双向读写循环 ───────────────────────────────────────────────────
    let mut malformed: u32 = 0;
    // connect already stamped last_seen_at; the next write is a full interval out.
    let mut last_seen_written = std::time::Instant::now();
    let idle = tokio::time::sleep(IDLE_TIMEOUT);
    tokio::pin!(idle);
    let mut probe = tokio::time::interval(PROBE_INTERVAL);
    probe.tick().await; // first tick fires immediately — skip it.
    let reason = loop {
        tokio::select! {
            // 收 bot 发来的控制帧（任何入站流量都重置 idle 计时器）
            msg = socket.recv() => {
                idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<Value>(&text) {
                            Ok(frame) => {
                                malformed = 0;
                                if last_seen_written.elapsed() >= LAST_SEEN_WRITE_INTERVAL {
                                    last_seen_written = std::time::Instant::now();
                                    touch_host(&state, &bot).await;
                                }
                                handle_control_frame(&frame, &state, &bot, connection_id, &mut socket).await;
                            }
                            Err(e) => {
                                malformed += 1;
                                tracing::warn!(bot_id = %bot.bot_id, malformed, error = %e, "malformed control frame (ignored)");
                                if malformed >= MAX_MALFORMED_FRAMES {
                                    close(&mut socket, CLOSE_PROTOCOL_ERROR, "too many malformed frames").await;
                                    break "protocol_error";
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(d))) => { let _ = socket.send(Message::Pong(d)).await; }
                    Some(Ok(Message::Close(_))) | None => break "closed",
                    _ => {}
                }
            }

            // 收 dispatcher 发来的 task 帧，转发给 bot
            task = task_rx.recv() => {
                match task {
                    Some(t) => {
                        if ws_send(&mut socket, &t).await.is_err() { break "write_failed"; }
                    }
                    None => break "unbound",
                }
            }

            // 被新连接 supersede（仅当有人显式发送信号，非 channel 关闭）
            result = &mut supersede_rx => {
                if result.is_ok() {
                    close(&mut socket, CLOSE_SUPERSEDED, "superseded by new connection").await;
                    break "superseded";
                }
                break "closed";
            }

            // 心跳兜底：连 IDLE_TIMEOUT 没有任何入站帧（含 WS pong）→ 回收连接。
            _ = &mut idle => {
                close(&mut socket, CLOSE_IDLE_TIMEOUT, "heartbeat idle timeout").await;
                break "idle_timeout";
            }
            _ = probe.tick() => {
                if socket.send(Message::Ping(Vec::new())).await.is_err() { break "closed"; }
            }
        }
    };

    let superseded = reason == "superseded";
    cleanup_control_connection(&state, bot.bot_id, connection_id);
    record_disconnect(&state, bot.host_id).await;
    tracing::info!(bot_id = %bot.bot_id, host_id = %bot.host_id, reason, "control disconnected");
    crate::domain::bot_events::record_bg(
        &state.db,
        bot.bot_id,
        "control",
        crate::domain::bot_events::EVENT_DISCONNECTED,
        Some(reason),
        connection_id,
    );

    // 被 supersede 时新连接已写入 session，不能 unbind（会删掉新 session）
    if !superseded {
        crate::gateway::presence::broadcast_bot_presence(&state, bot.bot_id).await;
    }
}

// A revoke can commit between authentication and registration. Recheck
// before hello so the new connection cannot miss the registry kick.
async fn still_authorized(state: &AppState, bot: &BotInfo) -> bool {
    matches!(host_bindings::authenticate(
        &state.db, &bot.credential_hash, Some(&bot.host_id.to_string()), Some(&bot.binding_id.to_string())
    ).await, Ok(Some(row)) if row.bot_id == bot.bot_id.to_string())
}

async fn record_disconnect(state: &AppState, host_id: Uuid) {
    if !state.bot_locator.connected_hosts().contains(&host_id) {
        let _ = hosts::record_disconnect(&state.db, host_id).await;
    }
}

/// How stale `last_seen_at` may get while a connector is healthy.
///
/// It used to be written on every inbound control frame. That is bounded by the
/// connector's 25s heartbeat in normal operation, but it made a DB write part of
/// frame handling — a per-bot periodic write to a row the host lists
/// read, scaling with the fleet for no added precision. The column answers "when
/// did we last hear from this device", which a minute's resolution covers; a
/// connection that goes quiet is caught by the 90s idle reaper, not by this.
const LAST_SEEN_WRITE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);

async fn touch_host(state: &AppState, bot: &BotInfo) {
    let _ = hosts::touch(&state.db, bot.host_id).await;
}

async fn handle_control_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    connection_id: Uuid,
    socket: &mut WebSocket,
) {
    let bot_id = bot.bot_id;
    // Typed parse — the shared enum is the single schema both ends compile
    // against, so a field rename can no longer silently read as None (the
    // plugin_version bug class). Handlers that persist or tolerate legacy
    // shapes still receive the raw `frame` for their payload.
    let parsed: proto::ControlOutbound = match serde_json::from_value(frame.clone()) {
        Ok(parsed) => parsed,
        Err(err) => {
            tracing::warn!(
                bot_id = %bot_id,
                frame_type = frame.get("type").and_then(|v| v.as_str()).unwrap_or(""),
                %err,
                "control frame failed typed parse"
            );
            return;
        }
    };
    match parsed {
        proto::ControlOutbound::Ping => {} // pong 由 WS 层处理
        proto::ControlOutbound::TaskAccept {
            task_id,
            placeholder_msg_id,
            channel_id,
            execution_id,
            ..
        } => {
            use crate::gateway::task_acceptance::{self, Decision};
            let decision = if state.bot_locator.control_generation(bot_id).await
                != Some(connection_id)
                || !state.bot_locator.supports_task_acceptance(bot_id).await
            {
                Decision {
                    status: proto::TaskAcceptanceStatus::Rejected,
                    error: Some(
                        "task acceptance was not negotiated on this control connection".into(),
                    ),
                }
            } else if let (Ok(task), Ok(placeholder), Ok(channel), Ok(execution)) = (
                task_id.parse::<Uuid>(),
                placeholder_msg_id.parse::<Uuid>(),
                channel_id.parse::<Uuid>(),
                execution_id.parse::<Uuid>(),
            ) {
                match task_acceptance::claim(
                    &state.db,
                    bot_id,
                    task_acceptance::ControlConnection {
                        id: connection_id,
                        host_id: Some(bot.host_id),
                    },
                    task,
                    placeholder,
                    channel,
                    execution,
                )
                .await
                {
                    Ok(decision) => decision,
                    Err(error) => {
                        tracing::warn!(%bot_id, %task_id, %error, "task execution grant failed to commit");
                        Decision {
                            status: proto::TaskAcceptanceStatus::Rejected,
                            error: Some("task execution grant could not be persisted".into()),
                        }
                    }
                }
            } else {
                Decision {
                    status: proto::TaskAcceptanceStatus::Rejected,
                    error: Some("invalid task acceptance identity".into()),
                }
            };
            let response = bridge_frames::frame_value(&proto::ControlInbound::TaskAcceptance {
                v: BRIDGE_PROTOCOL_VERSION,
                task_id,
                placeholder_msg_id,
                channel_id,
                execution_id,
                status: decision.status,
                error: decision.error,
            });
            let _ = ws_send(socket, &response).await;
        }
        proto::ControlOutbound::Ready {
            connector_version,
            plugin_version,
            runtime,
            connector_capabilities,
            ..
        } => {
            // The Rust connector reports `connector_version`; the retired TS
            // connector used `plugin_version` — both are first-class fields on
            // the shared Ready variant (pinned by fixtures/compat/).
            let connector_version = connector_version.or(plugin_version);
            tracing::info!(bot_id = %bot_id, version = ?connector_version, "bot ready");
            // Persist the connector's advertised capabilities (e.g. whether the
            // downstream agent accepts audio/image prompts) so the platform can
            // consult them offline — the composer warns before sending voice to
            // a bot that can't hear it, and the dispatcher skips inlining bytes
            // the agent would only discard. Refreshed on every (re)connect, so
            // a connector upgrade updates them automatically. The version rides
            // along so bot status can report update availability while offline.
            let caps = connector_capabilities;
            let mcp_delivery = caps
                .as_ref()
                .and_then(|caps| caps.get("mcp_delivery"))
                .and_then(|value| {
                    serde_json::from_value::<proto::McpDeliveryReport>(value.clone()).ok()
                });
            state.mcp_delivery.record_ready(
                bot.binding_id,
                mcp_delivery.as_ref(),
                crate::gateway::mcp_delivery::agent_key(
                    runtime.as_ref().and_then(|runtime| runtime.name.as_deref()),
                    runtime
                        .as_ref()
                        .and_then(|runtime| runtime.version.as_deref()),
                ),
            );
            state.bot_registry.set_task_acceptance(
                bot_id,
                connection_id,
                caps.as_ref().is_some_and(|caps| {
                    caps.get("task_acceptance").and_then(Value::as_bool) == Some(true)
                        && caps.get("terminal_replay").and_then(Value::as_bool) == Some(true)
                }),
            );
            if caps.is_some() || connector_version.is_some() {
                let caps_str = serde_json::to_string(&caps.unwrap_or(Value::Null))
                    .unwrap_or_else(|_| "null".into());
                let result = sqlx::query!(
                    "UPDATE bots
                     SET binding_config = COALESCE(binding_config, '{}'::jsonb)
                         || jsonb_build_object(
                             'connector_control',
                             COALESCE(binding_config->'connector_control', '{}'::jsonb)
                             || CASE WHEN $2::text::jsonb IS NOT NULL AND $2::text::jsonb <> 'null'::jsonb
                                     THEN jsonb_build_object(
                                         'capabilities', $2::text::jsonb,
                                         'capabilities_updated_at', to_jsonb(NOW())
                                     )
                                     ELSE '{}'::jsonb END
                             || CASE WHEN $3::text IS NOT NULL
                                     THEN jsonb_build_object('connector_version', $3::text)
                                     ELSE '{}'::jsonb END
                     )
                     WHERE bot_id = $1",
                    bot_id.to_string(),
                    &caps_str,
                    connector_version.as_deref(),
                )
                .execute(&state.db)
                .await;
                if let Err(e) = result {
                    tracing::warn!(bot_id = %bot_id, err = %e, "capabilities persist failed");
                }
                let host_result = sqlx::query!(
                    "UPDATE hosts
                     SET connector_version = COALESCE($2, connector_version),
                         capabilities = CASE WHEN $3::text::jsonb = 'null'::jsonb
                                             THEN capabilities ELSE $3::text::jsonb END,
                         last_seen_at = NOW(), updated_at = NOW()
                     WHERE host_id = $1 AND revoked_at IS NULL",
                    bot.host_id.to_string(),
                    connector_version.as_deref(),
                    &caps_str
                )
                .execute(&state.db)
                .await;
                if let Err(e) = host_result {
                    tracing::warn!(host_id = %bot.host_id, err = %e, "host capabilities persist failed");
                }
            }
        }
        proto::ControlOutbound::RuntimeSessionControlAck { .. } => {
            // The handler keeps the raw frame: it tolerates the legacy shape
            // where session fields live at the top level instead of `session{}`.
            match handle_runtime_session_control_ack(frame, state, bot).await {
                Ok(session_id) => {
                    tracing::info!(
                        bot_id = %bot_id,
                        session_id = %session_id,
                        "runtime session control ack applied"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        bot_id = %bot_id,
                        err = %e,
                        "runtime session control ack rejected"
                    );
                }
            }
            // Wake a waiting caller only after the session row reflects the ack.
            if let Some(request_id) = frame.get("request_id").and_then(Value::as_str) {
                state
                    .session_control_acks
                    .resolve(request_id, frame.clone());
            }
        }
        proto::ControlOutbound::ConfigOptions { options, v } => {
            // Advertised-options snapshot (configOptions / modes / models /
            // availableCommands / currentModeId / currentModelId). PATCH-merge:
            // each report carries only the fields its source event had (e.g. an
            // available_commands_update has no configOptions), so incoming
            // fields overlay the stored snapshot instead of replacing it —
            // otherwise a later commands update would null out the model list.
            let mut incoming = options.as_object().cloned().unwrap_or_default();
            // Defense against older connectors that still send explicit nulls.
            incoming.retain(|_, v| !v.is_null());
            let incoming_str =
                serde_json::to_string(&Value::Object(incoming)).unwrap_or_else(|_| "{}".into());
            let v_str = v.to_string();
            let result = sqlx::query!(
                "UPDATE bots SET binding_config = jsonb_set(
                     jsonb_set(
                         COALESCE(binding_config, '{}'::jsonb),
                         '{connector_control}',
                         COALESCE(binding_config -> 'connector_control', '{}'::jsonb),
                         true),
                     '{connector_control,options}',
                     jsonb_build_object(
                         'v', $2::text::jsonb,
                         'options',
                         COALESCE(binding_config #> '{connector_control,options,options}',
                                  '{}'::jsonb) || $3::text::jsonb),
                     true)
                 WHERE bot_id = $1",
                bot_id.to_string(),
                &v_str,
                &incoming_str,
            )
            .execute(&state.db)
            .await;
            if let Err(e) = result {
                tracing::warn!(bot_id = %bot_id, err = %e, "config options merge failed");
            }
        }
        kind @ (proto::ControlOutbound::ConfigStatus { .. }
        | proto::ControlOutbound::ConfigOptionStatus { .. }) => {
            // connector 上报配置状态，统一写入 binding_config.connector_control.*
            // Raw `frame` is persisted (minus type) so fields beyond the typed
            // schema survive in the stored blob.
            let config_key = match kind {
                proto::ControlOutbound::ConfigStatus { .. } => "last_status",
                _ => "last_option_status",
            };
            let mut payload = frame.clone();
            // 去掉 type 字段，只存业务数据
            if let Some(obj) = payload.as_object_mut() {
                obj.remove("type");
            }
            let payload_str = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
            let result = sqlx::query!(
                "UPDATE bots
                 SET binding_config = COALESCE(binding_config, '{}'::jsonb)
                     || jsonb_build_object(
                         'connector_control',
                         COALESCE(binding_config->'connector_control', '{}'::jsonb)
                         || jsonb_build_object($2::text, $3::text::jsonb)
                 )
                 WHERE bot_id = $1",
                bot_id.to_string(),
                config_key,
                &payload_str,
            )
            .execute(&state.db)
            .await;
            if let Err(e) = result {
                tracing::warn!(bot_id = %bot_id, key = config_key, err = %e, "config persist failed");
            }
        }
        proto::ControlOutbound::Auth { .. } | proto::ControlOutbound::Unknown => {
            tracing::debug!(
                bot_id = %bot_id,
                frame_type = frame.get("type").and_then(|v| v.as_str()).unwrap_or(""),
                "unhandled control frame"
            );
        }
    }
}

async fn handle_runtime_session_control_ack(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
) -> Result<Uuid, crate::errors::AppError> {
    let ok = frame.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        return Err(crate::errors::AppError::BadRequest(
            frame
                .get("error")
                .or_else(|| frame.get("detail"))
                .and_then(Value::as_str)
                .unwrap_or("runtime_session_control failed")
                .to_string(),
        ));
    }

    let session = frame.get("session").unwrap_or(frame);
    let session_id = session
        .get("session_id")
        .or_else(|| session.get("id"))
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse::<Uuid>().ok());
    let provider_session_key = session
        .get("provider_session_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let provider_session_id = session
        .get("provider_session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let status = match session.get("status").or_else(|| frame.get("status")) {
        None | Some(Value::Null) => sessions::RuntimeSessionStatus::Active,
        Some(Value::String(raw)) if raw.trim().is_empty() => sessions::RuntimeSessionStatus::Active,
        Some(value) => {
            let raw = value.as_str().ok_or_else(|| {
                crate::errors::AppError::BadRequest(
                    "runtime session status must be a string".into(),
                )
            })?;
            sessions::RuntimeSessionStatus::try_from(raw.trim()).map_err(|_| {
                crate::errors::AppError::BadRequest(format!(
                    "invalid runtime session status: {raw}"
                ))
            })?
        }
    };
    let metadata = Some(json!({
        "runtime_session_control_ack": {
            "request_id": frame.get("request_id").cloned().unwrap_or(Value::Null),
            "action": frame.get("action").cloned().unwrap_or(Value::Null),
            "status": status,
            "acked_at": chrono::Utc::now().to_rfc3339(),
        }
    }));

    sessions::apply_runtime_session_ack(
        &state.db,
        bot.bot_id,
        &bot.provider_account_id,
        session_id,
        provider_session_key,
        provider_session_id,
        status,
        metadata,
    )
    .await
}

// ── Data WS ───────────────────────────────────────────────────────────────────

/// GET /ws/agent-bridge/data
pub async fn data_handler(
    ws: WebSocketUpgrade,
    axum::extract::Query(target): axum::extract::Query<BridgeTarget>,
    headers: HeaderMap,
    connect_info: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    State(state): State<AppState>,
) -> Response {
    let client = connect_key(&headers, connect_info, &state);
    if let Some(retry_after_secs) = connect_limiter().retry_after(&client) {
        return AppError::TooManyRequests { retry_after_secs }.into_response();
    }
    let header_token = bearer_token(&headers);
    ws.on_upgrade(move |socket| handle_data(socket, state, header_token, target, client))
}

async fn handle_data(
    mut socket: WebSocket,
    state: AppState,
    header_token: Option<String>,
    target: BridgeTarget,
    client: String,
) {
    // ── 1. 鉴权 ──────────────────────────────────────────────────────────
    let bot = match auth_bot(
        &mut socket,
        &state,
        header_token,
        target.binding_id.as_deref(),
    )
    .await
    {
        Some(b) => {
            connect_limiter().reset(&client);
            b
        }
        None => {
            connect_limiter().record_failure(&client);
            return;
        }
    };

    // ── 2. 注册 data 连接 ────────────────────────────────────────────────
    let connection_id = Uuid::new_v4();
    let (res_tx, mut res_rx) = mpsc::channel::<Value>(128);
    // Terminal tasks answer on their own queue. Holding a clone of `res_tx` here
    // would keep `res_rx` open and defeat the registry's unbind/kick close signal.
    let (reply_tx, mut reply_rx) = mpsc::channel::<Value>(32);

    state
        .bot_registry
        .bind_data(bot.bot_id, bot.host_id, connection_id, res_tx);
    if !still_authorized(&state, &bot).await {
        state.bot_registry.unbind_data(bot.bot_id, connection_id);
        close(&mut socket, CLOSE_AUTH_FAIL, "host authorization changed").await;
        return;
    }

    // ── 3. 发 hello 帧 ──────────────────────────────────────────────────
    // last_event_seq: 最后一次事件的 seq（重连重放用，暂返回 0）
    let hello = bridge_frames::data_hello_frame(
        bot.bot_id,
        bot.host_id,
        bot.binding_id,
        connection_id,
        server_capabilities(&state),
        bot.acp_security.as_ref(),
    );
    if ws_send(&mut socket, &hello).await.is_err() {
        state.bot_registry.unbind_data(bot.bot_id, connection_id);
        crate::gateway::presence::broadcast_bot_presence(&state, bot.bot_id).await;
        return;
    }

    tracing::info!(bot_id = %bot.bot_id, "data connected");
    crate::domain::bot_events::record_bg(
        &state.db,
        bot.bot_id,
        "data",
        crate::domain::bot_events::EVENT_CONNECTED,
        None,
        connection_id,
    );

    // data WS 接上后 is_online 可能翻转为在线 → 向其频道广播 presence。
    crate::gateway::presence::broadcast_bot_presence(&state, bot.bot_id).await;

    // ── 4. 双向读写循环 ───────────────────────────────────────────────────
    let mut malformed: u32 = 0;
    let mut terminal_task: Option<tokio::task::JoinHandle<()>> = None;
    let idle = tokio::time::sleep(IDLE_TIMEOUT);
    tokio::pin!(idle);
    let mut probe = tokio::time::interval(PROBE_INTERVAL);
    probe.tick().await; // first tick fires immediately — skip it.
    let reason = loop {
        tokio::select! {
            msg = socket.recv() => {
                idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(frame) = serde_json::from_str::<Value>(&text) {
                            malformed = 0;
                            // Only Delta (the latency-critical stream, fenced per message by
                            // the stream registry) and Ping (no ordering semantics; keeps the
                            // heartbeat answered during a slow finalize) may overtake an
                            // in-flight terminal frame. Every other frame keeps arrival
                            // order, so finalize/channel_seq ordering is unchanged.
                            if !matches!(
                                frame.get("type").and_then(Value::as_str),
                                Some("delta" | "ping")
                            ) {
                                if let Some(task) = terminal_task.take() {
                                    if await_terminal_task(task, &mut socket, &mut reply_rx).await.is_err() {
                                        break "write_failed";
                                    }
                                }
                            }
                            if is_terminal_data_frame(&frame) {
                                // Fence the stream (no Delta may follow message_done) and end
                                // its Delta binding. A limited delegation's unspent uses are
                                // refunded before the terminal's own use check; others refund
                                // in the background off the terminal's path.
                                let refund = release_delta_capability(&frame, &state, &bot, connection_id);
                                // Finalizing runs a PG transaction plus fan-out; doing it
                                // inline stalls this bot's other live streams behind it.
                                terminal_task = Some(tokio::spawn(process_terminal_frame(
                                    frame,
                                    state.clone(),
                                    bot.clone(),
                                    reply_tx.clone(),
                                    refund,
                                )));
                                continue;
                            }
                            if bot.require_capability {
                                if let Err(denial) =
                                    authorize_capability(&frame, &state, &bot, connection_id).await
                                {
                                    if let Some(denial) = denial {
                                        let _ = ws_send(&mut socket, &denial).await;
                                    }
                                    continue;
                                }
                            }
                            handle_data_frame(&frame, &state, &bot, &mut socket).await;
                        } else {
                            malformed += 1;
                            tracing::warn!(bot_id = %bot.bot_id, malformed, "malformed data frame (ignored)");
                            if malformed >= MAX_MALFORMED_FRAMES {
                                close(&mut socket, CLOSE_PROTOCOL_ERROR, "too many malformed frames").await;
                                break "protocol_error";
                            }
                        }
                    }
                    Some(Ok(Message::Ping(d))) => { let _ = socket.send(Message::Pong(d)).await; }
                    Some(Ok(Message::Close(_))) | None => break "closed",
                    _ => {}
                }
            }

            // 终态任务的应答（terminal_ack 等）。
            Some(reply) = reply_rx.recv() => {
                if ws_send(&mut socket, &reply).await.is_err() { break "write_failed"; }
            }

            // Backend 发给 bot 的帧（permission_request、workspace_req 等）
            outbound = res_rx.recv() => {
                match outbound {
                    Some(frame) => {
                        if ws_send(&mut socket, &frame).await.is_err() { break "write_failed"; }
                    }
                    None => break "unbound",
                }
            }

            // 心跳兜底：连 IDLE_TIMEOUT 没有任何入站帧（含 WS pong）→ 回收连接。
            _ = &mut idle => {
                close(&mut socket, CLOSE_IDLE_TIMEOUT, "heartbeat idle timeout").await;
                break "idle_timeout";
            }
            _ = probe.tick() => {
                if socket.send(Message::Ping(Vec::new())).await.is_err() { break "closed"; }
            }
        }
    };

    tracing::info!(bot_id = %bot.bot_id, reason, "data disconnected");
    // Delta bindings never outlive their connection; refund what they prepaid.
    for refund in state
        .stream_registry
        .take_delta_capabilities_on(bot.bot_id, connection_id)
    {
        state.stream_registry.queue_refund(refund);
    }
    crate::domain::bot_events::record_bg(
        &state.db,
        bot.bot_id,
        "data",
        crate::domain::bot_events::EVENT_DISCONNECTED,
        Some(reason),
        connection_id,
    );
    // conn 守护：重连后旧 data socket 的迟到 cleanup 不会打掉新绑定（也就不会
    // 把实际在线的 bot 广播成离线）。
    state.bot_registry.unbind_data(bot.bot_id, connection_id);
    record_disconnect(&state, bot.host_id).await;
    crate::gateway::presence::broadcast_bot_presence(&state, bot.bot_id).await;
}

/// Done, or Error that carries an execution `msg_id`: frames that finalize a turn.
fn is_terminal_data_frame(frame: &Value) -> bool {
    match frame.get("type").and_then(Value::as_str) {
        Some("done") => true,
        Some("error") => frame.get("msg_id").is_some(),
        _ => false,
    }
}

fn delta_msg_id(frame: &Value) -> Option<Uuid> {
    if frame.get("type").and_then(Value::as_str) != Some("delta") {
        return None;
    }
    frame.get("msg_id")?.as_str()?.parse().ok()
}

/// Authorize a data frame for a capability-enforced bot. `Err(Some(frame))` is
/// sent back; `Err(None)` drops the frame silently (its stream was already told).
///
/// An unsigned Delta rides on its stream's binding, created when the stream's
/// first signed Delta verified on this connection: its scope fields must match
/// that Delta's, it spends a prepaid use, and the delegation is re-checked in PG
/// at least every `DELTA_CAPABILITY_RECHECK` (revocation/expiry/session close).
/// Running out of prepaid uses inside that window only reserves more
/// (`max_uses`). Every other frame is verified per frame.
async fn authorize_capability(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    connection_id: Uuid,
) -> Result<(), Option<Value>> {
    let delta_msg = delta_msg_id(frame);
    let signed = frame.get("acp_capability").is_some();
    let registry = &state.stream_registry;
    if let (Some(msg_id), false) = (delta_msg, signed) {
        let scope = acp_capability::delta_scope_fingerprint(frame);
        let detail = match registry.use_delta_capability(msg_id, bot.bot_id, connection_id, &scope)
        {
            DeltaCapabilityUse::Granted => return Ok(()),
            DeltaCapabilityUse::Recheck {
                delegation_id,
                prepaid,
                full,
            } => {
                let checked = acp_capability::revalidate_delta_binding(
                    &state.db,
                    &bot.bot_id,
                    &bot.provider_account_id,
                    &delegation_id,
                    frame,
                    (acp_capability::DELTA_USE_BATCH - prepaid).max(0),
                    full,
                )
                .await;
                match checked {
                    Ok(grant) => match registry.finish_delta_recheck(
                        msg_id,
                        bot.bot_id,
                        connection_id,
                        delegation_id,
                        grant,
                        full,
                    ) {
                        Ok(()) => return Ok(()),
                        Err(refund) => {
                            registry.queue_refund(refund);
                            "delegation uses exhausted".to_string()
                        }
                    },
                    // A store outage is not a denial: keep the binding, skip the audit
                    // row, and do not ask the connector to re-sign.
                    Err(err @ acp_capability::CapabilityError::Unavailable(_)) => {
                        tracing::warn!(bot_id = %bot.bot_id, msg_id = %msg_id, err = %err, "delta capability recheck unavailable");
                        return Err(Some(bridge_error(
                            "CAPABILITY_UNAVAILABLE",
                            &err.to_string(),
                        )));
                    }
                    Err(err) => {
                        if let Some(refund) =
                            registry.take_delta_capability(msg_id, bot.bot_id, connection_id)
                        {
                            registry.queue_refund(refund);
                        }
                        log_capability_denial(frame, state, bot, &err).await;
                        err.to_string()
                    }
                }
            }
            // An unsigned Delta can only pass through a binding. Answer at once
            // instead of a doomed full check that would audit every in-flight Delta.
            DeltaCapabilityUse::Unbound => {
                tracing::debug!(bot_id = %bot.bot_id, msg_id = %msg_id, "unsigned delta without a matching stream binding");
                "unsigned delta requires a verified signed delta with the same scope on this stream and connection".to_string()
            }
        };
        // Name the stream once per lapse; the connector's next Delta for it is then
        // signed. Repeating it for every in-flight Delta would re-sign each one.
        return Err(registry
            .note_delta_rejection(msg_id, bot.bot_id)
            .then(|| delta_capability_error("DELTA_CAPABILITY_REQUIRED", &detail, msg_id)));
    }
    if let Err(err) = authorize_data_frame_logged(frame, state, bot).await {
        let code = match err {
            acp_capability::CapabilityError::Unavailable(_) => "CAPABILITY_UNAVAILABLE",
            _ => "CAPABILITY_DENIED",
        };
        return Err(Some(match delta_msg {
            Some(msg_id) if code == "CAPABILITY_DENIED" => {
                delta_capability_error(code, &err.to_string(), msg_id)
            }
            _ => bridge_error(code, &err.to_string()),
        }));
    }
    if let (Some(msg_id), Some(delegation_id)) =
        (delta_msg, acp_capability::envelope_delegation_id(frame))
    {
        if let Some(previous) = registry.bind_delta_capability(
            msg_id,
            bot.bot_id,
            connection_id,
            delegation_id,
            acp_capability::delta_scope_fingerprint(frame),
        ) {
            registry.queue_refund(previous);
        }
    }
    Ok(())
}

/// A terminal frame fences its stream against later Delta and ends its Delta
/// binding on this connection. Returns the unspent uses that must be refunded
/// before the terminal's own use check (limited delegations); any other unspent
/// uses are queued for background refund.
fn release_delta_capability(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    connection_id: Uuid,
) -> Option<DeltaRefund> {
    let msg_id = frame.get("msg_id")?.as_str()?.parse().ok()?;
    let registry = &state.stream_registry;
    registry.begin_terminal(msg_id, bot.bot_id);
    let refund = registry.take_delta_capability(msg_id, bot.bot_id, connection_id)?;
    if refund.limited && refund.unused > 0 {
        return Some(refund);
    }
    registry.queue_refund(refund);
    None
}

/// Wait for the in-flight terminal task while still forwarding its replies;
/// otherwise a full reply queue could deadlock it.
async fn await_terminal_task(
    mut task: tokio::task::JoinHandle<()>,
    socket: &mut WebSocket,
    reply_rx: &mut mpsc::Receiver<Value>,
) -> Result<(), ()> {
    loop {
        tokio::select! {
            _ = &mut task => break,
            Some(frame) = reply_rx.recv() => ws_send(socket, &frame).await?,
        }
    }
    // Replies sent just before the task finished stay ahead of later frames.
    while let Ok(frame) = reply_rx.try_recv() {
        ws_send(socket, &frame).await?;
    }
    Ok(())
}

/// Process one terminal frame off the read loop. Detached on disconnect: the
/// commit still completes and the connector's resend receives a replay receipt.
async fn process_terminal_frame(
    frame: Value,
    state: AppState,
    bot: BotInfo,
    replies: mpsc::Sender<Value>,
    refund: Option<DeltaRefund>,
) {
    if let Some(refund) = refund {
        acp_capability::refund_delta_uses(&state.db, &refund.delegation_id, refund.unused).await;
    }
    finalize_terminal_frame(&frame, &state, &bot, &replies).await;
    // Lift the fence whatever the outcome; a committed result already removed
    // the stream, and a rejected one may be retried.
    if let Some(msg_id) = frame
        .get("msg_id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse().ok())
    {
        state.stream_registry.end_terminal(msg_id, bot.bot_id);
    }
}

async fn finalize_terminal_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    replies: &mpsc::Sender<Value>,
) {
    // An exact committed receipt is a read-only answer: its original session may
    // now be idle or belong to newer work, so do not authorize/touch it as a write.
    if replay_terminal_frame(frame, state, bot, replies).await {
        return;
    }
    if bot.require_capability {
        if let Err(err) = authorize_data_frame_logged(frame, state, bot).await {
            // A concurrent first result can commit between our receipt read and the
            // active session check. Confirm it before denial.
            if !replay_terminal_frame(frame, state, bot, replies).await {
                let error = match err {
                    acp_capability::CapabilityError::Unavailable(_) => TerminalError::unavailable(),
                    _ => TerminalError::rejected(
                        "TERMINAL_FORBIDDEN",
                        "terminal capability was denied",
                    ),
                };
                reject_terminal_frame(frame, replies, error).await;
            }
            return;
        }
    }
    tracing::info!(
        bot_id = %bot.bot_id,
        msg_id = frame.get("msg_id").and_then(|v| v.as_str()).unwrap_or(""),
        frame_type = frame.get("type").and_then(|v| v.as_str()).unwrap_or(""),
        "terminal frame received"
    );
    handle_terminal_frame(frame, state, bot, replies).await;
}

/// Capability check for a data frame. A denial is logged and persisted; a store
/// outage (`Unavailable`) is only traced, since it is not a decision.
async fn authorize_data_frame_logged(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
) -> Result<(), acp_capability::CapabilityError> {
    match acp_capability::authorize_data_frame(
        &state.db,
        &bot.bot_id,
        &bot.provider_account_id,
        frame,
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(err @ acp_capability::CapabilityError::Unavailable(_)) => {
            tracing::warn!(bot_id = %bot.bot_id, err = %err, "capability check unavailable");
            Err(err)
        }
        Err(err) => {
            log_capability_denial(frame, state, bot, &err).await;
            Err(err)
        }
    }
}

/// Persist and trace a capability denial for audit.
async fn log_capability_denial(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    err: &acp_capability::CapabilityError,
) {
    let frame_type = frame
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let decision_context = err.decision_context();
    let action = decision_context.map(|ctx| ctx.action.as_str());
    let resource = decision_context.and_then(|ctx| ctx.resource.as_deref());

    let _ = acp_capability::log_capability_reject(
        &state.db,
        &bot.bot_id,
        &bot.provider_account_id,
        frame_type,
        &err.to_string(),
        action,
        resource,
        decision_context,
    )
    .await
    .inspect_err(|log_err| {
        tracing::warn!(
            bot_id = %bot.bot_id,
            frame_type = frame_type,
            err = %log_err,
            "failed to persist capability reject log"
        );
    });

    if let Some(ctx) = err.decision_context() {
        tracing::warn!(
            bot_id = %bot.bot_id,
            frame_type = %ctx.frame_type,
            action = %ctx.action,
            scope_type = %ctx.delegation_scope_type,
            scope_id = ctx.delegation_scope_id.as_deref().unwrap_or("none"),
            request_session_id = ctx.request_session_id.as_deref().unwrap_or("none"),
            resolved_session_id = ctx.resolved_session_id.as_deref().unwrap_or("none"),
            resolved_session_status = ctx.resolved_session_status.map(sessions::RuntimeSessionStatus::as_str).unwrap_or("none"),
            resolved_scope_type = ctx.resolved_session_scope_type.map(sessions::SessionScopeType::as_str).unwrap_or("none"),
            resolved_scope_id = ctx.resolved_session_scope_id.as_deref().unwrap_or("none"),
            session_locator_source = ctx.session_locator_source.as_deref().unwrap_or("missing"),
            session_locator_value = ctx.session_locator_value.as_deref().unwrap_or("none"),
            resource = ctx.resource.as_deref().unwrap_or("none"),
            detail = %err,
            "data frame rejected by capability check"
        );
    } else {
        tracing::warn!(
            bot_id = %bot.bot_id,
            frame_type = frame_type,
            err = %err,
            "data frame rejected by capability check"
        );
    }
}

/// Route raw data payloads so handlers can validate their operation-specific
/// identity and return correlated protocol errors. Done/Error require a granted
/// execution and always answer with terminal_ack; the retired reply alias is
/// explicitly rejected. The shared schema and golden fixtures pin the canonical
/// producer shapes (see bridge_frames::tests::to_gateway_fixtures_parse_typed).
async fn handle_data_frame(frame: &Value, state: &AppState, bot: &BotInfo, socket: &mut WebSocket) {
    let ftype = frame.get("type").and_then(|v| v.as_str()).unwrap_or("");

    match ftype {
        // ── 流式输出（写后投递）────────────────────────────────────────────
        "delta" => {
            tracing::debug!(
                bot_id = %bot.bot_id,
                msg_id = frame.get("msg_id").and_then(|v| v.as_str()).unwrap_or(""),
                bytes = frame
                    .get("delta")
                    .or_else(|| frame.get("content"))
                    .and_then(|v| v.as_str())
                    .map(str::len)
                    .unwrap_or(0),
                "delta frame"
            );
            if let Err(e) = handle_delta(
                &state.stream_registry,
                &state.fanout,
                &state.db,
                bot.bot_id,
                &bot.provider_account_id,
                frame,
            )
            .await
            {
                tracing::warn!(bot_id = %bot.bot_id, err = e, "delta rejected");
                let _ = ws_send(socket, &bridge_error("DELTA_REJECTED", e)).await;
            }
        }

        // Done and execution-bound Error are routed to `process_terminal_frame`
        // by the read loop (see `is_terminal_data_frame`) and never reach here.
        "error" => {
            tracing::debug!(bot_id = %bot.bot_id, "connector protocol error frame received");
        }

        "reply" => {
            let detail =
                "reply is retired; task results must use done or error with an execution identity";
            let response = match client_msg_id(frame) {
                Some(client_msg_id) => send_ack_err(&client_msg_id, "INVALID_FRAME", detail),
                None => bridge_error("INVALID_FRAME", detail),
            };
            let _ = ws_send(socket, &response).await;
        }

        // ── bot 主动发新消息 ───────────────────────────────────────────────
        "send" => {
            let client_msg_id = client_msg_id(frame);
            match handle_send(
                &state.stream_registry,
                &state.fanout,
                &state.db,
                &state.bot_locator,
                bot.bot_id,
                frame,
            )
            .await
            {
                Ok(sent) => {
                    if !sent.replayed {
                        spawn_bot_mention_pushes(state, bot.bot_id, sent.msg_id);
                    }
                    if let Some(client_msg_id) = client_msg_id {
                        let _ =
                            ws_send(socket, &send_ack_ok(&client_msg_id, sent.msg_id, false)).await;
                    }
                }
                Err(e) => {
                    tracing::warn!(bot_id = %bot.bot_id, err = e, "send failed");
                    if let Some(client_msg_id) = client_msg_id {
                        let _ =
                            ws_send(socket, &send_ack_err(&client_msg_id, "SEND_FAILED", e)).await;
                    } else {
                        let _ = ws_send(socket, &bridge_error("SEND_FAILED", e)).await;
                    }
                }
            }
        }

        "claim_evaluation_result" => {
            let evaluation_id = frame
                .get("evaluation_id")
                .and_then(Value::as_str)
                .and_then(|v| v.parse::<Uuid>().ok());
            let Some(evaluation_id) = evaluation_id else {
                let _ = ws_send(
                    socket,
                    &bridge_error("INVALID_FRAME", "missing evaluation_id"),
                )
                .await;
                return;
            };
            match crate::gateway::task_claim_scheduler::complete(
                &state.db,
                state.fanout.as_ref(),
                bot.bot_id,
                evaluation_id,
                frame.get("content").and_then(Value::as_str),
                frame.get("error").and_then(Value::as_str),
            )
            .await
            {
                Ok(result) => {
                    let _ = ws_send(socket, &json!({"type":"task_claim_ack","v":BRIDGE_PROTOCOL_VERSION,"evaluation_id":evaluation_id,"ok":true,"data":result})).await;
                }
                Err(error) => {
                    // The shared transaction owns state transitions. A failed
                    // write stays retryable; an unknown/foreign evaluation must
                    // never be failed by an unscoped fallback UPDATE.
                    tracing::error!(
                        %evaluation_id,
                        bot_id = %bot.bot_id,
                        error = %error,
                        "task-claim completion failed"
                    );
                    let message = match error {
                        crate::errors::AppError::Db(_) | crate::errors::AppError::Internal(_) => {
                            "could not complete task-claim evaluation".to_string()
                        }
                        other => other.to_string(),
                    };
                    let _ = ws_send(socket, &json!({"type":"task_claim_ack","v":BRIDGE_PROTOCOL_VERSION,"evaluation_id":evaluation_id,"ok":false,"error":message})).await;
                }
            }
        }

        "suggestion_result" => {
            if let Some(request_id) = frame
                .get("request_id")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<Uuid>().ok())
            {
                crate::api::messages::complete_suggestion_request(
                    bot.bot_id,
                    request_id,
                    frame.get("content").and_then(Value::as_str),
                    frame.get("error").and_then(Value::as_str),
                );
            }
        }

        // ── attach 载入的历史（connector → gateway）────────────────────────
        // Signed like `send` (acp_capability) for bots that require capabilities;
        // that check ran in the read loop before this dispatch.
        "session_history" => {
            if let Err(error) =
                crate::api::session_attach::store_session_history(state, bot.bot_id, frame).await
            {
                tracing::warn!(bot_id = %bot.bot_id, %error, "session_history not stored");
            }
        }

        // ── resource 访问 ──────────────────────────────────────────────────
        // ── 远程工作区 RPC 响应（connector → gateway，按 req_id 关联）──────────
        "workspace_res" => {
            if let Some(req_id) = frame.get("req_id").and_then(Value::as_str) {
                state.workspace_rpc.resolve(req_id, frame.clone());
            }
        }

        // ── 远程工作区文件变更推送（connector → gateway，主动 push）──────────
        // The connector's live watcher fires `{root, paths, kind}` when watched
        // files change. The frame is bot-scoped (this WS is authenticated as the
        // bot), so fan a signal-only `workspace_signal{bot_id, root, paths}` to every
        // channel the bot is a member of — recipients re-pull via their own authz'd
        // workspace REST reads (no file content crosses here). Mirrors the
        // board_signal / trace validated-then-fanned pattern.
        "workspace_event" => {
            handle_workspace_event_frame(frame, state, bot).await;
        }

        // ── 审批请求（转发给频道内用户）─────────────────────────────────────
        "permission_request" => {
            let client_msg_id = client_msg_id(frame);
            match handle_permission_request_frame(frame, state, bot).await {
                Ok(message_id) => {
                    if let Some(client_msg_id) = client_msg_id {
                        let _ =
                            ws_send(socket, &send_ack_ok(&client_msg_id, message_id, false)).await;
                    }
                }
                Err(e) => {
                    tracing::warn!(bot_id = %bot.bot_id, err = e, "permission_request rejected");
                    if let Some(client_msg_id) = client_msg_id {
                        let _ = ws_send(
                            socket,
                            &send_ack_err(&client_msg_id, "PERMISSION_REQUEST_FAILED", e),
                        )
                        .await;
                    } else {
                        let _ =
                            ws_send(socket, &bridge_error("PERMISSION_REQUEST_FAILED", e)).await;
                    }
                }
            }
        }
        // ── 审批终态（超时/取消，连接器本地裁决后通知，避免卡片永久 pending）──
        "permission_cancel" => {
            handle_permission_cancel_frame(frame, state, bot).await;
        }
        "elicitation_request" => {
            let client_msg_id = client_msg_id(frame);
            match handle_elicitation_request_frame(frame, state, bot).await {
                Ok(message_id) => {
                    if let Some(client_msg_id) = client_msg_id {
                        let _ =
                            ws_send(socket, &send_ack_ok(&client_msg_id, message_id, false)).await;
                    }
                }
                Err(e) => {
                    tracing::warn!(bot_id = %bot.bot_id, err = e, "elicitation_request rejected");
                    if let Some(client_msg_id) = client_msg_id {
                        let _ = ws_send(
                            socket,
                            &send_ack_err(&client_msg_id, "ELICITATION_REQUEST_FAILED", e),
                        )
                        .await;
                    }
                }
            }
        }
        "elicitation_cancel" => {
            handle_elicitation_terminal_frame(frame, state, bot, false).await;
        }
        "elicitation_complete" => {
            handle_elicitation_terminal_frame(frame, state, bot, true).await;
        }
        // ── ACP agent auth expired / failed — channel card for human re-login ─
        "auth_required" => {
            let client_msg_id = client_msg_id(frame);
            match handle_auth_required_frame(frame, state, bot).await {
                Ok(message_id) => {
                    if let Some(client_msg_id) = client_msg_id {
                        let _ =
                            ws_send(socket, &send_ack_ok(&client_msg_id, message_id, false)).await;
                    }
                }
                Err(e) => {
                    tracing::warn!(bot_id = %bot.bot_id, err = e, "auth_required rejected");
                    if let Some(client_msg_id) = client_msg_id {
                        let _ = ws_send(
                            socket,
                            &send_ack_err(&client_msg_id, "AUTH_REQUIRED_FAILED", e),
                        )
                        .await;
                    } else {
                        let _ = ws_send(socket, &bridge_error("AUTH_REQUIRED_FAILED", e)).await;
                    }
                }
            }
        }
        "auth_cancel" => {
            handle_auth_cancel_frame(frame, state, bot).await;
        }
        "session_update" => {
            if let Err(e) =
                handle_session_update(&state.db, bot.bot_id, &bot.provider_account_id, frame).await
            {
                tracing::warn!(bot_id = %bot.bot_id, err = e, "session_update rejected");
                let _ = ws_send(socket, &bridge_error("SESSION_UPDATE_FAILED", e)).await;
            }
        }

        "ping" => {
            let _ = ws_send(socket, &bridge_frames::pong_frame()).await;
        }

        "resume" => {
            // event_log 重放：需要 event_log 表基础设施，暂未实现。
            // bot 重连后需自行通过 channel.activity.read?since_seq=<last_known>
            // 补齐上下文；`server_capabilities` 以 "resume": "ack_only" 声明这一点。
            //
            // A non-zero last_event_seq means the connector believes it missed
            // frames while its data socket was down, and the ack it gets back
            // cannot replay them. Nothing downstream reports that, so log it at
            // warn: it is the only signal an operator gets that a reconnect was
            // lossy rather than seamless.
            let up_to_seq = frame
                .get("last_event_seq")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0);
            if up_to_seq > 0 {
                tracing::warn!(
                    bot_id = %bot.bot_id,
                    host_id = %bot.host_id,
                    last_event_seq = up_to_seq,
                    "connector asked to resume a data stream; no event log exists to replay from,                      so frames pushed while it was disconnected are lost"
                );
            }
            let _ = ws_send(socket, &bridge_frames::resume_ack_frame(up_to_seq)).await;
        }

        // ── agent 进度（trace）：记录 + 转发给浏览器，让 UI 显示「思考中」状态 ──
        "trace" => {
            handle_trace_frame(frame, state, bot).await;
        }

        // ── generic ACP event passthrough (docs/arch/ACP_EVENT_TAXONOMY.md) ──
        // The connector forwards every ACP session/update verbatim; classify via
        // the acp_events registry and record to acp_event_logs (skip streaming chunks).
        "acp_event" => {
            handle_acp_event_frame(frame, state, bot).await;
        }

        // ── agent 产出的文件（如生成的图片）→ 频道附件 ───────────────────────
        // Stored through `channel.files.create`, so it gets the same channel
        // write check, size cap and artifact catalog entry as an MCP delivery.
        // The returned file_id is what the connector lists in `done.file_ids`.
        "file_upload" => {
            let ack = handle_file_upload_frame(frame, state, bot).await;
            let _ = ws_send(socket, &ack).await;
        }

        other => {
            tracing::debug!(bot_id = %bot.bot_id, frame_type = other, "unknown data frame");
        }
    }
}

/// Persist a generic ACP event (the complete-stream passthrough). Best-effort:
/// a log-write failure must never disrupt the live agent. Streaming text chunks
/// are dropped here (the bot's message already carries the text).
/// Store a connector-delivered file as a channel attachment and answer with a
/// `file_upload_ack`. `client_file_id` doubles as the idempotency key, so a
/// retried upload resolves to the same file instead of a duplicate.
async fn handle_file_upload_frame(frame: &Value, state: &AppState, bot: &BotInfo) -> Value {
    let client_file_id = frame
        .get("client_file_id")
        .and_then(Value::as_str)
        .filter(|id| !id.trim().is_empty());
    let Some(client_file_id) = client_file_id else {
        return file_upload_ack_err(None, "INVALID_FRAME", "client_file_id required");
    };
    let Some(channel) = frame.get("channel_id").and_then(Value::as_str) else {
        return file_upload_ack_err(Some(client_file_id), "INVALID_FRAME", "channel_id required");
    };
    let principal = match crate::domain::bot_execution::authorization::upload_principal(
        &state.db,
        bot.bot_id,
        bot.host_id,
        channel,
        client_file_id,
    )
    .await
    {
        Ok(principal) => principal,
        Err((code, message)) => return file_upload_ack_err(Some(client_file_id), &code, &message),
    };
    let req = json!({
        "type": "resource_req",
        "v": 1,
        "req_id": Uuid::new_v4().to_string(),
        "resource": "channel.files.create",
        "params": {
            "channel_id": frame.get("channel_id"),
            "filename": frame.get("filename"),
            "content_type": frame.get("content_type"),
            "data_b64": frame.get("data_b64"),
            "idempotency_key": format!("file_upload:{client_file_id}"),
        },
    });
    let res = crate::gateway::resource_effects::dispatch_with_effects(state, principal, &req).await;
    if res.get("ok").and_then(Value::as_bool) == Some(true) {
        return file_upload_ack_ok(client_file_id, res.get("data").unwrap_or(&Value::Null));
    }
    let error = |field: &str| {
        res.get("error")
            .and_then(|error| error.get(field))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let code = error("code").unwrap_or_else(|| "FILE_UPLOAD_FAILED".to_string());
    let message = error("message").unwrap_or_else(|| "file upload failed".to_string());
    tracing::warn!(bot_id = %bot.bot_id, client_file_id, code, "file_upload rejected");
    file_upload_ack_err(Some(client_file_id), &code, &message)
}

async fn handle_acp_event_frame(frame: &Value, state: &AppState, bot: &BotInfo) {
    // The channel_id is bot-supplied and must not be trusted: only record,
    // promote (plan/usage/commands stores) and broadcast into channels the bot is
    // actually a member of (mirrors handle_trace_frame / handle_permission_request_frame).
    // Otherwise a self-registered bot could spoof artifact updates and board signals
    // into arbitrary channels. A present channel_id must pass the membership check
    // before any store write / acp_event_logs insert / broadcast below.
    if let Some(channel_id) = frame
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<Uuid>().ok())
    {
        if ensure_bot_channel_member(&state.db, bot.bot_id, channel_id)
            .await
            .is_err()
        {
            tracing::debug!(
                bot_id = %bot.bot_id,
                %channel_id,
                "acp_event dropped: bot not a member of target channel"
            );
            return;
        }
    }

    let name = frame
        .get("name")
        .or_else(|| frame.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if name.is_empty() || !crate::domain::acp_events::should_log(name) {
        return;
    }
    let home = crate::domain::acp_events::classify(name)
        .map(|e| e.home.as_str())
        .unwrap_or("");
    let payload = frame.get("payload").cloned().unwrap_or(Value::Null);
    if let Err(err) = sqlx::query!(
        "INSERT INTO acp_event_logs (id, bot_id, channel_id, session_id, name, home, payload)
         VALUES ($1, $2, $3, $4, $5, $6, $7::text::jsonb)",
        Uuid::new_v4().to_string(),
        bot.bot_id.to_string(),
        frame.get("channel_id").and_then(Value::as_str),
        frame.get("session_id").and_then(Value::as_str),
        name,
        home,
        payload.to_string(),
    )
    .execute(&state.db)
    .await
    {
        tracing::warn!(bot_id = %bot.bot_id, %name, error = %err, "acp_event log write failed");
    }

    // ── Phase A: promote the three artifact updates (plan / usage / available
    // commands) into typed, queryable storage. The parse layer is shared
    // (domain::acp_session_updates); each store is per-feature and best-effort —
    // it swallows its own errors so the live turn is never disrupted. ──
    if let Some(parsed) = crate::domain::acp_session_updates::parse(name, &payload) {
        use crate::domain::acp_session_updates::ParsedUpdate;
        let channel_id = frame.get("channel_id").and_then(Value::as_str);
        let session_id = frame.get("session_id").and_then(Value::as_str);
        let bot_id = bot.bot_id.to_string();
        // Which ViewBoard this update feeds (for the live-push nudge below).
        let board = match &parsed {
            ParsedUpdate::AvailableCommands(_) => "commands",
            ParsedUpdate::Plan(_) => "plan",
            ParsedUpdate::Usage(_) => "cost",
        };
        match parsed {
            ParsedUpdate::AvailableCommands(ac) => {
                crate::domain::commands_store::record(
                    &state.db, channel_id, &bot_id, session_id, &ac,
                )
                .await
            }
            ParsedUpdate::Plan(p) => {
                crate::domain::plan_store::record(&state.db, channel_id, &bot_id, session_id, &p)
                    .await
            }
            ParsedUpdate::Usage(u) => {
                crate::domain::usage_store::record(&state.db, channel_id, &bot_id, session_id, &u)
                    .await
            }
        }
        // Live-push: nudge the channel's ViewBoards to re-pull. These board events
        // don't otherwise fan out to browsers (DECENTRALIZED_MESH §6: realtime is
        // conversational-only), so the board is pull-only without this signal. The
        // frame carries no data — boards re-fetch via their own authz'd *.read verb.
        if let Some(cid) = channel_id.and_then(|s| s.parse::<Uuid>().ok()) {
            let wire = WireFrame::channel(
                cid,
                "board_signal",
                json!({ "channel_id": cid, "board": board }),
            );
            state.fanout.broadcast_channel(cid, wire).await;
        }
    }
}

/// 记录 agent 进度（trace）并 fan-out 一个 `bot_trace` 帧给频道内浏览器。
/// trace 非终态帧，队列满时可丢弃（下一条 trace 或 message_done 会覆盖状态）。
async fn handle_trace_frame(frame: &Value, state: &AppState, bot: &BotInfo) {
    let msg_id = frame.get("msg_id").and_then(Value::as_str);
    let phase = frame.get("phase").and_then(Value::as_str);
    let status = frame.get("status").and_then(Value::as_str);
    let title = frame.get("title").and_then(Value::as_str);

    tracing::info!(
        bot_id = %bot.bot_id,
        msg_id = msg_id.unwrap_or(""),
        phase = phase.unwrap_or(""),
        status = status.unwrap_or(""),
        title = title.unwrap_or(""),
        "agent trace"
    );

    let Some(channel_id) = frame
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<Uuid>().ok())
    else {
        return;
    };

    // The channel_id is bot-supplied and must not be trusted: only forward
    // progress into channels the bot is actually a member of (mirrors the
    // delta/done/send/permission_request handlers). Otherwise a self-registered
    // bot could spoof agent-progress text into arbitrary channels.
    if ensure_bot_channel_member(&state.db, bot.bot_id, channel_id)
        .await
        .is_err()
    {
        return;
    }

    let Ok(Some(turn)) =
        turns::activity(&state.db, bot.bot_id, channel_id, frame, Activity::Trace).await
    else {
        return;
    };

    // Build the public event once. The same canonical id is persisted and sent
    // live, so REST replay and WebSocket delivery deduplicate even for phases
    // (plan/prompt) that have no tool_call_id or request_id.
    let trace_payload = crate::domain::trace::normalize_event_payload(json!({
        "msg_id": msg_id,
        "channel_id": channel_id,
        "bot_id": bot.bot_id,
        "task_id": turn.task_id,
        "turn_id": turn.turn_id,
        "session_id": turn.session_id,
        "execution_id": turn.execution_id,
        "run_id": frame.get("run_id").and_then(Value::as_str),
        "stream": frame.get("stream").and_then(Value::as_str),
        "producer_seq": frame.get("seq").and_then(Value::as_u64),
        "event_id": frame
            .get("id")
            .or_else(|| frame.get("event_id"))
            .and_then(Value::as_str),
        "tool_call_id": frame.get("tool_call_id").and_then(Value::as_str),
        "request_id": frame.get("request_id").and_then(Value::as_str),
        "phase": phase,
        "status": status,
        "title": title,
        "message": frame.get("message").and_then(Value::as_str),
        "data": frame.get("data"),
        "created_at": chrono::Utc::now().to_rfc3339(),
    }));

    // Persist the trace durably (best-effort, fire-and-forget — never .await
    // before the live fan-out below, so a slow DB can't backpressure the
    // connector frame loop). The write-time allowlist thins high-frequency rows;
    // kind='approval' is always kept. docs/arch/TRACE_PERSISTENCE.md.
    if let Some(mid) = msg_id {
        let phase_s = phase.unwrap_or("").to_string();
        let kind: &'static str = if phase_s == "approval" {
            "approval"
        } else {
            "trace"
        };
        if crate::domain::trace::should_persist(kind, &phase_s) {
            let ev = crate::domain::trace::TraceEvent {
                id: trace_payload
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                msg_id: mid.to_string(),
                channel_id: channel_id.to_string(),
                bot_id: Some(bot.bot_id.to_string()),
                task_id: Some(turn.task_id),
                run_id: frame
                    .get("run_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                stream: frame
                    .get("stream")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                kind,
                phase: phase_s,
                status: status.map(str::to_string),
                title: title.map(str::to_string),
                message: frame
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                data: frame.get("data").cloned(),
                request_id: frame
                    .get("request_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                approval_kind: frame
                    .get("data")
                    .and_then(|d| d.get("approval_kind"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
                ..Default::default()
            };
            let db = state.db.clone();
            tokio::spawn(async move {
                if let Err(err) = crate::domain::trace::record(&db, ev).await {
                    tracing::warn!(error = %err, "message_traces persist failed");
                }
            });
        }
    }

    let wire = WireFrame::channel(channel_id, "bot_trace", trace_payload);
    // Live per-subscriber SEE (docs/arch/ACP_EVENT_TAXONOMY.md): the bot's internal
    // activity is gated by SEE(tool_call); approval traces by SEE(permission_request).
    // Members an owner denied SEE for don't receive the live frame.
    let see_class = if phase == Some("approval") {
        crate::domain::bot_event_policy::EV_PERMISSION_REQUEST
    } else {
        crate::domain::bot_event_policy::EV_TOOL_CALL
    };
    let allowed = allowed_seers(state, bot.bot_id, channel_id, see_class).await;
    state
        .fanout
        .broadcast_channel_to_users(channel_id, wire, allowed)
        .await;
}

/// Live SEE applies current channel membership before the shared event policy.
/// Subscription is the delivery scope, not a durable membership proof. A single
/// broadcast reuses bot rules/groups; later broadcasts reload current authority.
pub(crate) async fn allowed_seers(
    state: &AppState,
    bot_id: Uuid,
    channel_id: Uuid,
    event_class: &str,
) -> Vec<Uuid> {
    let online = state.fanout.online_users(channel_id);
    if online.is_empty() {
        return Vec::new();
    }
    let online_ids: Vec<String> = online.iter().map(Uuid::to_string).collect();
    let bot_id = bot_id.to_string();
    let channel_id = channel_id.to_string();
    let members = match crate::domain::bot_event_policy::live_seers(
        &state.db,
        &bot_id,
        &channel_id,
        &online_ids,
        event_class,
    )
    .await
    {
        Ok(members) => members,
        Err(error) => {
            tracing::warn!(%bot_id, %channel_id, %event_class, %error,
                "live SEE lookup failed; fail-closed for ordinary viewers");
            // The policy-independent admin bypass still requires current channel
            // membership and DB role. A policy outage must never grant SEE by default.
            match sqlx::query_scalar!(
                "SELECT cm.member_id FROM channel_memberships cm JOIN users u ON u.user_id = cm.member_id
                 WHERE cm.channel_id = $1 AND cm.member_type = 'user' AND cm.member_id = ANY($2)
                   AND u.role IN ('system_admin', 'admin')",
                &channel_id,
                &online_ids,
            )
            .fetch_all(&state.db)
            .await
            {
                Ok(admins) => admins,
                Err(error) => {
                    tracing::warn!(%bot_id, %channel_id, %event_class, %error,
                        "live SEE membership lookup failed; no recipients");
                    Vec::new()
                }
            }
        }
    };
    members
        .into_iter()
        .filter_map(|id| id.parse().ok())
        .collect()
}

async fn reject_terminal_frame(frame: &Value, replies: &mpsc::Sender<Value>, error: TerminalError) {
    let response = match client_msg_id(frame) {
        Some(client_msg_id) => {
            terminal_ack_err(&client_msg_id, error.code, error.detail, error.retryable)
        }
        None => bridge_error(error.code, error.detail),
    };
    let _ = replies.send(response).await;
}

/// True only when a committed replay or a definitive protocol/ledger error was
/// answered. A fresh result continues through the full authorization/write path.
async fn replay_terminal_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    replies: &mpsc::Sender<Value>,
) -> bool {
    match task_results::replay(&state.db, bot.bot_id, frame).await {
        Ok(None) => false,
        Ok(Some(TerminalOutcome::Replayed)) => {
            if let (Some(client_msg_id), Some(msg_id)) = (
                client_msg_id(frame),
                frame
                    .get("msg_id")
                    .and_then(Value::as_str)
                    .and_then(|id| id.parse().ok()),
            ) {
                let _ = replies.send(terminal_ack_ok(&client_msg_id, msg_id)).await;
            }
            true
        }
        Ok(Some(TerminalOutcome::Committed)) => {
            unreachable!("a receipt read cannot commit a result")
        }
        Err(error) => {
            reject_terminal_frame(frame, replies, error).await;
            true
        }
    }
}

async fn handle_terminal_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    replies: &mpsc::Sender<Value>,
) {
    let client_msg_id = client_msg_id(frame);
    let msg_id = frame
        .get("msg_id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse::<Uuid>().ok());
    // Peek before handle_done removes the StreamEntry.
    let trigger_msg_id = msg_id.and_then(|mid| state.stream_registry.trigger_msg_id(mid));

    match handle_done(
        &state.stream_registry,
        &state.fanout,
        &state.db,
        &state.bot_locator,
        bot.bot_id,
        frame,
    )
    .await
    {
        Ok(TerminalOutcome::Replayed) => {
            if let (Some(client_msg_id), Some(msg_id)) = (client_msg_id, msg_id) {
                let _ = replies.send(terminal_ack_ok(&client_msg_id, msg_id)).await;
            }
        }
        Ok(TerminalOutcome::Committed) => {
            // A finalized turn may have @mentioned humans (mention_ids on the
            // done frame) — same out-of-app nudge as the send/post_message paths.
            if let Some(mid) = msg_id {
                spawn_bot_mention_pushes(state, bot.bot_id, mid);
            }
            // User-triggered turn complete → BotReply APNs (skipped for bot@bot
            // triggers and when Mention already covers the same user).
            // The channel lookup is shared with the workspace tick below.
            let mut channel: Option<Option<Uuid>> = None;
            if let (Some(mid), Some(trigger)) = (msg_id, trigger_msg_id) {
                let cid = channel_of_bot_message(&state.db, bot.bot_id, mid).await;
                channel = Some(cid);
                if let Some(cid) = cid {
                    crate::notify::push_bot_reply_apns(state, cid, bot.bot_id, trigger, mid);
                }
            }
            // Turn-complete workspace freshness: the turn just finalized. If this
            // bot is workspace-capable (its connector is online), it may have
            // mutated its Desk during the turn — emit one data-free tick so any open
            // workspace view re-pulls. board name "workspace" (cross-slice contract);
            // clients re-fetch via their own authz'd reads. channel_id is re-derived
            // from the (now finalized, bot-owned) msg_id — handle_done already
            // verified ownership but consumes the channel_id internally.
            if let Some(mid) = msg_id {
                if state.bot_locator.is_online(bot.bot_id).await {
                    let cid = match channel {
                        Some(cid) => cid,
                        None => channel_of_bot_message(&state.db, bot.bot_id, mid).await,
                    };
                    if let Some(cid) = cid {
                        let wire = WireFrame::channel(
                            cid,
                            "board_signal",
                            json!({
                                "channel_id": cid,
                                "board": "workspace",
                                "bot_id": bot.bot_id,
                            }),
                        );
                        state.fanout.broadcast_channel(cid, wire).await;
                    }
                }
            }
            let Some(client_msg_id) = client_msg_id else {
                return;
            };
            let Some(msg_id) = msg_id else {
                let _ = replies
                    .send(terminal_ack_err(
                        &client_msg_id,
                        "INVALID_FRAME",
                        "missing msg_id",
                        false,
                    ))
                    .await;
                return;
            };
            let _ = replies.send(terminal_ack_ok(&client_msg_id, msg_id)).await;
        }
        Err(e) => {
            tracing::warn!(bot_id = %bot.bot_id, err = %e, "terminal frame rejected");
            if let Some(client_msg_id) = client_msg_id {
                let ack = terminal_ack_err(&client_msg_id, e.code, e.detail, e.retryable);
                let _ = replies.send(ack).await;
            } else {
                let _ = replies.send(bridge_error(e.code, e.detail)).await;
            }
        }
    }
}

/// Web Push the humans a bot's `send`/`done` frame @mentioned (kind=mention).
/// The post_message resource path gets this in `resource_effects`; these two
/// bridge paths persist mentions inside `stream.rs` (which has no AppState),
/// so the hook lives here at the WS boundary — re-reading the just-committed
/// mention rows costs one indexed query and only runs on success. Fire-and-
/// forget: spawns immediately, never blocks the connector read loop.
fn spawn_bot_mention_pushes(state: &AppState, bot_id: Uuid, msg_id: Uuid) {
    let state = state.clone();
    tokio::spawn(async move {
        let rows = sqlx::query!(
            "SELECT mm.member_id, m.channel_id, m.content
             FROM message_mentions mm
             JOIN messages m ON m.msg_id = mm.msg_id
             WHERE mm.msg_id = $1 AND mm.member_type = 'user'",
            msg_id.to_string(),
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        if rows.is_empty() {
            return;
        }
        let sender_name: Option<String> = sqlx::query_scalar!(
            r#"SELECT COALESCE(display_name, username) AS "value!" FROM bots WHERE bot_id = $1"#,
            bot_id.to_string(),
        )
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        let channel_id: String = rows[0].channel_id.clone();
        let body: String = rows[0].content.clone().chars().take(200).collect();
        let payload = json!({
            "kind": "mention",
            "channel_id": channel_id,
            "msg_id": msg_id,
            "sender_name": sender_name,
            "body": body,
        });
        let mut mentioned_users = Vec::new();
        for row in &rows {
            let user_id: String = row.member_id.clone();
            // Desktop shell: user-scoped WS frame (works without VAPID).
            crate::api::notifications::push_notification(&state, &user_id, payload.clone()).await;
            // Browsers/PWA: Web Push, when configured.
            if let Some(sender) = state.web_push.as_ref() {
                crate::infra::web_push::push_to_user(&state.db, sender, &user_id, payload.clone())
                    .await;
            }
            if let Ok(uid) = user_id.parse::<Uuid>() {
                mentioned_users.push(uid);
            }
        }
        // iOS / native: APNs (parity with human REST mention fanout).
        if let Ok(cid) = channel_id.parse::<Uuid>() {
            crate::notify::push_bot_mentions_apns(&state, cid, bot_id, mentioned_users);
        }
    });
}

async fn handle_permission_request_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
) -> Result<Uuid, &'static str> {
    let channel_id: Uuid = frame
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse().ok())
        .ok_or("missing channel_id")?;
    ensure_bot_channel_member(&state.db, bot.bot_id, channel_id).await?;

    // The agent decides WHEN to ask (its mode); Cheers always surfaces the ask as a
    // pending card and routes the answer to RESPOND-authorized users (see
    // docs/arch/ACP_EVENT_TAXONOMY.md). No per-tool-kind auto-answer here.
    let msg_id = Uuid::new_v4();
    // Canonical multi-agent extraction: fill command / locations / summary so
    // Web, iOS, Audit, and push all see the same concrete payload (#332).
    let (title, body, tool) = crate::domain::tool_request::normalize_permission_payload(
        frame.get("title").and_then(Value::as_str),
        frame.get("body").and_then(Value::as_str),
        frame.get("tool"),
    );
    let content = if title == "Approval needed" || title == body {
        body.clone()
    } else {
        format!("{title}\n\n{body}")
    };
    let turn = turns::activity(
        &state.db,
        bot.bot_id,
        channel_id,
        frame,
        Activity::Interaction,
    )
    .await?;
    let mut content_data = json!({
        "kind": "agent_bridge_permission_request",
        "request_id": frame.get("request_id").cloned().unwrap_or(Value::Null),
        "task_id": frame.get("task_id").cloned().unwrap_or(Value::Null),
        "source_msg_id": frame.get("msg_id").cloned().unwrap_or(Value::Null),
        "session_id": frame.get("session_id").cloned().unwrap_or(Value::Null),
        "provider_session_key": frame.get("provider_session_key").cloned().unwrap_or(Value::Null),
        "provider_session_id": frame.get("provider_session_id").cloned().unwrap_or(Value::Null),
        "title": title,
        "body": body,
        "tool": tool,
        "options": frame.get("options").cloned().unwrap_or_else(|| json!([])),
        "resolved": false,
        "bot_owner_id": bot.owner_id.clone(),
    });
    if let Some(turn) = &turn {
        turn.stamp(&mut content_data);
    }
    let content_data_for_db = content_data.to_string();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(crate::gateway::log_db_err("permission_request: begin tx"))?;
    let channel_seq =
        channel_seq::allocate(&mut tx, channel_id)
            .await
            .map_err(crate::gateway::log_db_err(
                "permission_request: allocate channel_seq",
            ))?;
    if let Some(turn) = &turn {
        turns::lock_execution(&mut tx, bot.bot_id, channel_id, &turn.execution_id)
            .await
            .map_err(|_| "turn is no longer active")?;
    }
    sqlx::query!(
        "INSERT INTO messages
            (msg_id, channel_id, sender_type, sender_id, content, msg_type,
             is_partial, content_data, file_ids, channel_seq,turn_id,session_id)
         VALUES ($1, $2, 'bot', $3, $4, 'permission', FALSE, $5::text::jsonb, '[]'::jsonb, $6,$7,$8)",
        msg_id.to_string(),
        channel_id.to_string(),
        bot.bot_id.to_string(),
        &content,
        &content_data_for_db,
        channel_seq,
        turn.as_ref().map(|t|t.turn_id.as_str()),
        turn.as_ref().and_then(|t|t.session_id.as_deref()),
    )
    .execute(&mut *tx)
    .await
    .map_err(crate::gateway::log_db_err(
        "permission_request: insert message",
    ))?;
    tx.commit()
        .await
        .map_err(crate::gateway::log_db_err("permission_request: commit tx"))?;

    // OS push — the approval is THE mobile use case (design §5.3): notify the
    // bot's owner (primary approver) with a time-sensitive, actionable banner
    // carrying the default allow/reject option ids. Fire-and-forget.
    if let Some(owner) = bot
        .owner_id
        .as_deref()
        .and_then(|raw| raw.parse::<Uuid>().ok())
    {
        let (approve_option_id, reject_option_id) =
            crate::notify::approval_option_ids(&content_data["options"]);
        crate::notify::push_to_user(
            state,
            owner,
            crate::notify::PushKind::PermissionRequest {
                channel_id,
                request_id: frame
                    .get("request_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                bot_name: bot
                    .display_name
                    .clone()
                    .unwrap_or_else(|| bot.username.clone()),
                title: title.clone(),
                approve_option_id,
                reject_option_id,
            },
        );
    }

    // Audit the request itself so `approval_audit` holds the full
    // requested → resolved/timeout chain in one place (resolve and timeout are
    // already audited; this closes the gap at card creation). Best-effort: an
    // audit-write failure must not block the user-visible card.
    if let Err(err) = crate::domain::approval::record_audit(
        &state.db,
        crate::domain::approval::AuditEvent {
            event_type: "requested",
            bot_id: Some(bot.bot_id),
            channel_id,
            request_id: frame
                .get("request_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            msg_id: Some(msg_id),
            detail: Some(json!({
                "title": title,
                "body": body,
                "tool": tool,
            })),
            ..Default::default()
        },
    )
    .await
    {
        tracing::warn!(%channel_id, error = %err, "permission_request: audit write failed");
    }

    // Mirror the request into the durable trace timeline as an approval event,
    // anchored to the BOT TURN (source_msg_id, = frame.msg_id) — NOT the
    // permission card's own msg_id — so it interleaves with that turn's
    // tool_call/plan traces. Best-effort, after the legal audit write.
    let trace_anchor = frame
        .get("msg_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| msg_id.to_string());
    if let Err(err) = crate::domain::trace::record(
        &state.db,
        crate::domain::trace::TraceEvent {
            msg_id: trace_anchor,
            channel_id: channel_id.to_string(),
            bot_id: Some(bot.bot_id.to_string()),
            kind: "approval",
            phase: "approval".to_string(),
            status: Some("pending".to_string()),
            title: Some(title.clone()),
            message: Some(body.clone()),
            data: Some(json!({ "tool": tool })),
            request_id: frame
                .get("request_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            approval_kind: Some("requested".to_string()),
            ..Default::default()
        },
    )
    .await
    {
        tracing::warn!(%channel_id, error = %err, "permission_request: trace write failed");
    }

    let wire = bot_card_frame(
        channel_id,
        msg_id,
        Some(channel_seq),
        bot.bot_id,
        &content,
        "permission",
        content_data,
    );
    // Live per-subscriber SEE: only members allowed to SEE permission_request get
    // the card frame (RESPOND still separately gates who may *answer* it).
    let allowed = allowed_seers(
        state,
        bot.bot_id,
        channel_id,
        crate::domain::bot_event_policy::EV_PERMISSION_REQUEST,
    )
    .await;
    state
        .fanout
        .broadcast_channel_to_users(channel_id, wire, allowed)
        .await;

    // Out-of-app nudge to the approver set (bot owner + active delegates) so a
    // pending card reaches people who are away from the tab: Web Push AND a
    // user-scoped WS frame (desktop shell) — the WS half runs even without a
    // VAPID key. The card is already durable and fanned out above — this is
    // fire-and-forget and must not sit between the frame and its fan-out.
    {
        let mut approvers: Vec<String> = Vec::new();
        if let Some(owner) = bot.owner_id.as_deref() {
            approvers.push(owner.to_string());
        }
        match crate::domain::approval::list_approvers(&state.db, bot.bot_id, channel_id).await {
            Ok(delegates) => approvers.extend(
                delegates
                    .iter()
                    .filter_map(|d| d.get("user_id").and_then(Value::as_str))
                    .map(str::to_string),
            ),
            Err(err) => {
                tracing::warn!(%channel_id, error = %err, "permission_request: approver lookup for push failed");
            }
        }
        approvers.sort();
        approvers.dedup();
        // Truncate agent-supplied text (a body can be a multi-KB command):
        // push services cap the message at 4096 bytes, and the notification
        // banner only needs a teaser — the full card is in the channel.
        let nudge = json!({
            "kind": "permission_request",
            "channel_id": channel_id,
            "msg_id": msg_id,
            "title": title.chars().take(120).collect::<String>(),
            "body": body.chars().take(200).collect::<String>(),
        });
        // The desktop shell gets extra fields the browser/PWA push copy doesn't:
        // request_id (to resolve), the tool preview (target path/command for a
        // local stat + git status), and options (allow/reject option_ids). These
        // stay OFF the Web Push copy below, which has a hard 4 KB payload cap.
        let desktop_nudge = {
            let mut n = nudge.clone();
            if let Some(obj) = n.as_object_mut() {
                obj.insert(
                    "request_id".into(),
                    frame.get("request_id").cloned().unwrap_or(Value::Null),
                );
                obj.insert("tool".into(), tool.clone());
                obj.insert(
                    "options".into(),
                    frame.get("options").cloned().unwrap_or_else(|| json!([])),
                );
            }
            n
        };
        // Web Push for browsers/PWA (capped copy), user-scoped WS frame for the
        // desktop shell (no Push API in WKWebView) with the enriched copy.
        crate::api::notifications::spawn_notify_users_ws(state, approvers.clone(), desktop_nudge);
        crate::infra::web_push::spawn_push_to_users(state, approvers, nudge);
    }

    Ok(msg_id)
}

/// Detects form fields that ACP requires clients to reject as sensitive input.
fn elicitation_schema_is_sensitive(schema: &Value) -> bool {
    const TERMS: &[&str] = &[
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "private_key",
        "access_token",
        "refresh_token",
        "auth_token",
        "recovery_code",
        "credit_card",
        "card_number",
        "cvv",
    ];
    schema
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|properties| {
            properties.iter().any(|(name, field)| {
                let normalized_name = name.to_ascii_lowercase().replace(['-', ' '], "_");
                let prose = format!(
                    "{} {}",
                    field
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    field
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                )
                .to_ascii_lowercase();
                TERMS
                    .iter()
                    .any(|term| normalized_name == *term || prose.contains(&term.replace('_', " ")))
            })
        })
}

/// Returns true only for an ACP URL elicitation targeting this Gateway's MCP OAuth UI.
fn is_mcp_oauth_elicitation_url(target: &url::Url, issuer: &str) -> bool {
    url::Url::parse(issuer).is_ok_and(|issuer| {
        target.origin() == issuer.origin()
            && matches!(target.path(), "/oauth/authorize" | "/mcp-authorize")
    })
}

/// Persists ACP v1 form/URL elicitation as an ordinary channel message card.
async fn handle_elicitation_request_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
) -> Result<Uuid, &'static str> {
    let channel_id: Uuid = frame
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse().ok())
        .ok_or("missing channel_id")?;
    ensure_bot_channel_member(&state.db, bot.bot_id, channel_id).await?;
    let params = frame.get("params").cloned().ok_or("missing params")?;
    let mode = params
        .get("mode")
        .and_then(Value::as_str)
        .ok_or("missing mode")?;
    if !matches!(mode, "form" | "url") {
        return Err("unsupported elicitation mode");
    }
    if mode == "form"
        && params
            .get("requestedSchema")
            .is_some_and(elicitation_schema_is_sensitive)
    {
        return Err("sensitive fields are not allowed in form elicitation");
    }
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or("missing message")?;
    let initiating_user_id = frame
        .get("initiating_user_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    if let Some(initiating_user_id) = initiating_user_id {
        let request_scoped = params.get("requestId").is_some();
        if request_scoped
            && !matches!(
                frame.get("acp_request_id"),
                Some(Value::String(_) | Value::Number(_))
            )
        {
            return Err("request-scoped elicitation missing ACP request_id");
        }
        let origin_msg_id = frame
            .get("origin_msg_id")
            .and_then(Value::as_str)
            .ok_or("request-scoped elicitation missing origin_msg_id")?;
        let verified = sqlx::query_scalar!(
            r#"SELECT EXISTS(
                SELECT 1
                FROM messages AS m
                INNER JOIN channel_memberships AS cm
                    ON cm.channel_id = m.channel_id AND cm.member_id = m.sender_id
                WHERE m.msg_id = $1 AND m.channel_id = $2
                  AND m.sender_type = 'user' AND m.sender_id = $3
                  AND cm.member_type = 'user'
            ) AS "value!" "#,
            origin_msg_id,
            channel_id.to_string(),
            initiating_user_id,
        )
        .fetch_one(&state.db)
        .await
        .map_err(crate::gateway::log_db_err(
            "elicitation: verify initiating user",
        ))?;
        if !verified {
            return Err("elicitation initiating user could not be verified");
        }
    }
    let mut interaction_kind = "general";
    if mode == "url" {
        let raw_url = params
            .get("url")
            .and_then(Value::as_str)
            .ok_or("missing url")?;
        let url = url::Url::parse(raw_url).map_err(|_| "invalid elicitation URL")?;
        let secure = url.scheme() == "https" && url.host_str().is_some();
        let loopback = url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        if !(secure || loopback) {
            return Err("elicitation URL must use HTTPS");
        }
        if is_mcp_oauth_elicitation_url(&url, &state.config.mcp_authorization_issuer()) {
            if initiating_user_id.is_none() {
                return Err("MCP OAuth elicitation requires a verified initiating user");
            }
            interaction_kind = "mcp_oauth";
        }
    }

    let msg_id = Uuid::new_v4();
    let request_id = frame.get("request_id").cloned().unwrap_or(Value::Null);
    let turn = turns::activity(
        &state.db,
        bot.bot_id,
        channel_id,
        frame,
        Activity::Interaction,
    )
    .await?;
    let mut content_data = json!({
        "kind": "agent_bridge_elicitation",
        "interaction_kind": interaction_kind,
        "host_id": bot.host_id,
        "request_id": request_id,
        "task_id": frame.get("task_id").cloned().unwrap_or(Value::Null),
        "source_msg_id": frame.get("msg_id").cloned().unwrap_or(Value::Null),
        "origin_msg_id": frame.get("origin_msg_id").cloned().unwrap_or(Value::Null),
        "acp_request_id": frame.get("acp_request_id").cloned().unwrap_or(Value::Null),
        "initiating_user_id": frame.get("initiating_user_id").cloned().unwrap_or(Value::Null),
        "session_id": frame.get("session_id").cloned().unwrap_or(Value::Null),
        "mode": mode,
        "message": message,
        "requested_schema": params.get("requestedSchema").cloned().unwrap_or(Value::Null),
        "url": params.get("url").cloned().unwrap_or(Value::Null),
        "elicitation_id": params.get("elicitationId").cloned().unwrap_or(Value::Null),
        "tool_call_id": params.get("toolCallId").cloned().unwrap_or(Value::Null),
        "params": params,
        "resolved": false,
    });
    if let Some(turn) = &turn {
        turn.stamp(&mut content_data);
    }
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(crate::gateway::log_db_err("elicitation: begin"))?;
    let channel_seq =
        channel_seq::allocate(&mut tx, channel_id)
            .await
            .map_err(crate::gateway::log_db_err(
                "elicitation: allocate channel_seq",
            ))?;
    if let Some(turn) = &turn {
        turns::lock_execution(&mut tx, bot.bot_id, channel_id, &turn.execution_id)
            .await
            .map_err(|_| "turn is no longer active")?;
    }
    sqlx::query!(
        "INSERT INTO messages
         (msg_id, channel_id, sender_type, sender_id, content, msg_type,
          is_partial, content_data, file_ids, channel_seq,turn_id,session_id)
         VALUES ($1, $2, 'bot', $3, $4, 'elicitation', FALSE, $5::text::jsonb, '[]'::jsonb, $6,$7,$8)",
        msg_id.to_string(),
        channel_id.to_string(),
        bot.bot_id.to_string(),
        message,
        content_data.to_string(),
        channel_seq,
        turn.as_ref().map(|t|t.turn_id.as_str()),
        turn.as_ref().and_then(|t|t.session_id.as_deref()),
    )
    .execute(&mut *tx)
    .await
    .map_err(crate::gateway::log_db_err("elicitation: insert"))?;
    tx.commit()
        .await
        .map_err(crate::gateway::log_db_err("elicitation: commit"))?;

    if interaction_kind == "mcp_oauth" {
        sqlx::query!(
            "UPDATE hosts
             SET mcp_connection_state = 'action_required', mcp_state_updated_at = NOW(),
                 updated_at = NOW()
             WHERE host_id = $1 AND revoked_at IS NULL
               AND mcp_connection_state <> 'connected'",
            bot.host_id.to_string()
        )
        .execute(&state.db)
        .await
        .map_err(crate::gateway::log_db_err(
            "elicitation: mark MCP action required",
        ))?;
    }

    state
        .fanout
        .broadcast_channel(
            channel_id,
            bot_card_frame(
                channel_id,
                msg_id,
                Some(channel_seq),
                bot.bot_id,
                message,
                "elicitation",
                content_data,
            ),
        )
        .await;
    Ok(msg_id)
}

/// Finalizes a URL completion or connector-side timeout without racing a user response.
async fn handle_elicitation_terminal_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
    completed: bool,
) {
    let (field, value) = if completed {
        (
            "elicitation_id",
            frame.get("elicitation_id").and_then(Value::as_str),
        )
    } else {
        (
            "request_id",
            frame.get("request_id").and_then(Value::as_str),
        )
    };
    let Some(value) = value else {
        return;
    };
    let row = if completed {
        sqlx::query_as!(ElicitationRow,
            "UPDATE messages SET content_data = content_data || jsonb_build_object('resolved', true, 'status', 'completed')
             WHERE sender_id = $1 AND msg_type = 'elicitation'
               AND content_data ->> 'elicitation_id' = $2
               AND content_data ->> 'status' = 'accept'
             RETURNING msg_id, channel_id, channel_seq, content, content_data",
            bot.bot_id.to_string(),
            value,
        ).fetch_optional(&state.db)
        .await
    } else {
        sqlx::query_as!(ElicitationRow,
            "UPDATE messages SET content_data = content_data || jsonb_build_object('resolved', true, 'status', 'cancelled')
             WHERE sender_id = $1 AND msg_type = 'elicitation' AND content_data ->> $2 = $3
               AND COALESCE((content_data ->> 'resolved')::boolean, false) = false
             RETURNING msg_id, channel_id, channel_seq, content, content_data",
            bot.bot_id.to_string(),
            field,
            value,
        ).fetch_optional(&state.db)
        .await
    };
    if let Ok(Some(row)) = row {
        if let Ok(channel_id) = row.channel_id.parse::<Uuid>() {
            state.fanout.broadcast_channel(channel_id, WireFrame::channel(channel_id, "message", json!({
                "v": MESSAGE_SCHEMA_VERSION,
                "msg_id": row.msg_id,
                "channel_id": channel_id,
                "channel_seq": row.channel_seq.unwrap_or_default(),
                "sender_type":"bot", "sender_id":bot.bot_id,
                "content":row.content,
                "msg_type":"elicitation", "is_partial":false, "file_ids":[], "mentions":[], "files":[],
                "content_data":row.content_data.unwrap_or(Value::Null),
            }))).await;
        }
    }
}

/// Persist an ACP agent re-auth card and fan it out to the channel.
async fn handle_auth_required_frame(
    frame: &Value,
    state: &AppState,
    bot: &BotInfo,
) -> Result<Uuid, &'static str> {
    let channel_id: Uuid = frame
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse().ok())
        .ok_or("missing channel_id")?;
    ensure_bot_channel_member(&state.db, bot.bot_id, channel_id).await?;
    let agent_type: String = sqlx::query_scalar!(
        "SELECT bhb.agent_type
         FROM bot_host_bindings bhb
         WHERE bhb.host_id = $1 AND bhb.bot_id = $2",
        bot.host_id.to_string(),
        bot.bot_id.to_string()
    )
    .fetch_optional(&state.db)
    .await
    .map_err(crate::gateway::log_db_err(
        "auth_required: load agent profile",
    ))?
    .unwrap_or_else(|| "generic".to_string());
    let agent_profile = crate::domain::agent_catalog::profile(&agent_type);

    let method_id = frame
        .get("method_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or("missing method_id")?;
    let methods = frame
        .get("methods")
        .and_then(Value::as_array)
        .filter(|methods| !methods.is_empty())
        .ok_or("missing auth methods")?;
    if !methods
        .iter()
        .any(|method| method.get("method_id").and_then(Value::as_str) == Some(method_id))
    {
        return Err("recommended auth method was not advertised");
    }
    let name = frame
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Sign in required");
    let description = frame
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("This agent needs you to complete authentication, then tap I've signed in.");
    let content = if name == "Sign in required" {
        description.to_string()
    } else {
        format!("{name}\n\n{description}")
    };
    let msg_id = Uuid::new_v4();
    let turn = turns::activity(
        &state.db,
        bot.bot_id,
        channel_id,
        frame,
        Activity::Interaction,
    )
    .await?;
    let mut content_data = json!({
        "kind": "agent_bridge_auth_required",
        "request_id": frame.get("request_id").cloned().unwrap_or(Value::Null),
        "task_id": frame.get("task_id").cloned().unwrap_or(Value::Null),
        "source_msg_id": frame.get("msg_id").cloned().unwrap_or(Value::Null),
        "session_id": frame.get("session_id").cloned().unwrap_or(Value::Null),
        "provider_session_key": frame.get("provider_session_key").cloned().unwrap_or(Value::Null),
        "provider_session_id": frame.get("provider_session_id").cloned().unwrap_or(Value::Null),
        "method_id": method_id,
        "methods": methods,
        "name": name,
        "description": description,
        "link": frame.get("link").cloned().unwrap_or(Value::Null),
        "auth_type": frame.get("auth_type").cloned().unwrap_or(Value::Null),
        "agent_profile": agent_profile,
        "resolved": false,
        "bot_owner_id": bot.owner_id.clone(),
    });
    if let Some(turn) = &turn {
        turn.stamp(&mut content_data);
    }
    let content_data_for_db = content_data.to_string();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(crate::gateway::log_db_err("auth_required: begin tx"))?;
    let channel_seq =
        channel_seq::allocate(&mut tx, channel_id)
            .await
            .map_err(crate::gateway::log_db_err(
                "auth_required: allocate channel_seq",
            ))?;
    if let Some(turn) = &turn {
        turns::lock_execution(&mut tx, bot.bot_id, channel_id, &turn.execution_id)
            .await
            .map_err(|_| "turn is no longer active")?;
    }
    sqlx::query!(
        "INSERT INTO messages
            (msg_id, channel_id, sender_type, sender_id, content, msg_type,
             is_partial, content_data, file_ids, channel_seq,turn_id,session_id)
         VALUES ($1, $2, 'bot', $3, $4, 'auth_required', FALSE, $5::text::jsonb, '[]'::jsonb, $6,$7,$8)",
        msg_id.to_string(),
        channel_id.to_string(),
        bot.bot_id.to_string(),
        &content,
        &content_data_for_db,
        channel_seq,
        turn.as_ref().map(|t|t.turn_id.as_str()),
        turn.as_ref().and_then(|t|t.session_id.as_deref()),
    )
    .execute(&mut *tx)
    .await
    .map_err(crate::gateway::log_db_err("auth_required: insert message"))?;
    tx.commit()
        .await
        .map_err(crate::gateway::log_db_err("auth_required: commit tx"))?;

    if let Some(owner) = bot
        .owner_id
        .as_deref()
        .and_then(|raw| raw.parse::<Uuid>().ok())
    {
        crate::notify::push_to_user(
            state,
            owner,
            crate::notify::PushKind::PermissionRequest {
                channel_id,
                request_id: frame
                    .get("request_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                bot_name: bot
                    .display_name
                    .clone()
                    .unwrap_or_else(|| bot.username.clone()),
                title: name.to_string(),
                approve_option_id: Some("retry".to_string()),
                reject_option_id: Some("cancel".to_string()),
            },
        );
    }

    let wire = bot_card_frame(
        channel_id,
        msg_id,
        Some(channel_seq),
        bot.bot_id,
        &content,
        "auth_required",
        content_data,
    );
    state.fanout.broadcast_channel(channel_id, wire).await;
    Ok(msg_id)
}

async fn handle_auth_cancel_frame(frame: &Value, state: &AppState, bot: &BotInfo) {
    let Some(request_id) = frame.get("request_id").and_then(Value::as_str) else {
        return;
    };
    let reason = frame
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("timeout");
    let pending = match crate::domain::approval::find_pending_by_request_id_of_type(
        &state.db,
        request_id,
        "auth_required",
    )
    .await
    {
        Ok(Some(p)) => p,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, request_id, "auth_cancel: lookup failed");
            return;
        }
    };
    if pending.bot_id != bot.bot_id
        || pending
            .content_data
            .get("resolved")
            .and_then(Value::as_bool)
            == Some(true)
    {
        return;
    }
    let now = chrono::Utc::now().to_rfc3339();
    let patch = json!({
        "resolved": true,
        "resolved_kind": reason,
        "resolved_at": now,
        "chosen_action": "cancel",
    });
    if let Ok(true) = crate::domain::approval::patch_content_data_if_unresolved(
        &state.db,
        pending.msg_id,
        patch.clone(),
    )
    .await
    {
        let mut content_data = pending.content_data.clone();
        if let (Value::Object(target), Value::Object(src)) = (&mut content_data, &patch) {
            for (k, v) in src {
                target.insert(k.clone(), v.clone());
            }
        }
        let wire = bot_card_frame(
            pending.channel_id,
            pending.msg_id,
            pending.channel_seq,
            pending.bot_id,
            &pending.content,
            "auth_required",
            content_data,
        );
        state
            .fanout
            .broadcast_channel(pending.channel_id, wire)
            .await;
        tracing::info!(request_id, reason, "auth_required card finalized");
    }
}

/// Finalize a still-pending approval card after the connector reported the ACP
/// request reached a terminal state locally (timeout / cancel) with no human
/// decision. Idempotent: skips cards already resolved by a human.
async fn handle_permission_cancel_frame(frame: &Value, state: &AppState, bot: &BotInfo) {
    let Some(request_id) = frame.get("request_id").and_then(Value::as_str) else {
        return;
    };
    let reason = frame
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("timeout");

    let pending =
        match crate::domain::approval::find_pending_by_request_id(&state.db, request_id).await {
            Ok(Some(p)) => p,
            Ok(None) => return, // never forwarded, or already swept
            Err(e) => {
                tracing::warn!(error = %e, request_id, "permission_cancel: lookup failed");
                return;
            }
        };
    // Only this bot's own requests; and skip if a human already resolved it.
    if pending.bot_id != bot.bot_id
        || pending
            .content_data
            .get("resolved")
            .and_then(Value::as_bool)
            == Some(true)
    {
        return;
    }

    // Shared finalize (atomic CAS + audit + trace + broadcast); identical to the
    // server-side TTL sweeper so the two paths can never diverge.
    if crate::gateway::approval_sweeper::finalize_expired(state, &pending, reason).await {
        tracing::info!(request_id, reason, "permission card finalized as expired");
    }
}

/// Channel `message` frame for a committed bot card (permission / elicitation /
/// auth_required). One shape so the card frames cannot drift apart.
pub(crate) fn bot_card_frame(
    channel_id: Uuid,
    msg_id: Uuid,
    channel_seq: Option<i64>,
    bot_id: Uuid,
    content: &str,
    msg_type: &str,
    content_data: Value,
) -> WireFrame {
    WireFrame::channel(
        channel_id,
        "message",
        json!({
            "v": MESSAGE_SCHEMA_VERSION,
            "msg_id": msg_id,
            "channel_id": channel_id,
            "channel_seq": channel_seq,
            "sender_type": "bot",
            "sender_id": bot_id,
            "content": content,
            "msg_type": msg_type,
            "is_partial": false,
            "reply_to_msg_id": null,
            "file_ids": [],
            "mentions": [],
            "files": [],
            "content_data": content_data,
        }),
    )
}

async fn ensure_bot_channel_member(
    db: &PgPool,
    bot_id: Uuid,
    channel_id: Uuid,
) -> Result<(), &'static str> {
    let is_member = sqlx::query!(
        "SELECT EXISTS(
            SELECT 1 AS present FROM channel_memberships
            WHERE channel_id = $1 AND member_id = $2 AND member_type = 'bot'
        ) AS ok",
        channel_id.to_string(),
        bot_id.to_string(),
    )
    .fetch_one(db)
    .await
    .map_err(crate::gateway::log_db_err(
        "ensure_bot_channel_member: select membership exists",
    ))?
    .ok
    .unwrap_or(false);

    if is_member {
        Ok(())
    } else {
        Err("bot is not a member of the target channel")
    }
}

/// Resolve the channel a bot's message belongs to (bot-scoped). Used post-`handle_done`
/// to target the turn-complete `board_signal`: `handle_done` already verified the bot
/// owns `msg_id` but consumes its channel_id internally, and the message is now
/// finalized (so `verify_ownership` can no longer be reused), so we re-derive it here.
async fn channel_of_bot_message(db: &PgPool, bot_id: Uuid, msg_id: Uuid) -> Option<Uuid> {
    sqlx::query!(
        "SELECT channel_id FROM messages
         WHERE msg_id = $1 AND sender_id = $2 AND sender_type = 'bot'",
        msg_id.to_string(),
        bot_id.to_string(),
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .and_then(|row| row.channel_id.parse::<Uuid>().ok())
}

fn client_msg_id(frame: &Value) -> Option<String> {
    frame
        .get("client_msg_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

// send_ack / terminal_ack / error constructors live in gateway::bridge_frames
// so their bytes are pinned by the shared golden fixtures.

fn server_capabilities(state: &AppState) -> Value {
    let mut caps = json!({
        "auth": ["authorization_bearer", "auth_frame"],
        "task_stream": "control",
        "runtime_session_control": true,
        "send_ack": true,
        "terminal_ack": true,
        "terminal_replay": true,
        "task_acceptance": true,
        "resume": "ack_only",
        // A limits object: the connector skips images the gateway would reject
        // instead of sending them across the socket first.
        "file_upload": { "max_bytes": crate::resource::files::MAX_DELIVER_BYTES },
        "acp_security": true,
        // Signed bots sign a stream's first Delta; later Delta on the same data
        // connection omit acp_capability. Done/Error stay signed per frame.
        "delta_capability": "first_per_stream",
    });
    // Advertise the release version this gateway serves via its download proxy
    // so an opted-in connector can self-update. Absent when the operator pins
    // nothing (proxy then tracks "latest", whose version the gateway can't know
    // without polling GitHub — connectors treat absence as "no update signal").
    if let Some(v) = &state.config.connector_release_version {
        caps["latest_connector_version"] = json!(v);
    }
    if let Some(modes) = &state.config.mcp_allowed_delivery_modes {
        caps["mcp_allowed_modes"] = json!(modes);
    }
    caps
}

// ── 鉴权：Authorization Bearer 或首帧 auth ─────────────────────────────────────

#[derive(Debug)]
enum AuthFailure {
    InvalidToken,
    BotUnavailable,
}

fn connect_limiter() -> &'static crate::infra::ratelimit::FixedWindowLimiter {
    crate::infra::ratelimit::bridge_connect_limiter()
}

/// Rate-limit key for one connecting host, resolved the same way every other
/// public endpoint resolves it (peer address unless the deploy trusts a proxy).
fn connect_key(
    headers: &HeaderMap,
    connect_info: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    state: &AppState,
) -> String {
    crate::infra::ratelimit::client_key(
        headers,
        connect_info.map(|axum::extract::ConnectInfo(addr)| addr),
        state.config.trust_proxy_headers,
    )
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

async fn auth_bot(
    socket: &mut WebSocket,
    state: &AppState,
    header_token: Option<String>,
    binding_id: Option<&str>,
) -> Option<BotInfo> {
    if let Some(token) = header_token {
        return match resolve_host(&state.db, &token, binding_id, None).await {
            Ok(bot) => Some(bot),
            Err(AuthFailure::BotUnavailable) => {
                close(socket, CLOSE_BOT_UNAVAILABLE, "bot is not online").await;
                None
            }
            Err(AuthFailure::InvalidToken) => {
                close(socket, CLOSE_AUTH_FAIL, "invalid or revoked token").await;
                None
            }
        };
    }

    use tokio::time::{sleep, Duration};

    let timeout = sleep(Duration::from_secs(10));
    tokio::pin!(timeout);

    loop {
        tokio::select! {
            _ = &mut timeout => {
                close(socket, CLOSE_AUTH_FAIL, "auth timeout").await;
                return None;
            }
            msg = socket.recv() => {
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Ping(d))) => {
                        let _ = socket.send(Message::Pong(d)).await;
                        continue;
                    }
                    _ => return None,
                };

                let frame: Value = match serde_json::from_str(&text) {
                    Ok(v) => v,
                    Err(_) => continue,
                };

                if frame.get("type").and_then(Value::as_str) != Some("auth") {
                    close(socket, CLOSE_AUTH_FAIL, "first JSON frame must be auth").await;
                    return None;
                }

                // Protocol negotiation, checked BEFORE the token hits the DB: the
                // auth frame states the connector's bridge protocol version
                // (absent ⇒ v1, the legacy default). Reject anything else with a
                // 4400 close whose reason names the supported version — the
                // connector-facing half of the handshake; the connector already
                // strictly validates the gateway's hello (ensure_supported_version).
                // NOTE: header-Bearer auth carries no auth frame; those connectors
                // are covered by their own hello-side check.
                let peer_version = frame
                    .get("bridge_protocol_version")
                    .or_else(|| frame.get("v"))
                    .and_then(Value::as_u64)
                    .unwrap_or(BRIDGE_PROTOCOL_VERSION as u64);
                if peer_version != BRIDGE_PROTOCOL_VERSION as u64 {
                    tracing::warn!(
                        version = peer_version,
                        connector = ?frame.get("connector"),
                        "rejecting connector with unsupported bridge protocol version"
                    );
                    close(
                        socket,
                        CLOSE_PROTOCOL_ERROR,
                        &format!(
                            "unsupported bridge protocol version {peer_version}; supported: {BRIDGE_PROTOCOL_VERSION}"
                        ),
                    )
                    .await;
                    return None;
                }

                let token = match frame.get("token").and_then(Value::as_str) {
                    Some(t) => t.to_string(),
                    None => {
                        close(socket, CLOSE_AUTH_FAIL, "missing auth token").await;
                        return None;
                    }
                };

                let connector = frame.get("connector");
                let selector = match frame.get("binding_id") {
                    None => binding_id,
                    Some(Value::String(id)) if binding_id.is_none_or(|value| value == id) => Some(id.as_str()),
                    Some(_) => {
                        close(socket, CLOSE_AUTH_FAIL, "invalid binding_id").await;
                        return None;
                    }
                };
                match resolve_host(&state.db, &token, selector, connector).await {
                    Ok(bot) => return Some(bot),
                    Err(AuthFailure::BotUnavailable) => {
                        close(socket, CLOSE_BOT_UNAVAILABLE, "bot is not online").await;
                        return None;
                    }
                    Err(AuthFailure::InvalidToken) => {
                        close(socket, CLOSE_AUTH_FAIL, "invalid or revoked token").await;
                        return None;
                    }
                }
            }
        }
    }
}

/// Resolve one active, non-revoked connector host and its Bot identity.
/// Bot tokens are intentionally not accepted: otherwise a legacy shared token
/// could bypass per-host revocation and active/standby enforcement.
async fn resolve_host(
    db: &PgPool,
    credential: &str,
    binding_id: Option<&str>,
    connector: Option<&Value>,
) -> Result<BotInfo, AuthFailure> {
    let credential_hash = hash_host_credential(credential);

    let Some(row) = host_bindings::authenticate(db, &credential_hash, None, binding_id)
        .await
        .map_err(|_| AuthFailure::InvalidToken)?
    else {
        // Preserve the distinct unavailable close for a known disabled device.
        let known = host_bindings::known_credential(db, &credential_hash)
            .await
            .unwrap_or(false);
        return Err(if known {
            AuthFailure::BotUnavailable
        } else {
            AuthFailure::InvalidToken
        });
    };
    let bot_id: Uuid = row.bot_id.parse().map_err(|_| AuthFailure::InvalidToken)?;
    let host_id: Uuid = row.host_id.parse().map_err(|_| AuthFailure::InvalidToken)?;
    let binding_config = row.binding_config;
    let connector_version = connector
        .and_then(|value| value.get("version"))
        .and_then(Value::as_str);
    let connected = host_bindings::record_connection(
        db,
        host_id,
        &row.binding_id,
        &credential_hash,
        connector_version,
    )
    .await
    .map_err(|_| AuthFailure::InvalidToken)?;
    if !connected {
        return Err(AuthFailure::BotUnavailable);
    }
    let provider_account_id = resolve_bot_provider_account_id(binding_config.as_ref())
        .unwrap_or_else(|| bot_id.to_string());
    // H6 (non-breaking): honor an explicit require_capability, else enforce only
    // when the bot has an active capability delegation. A bot that never opted
    // into signed capabilities keeps working with an unsigned data plane.
    let require_capability = match resolve_bot_require_capability(binding_config.as_ref()) {
        Some(explicit) => explicit,
        None => bot_has_active_delegation(db, &bot_id).await,
    };
    Ok(BotInfo {
        bot_id,
        host_id,
        credential_hash,
        binding_id: row
            .binding_id
            .parse()
            .map_err(|_| AuthFailure::InvalidToken)?,
        provider_account_id,
        username: row.username,
        display_name: row.display_name,
        require_capability,
        acp_security: resolve_bot_acp_security(binding_config.as_ref()),
        connector_config: resolve_bot_connector_config(binding_config.as_ref()),
        owner_id: row.owner_id,
    })
}

/// Explicit `acp_security.require_capability` setting, or None when unset. When
/// None the gateway defaults to "enforce iff the bot has an active capability
/// delegation" (see resolve_bot): bots that opted into signed capabilities are
/// fail-closed, bots that never did keep working unsigned (audit H6,
/// non-breaking rollout).
fn resolve_bot_require_capability(binding_config: Option<&Value>) -> Option<bool> {
    binding_config
        .and_then(|cfg| cfg.get("acp_security"))
        .and_then(|acp| acp.get("require_capability"))
        .and_then(Value::as_bool)
}

/// Whether a bot has at least one active (non-revoked, in-status, non-expired,
/// not uses-exhausted) capability delegation.
async fn bot_has_active_delegation(db: &PgPool, bot_id: &Uuid) -> bool {
    sqlx::query!(
        "SELECT EXISTS(
            SELECT 1 AS present FROM acp_capability_delegations
            WHERE bot_id = $1
              AND revoked = FALSE
              AND status = 'active'
              AND (expires_at IS NULL OR expires_at > NOW())
              AND (max_uses IS NULL OR use_count < max_uses)
        ) AS ok",
        bot_id.to_string(),
    )
    .fetch_one(db)
    .await
    .ok()
    .and_then(|row| row.ok)
    .unwrap_or(false)
}

fn resolve_bot_provider_account_id(binding_config: Option<&Value>) -> Option<String> {
    let top = binding_config?;

    fn trim_or_none(value: &Value) -> Option<String> {
        let value = value.as_str()?.trim();
        if value.is_empty() {
            return None;
        }
        Some(value.to_string())
    }

    const KEYS: [&str; 6] = [
        "provider_account_id",
        "provider_account",
        "account_id",
        "account",
        "agent_id",
        "id",
    ];

    if let Some(acp) = top.get("acp").and_then(Value::as_object) {
        for key in KEYS {
            if let Some(v) = acp.get(key).and_then(trim_or_none) {
                return Some(v);
            }
        }
    }

    for key in KEYS {
        if let Some(v) = top.get(key).and_then(trim_or_none) {
            return Some(v);
        }
    }

    None
}

fn resolve_bot_connector_config(binding_config: Option<&Value>) -> Option<Value> {
    binding_config
        .and_then(|cfg| cfg.get("connector_control"))
        .filter(|value| value.is_object())
        .cloned()
}

fn resolve_bot_acp_security(binding_config: Option<&Value>) -> Option<Value> {
    let acp_security = binding_config?
        .as_object()?
        .get("acp_security")?
        .as_object()?;

    let mode = acp_security
        .get("mode")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("X25519-ECDH");
    let algorithm = acp_security
        .get("algorithm")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("AES-256-GCM");
    let allow_plaintext_fallback = acp_security
        .get("allow_plaintext_fallback")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let require_capability = acp_security
        .get("require_capability")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Some(json!({
        "enabled": acp_security.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        "mode": mode,
        "algorithm": algorithm,
        "allow_plaintext_fallback": allow_plaintext_fallback,
        "require_capability": require_capability,
        "phase": "negotiated",
    }))
}

/// Fan the connector's `workspace_event` file-change push out to browsers as a
/// signal-only `workspace_signal` frame. The frame is bot-scoped (the WS is already
/// authenticated as `bot`), so we look up every channel the bot belongs to and
/// broadcast `{bot_id, root, paths}` — no file content, recipients re-fetch through
/// their own authorized workspace REST reads. `kind` is advisory only.
async fn handle_workspace_event_frame(frame: &Value, state: &AppState, bot: &BotInfo) {
    let root = frame.get("root").cloned().unwrap_or(Value::Null);
    let paths = frame.get("paths").cloned().unwrap_or_else(|| json!([]));

    let channels: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT channel_id FROM channel_memberships
         WHERE member_id = $1 AND member_type = 'bot'",
        bot.bot_id.to_string(),
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .filter_map(|s| Uuid::parse_str(&s).ok())
    .collect();

    for cid in channels {
        let wire = WireFrame::channel(
            cid,
            "workspace_signal",
            json!({
                "bot_id": bot.bot_id.to_string(),
                "root": root,
                "paths": paths,
            }),
        );
        state.fanout.broadcast_channel(cid, wire).await;
    }
}

async fn load_memberships(db: &PgPool, bot_id: Uuid) -> Vec<Value> {
    let rows = sqlx::query!(
        "SELECT cm.channel_id, c.name
         FROM channel_memberships cm
         JOIN channels c ON c.channel_id = cm.channel_id
         WHERE cm.member_id = $1 AND cm.member_type = 'bot'",
        bot_id.to_string(),
    )
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.iter()
        .map(|r| {
            json!({
                "channel_id": r.channel_id.clone(),
                "channel_name": r.name.clone(),
            })
        })
        .collect()
}

// ── 辅助 ──────────────────────────────────────────────────────────────────────

async fn ws_send(socket: &mut WebSocket, value: &Value) -> Result<(), ()> {
    let json = serde_json::to_string(value).map_err(|_| ())?;
    socket.send(Message::Text(json)).await.map_err(|_| ())
}

async fn close(socket: &mut WebSocket, code: u16, reason: &str) {
    let _ = socket
        .send(Message::Close(Some(axum::extract::ws::CloseFrame {
            code,
            reason: reason.to_string().into(),
        })))
        .await;
}

#[cfg(test)]
mod elicitation_url_tests {
    use super::is_mcp_oauth_elicitation_url;

    #[test]
    fn only_same_origin_mcp_oauth_urls_get_product_presentation() {
        let issuer = "https://cheers.example";
        let authorize =
            url::Url::parse("https://cheers.example/oauth/authorize?client_id=public&state=opaque")
                .expect("valid URL");
        assert!(is_mcp_oauth_elicitation_url(&authorize, issuer));

        let consent = url::Url::parse("https://cheers.example/mcp-authorize?request=opaque")
            .expect("valid URL");
        assert!(is_mcp_oauth_elicitation_url(&consent, issuer));

        let lookalike =
            url::Url::parse("https://cheers.example.evil.test/oauth/authorize").expect("valid URL");
        assert!(!is_mcp_oauth_elicitation_url(&lookalike, issuer));

        let unrelated = url::Url::parse("https://cheers.example/settings").expect("valid URL");
        assert!(!is_mcp_oauth_elicitation_url(&unrelated, issuer));
    }
}
