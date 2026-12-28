//! HTTP and WebSocket route construction for the Axum application.
//!
//! The router is intentionally split into three groups:
//! - `public`: endpoints available before authentication (health/login).
//! - `authed`: endpoints requiring JWT middleware.
//! - `ws_routes`: WebSocket upgrade and Agent Bridge endpoints.

use std::time::Duration;

use axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderName, HeaderValue, Method, Request},
    middleware,
    routing::{delete, get, patch, post, put},
    Router,
};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

use crate::{
    api::{
        self,
        middleware::{jwt_auth, optional_jwt_auth},
    },
    app_state::AppState,
    gateway::ws,
};

pub fn build(state: AppState) -> Router {
    let cors = build_cors(&state);
    let request_id_header = HeaderName::from_static("x-request-id");

    // Keep CORS policy explicit at the top-level router so every grouped route
    // shares a consistent browser/API access policy.
    Router::new()
        .merge(build_public_routes(&state))
        .merge(build_auth_flow_routes(state.clone()))
        .merge(build_authed_routes(state.clone()))
        .merge(build_ws_routes())
        // Explicit request-body cap (audit H3/M5): replaces the implicit 2MB
        // default with an intentional ceiling sized for attachments.
        .layer(DefaultBodyLimit::max(
            state.config.max_request_body_mib * 1024 * 1024,
        ))
        // Backstop request timeout so a stuck handler can't pin a worker; set
        // generously so legitimate slow connector RPCs aren't cut off.
        .layer(TimeoutLayer::new(Duration::from_secs(120)))
        .layer(middleware::from_fn(api::v2_messages::error_envelopes))
        // Every REST response carries a request id. Native clients log this id,
        // so login, push, reconnect-adjacent REST calls and approval deep links
        // can be correlated with the gateway span without logging credentials.
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request<_>| {
                let request_id = request
                    .headers()
                    .get("x-request-id")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("");
                tracing::info_span!(
                    "http_request",
                    method = %request.method(),
                    uri = %request.uri().path(),
                    request_id = %request_id
                )
            }),
        )
        .layer(PropagateRequestIdLayer::new(request_id_header.clone()))
        .layer(SetRequestIdLayer::new(request_id_header, MakeRequestUuid))
        // CORS stays outermost so 4xx / timeout / 413 responses still carry the
        // CORS headers the browser needs to read them.
        .layer(cors)
        .with_state(state)
}

fn build_auth_flow_routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/api/v1/auth/flows/start", post(api::auth_flow::start))
        .route(
            "/api/v1/auth/flows/:transaction_id/password",
            post(api::auth_flow::password),
        )
        .route(
            "/api/v1/auth/flows/:transaction_id/email/send",
            post(api::auth_flow::send_email),
        )
        .route(
            "/api/v1/auth/flows/:transaction_id/email/verify",
            post(api::auth_flow::verify_email),
        )
        .route(
            "/api/v1/auth/flows/:transaction_id/totp/verify",
            post(api::auth_flow::verify_totp),
        )
        .route(
            "/api/v1/auth/flows/:transaction_id/passkey/options",
            post(api::auth_flow::passkey_options),
        )
        .route(
            "/api/v1/auth/flows/:transaction_id/passkey/verify",
            post(api::auth_flow::verify_passkey),
        )
        .route(
            "/api/v1/auth/flows/:transaction_id/cancel",
            post(api::auth_flow::cancel),
        )
        .layer(middleware::from_fn_with_state(state, optional_jwt_auth))
}

fn build_cors(state: &AppState) -> CorsLayer {
    // Fail-closed: never reflect `Any` origin. An unset CORS_ALLOWED_ORIGINS
    // falls back to a localhost dev allowlist (see Config::allowed_origins), and
    // we warn so a production deploy can't silently ship a wide-open policy.
    if state
        .config
        .cors_allowed_origins
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        tracing::warn!(
            "CORS_ALLOWED_ORIGINS not set — using localhost dev allowlist; set it explicitly in production"
        );
    }

    let origins = state
        .config
        .allowed_origins()
        .into_iter()
        .filter_map(|s| HeaderValue::from_str(&s).ok())
        .collect::<Vec<_>>();

    cors_layer(origins)
}

fn cors_layer(origins: Vec<HeaderValue>) -> CorsLayer {
    CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ORIGIN,
            HeaderName::from_static("mcp-protocol-version"),
            HeaderName::from_static("mcp-method"),
            HeaderName::from_static("mcp-name"),
            HeaderName::from_static("x-csrf-token"),
        ])
        .expose_headers([
            HeaderName::from_static("x-request-id"),
            header::WWW_AUTHENTICATE,
        ])
        .allow_origin(AllowOrigin::list(origins))
        // Desktop API requests originate in WKWebView and use
        // `credentials: include`. Browsers reject even cookie-free responses
        // unless credentialed CORS is explicit. Origins remain fail-closed via
        // the allowlist above, so credentials are never combined with `*`.
        .allow_credentials(true)
}

