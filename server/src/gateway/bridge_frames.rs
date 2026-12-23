//! Every frame the gateway sends to a connector over the Agent Bridge WS,
//! as named constructors in one place.
//!
//! These used to be inline `json!` blocks scattered across ws/agent_bridge.rs,
//! dispatcher.rs and the api/ handlers, which is how field-name drift crept in
//! (the connector sent `ready.connector_version`, the gateway read
//! `plugin_version`). Each constructor is pinned to a golden fixture under
//! `packages/cheers-acp-connector-rs/bridge-protocol/fixtures/` — the same
//! files the connector's serde tests parse — so both ends agree on the exact
//! bytes. Change a frame ⇒ the fixture test fails ⇒ regen with
//! `CHEERS_REGEN_FIXTURES=1 cargo test` and prove wire-safety in the PR.
//!
//! Wire-compat notes (do NOT "normalize" without a fleet version floor):
//! - `cancel` / `workspace_req` / `pong` carry no `v` field.
//! - `hello` carries both `v` and `bridge_protocol_version` (same value), and
//!   `session_id` == `connection_id`.
//! - `config_update.settings` keys are camelCase — that IS the contract
//!   (`ConnectorControlSettings` on the connector side).
//! - the `task` frame intentionally duplicates `msg_id`==`trigger_msg_id` and
//!   repeats session identifiers in the nested `session{}` ref.

use cheers_bridge_protocol as proto;
use serde_json::{json, Value};
use uuid::Uuid;

/// Serialize a typed protocol frame at the existing `Value` send seams
/// (`ws_send` / `dispatch_task` / `send_data` are unchanged). Infallible for
/// these types; the exact bytes are pinned by the fixture tests below.
pub(crate) fn frame_value<T: serde::Serialize>(frame: &T) -> Value {
    serde_json::to_value(frame).expect("bridge frame serializes")
}

/// Agent Bridge protocol version stamped into (most) gateway frames and
/// validated against the connector's `auth` frame — re-exported from the
/// shared crate so both ends can only ever disagree at compile time.
pub(crate) use cheers_bridge_protocol::BRIDGE_PROTOCOL_VERSION;

/// Control-stream `hello` — the first frame after auth, carrying the bot's
/// identity, channel membership snapshot, persisted connector_control config
/// and the gateway's capability advertisement.
#[allow(clippy::too_many_arguments)]
pub(crate) fn control_hello_frame(
    bot_id: Uuid,
    host_id: Uuid,
    binding_id: Uuid,
    bot_username: &str,
    bot_display_name: Option<&str>,
    connection_id: Uuid,
    memberships: Value,
    connector_config: Option<&Value>,
    server_capabilities: Value,
    mcp_url: &str,
    acp_security: Option<&Value>,
) -> Value {
    let mut hello = json!({
        "type": "hello",
        "v": BRIDGE_PROTOCOL_VERSION,
        "bridge_protocol_version": BRIDGE_PROTOCOL_VERSION,
        "stream": "control",
        "bot_id": bot_id,
        "host_id": host_id,
        "binding_id": binding_id,
        "bot_username": bot_username,
        "bot_display_name": bot_display_name,
        "connection_id": connection_id,
        "session_id": connection_id,
        "memberships": memberships,
        "connector_config": connector_config,
        "server_capabilities": server_capabilities,
        "mcp_url": mcp_url,
    });
    if let Some(acp_security) = acp_security {
        hello["acp_security"] = acp_security.clone();
    }
    hello
}

/// Data-stream `hello`. `last_event_seq` is fixed 0 until event-log replay
/// exists (resume is ack-only, see `resume_ack_frame`).
pub(crate) fn data_hello_frame(
    bot_id: Uuid,
    host_id: Uuid,
    binding_id: Uuid,
    connection_id: Uuid,
    server_capabilities: Value,
    acp_security: Option<&Value>,
) -> Value {
    let mut hello = json!({
        "type": "hello",
        "v": BRIDGE_PROTOCOL_VERSION,
        "bridge_protocol_version": BRIDGE_PROTOCOL_VERSION,
        "stream": "data",
        "bot_id": bot_id,
        "host_id": host_id,
        "binding_id": binding_id,
        "connection_id": connection_id,
        "session_id": connection_id,
        "last_event_seq": 0,
        "server_capabilities": server_capabilities,
    });
    if let Some(acp_security) = acp_security {
        hello["acp_security"] = acp_security.clone();
    }
    hello
}

