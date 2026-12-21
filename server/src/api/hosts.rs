//! Connector host management for Agent Bridge connectors.
//!
//! A bot remains the durable channel identity. Each row here represents one
//! concrete connector host with its own revocable, rotatable bearer secret.

use axum::{
    extract::{Path, State},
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
    domain::mcp_check,
    errors::AppError,
    infra::crypto::{generate_host_credential, hash_host_credential},
};

/// GET /api/v1/me/hosts — List the authenticated user's own hosts (`hosts`)
/// together with the Cheers bots currently bound to each host (`bot_host_bindings`).
pub async fn list_my_hosts(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    use sqlx::Row;

    let host_rows = sqlx::query(
        "SELECT host_id, device_name, credential_prefix, status, connector_version,
                capabilities, allowed_roots, last_seen_at, connected_at,
                created_at, updated_at, revoked_at
         FROM hosts
         WHERE owner_user_id = $1
           AND revoked_at IS NULL
         ORDER BY created_at DESC",
    )
    .bind(&claims.sub)
    .fetch_all(&state.db)
    .await?;

    let binding_rows = sqlx::query(
        "SELECT b.binding_id, b.bot_id, b.host_id, b.agent_type, b.status,
                b.root_scope, b.created_at, b.updated_at,
                ba.username, ba.display_name, ba.avatar_url
         FROM bot_host_bindings b
         JOIN hosts h ON h.host_id = b.host_id
         JOIN bots ba ON ba.bot_id = b.bot_id
         WHERE h.owner_user_id = $1
           AND h.revoked_at IS NULL
           AND b.revoked_at IS NULL
         ORDER BY b.created_at DESC",
    )
    .bind(&claims.sub)
    .fetch_all(&state.db)
    .await?;

    let mut bindings_by_host: std::collections::HashMap<String, Vec<Value>> =
        std::collections::HashMap::new();
    for row in binding_rows {
        let host_id: String = row.try_get("host_id")?;
        let bot_id: String = row.try_get("bot_id")?;
        let binding_id: String = row.try_get("binding_id")?;
        let agent_type: String = row.try_get("agent_type")?;
        let status: String = row.try_get("status")?;
        let root_scope: Option<Value> = row.try_get("root_scope")?;
        let username: String = row.try_get("username")?;
        let display_name: Option<String> = row.try_get("display_name")?;
        let avatar_url: Option<String> = row.try_get("avatar_url")?;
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

    let hosts: Vec<Value> = host_rows
        .into_iter()
        .map(|row| -> Result<Value, sqlx::Error> {
            let host_id: String = row.try_get("host_id")?;
            let device_name: String = row.try_get("device_name")?;
            let credential_prefix: Option<String> = row.try_get("credential_prefix")?;
            let status: String = row.try_get("status")?;
            let connector_version: Option<String> = row.try_get("connector_version")?;
            let capabilities: Option<Value> = row.try_get("capabilities")?;
            let allowed_roots: Value = row.try_get("allowed_roots")?;
            let last_seen_at: Option<chrono::DateTime<chrono::Utc>> =
                row.try_get("last_seen_at")?;
            let connected_at: Option<chrono::DateTime<chrono::Utc>> =
                row.try_get("connected_at")?;
            let created_at: chrono::DateTime<chrono::Utc> = row.try_get("created_at")?;
            let updated_at: chrono::DateTime<chrono::Utc> = row.try_get("updated_at")?;
            let bindings = bindings_by_host.remove(&host_id).unwrap_or_default();
            Ok(json!({
                "host_id": host_id,
                "uri": format!("cheers:host/{host_id}"),
                "device_name": device_name,
                "credential_prefix": credential_prefix,
                "status": status,
                "connector_version": connector_version,
                "capabilities": capabilities,
                "allowed_roots": allowed_roots,
                "last_seen_at": last_seen_at,
                "connected_at": connected_at,
                "created_at": created_at,
                "updated_at": updated_at,
                "bindings": bindings,
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Json(json!({ "hosts": hosts })))
}

#[derive(serde::Deserialize)]
pub struct RebindHostBotRequest {
    pub bot_id: String,
    #[serde(default)]
    pub agent_type: Option<String>,
    #[serde(default)]
    pub root_scope: Option<Value>,
}

/// POST /api/v1/me/hosts/:host_id/bindings — Bind or promote a bot onto one of
async fn ensure_host_owner_or_admin(
    state: &AppState,
    claims: &Claims,
    host_id: &str,
) -> Result<(), AppError> {
    if crate::api::bots::is_admin(claims) {
        return Ok(());
    }
    let owner_user_id: Option<String> =
        sqlx::query_scalar("SELECT owner_user_id FROM hosts WHERE host_id = $1")
            .bind(host_id)
            .fetch_optional(&state.db)
            .await?;
    let Some(owner_user_id) = owner_user_id else {
        return Err(AppError::NotFound);
    };
    if owner_user_id != claims.sub {
        return Err(AppError::Forbidden("host belongs to another user".into()));
    }
    Ok(())
}

/// the caller's own hosts. Demotes any other active binding for that bot to
/// `standby` atomically (one active binding per bot).
pub async fn rebind_host_bot(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(host_id): Path<String>,
    Json(body): Json<RebindHostBotRequest>,
) -> Result<Json<Value>, AppError> {
    use sqlx::Row;
    let bot_id = body.bot_id.trim();
    if bot_id.is_empty() {
        return Err(AppError::BadRequest("bot_id is required".into()));
    }
    if body.root_scope.is_some() {
        return Err(AppError::BadRequest(
            "root_scope narrowing is not yet enforced".into(),
        ));
    }
    ensure_recent_bot_owner_or_admin(&state, &claims, bot_id).await?;
    let admin = crate::api::bots::is_admin(&claims);

    let mut tx = state.db.begin().await?;
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)").bind(bot_id),
    )
    .await?;

    let host_row = sqlx::query(
        "SELECT owner_user_id, status, revoked_at, credential_hash
         FROM hosts
         WHERE host_id = $1
         FOR UPDATE",
    )
    .bind(&host_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    let owner_user_id: String = host_row.try_get("owner_user_id")?;
    let host_status: String = host_row.try_get("status")?;
    let revoked_at: Option<chrono::DateTime<chrono::Utc>> = host_row.try_get("revoked_at")?;
    let credential_hash: Option<String> = host_row.try_get("credential_hash")?;
    if !admin && owner_user_id != claims.sub {
        return Err(AppError::Forbidden("host belongs to another user".into()));
    }
    if revoked_at.is_some() || host_status != "active" || credential_hash.is_none() {
        return Err(AppError::BadRequest(
            "host must be active and paired before binding a bot".into(),
        ));
    }

    sqlx::query(
        "UPDATE bot_host_bindings
         SET status = 'standby', updated_at = NOW()
         WHERE bot_id = $1 AND host_id <> $2 AND status = 'active' AND revoked_at IS NULL",
    )
    .bind(bot_id)
    .bind(&host_id)
    .execute(&mut *tx)
    .await?;

    let agent_type = body
        .agent_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let binding_id = Uuid::new_v4().to_string();
    let row = sqlx::query(
        "INSERT INTO bot_host_bindings (binding_id, bot_id, host_id, agent_type, status, root_scope)
         VALUES ($1, $2, $3, COALESCE($4, 'generic'), 'active', $5)
         ON CONFLICT (bot_id, host_id) DO UPDATE SET
             status = 'active',
             revoked_at = NULL,
             agent_type = COALESCE($4, bot_host_bindings.agent_type),
             root_scope = COALESCE($5, bot_host_bindings.root_scope),
             updated_at = NOW()
         RETURNING binding_id, agent_type, status, root_scope",
    )
    .bind(&binding_id)
    .bind(bot_id)
    .bind(&host_id)
    .bind(agent_type)
    .bind(body.root_scope.clone())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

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

    let returned_binding_id: String = row.try_get("binding_id")?;
    let returned_agent_type: String = row.try_get("agent_type")?;
    let returned_status: String = row.try_get("status")?;
    let returned_root_scope: Option<Value> = row.try_get("root_scope")?;
    Ok(Json(json!({
        "binding_id": returned_binding_id,
        "bot_id": bot_id,
        "host_id": host_id,
        "agent_type": returned_agent_type,
        "status": returned_status,
        "root_scope": returned_root_scope,
    })))
}

pub async fn list_hosts(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bot_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let bot_uuid = Uuid::parse_str(&bot_id).map_err(|_| AppError::NotFound)?;
    let bot_online = state.bot_locator.is_online(bot_uuid).await;
    // A revoked pending host never held a credential and is not a runtime
    // location — it is an abandoned pairing attempt, kept only until the reaper
    // clears it with its code (up to a day). Listing it as a device is noise, and
    // replacing a code in the setup wizard leaves one behind every time. The
    // management audit log keeps the trail.
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT h.host_id, h.device_name, bhb.agent_type, h.credential_prefix,
                CASE WHEN h.status = 'pending' THEN 'pending' ELSE bhb.status END AS status,
                h.connector_version, h.capabilities, h.last_seen_at, h.connected_at,
                h.credential_rotated_at, h.created_at, h.updated_at,
                COALESCE(bhb.revoked_at, h.revoked_at) AS revoked_at,
                h.mcp_connection_state, h.mcp_state_updated_at, h.mcp_connected_at,
                h.mcp_last_seen_at, h.mcp_header_refresh, h.mcp_header_refresh_agent,
                h.mcp_header_refresh_at
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE bhb.bot_id = $1
           AND NOT (h.status = 'pending' AND COALESCE(bhb.revoked_at, h.revoked_at) IS NOT NULL)
         ORDER BY h.created_at DESC",
    )
    .bind(&bot_id)
    .fetch_all(&state.db)
    .await?;

    let mut hosts = Vec::with_capacity(rows.len());
    for row in rows {
        let host_id: String = row.try_get("host_id")?;
        let device_name: String = row.try_get("device_name")?;
        let agent_type: String = row.try_get("agent_type")?;
        let credential_prefix: Option<String> = row.try_get("credential_prefix")?;
        let status: String = row.try_get("status")?;
        let connector_version: Option<String> = row.try_get("connector_version")?;
        let capabilities: Option<Value> = row.try_get("capabilities")?;
        let last_seen_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("last_seen_at")?;
        let connected_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("connected_at")?;
        let credential_rotated_at: chrono::DateTime<chrono::Utc> =
            row.try_get("credential_rotated_at")?;
        let created_at: chrono::DateTime<chrono::Utc> = row.try_get("created_at")?;
        let updated_at: chrono::DateTime<chrono::Utc> = row.try_get("updated_at")?;
        let revoked_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("revoked_at")?;
        let mcp_connection_state: String = row.try_get("mcp_connection_state")?;
        let mcp_state_updated_at: chrono::DateTime<chrono::Utc> =
            row.try_get("mcp_state_updated_at")?;
        let mcp_connected_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("mcp_connected_at")?;
        let mcp_last_seen_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("mcp_last_seen_at")?;
        let mcp_header_refresh: Option<bool> = row.try_get("mcp_header_refresh")?;
        let mcp_header_refresh_agent: Option<String> = row.try_get("mcp_header_refresh_agent")?;
        let mcp_header_refresh_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("mcp_header_refresh_at")?;
        let mcp_delivery = capabilities
            .as_ref()
            .and_then(|caps| caps.get("mcp_delivery"))
            .cloned();
        hosts.push(json!({
            "host_id": host_id,
            "device_name": device_name,
            "agent_type": agent_type,
            "agent_profile": crate::domain::agent_catalog::profile(&agent_type),
            "credential_prefix": credential_prefix.unwrap_or_default(),
            "status": status,
            "online": bot_online && status == "active" && revoked_at.is_none(),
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
    Ok(Json(json!({ "bot_id": bot_id, "hosts": hosts })))
}

/// The three-layer Cheers MCP check for one host (see `domain::mcp_check`).
pub async fn check_host_mcp(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let bot_uuid = Uuid::parse_str(&bot_id).map_err(|_| AppError::NotFound)?;
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT CASE WHEN h.status = 'pending' THEN 'pending' ELSE bhb.status END AS status,
                COALESCE(bhb.revoked_at, h.revoked_at) AS revoked_at,
                bhb.agent_type, h.connector_version, h.last_seen_at,
                h.mcp_connection_state, h.mcp_token_issued_at, h.mcp_connected_at,
                h.mcp_last_seen_at, h.mcp_protocol_version, h.mcp_client_name,
                h.mcp_client_version, h.mcp_rejected_at, h.mcp_rejection
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE h.host_id = $1 AND bhb.bot_id = $2",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;

    let status: String = row.try_get("status")?;
    let revoked_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("revoked_at")?;
    let revoked = revoked_at.is_some();
    let online = !revoked && status == "active" && state.bot_locator.is_online(bot_uuid).await;
    let agent_type: String = row.try_get("agent_type")?;
    let host = mcp_check::HostEvidence {
        revoked,
        online,
        connector_version: row.try_get("connector_version")?,
        last_seen_at: row.try_get("last_seen_at")?,
        agent: crate::domain::agent_catalog::profile(&agent_type),
        mcp_state: if revoked {
            "revoked".into()
        } else {
            row.try_get("mcp_connection_state")?
        },
        mcp_token_issued_at: row.try_get("mcp_token_issued_at")?,
        mcp_connected_at: row.try_get("mcp_connected_at")?,
        mcp_last_seen_at: row.try_get("mcp_last_seen_at")?,
        mcp_protocol_version: row.try_get("mcp_protocol_version")?,
        mcp_client_name: row.try_get("mcp_client_name")?,
        mcp_client_version: row.try_get("mcp_client_version")?,
        mcp_rejected_at: row.try_get("mcp_rejected_at")?,
        mcp_rejection: row.try_get("mcp_rejection")?,
        status,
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
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM hosts h
            JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
            WHERE h.host_id = $1 AND bhb.bot_id = $2
              AND h.status = 'active' AND h.revoked_at IS NULL
              AND bhb.status = 'active' AND bhb.revoked_at IS NULL
        )",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_one(&state.db)
    .await?;
    if !active {
        return Err(AppError::BadRequest(
            "repository discovery requires the Bot's active Host".into(),
        ));
    }
    let bot_id = Uuid::parse_str(&bot_id).map_err(|_| AppError::NotFound)?;
    Ok(Json(
        crate::api::workspace::discover_bot_repositories(&state, bot_id).await?,
    ))
}

pub async fn activate_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_recent_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtext($1)::bigint)",
            &bot_id,
        ),
    )
    .await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM hosts h
            JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
            WHERE h.host_id = $1 AND bhb.bot_id = $2
              AND h.revoked_at IS NULL AND bhb.revoked_at IS NULL
              AND bhb.status IN ('active', 'standby')
              AND h.credential_hash IS NOT NULL
        )",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(AppError::NotFound);
    }
    sqlx::query(
        "UPDATE bot_host_bindings SET status = 'standby', updated_at = NOW()
         WHERE bot_id = $1 AND status = 'active' AND revoked_at IS NULL",
    )
    .bind(&bot_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE bot_host_bindings SET status = 'active', updated_at = NOW()
         WHERE host_id = $1 AND bot_id = $2 AND revoked_at IS NULL",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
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
        json!({"bot_id": bot_id, "host_id": host_id, "status": "active"}),
    ))
}

