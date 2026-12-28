//! Connector host management for Agent Bridge connectors.
//!
//! A bot remains the durable channel identity. Each row here represents one
//! concrete connector host with its own revocable, rotatable bearer secret.

use axum::{
    extract::{Path, Query, State},
    Extension, Json,
};
use serde_json::{json, Value};

use uuid::Uuid;

use crate::{
    api::{
        bots::{ensure_bot_owner_or_admin, ensure_recent_bot_owner_or_admin},
        middleware::Claims,
    },
    app_state::AppState,
    domain::bot_execution::{
        host_bindings,
        hosts::{self, BotHostBindingStatus, ConnectionState, HostActor, HostLifecycle},
        mcp_check, pairing,
    },
    errors::AppError,
};

/// GET /api/v1/me/hosts — List the authenticated user's own hosts (`hosts`)
/// together with the Cheers bots currently bound to each host (`bot_host_bindings`).
pub async fn list_my_hosts(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    let host_rows = sqlx::query!(
        "SELECT host_id, device_name, credential_prefix, is_disabled, disconnected_at, connector_version,
                capabilities, allowed_roots, last_seen_at, connected_at,
                created_at, updated_at, revoked_at
         FROM hosts
         WHERE owner_user_id = $1
         ORDER BY created_at DESC",
        &claims.sub
    )
    .fetch_all(&state.db)
    .await?;

    let binding_rows = sqlx::query!(
        "SELECT b.binding_id, b.bot_id, b.host_id, b.agent_type, b.status AS \"status!: BotHostBindingStatus\",
                b.root_scope, b.created_at, b.updated_at,
                ba.username, ba.display_name, ba.avatar_url
         FROM bot_host_bindings b
         JOIN hosts h ON h.host_id = b.host_id
         JOIN bots ba ON ba.bot_id = b.bot_id
         WHERE h.owner_user_id = $1
           AND h.revoked_at IS NULL
           AND b.revoked_at IS NULL
         ORDER BY b.created_at DESC",
        &claims.sub
    )
    .fetch_all(&state.db)
    .await?;

    let mut bindings_by_host: std::collections::HashMap<String, Vec<Value>> =
        std::collections::HashMap::new();
    for row in binding_rows {
        let host_id: String = row.host_id;
        let bot_id: String = row.bot_id;
        let binding_id: String = row.binding_id;
        let agent_type: String = row.agent_type;
        let status = row.status;
        let root_scope: Option<Value> = row.root_scope;
        let username: String = row.username;
        let display_name: Option<String> = row.display_name;
        let avatar_url: Option<String> = row.avatar_url;
        bindings_by_host.entry(host_id).or_default().push(json!({
            "binding_id": binding_id,
            "bot_id": bot_id,
            "bot_uri": format!("cheers:bot/{bot_id}"),
            "username": username,
            "display_name": display_name,
            "avatar_url": avatar_url,
            "agent_type": agent_type,
            "status": status,
            "root_scope": root_scope,
        }));
    }

    let connected = state.bot_locator.connected_hosts();
    let hosts: Vec<Value> = host_rows
        .into_iter()
        .map(|row| {
            let host_id: String = row.host_id;
            let device_name: String = row.device_name;
            let credential_prefix: Option<String> = row.credential_prefix;
            let status = HostLifecycle::derive(row.is_disabled, row.revoked_at.is_some());
            let connection_state = ConnectionState::derive(
                Uuid::parse_str(&host_id).is_ok_and(|id| connected.contains(&id)),
                row.last_seen_at.is_some(),
            );
            let connector_version: Option<String> = row.connector_version;
            let capabilities: Option<Value> = row.capabilities;
            let allowed_roots: Value = row.allowed_roots;
            let last_seen_at: Option<chrono::DateTime<chrono::Utc>> = row.last_seen_at;
            let connected_at: Option<chrono::DateTime<chrono::Utc>> = row.connected_at;
            let created_at: chrono::DateTime<chrono::Utc> = row.created_at;
            let updated_at: chrono::DateTime<chrono::Utc> = row.updated_at;
            let revoked_at: Option<chrono::DateTime<chrono::Utc>> = row.revoked_at;
            let bindings = bindings_by_host.remove(&host_id).unwrap_or_default();
            json!({
                "host_id": host_id,
                "uri": format!("cheers:host/{host_id}"),
                "device_name": device_name,
                "credential_prefix": credential_prefix,
                "status": status,
                "lifecycle": status,
                "is_disabled": row.is_disabled,
                "connection_state": connection_state,
                "disconnected_at": row.disconnected_at,
                "connector_version": connector_version,
                "capabilities": capabilities,
                "allowed_roots": allowed_roots,
                "last_seen_at": last_seen_at,
                "connected_at": connected_at,
                "created_at": created_at,
                "updated_at": updated_at,
                "revoked_at": revoked_at,
                "bindings": bindings,
            })
        })
        .collect();

    Ok(Json(json!({ "hosts": hosts })))
}