/// Bot-wide `config_update` push (owner posture / config-option overrides).
/// The settings' camelCase wire keys are the contract, encoded once in
/// `proto::ConnectorControlSettings`; the connector re-clamps via its L0 policy.
pub(crate) fn config_update_frame(settings: proto::ConnectorControlSettings) -> Value {
    frame_value(&proto::ControlInbound::ConfigUpdate {
        v: BRIDGE_PROTOCOL_VERSION,
        revision: None,
        settings: Some(settings),
        updated_at: None,
    })
}

/// Tells a connector whether its `direct` Agent picked up a renewed MCP token
/// (`gateway::mcp_delivery`).
pub(crate) fn mcp_delivery_observed_frame(
    channel_id: String,
    agent: String,
    header_refresh: bool,
) -> Value {
    frame_value(&proto::ControlInbound::McpDeliveryObserved {
        v: BRIDGE_PROTOCOL_VERSION,
        channel_id,
        agent,
        header_refresh,
    })
}

/// App-level heartbeat reply. Deliberately version-less (wire-compat).
pub(crate) fn pong_frame() -> Value {
    frame_value(&proto::DataInbound::Pong)
}

/// Resume acknowledgement: no event-log replay exists, so `replayed` is always
/// 0 and the connector re-syncs via channel.activity.read.
pub(crate) fn resume_ack_frame(up_to_seq: i64) -> Value {
    frame_value(&proto::DataInbound::ResumeAck {
        v: BRIDGE_PROTOCOL_VERSION,
        replayed: 0,
        up_to_seq: up_to_seq.max(0) as u64,
    })
}

pub(crate) fn send_ack_ok(
    client_msg_id: &str,
    message_id: Uuid,
    finalized_placeholder: bool,
) -> Value {
    frame_value(&proto::DataInbound::SendAck {
        v: BRIDGE_PROTOCOL_VERSION,
        client_msg_id: client_msg_id.to_string(),
        ok: true,
        message_id: Some(message_id.to_string()),
        finalized_placeholder: Some(finalized_placeholder),
        permission_resolution: None,
        error: None,
        code: None,
    })
}

pub(crate) fn send_ack_err(client_msg_id: &str, code: &str, error: &str) -> Value {
    frame_value(&proto::DataInbound::SendAck {
        v: BRIDGE_PROTOCOL_VERSION,
        client_msg_id: client_msg_id.to_string(),
        ok: false,
        message_id: None,
        finalized_placeholder: None,
        permission_resolution: None,
        error: Some(error.to_string()),
        code: Some(code.to_string()),
    })
}

/// Ack a stored `file_upload`. `file` is the `channel.files.create` result.
pub(crate) fn file_upload_ack_ok(client_file_id: &str, file: &Value) -> Value {
    let field = |key: &str| file.get(key).and_then(Value::as_str).map(str::to_string);
    frame_value(&proto::DataInbound::FileUploadAck {
        v: BRIDGE_PROTOCOL_VERSION,
        client_file_id: Some(client_file_id.to_string()),
        ok: true,
        file_id: field("file_id"),
        filename: field("filename"),
        content_type: field("content_type"),
        size_bytes: file.get("size_bytes").and_then(Value::as_u64),
        preview_url: None,
        download_url: field("download_url"),
        error: None,
        code: None,
    })
}

pub(crate) fn file_upload_ack_err(client_file_id: Option<&str>, code: &str, error: &str) -> Value {
    frame_value(&proto::DataInbound::FileUploadAck {
        v: BRIDGE_PROTOCOL_VERSION,
        client_file_id: client_file_id.map(str::to_string),
        ok: false,
        file_id: None,
        filename: None,
        content_type: None,
        size_bytes: None,
        preview_url: None,
        download_url: None,
        error: Some(error.to_string()),
        code: Some(code.to_string()),
    })
}