fn build_authed_routes(state: AppState) -> Router<AppState> {
    // Routes under this branch all require JWT authentication.
    Router::new()
        // Two-factor authentication (TOTP) management for the authenticated user.
        .route("/api/v1/auth/2fa/status", get(api::auth::two_factor_status))
        .route("/api/v1/auth/2fa/setup", post(api::auth::setup_two_factor))
        .route(
            "/api/v1/auth/2fa/enable",
            post(api::auth::enable_two_factor),
        )
        .route(
            "/api/v1/auth/2fa/disable",
            post(api::auth::disable_two_factor),
        )
        .route(
            "/api/v1/auth/2fa/methods/email",
            post(api::auth::set_email_two_factor),
        )
        .route(
            "/api/v1/auth/2fa/methods/email/send-code",
            post(api::auth::send_email_2fa_enroll_code),
        )
        .route(
            "/api/v1/auth/2fa/methods/password",
            post(api::auth::set_password_two_factor),
        )
        .route(
            "/api/v1/auth/2fa/recovery-codes",
            post(api::auth::regenerate_recovery_codes),
        )
        .route(
            "/api/v1/auth/trusted-devices",
            get(api::auth::list_trusted_devices).delete(api::auth::revoke_all_trusted_devices),
        )
        .route(
            "/api/v1/auth/trusted-devices/:trusted_device_id",
            delete(api::auth::revoke_trusted_device),
        )
        .route(
            "/api/v1/auth/passkey/register/options",
            post(api::passkey::register_options),
        )
        .route(
            "/api/v1/auth/passkey/register/finish",
            post(api::passkey::register_finish),
        )
        .route(
            "/api/v1/auth/passkey/credentials",
            get(api::passkey::list_credentials),
        )
        .route(
            "/api/v1/auth/passkey/credentials/:credential_pk",
            delete(api::passkey::delete_credential),
        )
        .route(
            "/api/v1/channels/:channel_id/annotations",
            get(api::annotations::list).post(api::annotations::create),
        )
        .route(
            "/api/v1/channels/:channel_id/annotations/:id",
            axum::routing::patch(api::annotations::edit).delete(api::annotations::remove),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks",
            get(api::activity_stacks::list_stacks).post(api::activity_stacks::create_stack),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/canvases",
            post(api::activity_stacks::create_canvas),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/types",
            get(api::activity_stacks::list_types).post(api::activity_stacks::create_type),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/types/:key",
            delete(api::activity_stacks::delete_type),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/links",
            post(api::activity_stacks::link_items),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/links/:link_id",
            delete(api::activity_stacks::unlink_items),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/:stack_id",
            get(api::activity_stacks::get_stack)
                .patch(api::activity_stacks::update_stack)
                .delete(api::activity_stacks::delete_stack),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/:stack_id/items",
            post(api::activity_stacks::attach_item),
        )
        .route(
            "/api/v1/channels/:channel_id/activity-stacks/:stack_id/items/:item_id",
            delete(api::activity_stacks::detach_item),
        )
        .route(
            "/api/v1/workbench/extensions",
            get(api::workbench::list_extensions),
        )
        .route(
            "/api/v1/workbench/extensions/:extension_id/scenes/:scene_id",
            get(api::workbench::get_scene),
        )
        .route(
            "/api/v1/scheduled-messages",
            get(api::scheduled_messages::list).post(api::scheduled_messages::create),
        )
        .route(
            "/api/v1/scheduled-messages/:task_id",
            put(api::scheduled_messages::update).delete(api::scheduled_messages::delete),
        )
        .route(
            "/api/v1/scheduled-messages/:task_id/runs",
            get(api::scheduled_messages::list_runs),
        )
        .route(
            "/api/v1/scheduled-messages/:task_id/run",
            post(api::scheduled_messages::run_now),
        )
        .route(
            "/api/v1/workspaces",
            get(api::workspaces::list_workspaces).post(api::workspaces::create_workspace),
        )
        .route("/api/v1/resources/resolve", post(api::resources::resolve))
        .route(
            "/api/v1/resources/executions",
            get(api::remote_executions::history),
        )
        .route(
            "/api/v1/channels/:channel_id/remote-executions",
            post(api::remote_executions::start),
        )
        .route(
            "/api/v1/resources/executions/:execution_id",
            post(api::remote_executions::control),
        )
        .route(
            "/api/v1/resources/draft",
            get(api::resources::read_draft).put(api::resources::write_draft),
        )
        // static segments → match before :workspace_id
        .route(
            "/api/v1/workspaces/personal",
            get(api::workspaces::get_personal_workspace),
        )
        .route(
            "/api/v1/workspaces/invites",
            get(api::workspaces::list_my_invites),
        )
        // Notification center: the caller's pending invites (workspace + channel).
        .route(
            "/api/v1/notifications",
            get(api::notifications::list_notifications),
        )
        .route(
            "/api/v1/notifications/read-all",
            post(api::notifications::mark_all_notifications_read),
        )
        .route(
            "/api/v1/notifications/:notification_id/read",
            post(api::notifications::mark_notification_read),
        )
        // Universal cross-entity tags/labels (backed by CheersUri `target_uri`).
        .route(
            "/api/v1/tags",
            get(api::tags::list_tags).post(api::tags::create_tag),
        )
        .route(
            "/api/v1/tags/by-target",
            get(api::tags::list_tags_by_target),
        )
        .route(
            "/api/v1/tags/by-targets",
            post(api::tags::list_tags_by_targets),
        )
        .route(
            "/api/v1/tags/:tag_id",
            patch(api::tags::update_tag).delete(api::tags::delete_tag),
        )
        .route(
            "/api/v1/tags/:tag_id/links",
            get(api::tags::list_tag_links)
                .post(api::tags::attach_tag)
                .delete(api::tags::detach_tag),
        )
        // Web Push (PWA): VAPID key + the caller's push-subscription registry.
        .route(
            "/api/v1/push/vapid-public-key",
            get(api::push::vapid_public_key),
        )
        .route(
            "/api/v1/push/subscriptions",
            post(api::push::subscribe).delete(api::push::unsubscribe),
        )
        // OS push device registration (docs/arch/MOBILE_APP_DESIGN.md §5.2)
        .route(
            "/api/v1/users/me/devices",
            post(api::devices::register_device),
        )
        .route(
            "/api/v1/users/me/devices/:push_token",
            delete(api::devices::delete_device),
        )
        .route(
            "/api/v1/workspaces/:workspace_id",
            patch(api::workspaces::update_workspace).delete(api::workspaces::delete_workspace),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/invite",
            post(api::workspaces::invite_workspace_member),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/accept",
            post(api::workspaces::accept_invite),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/decline",
            post(api::workspaces::decline_invite),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/members",
            get(api::workspaces::list_workspace_members)
                .post(api::workspaces::add_workspace_member),
        )
        // Fleet view: workspace-level approvals inbox + bot roster (docs/design/FLEET_VIEW.md)
        .route(
            "/api/v1/workspaces/:workspace_id/fleet",
            get(api::fleet::get_fleet),
        )
        // Primary Fleet page: workspace-agnostic bot roster + approvals.
        .route("/api/v1/fleet", get(api::fleet::get_fleet_all))
        .route("/api/v1/fleet/hosts", get(api::fleet::list_hosts_all))
        .route("/api/v1/fleet/audit", get(api::fleet::list_audit_all))
        // Rail badge: workspace-agnostic actionable-pending count
        .route("/api/v1/fleet/badge", get(api::fleet::get_fleet_badge))
        // 邀请候选搜索：好友按名字模糊匹配 ∪ 任何人按完整用户名/邮箱精确匹配
        // （沿用无全站姓名目录的隐私决策；/friends/search 只认 UUID，不适用于此）
        .route(
            "/api/v1/workspaces/:workspace_id/invitable",
            get(api::workspaces::search_workspace_invitable),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/members/:user_id",
            patch(api::workspaces::set_workspace_member_role)
                .delete(api::workspaces::remove_workspace_member),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/leave",
            post(api::workspaces::leave_workspace),
        )
        // Shareable invite links: mint/list/revoke = workspace admin; accept = any
        // authenticated user (possession of the token is the authorization).
        .route(
            "/api/v1/workspaces/:workspace_id/invite-links",
            get(api::invite_links::list_invite_links).post(api::invite_links::create_invite_link),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/invite-links/:link_id",
            delete(api::invite_links::revoke_invite_link),
        )
        .route(
            "/api/v1/invite-links/:token/accept",
            post(api::invite_links::accept_invite_link),
        )
        .route(
            "/api/v1/channels",
            get(api::channels::list_channels).post(api::channels::create_channel),
        )
        .route(
            "/api/v1/channels/notification-preferences",
            get(api::channels::list_notification_preferences),
        )
        // DM: a type='dm' channel. Static segment → matches before :channel_id.
        .route(
            "/api/v1/channels/latest-messages",
            post(api::messages::latest_messages),
        )
        .route(
            "/api/v1/channels/dm",
            get(api::channels::list_dms).post(api::channels::create_dm),
        )
        .route(
            "/api/v1/channels/:channel_id",
            get(api::channels::get_channel)
                .patch(api::channels::update_channel)
                .delete(api::channels::delete_channel),
        )
        .route(
            "/api/v1/channels/:channel_id/notification-preference",
            put(api::channels::update_notification_preference),
        )
        .route(
            "/api/v1/channels/:channel_id/members",
            get(api::channels::list_channel_members).post(api::channels::add_channel_member),
        )
        // Which external resource a channel mirrors, and the member projection
        // that follows from it. Channel-admin only, like any other channel edit.
        .route(
            "/api/v1/channels/:channel_id/integration",
            get(api::integration_channels::get_binding)
                .put(api::integration_channels::bind_channel)
                .delete(api::integration_channels::unbind_channel),
        )
        .route(
            "/api/v1/channels/:channel_id/integration/sync",
            post(api::integration_channels::sync_channel_members),
        )
        .route(
            "/api/v1/channels/:channel_id/integration/init",
            post(api::integration_channels::init_project),
        )
        .route(
            "/api/v1/integrations/:integration_id/installations",
            get(api::integration_channels::list_installations),
        )
        .route(
            "/api/v1/integrations/github/installations/start",
            post(api::integration_channels::start_github_installation),
        )
        .route(
            "/api/v1/integrations/:integration_id/installations/:installation_id/resources",
            get(api::integration_channels::list_resources),
        )
        .route(
            "/api/v1/channels/:channel_id/invitable",
            get(api::channels::search_invitable),
        )
        .route(
            "/api/v1/channels/:channel_id/members/:member_id",
            patch(api::channels::set_channel_member_role)
                .delete(api::channels::remove_channel_member),
        )
        .route(
            "/api/v1/channels/:channel_id/leave",
            post(api::channels::leave_channel),
        )
        // Self-serve join for public channels (Slack model) — active workspace
        // members only; private channels stay invite-only.
        .route(
            "/api/v1/channels/:channel_id/join",
            post(api::channels::join_channel),
        )
        // Consent flow for a channel invite (the invitee acts on their own invite).
        .route(
            "/api/v1/channels/:channel_id/accept",
            post(api::channels::accept_channel_invite),
        )
        .route(
            "/api/v1/channels/:channel_id/decline",
            post(api::channels::decline_channel_invite),
        )
        .route(
            "/api/v1/channels/:channel_id/bot-invites/:bot_id/accept",
            post(api::channels::accept_bot_channel_invite),
        )
        .route(
            "/api/v1/channels/:channel_id/bot-invites/:bot_id/decline",
            post(api::channels::decline_bot_channel_invite),
        )
        .route(
            "/api/v1/channels/:channel_id/messages",
            post(api::messages::send_message).get(api::messages::list_messages),
        )
        .route(
            "/api/v2/channels/:channel_id/messages",
            post(api::v2_messages::send)
                .layer(DefaultBodyLimit::max(api::v2_messages::MAX_REQUEST_BYTES)),
        )
        .route(
            "/api/v2/channels/:channel_id/submissions/:submission_id",
            get(api::v2_messages::lookup),
        )
        .route(
            "/api/v1/channels/:channel_id/messages/:msg_id",
            get(api::messages::get_message),
        )
        .route(
            "/api/v1/channels/:channel_id/messages/:msg_id/suggestions",
            post(api::messages::request_suggestions),
        )
        .route(
            "/api/v1/channels/:channel_id/discussions",
            get(api::discussions::list_discussions),
        )
        .route(
            "/api/v1/channels/:channel_id/discussions/:root_msg_id",
            get(api::discussions::get_discussion),
        )
        .route(
            "/api/v1/channels/:channel_id/task-claims",
            get(api::task_claims::list_claims),
        )
        .route(
            "/api/v1/channels/:channel_id/task-claims/:claim_id/resolve",
            post(api::task_claims::resolve_claim),
        )
        .route(
            "/api/v1/channels/:channel_id/task-claims/:claim_id/cancel",
            post(api::task_claims::cancel_claim),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/monitoring",
            get(api::task_claims::get_monitoring).put(api::task_claims::put_monitoring),
        )
        .route(
            "/api/v1/channels/:channel_id/read",
            post(api::channels::mark_channel_read),
        )
        // ── Real-time voice control plane (media flows directly via LiveKit) ─
        .route(
            "/api/v1/channels/:channel_id/voice/join",
            post(api::voice::join),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/state",
            get(api::voice::state),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/dictation-capability",
            get(api::voice::dictation_capability),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/dictation",
            post(api::voice::dictate).layer(DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .route("/api/v1/voice/presence", get(api::voice::presence))
        .route(
            "/api/v1/channels/:channel_id/voice/transcript",
            get(api::voice::transcript),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/transcription/start",
            post(api::voice::start_transcription),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/transcription/stop",
            post(api::voice::stop_transcription),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/consent",
            post(api::voice::grant_consent).delete(api::voice::withdraw_consent),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/transcript/export",
            get(api::voice_retention::export_transcript),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/transcript/:seq",
            delete(api::voice_retention::delete_transcript_segment),
        )
        .route(
            "/api/v1/channels/:channel_id/voice/config",
            put(api::voice_retention::update_voice_config),
        )
        .route(
            "/api/v1/channels/:channel_id/messages/:msg_id/cancel",
            post(api::messages::cancel_message),
        )
        // ── Per-channel sessions: primary + other (docs/arch/SESSION_MODEL.md) ─
        .route(
            "/api/v1/channels/:channel_id/sessions/resolve",
            post(api::session_attach::resolve_session),
        )
        .route(
            "/api/v1/bots/:bot_id/sessions/discover",
            get(api::session_attach::list_host_sessions),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/attach",
            post(api::session_attach::attach_session),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions",
            get(api::session_control::list_sessions).post(api::session_control::create_session),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id",
            axum::routing::delete(api::session_control::close_session),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/session-controls",
            get(api::session_control::session_controls),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id/mode",
            post(api::session_control::set_session_mode),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id/config-option",
            post(api::session_control::set_session_config_option),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id/workspace",
            put(api::session_control::set_session_workspace),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id/binding",
            put(api::session_control::rebind).delete(api::session_control::unbind),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id/priority",
            put(api::session_control::set_priority),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/sessions/:session_id/primary",
            post(api::session_control::set_primary_session),
        )
        // ── ACP per-operation approval (docs/arch/ACP_APPROVAL_FLOW.md) ──────
        .route(
            "/api/v1/channels/:channel_id/permissions/:request_id/resolve",
            post(api::approval::resolve_permission),
        )
        .route(
            "/api/v1/channels/:channel_id/auth-required/:request_id/ack",
            post(api::approval::ack_auth_required),
        )
        .route(
            "/api/v1/channels/:channel_id/elicitations/:request_id/resolve",
            post(api::approval::resolve_elicitation),
        )
        .route(
            "/api/v1/channels/:channel_id/permissions/:request_id/request-access",
            post(api::approval::request_access),
        )
        .route(
            "/api/v1/channels/:channel_id/permissions/audit",
            get(api::approval::list_audit),
        )
        // ── Durable agent-trace timeline (docs/arch/TRACE_PERSISTENCE.md) ─────
        .route(
            "/api/v1/channels/:channel_id/messages/:msg_id/trace",
            get(api::approval::list_message_trace),
        )
        .route(
            "/api/v1/channels/:channel_id/traces",
            get(api::approval::list_channel_trace),
        )
        .route(
            "/api/v1/bots/:bot_id/approvers",
            get(api::approval::list_approvers).post(api::approval::grant_approver),
        )
        .route(
            "/api/v1/bots/:bot_id/approvers/:user_id",
            delete(api::approval::revoke_approver),
        )
        // ── Axis B: per-operation permission rules (owner matrix) ────────────
        .route(
            "/api/v1/bots/:bot_id/permissions",
            get(api::bot_permission::list_permissions),
        )
        .route(
            "/api/v1/bots/:bot_id/permissions/posture",
            put(api::bot_permission::set_posture),
        )
        .route(
            "/api/v1/bots/:bot_id/permissions/config-option",
            put(api::bot_permission::set_config_option),
        )
        // ── Event-access matrix (INITIATE / SEE / RESPOND) ───────────────────
        .route(
            "/api/v1/bots/:bot_id/event-access",
            get(api::bot_permission::list_event_access)
                .put(api::bot_permission::upsert_event_rule)
                .delete(api::bot_permission::delete_event_rule),
        )
        // ── Bot-to-bot grants (dispatch / workspace_read; bot-subject rules) ──
        .route(
            "/api/v1/bots/:bot_id/bot-grants",
            get(api::bot_permission::list_bot_grants)
                .put(api::bot_permission::upsert_bot_grant)
                .delete(api::bot_permission::delete_bot_grant),
        )
        .route(
            "/api/v1/bots/:bot_id/acp-events",
            get(api::bot_permission::list_acp_events),
        )
        .route(
            "/api/v1/bots",
            get(api::bots::list_bots).post(api::bots::create_bot),
        )
        .route(
            "/api/v1/bots/:bot_id/turns/:turn_id",
            get(api::bots::get_turn),
        )
        .route(
            "/api/v1/bots/:bot_id/status",
            get(api::bots::get_bot_status),
        )
        .route(
            "/api/v1/bots/:bot_id/status/refresh",
            post(api::bots::refresh_bot_status),
        )
        .route(
            "/api/v1/bots/:bot_id/connection-events",
            get(api::bots::list_connection_events),
        )
        .route(
            "/api/v1/bots/:bot_id/profile",
            patch(api::bots::update_bot_profile),
        )
        .route(
            "/api/v1/bots/:bot_id/social-policy",
            get(api::bots::get_bot_social_policy).put(api::bots::update_bot_social_policy),
        )
        .route(
            "/api/v1/bots/:bot_id/mcp-policy",
            get(api::bots::get_bot_mcp_policy).put(api::bots::update_bot_mcp_policy),
        )
        .route("/api/v1/bots/:bot_id/test", post(api::bots::test_bot))
        .route("/api/v1/bots/:bot_id/disable", post(api::bots::disable_bot))
        .route("/api/v1/bots/:bot_id/enable", post(api::bots::enable_bot))
        .route("/api/v1/bots/:bot_id", delete(api::bots::delete_bot))
        .route(
            "/api/v1/bots/:bot_id/token",
            post(api::bots::issue_bot_token),
        )
        // ── Host pairing + connector config ──────────────────────────
        .route(
            "/api/v1/bots/:bot_id/connector-config",
            get(api::pairing::get_connector_config),
        )
        .route("/api/v1/me/hosts", get(api::hosts::list_my_hosts))
        .route(
            "/api/v1/me/hosts/:host_id",
            delete(api::hosts::delete_my_host).patch(api::hosts::set_host_availability),
        )
        .route(
            "/api/v1/me/hosts/:host_id/bindings",
            post(api::hosts::rebind_host_bot),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts",
            get(api::hosts::list_hosts).post(api::pairing::create_host),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/disable",
            post(api::hosts::disable_binding),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/activate",
            post(api::hosts::activate_host),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/credential",
            post(api::hosts::rotate_host_credential),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/reconnect",
            post(api::hosts::reconnect_host),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/repositories",
            get(api::hosts::list_host_repositories),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/mcp-check",
            get(api::hosts::check_host_mcp),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/pairing",
            delete(api::hosts::cancel_pairing),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id/record",
            delete(api::hosts::delete_host_record),
        )
        .route(
            "/api/v1/bots/:bot_id/hosts/:host_id",
            delete(api::hosts::revoke_host),
        )
        .route(
            "/api/v1/ops/connector-discovery",
            get(api::pairing::connector_discovery),
        )
        .route(
            "/api/v1/hosts/guidance",
            get(api::pairing::pairing_guidance),
        )
        .route("/api/v1/acp/agents", get(api::pairing::list_acp_agents))
        .route(
            "/api/v1/bots/:bot_id/capability-delegations",
            get(api::acp_capability::list_delegations).post(api::acp_capability::create_delegation),
        )
        .route(
            "/api/v1/bots/:bot_id/capability-reject-logs",
            get(api::acp_capability::list_reject_logs),
        )
        .route(
            "/api/v1/ops/capability-reject-logs",
            get(api::acp_capability::list_reject_logs_admin),
        )
        .route(
            "/api/v1/bots/:bot_id/capability-delegations/:delegation_id",
            delete(api::acp_capability::revoke_delegation),
        )
        .route(
            "/api/v1/channels/:channel_id/files",
            get(api::files::list_channel_files),
        )
        .route("/api/v1/files", post(api::files::upload_file))
        .route("/api/v1/files/presign", post(api::files::request_presign))
        // Avatar upload (authed; serving is public — see build_public_routes).
        .route(
            "/api/v1/users/me/avatar",
            post(api::avatars::upload_user_avatar),
        )
        .route(
            "/api/v1/bots/:bot_id/avatar",
            post(api::avatars::upload_bot_avatar),
        )
        .route(
            "/api/v1/channels/:channel_id/avatar",
            post(api::avatars::upload_channel_avatar),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/avatar",
            post(api::avatars::upload_workspace_avatar),
        )
        .route(
            "/api/v1/files/:file_id/confirm",
            post(api::files::confirm_upload),
        )
        .route(
            "/api/v1/files/:file_id/status",
            get(api::files::get_file_status),
        )
        .route(
            "/api/v1/files/:file_id/preview",
            get(api::files::preview_file),
        )
        .route(
            "/api/v1/files/:file_id/download",
            get(api::files::download_file),
        )
        .route(
            "/api/v1/files/:file_id/transcribe",
            post(api::files::transcribe_file),
        )
        // ── 远程工作区浏览（按 bot_id 路由到对应连接器机器）──────────────────
        .route(
            "/api/v1/channels/:channel_id/workspace/bots",
            get(api::workspace::list_workspace_bots),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/tree",
            get(api::workspace::get_tree),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/file",
            get(api::workspace::get_file).put(api::workspace::put_file),
        )
        // 只读 git 可见性(远程工作区的 status/diff/log,绝不改动仓库)
        .route(
            "/api/v1/channels/:channel_id/workspace/git/status",
            get(api::workspace::get_git_status),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/git/diff",
            get(api::workspace::get_git_diff),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/git/log",
            get(api::workspace::get_git_log),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/git/show",
            get(api::workspace::get_git_show),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/git/commit-files",
            get(api::workspace::get_git_commit_files),
        )
        // 工作区策略元数据(allowed_roots / default_cwd / git 开关),给根目录选择器用
        .route(
            "/api/v1/channels/:channel_id/workspace/meta",
            get(api::workspace::get_workspace_meta),
        )
        // 频道内各 session 的工作目录,给根目录选择器提供"从 session workdir 里选"
        .route(
            "/api/v1/channels/:channel_id/workspace/session-workdirs",
            get(api::workspace::get_session_workdirs),
        )
        // 远程工作区实时监听:start/stop 连接器的文件变更 watcher
        .route(
            "/api/v1/channels/:channel_id/workspace/watch",
            post(api::workspace::watch_workspace),
        )
        .route(
            "/api/v1/channels/:channel_id/workspace/unwatch",
            post(api::workspace::unwatch_workspace),
        )
        // 出处解析:把回复里点击的文件引用解析到正确的 store(inbox/desk/workspace)
        .route(
            "/api/v1/channels/:channel_id/resolve-ref",
            post(api::workspace::resolve_ref),
        )
        .route(
            "/api/v1/friends",
            get(api::friends::list_friends)
                .post(api::friends::add_friend)
                .delete(api::friends::remove_friend),
        )
        .route("/api/v1/friends/search", get(api::friends::search_users))
        .route(
            "/api/v1/friends/requests",
            get(api::friends::list_friend_requests),
        )
        .route(
            "/api/v1/friends/requests/:friendship_id",
            delete(api::friends::cancel_friend_request),
        )
        .route(
            "/api/v1/friends/requests/:user_id/accept",
            post(api::friends::accept_friend),
        )
        .route("/api/v1/friends/blocks", get(api::friends::list_blocks))
        .route("/api/v1/friends/block", post(api::friends::block_user))
        .route("/api/v1/friends/unblock", post(api::friends::unblock_user))
        // Account: self-service password change + server-side logout (token revocation).
        .route(
            "/api/v1/auth/change-password",
            post(api::auth::change_password),
        )
        .route("/api/v1/auth/set-password", post(api::auth::set_password))
        .route(
            "/api/v1/auth/email/request-code",
            post(api::auth::request_email_update_code),
        )
        .route("/api/v1/auth/email/update", post(api::auth::update_email))
        .route("/api/v1/auth/logout", post(api::auth::logout))
        .route(
            "/api/v1/auth/logout-current",
            post(api::auth::logout_current),
        )
        .route("/api/v1/auth/logout-all", post(api::auth::logout_all))
        .route("/api/v1/auth/sessions", get(api::auth::list_sessions))
        .route(
            "/api/v1/auth/sessions/:session_id",
            delete(api::auth::revoke_session),
        )
        .route(
            "/api/v1/users/me/external-identities/:provider",
            get(api::external_identities::status)
                .post(api::external_identities::link)
                .delete(api::external_identities::unlink),
        )
        .route(
            "/api/v1/users/me/external-identities/:provider/oauth-start",
            post(api::oauth::link_start),
        )
        .route(
            "/api/v1/users/me/delete",
            post(api::compliance::delete_account),
        )
        .route(
            "/api/v1/users/me/password",
            post(api::compliance::set_password),
        )
        .route("/api/v1/reports", post(api::compliance::create_report))
        .route(
            "/api/v1/users/me/ai-consents",
            get(api::compliance::my_consents),
        )
        .route("/api/v1/admin/reports", get(api::compliance::list_reports))
        .route(
            "/api/v1/admin/reports/:report_id",
            patch(api::compliance::update_report),
        )
        .route(
            "/api/v1/admin/reports/:report_id/message",
            delete(api::compliance::delete_reported_message),
        )
        .route("/api/v1/admin/jobs/stats", get(api::jobs::job_stats))
        .route("/api/v1/admin/jobs", get(api::jobs::list_jobs))
        .route(
            "/api/v1/admin/jobs/:job_id/requeue",
            post(api::jobs::requeue_job),
        )
        .route(
            "/api/v1/channels/:channel_id/ai-disclosures",
            get(api::compliance::disclosures),
        )
        .route(
            "/api/v1/channels/:channel_id/profile",
            get(api::channel_profiles::get_profile),
        )
        .route(
            "/api/v1/channels/:channel_id/profile/code",
            put(api::channel_profiles::put_code_profile),
        )
        .route(
            "/api/v1/channels/:channel_id/profile/code/status",
            put(api::channel_profiles::put_code_status),
        )
        .route(
            "/api/v1/channels/:channel_id/features/:feature",
            put(api::channel_features::enable_feature)
                .delete(api::channel_features::disable_feature),
        )
        .route(
            "/api/v1/channels/:channel_id/bots/:bot_id/ai-consent",
            post(api::compliance::grant_consent).delete(api::compliance::revoke_consent),
        )
        // Self-service profile: the caller's own identity + status line ("information"
        // is the bio). Static `/me` segment must precede `/:user_id`.
        .route(
            "/api/v1/users/me",
            get(api::users::get_me).patch(api::users::update_me),
        )
        // Admin user provisioning: list / create / soft-delete.
        .route(
            "/api/v1/users",
            get(api::users::list_users).post(api::users::create_user),
        )
        .route("/api/v1/users/:user_id", delete(api::users::delete_user))
        .route(
            "/api/v1/users/:user_id/suspend",
            post(api::users::suspend_user),
        )
        .route(
            "/api/v1/users/:user_id/unsuspend",
            post(api::users::unsuspend_user),
        )
        // Admin instance settings: speech-to-text endpoint (runtime, hot-reloaded).
        .route(
            "/api/v1/admin/settings/stt",
            get(api::stt_settings::get_settings).put(api::stt_settings::put_settings),
        )
        .route(
            "/api/v1/admin/settings/stt/test",
            post(api::stt_settings::test_settings),
        )
        // Admin instance settings: reviewed runtime overrides (no restart).
        .route(
            "/api/v1/admin/settings/runtime",
            get(api::runtime_settings::list_settings),
        )
        .route(
            "/api/v1/admin/settings/runtime/:key",
            put(api::runtime_settings::put_setting),
        )
        .route(
            "/api/v1/admin/settings/runtime/:key/revisions",
            get(api::runtime_settings::list_revisions),
        )
        .route(
            "/api/v1/mcp/oauth/authorize",
            get(api::mcp::authorize_inspect).post(api::mcp::authorize_approve),
        )
        .layer(middleware::from_fn_with_state(state.clone(), jwt_auth))
}

fn build_public_routes(state: &AppState) -> Router<AppState> {
    // Public endpoints used before token acquisition.
    Router::new()
        .route("/health", get(health))
        // RFC 9728 protected-resource metadata. Publish both the host-level
        // location requested by MCP clients and the path-derived `/mcp` alias.
        .route(
            "/.well-known/oauth-protected-resource",
            get(api::mcp::protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(api::mcp::protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(api::mcp::authorization_server_metadata),
        )
        // MCP is stateless: 2026-07-28 POSTs carry protocol metadata, and
        // initialization-based 2025-06-18/2025-11-25 clients get no session.
        // Every POST carries a host-bound, channel-narrowed bearer token; the
        // host is re-validated on each request, so revocation is immediate.
        // The default 12 MiB accommodates the existing 8 MiB binary attachment
        // limit after base64 expansion while retaining an endpoint-local hard cap.
        .route(
            "/mcp",
            post(api::mcp::mcp_http).layer(DefaultBodyLimit::max(
                state.config.mcp_max_body_mib * 1024 * 1024,
            )),
        )
        // Authenticated by its single-file ticket. The handler reads the body itself, up
        // to the size the ticket allows, so the body limit above does not apply.
        .route(
            "/api/v1/agent-uploads/:upload_id",
            put(api::agent_uploads::receive_upload),
        )
        .route(
            "/oauth/token",
            post(api::mcp::issue_mcp_access_token).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/oauth/authorize", get(api::mcp::authorize_start))
        .route("/api/v1/auth/login", post(api::auth::login))
        .route("/api/v1/auth/refresh", post(api::auth::refresh))
        .route(
            "/api/v1/auth/2fa/login",
            post(api::auth::verify_two_factor_login),
        )
        .route(
            "/api/v1/auth/2fa/email/send",
            post(api::auth::send_two_factor_email),
        )
        .route(
            "/api/v1/auth/2fa/passkey/options",
            post(api::passkey::factor_options),
        )
        .route(
            "/api/v1/auth/2fa/passkey/verify",
            post(api::passkey::factor_verify),
        )
        .route("/api/v1/auth/capabilities", get(api::auth::capabilities))
        .route(
            "/.well-known/apple-app-site-association",
            get(apple_app_site_association),
        )
        .route(
            "/apple-app-site-association",
            get(apple_app_site_association),
        )
        .route(
            "/api/v1/auth/oauth/:provider/start",
            post(api::oauth::start),
        )
        .route(
            "/api/v1/auth/oauth/apple/callback",
            post(api::oauth::apple_callback),
        )
        .route(
            "/api/v1/auth/oauth/google/callback",
            get(api::oauth::google_callback),
        )
        .route(
            "/api/v1/auth/oauth/github/callback",
            get(api::oauth::github_callback),
        )
        .route(
            "/api/v1/integrations/github/installations/callback",
            get(api::integration_channels::github_installation_callback),
        )
        .route(
            "/api/v1/integrations/github/events",
            post(api::integrations::receive_github).layer(DefaultBodyLimit::max(
                crate::domain::integrations::webhook::MAX_BODY_BYTES,
            )),
        )
        .route("/api/v1/auth/oauth/handoff", post(api::oauth::handoff))
        .route(
            "/api/v1/auth/apple/challenge",
            post(api::apple_auth::challenge),
        )
        .route("/api/v1/auth/apple", post(api::apple_auth::authorize))
        .route("/api/v1/auth/apple/events", post(api::apple_auth::events))
        // Public self-service sign-up (gated by config.open_registration): request an
        // email verification code, then register with it.
        .route(
            "/api/v1/auth/register/request-code",
            post(api::auth::register_request_code),
        )
        .route("/api/v1/auth/register", post(api::auth::register))
        // Public password-reset flow: request a one-time code, then set a new password.
        .route(
            "/api/v1/auth/forgot-password",
            post(api::auth::forgot_password),
        )
        .route(
            "/api/v1/auth/reset-password",
            post(api::auth::reset_password),
        )
        // Public, code-authenticated: a host redeems a host pairing
        // code for that host's credential + connector config.
        .route(
            "/api/v1/hosts/redeem",
            post(api::pairing::redeem_host_pairing),
        )
        // Public invite-link preview for the landing page: the visitor usually has
        // no account yet. Read-only + rate-limited; workspace details come back
        // only while the link is live.
        .route(
            "/api/v1/invite-links/:token",
            get(api::invite_links::preview_invite_link),
        )
        // Public, no secrets: the mode-2 connector installer, served with the
        // API base baked in (reachable via the existing nginx /api proxy).
        .route("/api/v1/install.sh", get(api::pairing::install_script))
        .route(
            "/api/v1/install.ps1",
            get(api::pairing::windows_install_script),
        )
        // Public: same-origin proxy for the prebuilt connector binaries — for hosts
        // that can reach this gateway but not GitHub (install.sh tries this first).
        .route(
            "/api/v1/connector/download/:asset",
            get(api::pairing::connector_download),
        )
        // Bot self-status: authenticated by the bot's Agent Bridge token (Bearer),
        // not a user JWT — the connector calls this to write the bot's own status
        // (ad-hoc or after a scheduled `status_update_prompt` run). No JWT layer.
        .route(
            "/api/v1/bots/:bot_id/self-status",
            post(api::bots::bot_self_status),
        )
        // LiveKit calls this from the media plane. Authentication is its signed
        // webhook JWT + raw-body SHA-256, not a browser session token.
        .route(
            "/api/v1/voice/livekit/webhook",
            post(api::voice::livekit_webhook).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        // Generic integration webhook ingress. Like the LiveKit route above it
        // sits outside browser auth: the provider authenticates with its own
        // signature over the raw body, verified before any JSON is parsed.
        .route(
            "/api/v1/integrations/:integration_id/:installation_id/events",
            post(api::integrations::receive).layer(DefaultBodyLimit::max(
                crate::domain::integrations::webhook::MAX_BODY_BYTES,
            )),
        )
        .route(
            "/internal/v1/voice/sessions/:voice_session_id/transcript-segments",
            post(api::voice::ingest_transcript_segment).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/internal/v1/voice/rooms/:room_name/context",
            get(api::voice::transcriber_context),
        )
        // Avatar images: public so an `<img src>` (no auth header) resolves. The
        // path is uuid-versioned + validated; the bytes aren't sensitive.
        .route(
            "/api/v1/users/:user_id/avatar/:file",
            get(api::avatars::get_user_avatar),
        )
        .route(
            "/api/v1/bots/:bot_id/avatar/:file",
            get(api::avatars::get_bot_avatar),
        )
        .route(
            "/api/v1/channels/:channel_id/avatar/:file",
            get(api::avatars::get_channel_avatar),
        )
        .route(
            "/api/v1/workspaces/:workspace_id/avatar/:file",
            get(api::avatars::get_workspace_avatar),
        )
}

fn build_ws_routes() -> Router<AppState> {
    // WebSocket endpoints are attached without JWT middleware; each handler
    // performs its own protocol-level validation where required.
    Router::new()
        .route("/ws", get(ws::browser::ws_handler))
        .route(
            "/ws/agent-bridge/control",
            get(ws::agent_bridge::control_handler),
        )
        .route("/ws/agent-bridge/data", get(ws::agent_bridge::data_handler))
}

async fn health() -> &'static str {
    "ok"
}

/// Apple Associated Domains file for Passkeys (`webcredentials`).
/// Served from the gateway so production can point the apex / www host at this
/// process (or proxy these paths) without a separate static site deploy.
async fn apple_app_site_association() -> impl axum::response::IntoResponse {
    let body = serde_json::json!({
        "webcredentials": {
            "apps": ["8M272Q9TAD.app.cheers.ios"]
        }
    });
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        axum::Json(body),
    )
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{header, Request},
        routing::get,
        Router,
    };
    use tower::Service;

    use super::*;

    #[tokio::test]
    async fn cors_allows_credentials_for_tauri_origin() {
        let mut service = Router::new()
            .route("/", get(|| async {}))
            .layer(cors_layer(vec![HeaderValue::from_static(
                "tauri://localhost",
            )]));
        let response = service
            .call(
                Request::builder()
                    .uri("/")
                    .header(header::ORIGIN, "tauri://localhost")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(
            response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some(&HeaderValue::from_static("tauri://localhost"))
        );
        assert_eq!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS),
            Some(&HeaderValue::from_static("true"))
        );
        assert_eq!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_EXPOSE_HEADERS),
            Some(&HeaderValue::from_static("x-request-id,www-authenticate"))
        );
    }

    #[tokio::test]
    async fn request_id_is_generated_and_propagated() {
        let request_id = HeaderName::from_static("x-request-id");
        let mut service = Router::new()
            .route("/", get(|| async {}))
            .layer(PropagateRequestIdLayer::new(request_id.clone()))
            .layer(SetRequestIdLayer::new(request_id.clone(), MakeRequestUuid));

        let response = service
            .call(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let value = response
            .headers()
            .get(&request_id)
            .and_then(|value| value.to_str().ok())
            .expect("x-request-id response header");

        assert!(uuid::Uuid::parse_str(value).is_ok());
    }
}