/// DELETE /api/v1/me/hosts/:host_id — Remove an owned device, including a host
/// whose final Bot binding was already removed. Detach historical sessions and
/// delete the host in one transaction.
pub async fn delete_my_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(host_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    let active_bot_ids = hosts::delete_owned(&state.db, host_actor(&claims), &host_id).await?;
    for bot_id in &active_bot_ids {
        kick_bot(&state, bot_id);
    }
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.deleted",
        None,
        Some(&host_id),
        Some(&claims.sub),
        json!({ "active_bot_ids": active_bot_ids }),
    )
    .await;
    Ok(Json(json!({ "host_id": host_id, "deleted": true })))
}

#[derive(serde::Deserialize)]
pub struct RebindHostBotRequest {
    pub bot_id: String,
    #[serde(default)]
    pub agent_type: Option<String>,
    #[serde(default)]
    pub root_scope: Option<Value>,
}

fn host_actor(claims: &Claims) -> HostActor<'_> {
    HostActor {
        user_id: &claims.sub,
        is_admin: crate::api::bots::is_admin(claims),
    }
}

/// Bind or promote a bot on the caller's host. Demotes its other active binding to
/// `standby` atomically (one active binding per bot).
pub async fn rebind_host_bot(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(host_id): Path<String>,
    Json(body): Json<RebindHostBotRequest>,
) -> Result<Json<Value>, AppError> {
    let bot_id = body.bot_id.trim();
    if bot_id.is_empty() {
        return Err(AppError::BadRequest("bot_id is required".into()));
    }
    ensure_recent_bot_owner_or_admin(&state, &claims, bot_id).await?;
    let row = host_bindings::rebind(
        &state.db,
        host_actor(&claims),
        bot_id,
        &host_id,
        body.agent_type.as_deref(),
        body.root_scope.as_ref(),
    )
    .await?;

    kick_bot(&state, bot_id);
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.rebound",
        Some(bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({ "root_scope": body.root_scope }),
    )
    .await;

    Ok(Json(json!({
        "binding_id": row.binding_id,
        "bot_id": bot_id,
        "host_id": host_id,
        "agent_type": row.agent_type,
        "status": row.status,
        "root_scope": row.root_scope,
    })))
}

#[derive(serde::Deserialize)]
pub struct HostListQuery {
    pairing_id: Option<String>,
}