pub(crate) fn terminal_ack_ok(client_msg_id: &str, msg_id: Uuid) -> Value {
    frame_value(&proto::DataInbound::TerminalAck {
        v: BRIDGE_PROTOCOL_VERSION,
        client_msg_id: client_msg_id.to_string(),
        ok: true,
        msg_id: Some(msg_id.to_string()),
        queued: None,
        job_id: None,
        error: None,
        code: None,
        retryable: None,
    })
}

pub(crate) fn terminal_ack_err(
    client_msg_id: &str,
    code: &str,
    error: &str,
    retryable: bool,
) -> Value {
    frame_value(&proto::DataInbound::TerminalAck {
        v: BRIDGE_PROTOCOL_VERSION,
        client_msg_id: client_msg_id.to_string(),
        ok: false,
        msg_id: None,
        queued: None,
        job_id: None,
        error: Some(error.to_string()),
        code: Some(code.to_string()),
        retryable: Some(retryable),
    })
}

pub(crate) fn bridge_error(code: &str, detail: &str) -> Value {
    frame_value(&proto::DataInbound::Error {
        error: proto::BridgeErrorFrame {
            v: BRIDGE_PROTOCOL_VERSION,
            code: code.to_string(),
            detail: Some(detail.to_string()),
            request_id: None,
            client_msg_id: None,
            msg_id: None,
            retryable: None,
        },
    })
}

/// Delta capability rejection naming the stream, so a per-stream signer signs
/// that stream's next Delta again instead of losing the rest of the stream.
pub(crate) fn delta_capability_error(code: &str, detail: &str, msg_id: Uuid) -> Value {
    frame_value(&proto::DataInbound::Error {
        error: proto::BridgeErrorFrame {
            v: BRIDGE_PROTOCOL_VERSION,
            code: code.to_string(),
            detail: Some(detail.to_string()),
            request_id: None,
            client_msg_id: None,
            msg_id: Some(msg_id.to_string()),
            retryable: Some(true),
        },
    })
}

/// Interrupt an in-flight turn (⏹). Version-less by contract.
pub(crate) fn cancel_frame(placeholder_msg_id: Uuid, reason: &str) -> Value {
    frame_value(&proto::ControlInbound::Cancel {
        msg_id: placeholder_msg_id.to_string(),
        reason: Some(reason.to_string()),
    })
}

/// Session lifecycle control (`attach`, `terminate`, …), answered by a
/// `runtime_session_control_ack` carrying the same `request_id`.
pub(crate) fn runtime_session_control_frame(
    request_id: &str,
    action: &str,
    session: proto::RuntimeSessionControlSession,
    reason: Option<&str>,
) -> Value {
    frame_value(&proto::ControlInbound::RuntimeSessionControl {
        v: BRIDGE_PROTOCOL_VERSION,
        request_id: request_id.to_string(),
        action: action.to_string(),
        session,
        runtime: proto::RuntimeDescriptor {
            protocol: "acp".to_string(),
            name: None,
            version: None,
            provider_session_id: None,
            config: None,
            extra: Default::default(),
        },
        reason: reason.map(str::to_string),
        deadline_ms: None,
    })
}

/// Session-targeted ACP `session/set_mode` (value-gated by the connector's L0
/// allowed_modes envelope).
pub(crate) fn mode_set_frame(
    request_id: &str,
    provider_session_key: &str,
    mode: &str,
    session_config: Option<proto::SessionConfigOverrides>,
) -> Value {
    frame_value(&proto::ControlInbound::ModeSet {
        v: BRIDGE_PROTOCOL_VERSION,
        request_id: request_id.to_string(),
        session_id: None,
        provider_session_key: Some(provider_session_key.to_string()),
        mode: mode.to_string(),
        session_config,
        updated_at: None,
    })
}