pub async fn rotate_host_credential(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_recent_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    ensure_host_owner_or_admin(&state, &claims, &host_id).await?;
    let active_bot_ids: Vec<String> = sqlx::query_scalar(
        "SELECT bot_id FROM bot_host_bindings
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
    )
    .bind(&host_id)
    .fetch_all(&state.db)
    .await?;
    let credential = generate_host_credential();
    let hash = hash_host_credential(&credential);
    let prefix = credential[..credential.len().min(13)].to_string();
    let status: Option<String> = sqlx::query_scalar(
        "UPDATE hosts h
         SET credential_hash = $1, credential_prefix = $2,
             credential_rotated_at = NOW(), updated_at = NOW(),
             mcp_connection_state = 'unconfigured', mcp_state_updated_at = NOW(),
             mcp_connected_at = NULL, mcp_last_seen_at = NULL,
             mcp_token_issued_at = NULL, mcp_protocol_version = NULL,
             mcp_client_name = NULL, mcp_client_version = NULL,
             mcp_rejected_at = NULL, mcp_rejection = NULL
         FROM bot_host_bindings bhb
         WHERE h.host_id = $3 AND bhb.host_id = h.host_id AND bhb.bot_id = $4
           AND h.revoked_at IS NULL AND bhb.revoked_at IS NULL
           AND bhb.status IN ('active', 'standby') AND h.credential_hash IS NOT NULL
         RETURNING bhb.status",
    )
    .bind(&hash)
    .bind(&prefix)
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_optional(&state.db)
    .await?;
    let Some(_status) = status else {
        return Err(AppError::NotFound);
    };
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
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM hosts h
            JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
            WHERE h.host_id = $1 AND bhb.bot_id = $2
              AND h.status = 'active' AND h.revoked_at IS NULL
              AND bhb.status = 'active' AND bhb.revoked_at IS NULL
        )",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_one(&state.db)
    .await?;
    if !active {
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

pub async fn revoke_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((bot_id, host_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    ensure_host_owner_or_admin(&state, &claims, &host_id).await?;
    let mut tx = state.db.begin().await?;
    let previous_status: Option<String> = sqlx::query_scalar(
        "SELECT CASE WHEN h.status = 'pending' THEN 'pending' ELSE bhb.status END
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE h.host_id = $1 AND bhb.bot_id = $2
         FOR UPDATE OF h, bhb",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(previous_status) = previous_status else {
        return Err(AppError::NotFound);
    };
    if previous_status == "pending" {
        sqlx::query!(
            "UPDATE host_pairing_codes SET revoked = TRUE
             WHERE host_id = $1 AND bot_id = $2
               AND redeemed_at IS NULL AND NOT revoked",
            &host_id,
            &bot_id,
        )
        .execute(&mut *tx)
        .await?;
    }
    let active_bot_ids: Vec<String> = sqlx::query_scalar(
        "SELECT bot_id FROM bot_host_bindings
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
    )
    .bind(&host_id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE bot_host_bindings
         SET revoked_at = COALESCE(revoked_at, NOW()), status = 'disabled', updated_at = NOW()
         WHERE host_id = $1 AND revoked_at IS NULL",
    )
    .bind(&host_id)
    .execute(&mut *tx)
    .await?;
    let next_host_status = status_after_revoke(&previous_status);
    sqlx::query(
        "UPDATE hosts
         SET revoked_at = COALESCE(revoked_at, NOW()), status = $2,
             mcp_connection_state = 'revoked', mcp_state_updated_at = NOW(), updated_at = NOW()
         WHERE host_id = $1",
    )
    .bind(&host_id)
    .bind(next_host_status)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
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
    ensure_host_owner_or_admin(&state, &claims, &host_id).await?;
    let mut tx = state.db.begin().await?;

    let revoked_at: Option<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar(
        "SELECT COALESCE(bhb.revoked_at, h.revoked_at)
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE h.host_id = $1 AND bhb.bot_id = $2
         FOR UPDATE OF h, bhb",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .fetch_optional(&mut *tx)
    .await?;

    match revoked_at {
        None => return Err(AppError::NotFound),
        Some(None) => {
            return Err(AppError::BadRequest(
                "revoke the host before deleting its record".into(),
            ));
        }
        Some(Some(_)) => {}
    }

    sqlx::query(
        "DELETE FROM bot_host_bindings
         WHERE host_id = $1 AND bot_id = $2",
    )
    .bind(&host_id)
    .bind(&bot_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM hosts WHERE host_id = $1")
        .bind(&host_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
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
/// A revoked pending Host stays pending until `pairing_reaper` removes
/// it with its revoked code. Credentialed Hosts become disabled.
fn status_after_revoke(previous_status: &str) -> &'static str {
    if previous_status == "pending" {
        "pending"
    } else {
        "disabled"
    }
}

fn kick_bot(state: &AppState, bot_id: &str) {
    if let Ok(id) = Uuid::parse_str(bot_id) {
        state.bot_registry.kick(id);
    }
}

#[cfg(test)]
mod tests {
    use super::status_after_revoke;

    #[test]
    fn pending_revoke_remains_reapable() {
        assert_eq!(status_after_revoke("pending"), "pending");
        assert_eq!(status_after_revoke("active"), "disabled");
        assert_eq!(status_after_revoke("standby"), "disabled");
    }
}