pub async fn list_hosts(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bot_id): Path<String>,
    Query(query): Query<HostListQuery>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let bot_uuid = Uuid::parse_str(&bot_id).map_err(|_| AppError::NotFound)?;
    // Observe the code first: once redeemed, the following list sees the
    // committed host and binding. A pending observation can be overtaken by a host.
    let pairing_state = if let Some(code_id) = query.pairing_id {
        pairing::observe(&state.db, &bot_id, &code_id).await?
    } else {
        None
    };
    let rows = sqlx::query!(
        "SELECT h.host_id, bhb.binding_id, h.device_name, bhb.agent_type, h.credential_prefix,
                bhb.status AS \"status!: BotHostBindingStatus\", h.is_disabled, h.revoked_at AS host_revoked_at, h.disconnected_at,
                h.connector_version, h.capabilities, h.last_seen_at, h.connected_at,
                h.credential_rotated_at, h.created_at, h.updated_at,
                COALESCE(bhb.revoked_at, h.revoked_at) AS revoked_at,
                h.mcp_connection_state, h.mcp_state_updated_at, h.mcp_connected_at,
                h.mcp_last_seen_at, h.mcp_header_refresh, h.mcp_header_refresh_agent,
                h.mcp_header_refresh_at
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE bhb.bot_id = $1
         ORDER BY h.created_at DESC",
        &bot_id
    )
    .fetch_all(&state.db)
    .await?;

    let online_host = state.bot_locator.online_host(bot_uuid).await;
    let connected = state.bot_locator.connected_hosts();
    let mut hosts = Vec::with_capacity(rows.len());
    for row in rows {
        let host_id: String = row.host_id;
        let device_name: String = row.device_name;
        let agent_type: String = row.agent_type;
        let credential_prefix: Option<String> = row.credential_prefix;
        let status = row.status;
        let connector_version: Option<String> = row.connector_version;
        let capabilities: Option<Value> = row.capabilities;
        let last_seen_at: Option<chrono::DateTime<chrono::Utc>> = row.last_seen_at;
        let connected_at: Option<chrono::DateTime<chrono::Utc>> = row.connected_at;
        let credential_rotated_at: chrono::DateTime<chrono::Utc> = row.credential_rotated_at;
        let created_at: chrono::DateTime<chrono::Utc> = row.created_at;
        let updated_at: chrono::DateTime<chrono::Utc> = row.updated_at;
        let revoked_at: Option<chrono::DateTime<chrono::Utc>> = row.revoked_at;
        let mcp_connection_state: String = row.mcp_connection_state;
        let mcp_state_updated_at: chrono::DateTime<chrono::Utc> = row.mcp_state_updated_at;
        let mcp_connected_at: Option<chrono::DateTime<chrono::Utc>> = row.mcp_connected_at;
        let mcp_last_seen_at: Option<chrono::DateTime<chrono::Utc>> = row.mcp_last_seen_at;
        let mcp_header_refresh: Option<bool> = row.mcp_header_refresh;
        let mcp_header_refresh_agent: Option<String> = row.mcp_header_refresh_agent;
        let mcp_header_refresh_at: Option<chrono::DateTime<chrono::Utc>> =
            row.mcp_header_refresh_at;
        let mcp_delivery = capabilities
            .as_ref()
            .and_then(|caps| caps.get("mcp_delivery"))
            .cloned();
        let lifecycle = HostLifecycle::derive(row.is_disabled, row.host_revoked_at.is_some());
        let connection_state = ConnectionState::derive(
            Uuid::parse_str(&host_id).is_ok_and(|id| connected.contains(&id)),
            last_seen_at.is_some(),
        );
        hosts.push(json!({
            "lifecycle": lifecycle,
            "connection_state": connection_state,
            "disconnected_at": row.disconnected_at,
            "host_id": host_id,
            "binding_id": row.binding_id,
            "device_name": device_name,
            "agent_type": agent_type,
            "agent_profile": crate::domain::agent_catalog::profile(&agent_type),
            "credential_prefix": credential_prefix.unwrap_or_default(),
            "status": status,
            "online": host_bindings::is_online(online_host, &host_id, status, revoked_at.is_some() || row.is_disabled),
            "connector_version": connector_version,
            "capabilities": capabilities,
            "last_seen_at": last_seen_at,
            "connected_at": connected_at,
            "credential_rotated_at": Some(credential_rotated_at),
            "created_at": Some(created_at),
            "updated_at": Some(updated_at),
            "revoked_at": revoked_at,
            "mcp_connection_state": if revoked_at.is_some() { "revoked".to_string() } else { mcp_connection_state },
            "mcp_state_updated_at": Some(mcp_state_updated_at),
            "mcp_connected_at": mcp_connected_at,
            "mcp_last_seen_at": mcp_last_seen_at,
            // How the Agent reaches Cheers MCP, as the connector last reported it
            // in `ready` (docs/arch/MCP_AUTH_ISOLATION.md §3.5), and the Gateway's
            // verdict on whether this Agent build picks up renewed tokens.
            "mcp_delivery": mcp_delivery,
            "mcp_header_refresh": mcp_header_refresh,
            "mcp_header_refresh_agent": mcp_header_refresh_agent,
            "mcp_header_refresh_at": mcp_header_refresh_at,
        }));
    }
    Ok(Json(
        json!({ "bot_id": bot_id, "hosts": hosts, "pairing_state": pairing_state }),
    ))
}