/// Session-targeted ACP `session/set_config_option`.
pub(crate) fn config_option_set_frame(
    request_id: &str,
    provider_session_key: &str,
    config_id: &str,
    value: &str,
    session_config: Option<proto::SessionConfigOverrides>,
) -> Value {
    frame_value(&proto::ControlInbound::ConfigOptionSet {
        v: BRIDGE_PROTOCOL_VERSION,
        request_id: request_id.to_string(),
        session_id: None,
        provider_session_key: Some(provider_session_key.to_string()),
        config_id: config_id.to_string(),
        value: value.to_string(),
        session_config,
        updated_at: None,
    })
}

/// Human decision on a forwarded `permission_request`, correlated by
/// `request_id`.
pub(crate) fn permission_resolution_frame(
    request_id: &str,
    message_id: &str,
    resolution: &str,
    option_id: &str,
    resolved_by: &str,
    resolved_at: &str,
) -> Value {
    frame_value(&proto::ControlInbound::PermissionResolution {
        v: BRIDGE_PROTOCOL_VERSION,
        resolution: proto::PermissionResolution {
            request_id: request_id.to_string(),
            message_id: Some(message_id.to_string()),
            resolution: resolution.to_string(),
            option_id: Some(option_id.to_string()),
            resolved_by: Some(resolved_by.to_string()),
            resolved_at: Some(resolved_at.to_string()),
            extra: Default::default(),
        },
    })
}

/// Authenticated user response to an ACP v1 elicitation.
pub(crate) fn elicitation_resolution_frame(
    request_id: &str,
    message_id: &str,
    action: &str,
    content: Option<Value>,
    resolved_by: &str,
    resolved_at: &str,
) -> Value {
    frame_value(&proto::ControlInbound::ElicitationResolution {
        v: BRIDGE_PROTOCOL_VERSION,
        resolution: proto::ElicitationResolution {
            request_id: request_id.to_string(),
            action: action.to_string(),
            content,
            message_id: Some(message_id.to_string()),
            resolved_by: Some(resolved_by.to_string()),
            resolved_at: Some(resolved_at.to_string()),
            extra: Default::default(),
        },
    })
}

/// Human acknowledgment of a forwarded `auth_required` card.
pub(crate) fn auth_acknowledged_frame(
    request_id: &str,
    message_id: &str,
    action: &str,
    method_id: Option<String>,
    resolved_by: &str,
    resolved_at: &str,
) -> Value {
    frame_value(&proto::ControlInbound::AuthAcknowledged {
        v: BRIDGE_PROTOCOL_VERSION,
        request_id: request_id.to_string(),
        action: action.to_string(),
        method_id,
        message_id: Some(message_id.to_string()),
        resolved_by: Some(resolved_by.to_string()),
        resolved_at: Some(resolved_at.to_string()),
    })
}

/// The op-specific keys a `workspace_req` may carry (`write` payloads, git
/// pagination, watch ids). `deny_unknown_fields`: a typo'd key from an api/
/// caller is now a loud error instead of a silently-dropped field.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkspaceReqExtra {
    remote_execution: Option<proto::RemoteExecutionRequest>,
    content_b64: Option<String>,
    staged: Option<bool>,
    limit: Option<u32>,
    skip: Option<u32>,
    commit: Option<String>,
    commit_path: Option<String>,
    watch_id: Option<String>,
    session_ref: Option<proto::session_ref::SessionRef>,
    cursor: Option<String>,
}

/// Parse the caller-supplied op-specific fields. `Null` (the documented "this
/// op needs none" value — most read/git callers pass it) means defaults; an
/// object is validated with deny_unknown_fields so a typo'd key errors loudly.
pub(crate) fn parse_workspace_extra(extra: Value) -> Result<WorkspaceReqExtra, String> {
    if extra.is_null() {
        return Ok(WorkspaceReqExtra::default());
    }
    serde_json::from_value(extra).map_err(|e| e.to_string())
}

/// Workspace RPC request, correlated by `req_id`; replies arrive as
/// `workspace_res`. Version-less by contract.
#[allow(clippy::too_many_arguments)]
pub(crate) fn workspace_req_frame(
    req_id: &str,
    op: &str,
    path: &str,
    root: Option<&str>,
    if_etag: Option<&str>,
    roots: &[String],
    extra: WorkspaceReqExtra,
) -> Value {
    frame_value(&proto::DataInbound::WorkspaceReq {
        remote_execution: extra.remote_execution,
        req_id: req_id.to_string(),
        op: op.to_string(),
        path: path.to_string(),
        root: root.map(str::to_string),
        content_b64: extra.content_b64,
        if_etag: if_etag.map(str::to_string),
        roots: roots.to_vec(),
        staged: extra.staged,
        limit: extra.limit,
        skip: extra.skip,
        commit: extra.commit,
        commit_path: extra.commit_path,
        watch_id: extra.watch_id,
        session_ref: extra.session_ref,
        cursor: extra.cursor,
    })
}

// ── golden-fixture test infrastructure ────────────────────────────────────────

/// Shared by this module's tests and dispatcher.rs's task-frame test.
#[cfg(test)]
pub(crate) mod fixture {
    use serde_json::Value;
    use std::path::PathBuf;