/// The three-layer Cheers MCP check for one host (see `domain::bot_execution::mcp_check`).
pub async fn check_host_mcp(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let bot_uuid = Uuid::parse_str(&bot_id).map_err(|_| AppError::NotFound)?;
    let row = sqlx::query!(
        "SELECT bhb.status AS \"status!: BotHostBindingStatus\", h.is_disabled,
                COALESCE(bhb.revoked_at, h.revoked_at) AS revoked_at,
                bhb.agent_type, h.connector_version, h.last_seen_at,
                h.mcp_connection_state, h.mcp_token_issued_at, h.mcp_connected_at,
                h.mcp_last_seen_at, h.mcp_protocol_version, h.mcp_client_name,
                h.mcp_client_version, h.mcp_rejected_at, h.mcp_rejection
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE h.host_id = $1 AND bhb.bot_id = $2",
        &host_id,
        &bot_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;

    let status = row.status;
    let revoked_at: Option<chrono::DateTime<chrono::Utc>> = row.revoked_at;
    let revoked = revoked_at.is_some();
    let online = host_bindings::is_online(
        state.bot_locator.online_host(bot_uuid).await,
        &host_id,
        status,
        revoked || row.is_disabled,
    );
    let agent_type: String = row.agent_type;
    let host = mcp_check::HostEvidence {
        revoked,
        online,
        connector_version: row.connector_version,
        last_seen_at: row.last_seen_at,
        agent: crate::domain::agent_catalog::profile(&agent_type),
        mcp_state: if revoked {
            "revoked".into()
        } else {
            row.mcp_connection_state
        },
        mcp_token_issued_at: row.mcp_token_issued_at,
        mcp_connected_at: row.mcp_connected_at,
        mcp_last_seen_at: row.mcp_last_seen_at,
        mcp_protocol_version: row.mcp_protocol_version,
        mcp_client_name: row.mcp_client_name,
        mcp_client_version: row.mcp_client_version,
        mcp_rejected_at: row.mcp_rejected_at,
        mcp_rejection: row.mcp_rejection,
        status: if row.is_disabled {
            BotHostBindingStatus::Disabled
        } else {
            status
        },
    };
    let resource_url = state.config.mcp_resource_url();
    let gateway = mcp_check::GatewayEvidence {
        public_url: state.config.mcp_public_url.as_deref(),
        resource_url: &resource_url,
        protocol_version: crate::api::mcp::MCP_PROTOCOL_VERSION,
        legacy_protocol_versions: &crate::api::mcp::MCP_LEGACY_PROTOCOL_VERSIONS,
    };
    let report = mcp_check::evaluate(&gateway, &host, chrono::Utc::now());
    Ok(Json(json!(report)))
}

pub async fn list_host_repositories(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    if !host_bindings::is_active(&state.db, &bot_id, &host_id).await? {
        return Err(AppError::BadRequest(
            "repository discovery requires the Bot's active Host".into(),
        ));
    }
    let bot_id = Uuid::parse_str(&bot_id).map_err(|_| AppError::NotFound)?;
    Ok(Json(
        crate::api::workspace::discover_bot_repositories(&state, bot_id).await?,
    ))
}

#[derive(serde::Deserialize)]
pub struct HostAvailability {
    is_disabled: bool,
}

/// A reversible device-wide switch. Preserve each bot's chosen binding.
pub async fn set_host_availability(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(host_id): Path<String>,
    Json(body): Json<HostAvailability>,
) -> Result<Json<Value>, AppError> {
    crate::domain::auth_sessions::require_recent_auth(&state.db, &claims.sub, &claims.sid).await?;
    let affected =
        hosts::set_disabled(&state.db, host_actor(&claims), &host_id, body.is_disabled).await?;
    for bot_id in affected {
        kick_bot(&state, &bot_id);
    }
    let lifecycle = HostLifecycle::derive(body.is_disabled, false);
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.availability_changed",
        None,
        Some(&host_id),
        Some(&claims.sub),
        json!({"lifecycle": lifecycle}),
    )
    .await;
    Ok(Json(json!({"host_id": host_id, "lifecycle": lifecycle})))
}