    pub(crate) fn fixtures_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../packages/cheers-acp-connector-rs/bridge-protocol/fixtures")
    }

    /// Golden check: `frame` must equal the fixture at `rel` as a
    /// `serde_json::Value` (key order irrelevant). `volatile` keys (e.g. a
    /// now() timestamp) are stripped before comparing. Run with
    /// `CHEERS_REGEN_FIXTURES=1` to (re)write the fixture from the constructor
    /// instead of asserting — any regen diff needs a wire-safety proof in the PR.
    pub(crate) fn assert_matches_fixture(frame: &Value, rel: &str, volatile: &[&str]) {
        let mut frame = frame.clone();
        if let Value::Object(map) = &mut frame {
            for key in volatile {
                map.remove(*key);
            }
        }
        let path = fixtures_root().join(rel);
        if std::env::var_os("CHEERS_REGEN_FIXTURES").is_some() {
            std::fs::create_dir_all(path.parent().expect("fixture path has parent"))
                .expect("create fixtures dir");
            let pretty = serde_json::to_string_pretty(&frame).expect("serialize fixture");
            std::fs::write(&path, format!("{pretty}\n")).expect("write fixture");
            return;
        }
        let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "missing fixture {} ({e}); generate with CHEERS_REGEN_FIXTURES=1 cargo test",
                path.display()
            )
        });
        let expected: Value = serde_json::from_str(&raw).expect("fixture is valid JSON");
        assert_eq!(
            frame, expected,
            "frame drifted from fixture {rel}; if intentional, prove wire-safety in the PR and regen"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::assert_matches_fixture;
    use super::*;

    fn bot_id() -> Uuid {
        Uuid::parse_str("6f9619ff-8b86-4d01-b42d-00c04fc964ff").unwrap()
    }

    fn conn_id() -> Uuid {
        Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap()
    }

    /// Every frame the CURRENT connector emits (the to_gateway fixtures, regen'd
    /// from its typed values) must parse through the shared enums on this side
    /// too — the gateway's inbound view can never lag the connector's outbound
    /// one without this test failing.
    #[test]
    fn to_gateway_fixtures_parse_typed() {
        let root = super::fixture::fixtures_root();
        for (dir, is_control) in [("control/to_gateway", true), ("data/to_gateway", false)] {
            let entries = std::fs::read_dir(root.join(dir))
                .unwrap_or_else(|e| panic!("fixtures dir {dir} missing: {e}"));
            for entry in entries {
                let path = entry.expect("dir entry").path();
                let raw = std::fs::read_to_string(&path).expect("read fixture");
                let value: Value = serde_json::from_str(&raw).expect("fixture is JSON");
                let name = path.display();
                if is_control {
                    let parsed: proto::ControlOutbound = serde_json::from_value(value)
                        .unwrap_or_else(|e| panic!("{name} failed typed parse: {e}"));
                    assert!(
                        !matches!(parsed, proto::ControlOutbound::Unknown),
                        "{name} fell through to Unknown"
                    );
                } else {
                    let parsed: proto::DataOutbound = serde_json::from_value(value)
                        .unwrap_or_else(|e| panic!("{name} failed typed parse: {e}"));
                    assert!(
                        !matches!(parsed, proto::DataOutbound::Unknown),
                        "{name} fell through to Unknown"
                    );
                }
            }
        }
        // The frozen legacy TS ready keeps parsing with the plugin_version alias.
        let legacy: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("compat/ready_plugin_version.json"))
                .expect("compat fixture"),
        )
        .expect("compat fixture is JSON");
        match serde_json::from_value(legacy).expect("legacy ready parses") {
            proto::ControlOutbound::Ready {
                connector_version,
                plugin_version,
                ..
            } => {
                assert!(connector_version.is_none());
                assert_eq!(plugin_version.as_deref(), Some("0.9.3"));
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn control_hello_matches_fixture() {
        let frame = control_hello_frame(
            bot_id(),
            conn_id(),
            Uuid::parse_str("dddddddd-1111-4333-8444-555555555555").unwrap(),
            "helper",
            Some("Helper"),
            conn_id(),
            json!([{
                "channel_id": "77777777-8888-4999-8aaa-bbbbbbbbbbbb",
                "channel_name": "general",
                "channel_type": "public",
                "workspace_id": "cccccccc-dddd-4eee-8fff-000000000000",
                "joined_at": "2026-06-01T10:15:30Z",
            }]),
            Some(&json!({"agentNativePermissionMode": "default"})),
            json!({
                "auth": ["authorization_bearer", "auth_frame"],
                "task_stream": "control",
                "runtime_session_control": true,
                "send_ack": true,
                "terminal_ack": true,
                "resume": "ack_only",
                "file_upload": false,
                "acp_security": true,
                "latest_connector_version": "0.1.27",
            }),
            "https://cheers.example/mcp",
            None,
        );
        assert_matches_fixture(&frame, "control/to_connector/hello.json", &[]);
    }

    #[test]
    fn data_hello_matches_fixture() {
        let frame = data_hello_frame(
            bot_id(),
            conn_id(),
            Uuid::parse_str("dddddddd-1111-4333-8444-555555555555").unwrap(),
            conn_id(),
            json!({
                "auth": ["authorization_bearer", "auth_frame"],
                "task_stream": "control",
                "runtime_session_control": true,
                "send_ack": true,
                "terminal_ack": true,
                "resume": "ack_only",
                "file_upload": false,
                "acp_security": true,
                "latest_connector_version": "0.1.27",
            }),
            None,
        );
        assert_matches_fixture(&frame, "data/to_connector/hello.json", &[]);
    }

    #[test]
    fn config_update_matches_fixture() {
        let frame = config_update_frame(proto::ConnectorControlSettings {
            agent_native_permission_mode: Some("acceptEdits".to_string()),
            ..Default::default()
        });
        assert_matches_fixture(&frame, "control/to_connector/config_update.json", &[]);
    }

    #[test]
    fn task_accept_matches_fixture() {
        let frame = frame_value(&proto::ControlOutbound::TaskAccept {
            v: BRIDGE_PROTOCOL_VERSION,
            task_id: "99999999-aaaa-4bbb-8ccc-dddddddddddd".into(),
            placeholder_msg_id: "33333333-4444-4555-8666-777777777777".into(),
            channel_id: "77777777-8888-4999-8aaa-bbbbbbbbbbbb".into(),
            execution_id: "11111111-2222-4333-8444-555555555555".into(),
        });
        assert_matches_fixture(&frame, "control/to_gateway/task_accept.json", &[]);
    }

    #[test]
    fn task_acceptance_matches_fixture() {
        let frame = frame_value(&proto::ControlInbound::TaskAcceptance {
            v: BRIDGE_PROTOCOL_VERSION,
            task_id: "99999999-aaaa-4bbb-8ccc-dddddddddddd".into(),
            placeholder_msg_id: "33333333-4444-4555-8666-777777777777".into(),
            channel_id: "77777777-8888-4999-8aaa-bbbbbbbbbbbb".into(),
            execution_id: "11111111-2222-4333-8444-555555555555".into(),
            status: proto::TaskAcceptanceStatus::Granted,
            error: None,
        });
        assert_matches_fixture(&frame, "control/to_connector/task_acceptance.json", &[]);
    }

    #[test]
    fn pong_matches_fixture() {
        assert_matches_fixture(&pong_frame(), "data/to_connector/pong.json", &[]);
    }

    #[test]
    fn resume_ack_matches_fixture() {
        assert_matches_fixture(
            &resume_ack_frame(42),
            "data/to_connector/resume_ack.json",
            &[],
        );
    }

    #[test]
    fn send_ack_ok_matches_fixture() {
        let frame = send_ack_ok("client-msg-1", bot_id(), true);
        assert_matches_fixture(&frame, "data/to_connector/send_ack_ok.json", &[]);
    }

    #[test]
    fn send_ack_err_matches_fixture() {
        let frame = send_ack_err("client-msg-1", "SEND_FAILED", "channel not writable");
        assert_matches_fixture(&frame, "data/to_connector/send_ack_err.json", &[]);
    }

    #[test]
    fn terminal_ack_ok_matches_fixture() {
        let frame = terminal_ack_ok("22222222-3333-4444-8555-666666666666", bot_id());
        assert_matches_fixture(&frame, "data/to_connector/terminal_ack_ok.json", &[]);
    }

    #[test]
    fn terminal_ack_err_matches_fixture() {
        let frame = terminal_ack_err(
            "22222222-3333-4444-8555-666666666666",
            "TERMINAL_REJECTED",
            "not the owner of msg",
            false,
        );
        assert_matches_fixture(&frame, "data/to_connector/terminal_ack_err.json", &[]);
    }

    #[test]
    fn bridge_error_matches_fixture() {
        let frame = bridge_error("CAPABILITY_DENIED", "signature verification failed");
        assert_matches_fixture(&frame, "data/to_connector/error.json", &[]);
    }

    #[test]
    fn cancel_matches_fixture() {
        let frame = cancel_frame(conn_id(), "user_cancelled");
        assert_matches_fixture(&frame, "control/to_connector/cancel.json", &[]);
    }

    #[test]
    fn mcp_delivery_observed_matches_fixture() {
        let frame = mcp_delivery_observed_frame(
            "11111111-2222-4333-8444-555555555555".into(),
            "codex-acp@2.3.0".into(),
            false,
        );
        assert_matches_fixture(
            &frame,
            "control/to_connector/mcp_delivery_observed.json",
            &[],
        );
    }

    #[test]
    fn mode_set_matches_fixture() {
        let frame = mode_set_frame(
            "99999999-aaaa-4bbb-8ccc-dddddddddddd",
            "cheers:channel:77777777-8888-4999-8aaa-bbbbbbbbbbbb:bot:6f9619ff-8b86-4d01-b42d-00c04fc964ff",
            "acceptEdits",
            None,
        );
        assert_matches_fixture(&frame, "control/to_connector/mode_set.json", &[]);
    }

    #[test]
    fn runtime_session_control_attach_matches_fixture() {
        let session_id = "eeeeeeee-ffff-4000-8111-222222222222";
        let frame = runtime_session_control_frame(
            "99999999-aaaa-4bbb-8ccc-dddddddddddd",
            "attach",
            proto::RuntimeSessionControlSession {
                id: session_id.into(),
                provider_session_key: format!("cheers:session:{session_id}"),
                primary_scope_type: Some("channel".into()),
                primary_scope_id: Some("77777777-8888-4999-8aaa-bbbbbbbbbbbb".into()),
                task_scope_id: None,
                cwd: Some("/workspace".into()),
                additional_dirs: vec![],
                session_config: None,
                provider_session_id: Some("01a1422e-d5e6-7e10-be3b-040fa49834a4".into()),
                extra: Default::default(),
            },
            None,
        );
        assert_matches_fixture(
            &frame,
            "control/to_connector/runtime_session_control_attach.json",
            &[],
        );
    }

    #[test]
    fn config_option_set_matches_fixture() {
        let frame = config_option_set_frame(
            "99999999-aaaa-4bbb-8ccc-dddddddddddd",
            "cheers:channel:77777777-8888-4999-8aaa-bbbbbbbbbbbb:bot:6f9619ff-8b86-4d01-b42d-00c04fc964ff",
            "model",
            "claude-sonnet-5",
            None,
        );
        assert_matches_fixture(&frame, "control/to_connector/config_option_set.json", &[]);
    }

    #[test]
    fn permission_resolution_matches_fixture() {
        let frame = permission_resolution_frame(
            "99999999-aaaa-4bbb-8ccc-dddddddddddd",
            "eeeeeeee-ffff-4000-8111-222222222222",
            "allow",
            "allow_once",
            "33333333-4444-4555-8666-777777777777",
            "2026-06-01T10:15:30+00:00",
        );
        assert_matches_fixture(
            &frame,
            "control/to_connector/permission_resolution.json",
            &[],
        );
    }

    /// Regression: read/git callers pass the documented `Value::Null` for
    /// "no op-specific fields" — the typed parse must treat it as defaults,
    /// not reject the whole request (broke the workspace browser in prod).
    #[test]
    fn workspace_extra_accepts_null_and_rejects_typos() {
        assert!(parse_workspace_extra(Value::Null).is_ok());
        assert!(parse_workspace_extra(json!({})).is_ok());
        let parsed = parse_workspace_extra(json!({"limit": 20})).expect("limit parses");
        assert_eq!(parsed.limit, Some(20));
        assert!(
            parse_workspace_extra(json!({"limt": 20})).is_err(),
            "typo must error"
        );
    }

    #[test]
    fn workspace_req_read_matches_fixture() {
        let frame = workspace_req_frame(
            "req-1",
            "read",
            "src/main.rs",
            Some("/workspace"),
            None,
            &["/workspace".to_string()],
            WorkspaceReqExtra::default(),
        );
        assert_matches_fixture(&frame, "data/to_connector/workspace_req_read.json", &[]);
    }

    #[test]
    fn workspace_req_write_matches_fixture() {
        let frame = workspace_req_frame(
            "req-2",
            "write",
            "notes.md",
            Some("/workspace"),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
            &["/workspace".to_string()],
            WorkspaceReqExtra {
                content_b64: Some("aGVsbG8=".to_string()),
                ..Default::default()
            },
        );
        assert_matches_fixture(&frame, "data/to_connector/workspace_req_write.json", &[]);
    }

    #[test]
    fn workspace_req_git_log_matches_fixture() {
        let frame = workspace_req_frame(
            "req-3",
            "git_log",
            "",
            Some("/workspace"),
            None,
            &[],
            WorkspaceReqExtra {
                limit: Some(20),
                skip: Some(40),
                ..Default::default()
            },
        );
        assert_matches_fixture(&frame, "data/to_connector/workspace_req_git_log.json", &[]);
    }

    #[test]
    fn workspace_req_watch_matches_fixture() {
        let frame = workspace_req_frame(
            "req-4",
            "watch",
            "",
            Some("/workspace"),
            None,
            &["/workspace".to_string()],
            WorkspaceReqExtra::default(),
        );
        assert_matches_fixture(&frame, "data/to_connector/workspace_req_watch.json", &[]);
    }

    #[test]
    fn workspace_req_session_resolve_matches_fixture() {
        let reference = proto::session_ref::parse_session_ref(
            "codex://threads/01a1422e-d5e6-7e10-be3b-040fa49834a4",
            None,
        )
        .unwrap();
        let frame = workspace_req_frame(
            "req-5",
            "session_resolve",
            "",
            None,
            None,
            &[],
            WorkspaceReqExtra {
                session_ref: Some(reference),
                ..Default::default()
            },
        );
        assert_matches_fixture(
            &frame,
            "data/to_connector/workspace_req_session_resolve.json",
            &[],
        );
    }
}