/// Disabling a route cannot invalidate a sibling bot's device credential.
pub async fn disable_binding(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_recent_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let previous = host_bindings::disable(&state.db, &bot_id, &host_id).await?;
    if previous == BotHostBindingStatus::Active {
        kick_bot(&state, &bot_id);
    }
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.binding_disabled",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({"previous_status": previous}),
    )
    .await;
    Ok(Json(
        json!({"bot_id": bot_id, "host_id": host_id, "status": BotHostBindingStatus::Disabled}),
    ))
}

pub async fn activate_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_recent_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    host_bindings::activate(&state.db, &bot_id, &host_id).await?;
    kick_bot(&state, &bot_id);
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.activated",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({}),
    )
    .await;
    tracing::info!(%bot_id, %host_id, owner = %claims.sub, "connector host activated");
    Ok(Json(
        json!({"bot_id": bot_id, "host_id": host_id, "status": BotHostBindingStatus::Active}),
    ))
}

pub async fn rotate_host_credential(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_recent_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let hosts::RotatedCredential {
        credential,
        prefix,
        active_bot_ids,
    } = hosts::rotate_credential(&state.db, host_actor(&claims), &bot_id, &host_id).await?;
    for affected_bot_id in active_bot_ids {
        kick_bot(&state, &affected_bot_id);
    }
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.credential_rotated",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({ "credential_prefix": prefix }),
    )
    .await;
    tracing::info!(%bot_id, %host_id, credential_prefix = %prefix, owner = %claims.sub, "connector host credential rotated");
    Ok(Json(json!({
        "bot_id": bot_id,
        "host_id": host_id,
        "credential": credential,
        "credential_prefix": prefix,
        "note": "Store this credential now. It is shown once and replaces only this host's previous credential."
    })))
}

pub async fn reconnect_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    if !host_bindings::is_active(&state.db, &bot_id, &host_id).await? {
        return Err(AppError::BadRequest(
            "only the active host can be reconnected".into(),
        ));
    }
    kick_bot(&state, &bot_id);
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.reconnect_requested",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({}),
    )
    .await;
    tracing::info!(%bot_id, %host_id, owner = %claims.sub, "connector host reconnect requested");
    Ok(Json(json!({
        "bot_id": bot_id,
        "host_id": host_id,
        "reconnect_requested": true
    })))
}

pub async fn cancel_pairing(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let code_id = pairing::cancel(&state.db, host_actor(&claims), &bot_id, &host_id).await?;
    crate::domain::bot_management_audit::record(
        &state.db,
        "pairing.cancelled",
        Some(&bot_id),
        None,
        Some(&claims.sub),
        json!({"pairing_id": code_id}),
    )
    .await;
    Ok(Json(
        json!({"bot_id": bot_id, "host_id": host_id, "revoked": true}),
    ))
}

pub async fn revoke_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let hosts::Revocation {
        previous_status,
        active_bot_ids,
    } = hosts::revoke(&state.db, host_actor(&claims), &bot_id, &host_id).await?;
    for affected_bot_id in active_bot_ids {
        kick_bot(&state, &affected_bot_id);
    }
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.revoked",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({ "previous_status": previous_status }),
    )
    .await;
    tracing::info!(%bot_id, %host_id, owner = %claims.sub, "connector host revoked");
    Ok(Json(
        json!({"bot_id": bot_id, "host_id": host_id, "revoked": true}),
    ))
}

pub async fn delete_host_record(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    hosts::delete_revoked(&state.db, host_actor(&claims), &bot_id, &host_id).await?;
    crate::domain::bot_management_audit::record(
        &state.db,
        "host.deleted",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({}),
    )
    .await;

    tracing::info!(
        %bot_id,
        %host_id,
        owner = %claims.sub,
        "connector host record deleted"
    );

    Ok(Json(json!({
        "bot_id": bot_id,
        "host_id": host_id,
        "deleted": true
    })))
}

fn kick_bot(state: &AppState, bot_id: &str) {
    if let Ok(id) = Uuid::parse_str(bot_id) {
        state.bot_registry.kick(id);
    }
}
