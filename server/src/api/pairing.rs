//! Host pairing — the shared primitive behind all connector setup
//! modes (manual / install-script / agent-self-connect).
//!
//! Flow: an owner creates a pending host and receives a short-lived,
//! single-use pairing code. A host redeems it once, anonymously, over TLS, to
//! activate that host and receive its credential + connector config.
//! The code and credential plaintexts are never stored. Redeeming a new terminal
//! makes it the bot's sole active host; older hosts remain
//! registered as standby and can be reactivated by the owner.
//!
//! Public surface is intentionally tiny: only `redeem` is unauthenticated (it
//! authenticates by the code itself). Create / config sit behind JWT and
//! `ensure_bot_owner_or_admin`.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap},
    response::IntoResponse,
    Extension, Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use uuid::Uuid;

use crate::{
    api::bots::{ensure_bot_owner_or_admin, ensure_recent_bot_owner_or_admin, version_triple},
    api::middleware::Claims,
    app_state::AppState,
    domain::agent_catalog,
    domain::connector_config::{
        self, control_url, data_url, RenderParams, TokenRef, DEFAULT_PUBLIC_BASE,
    },
    errors::AppError,
    infra::crypto::{
        generate_host_credential, generate_pairing_code, hash_host_credential, hash_pairing_code,
    },
};

/// How long a freshly minted code stays redeemable (15 minutes). Short by
/// design: the code is an ownerless bearer secret, so TTL + single-use + its
/// scope being exactly one pending host are what bound it.
const PAIRING_TTL_SECS: f64 = 900.0;

/// Per-bot live (un-redeemed, un-revoked, un-expired) code cap. One code per
/// target host is the norm; this stops an accidental mint loop hoarding codes.
const MAX_LIVE_PAIRINGS_PER_BOT: i64 = 5;

/// Per-owner global live-code cap. With up to 50 bots × 5/bot the per-bot cap
/// alone allows 250 outstanding secrets; this is the real abuse bound.
const MAX_LIVE_PAIRINGS_PER_OWNER: i64 = 20;

/// Sidecar path (relative to the connector config dir) the generated config
/// reads the host credential from. The install script writes the
/// plaintext here with 0600.
fn token_file_path(account_id: &str) -> String {
    format!("secrets/{account_id}.token")
}

/// Resolve the public WS base the connector should dial, and whether it came
/// from explicit config (vs. the localhost fallback that may need port-forward).
fn resolve_public_base(state: &AppState) -> (String, bool) {
    match state.config.connector_public_base.as_deref() {
        Some(b) if !b.trim().is_empty() => (b.trim().to_string(), true),
        _ => (DEFAULT_PUBLIC_BASE.to_string(), false),
    }
}

/// Normalize an agent_type input: any well-formed agent id, else generic.
fn normalize_agent_type(raw: Option<&str>) -> String {
    raw.map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_agent_id(s))
        .unwrap_or_else(|| agent_catalog::GENERIC_ID.into())
}

fn validate_agent_type(raw: &str) -> Result<String, AppError> {
    let value = raw.trim().to_ascii_lowercase();
    if !is_agent_id(&value) {
        return Err(AppError::BadRequest(
            "agent_type must be an ACP agent id (a lowercase letter, then a-z, 0-9, or -)".into(),
        ));
    }
    Ok(value)
}

/// ACP registry id syntax, which Cheers short names and `generic` also follow.
fn is_agent_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Renders the connector TOML off the async runtime: registry-derived presets
/// may make blocking ACP/npm registry fetches.
async fn render_config_toml(
    params: RenderParams,
    binding_id: Option<String>,
) -> Result<String, AppError> {
    tokio::task::spawn_blocking(move || {
        connector_config::render_bound_toml(&params, binding_id.as_deref())
    })
    .await
    .map_err(|e| AppError::Internal(format!("render connector config: {e}")))
}

#[derive(Deserialize)]
pub struct CreateHostRequest {
    /// Catalog id, ACP registry id, or generic (drives adapter.command).
    pub agent_type: String,
    /// Optional label known before the terminal redeems the code. The terminal
    /// may replace the placeholder with its local hostname during redemption.
    #[serde(default)]
    pub device_name: Option<String>,
}

/// POST /api/v1/bots/{bot_id}/hosts — create one pending host.
/// Owner/admin only. Returns its plaintext pairing code **once**.
pub async fn create_host(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bot_id): Path<String>,
    Json(body): Json<CreateHostRequest>,
) -> Result<Json<Value>, AppError> {
    ensure_recent_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let agent_type = validate_agent_type(&body.agent_type)?;

    let pairing_code = generate_pairing_code();
    let code_hash = hash_pairing_code(&pairing_code);
    let pairing_id = Uuid::new_v4().to_string();
    let host_id = Uuid::new_v4().to_string();
    let binding_id = Uuid::new_v4().to_string();
    let device_name = normalize_device_name(
        body.device_name.as_deref(),
        &format!("Pending host {}", &host_id[..8]),
    )?;

    // Cap check + insert run in one transaction guarded by a per-owner advisory
    // lock (audit follow-up L1): previously the two COUNT(*)s and the INSERT were
    // independent autocommit statements, so two interleaved mints could both pass
    // a sub-cap count and both insert, racing past the caps. The xact lock
    // serializes a single owner's concurrent mints (the realistic race: double
    // submit / retry); it's released on commit or on rollback when `tx` drops.
    let mut tx = state.db.begin().await?;
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtext($1)::bigint)",
            &claims.sub,
        ),
    )
    .await?;

    let live_for_bot: i64 = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "value!" FROM host_pairing_codes
         WHERE bot_id = $1 AND redeemed_at IS NULL AND NOT revoked AND expires_at > NOW()"#,
        &bot_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    if live_for_bot >= MAX_LIVE_PAIRINGS_PER_BOT {
        return Err(AppError::Forbidden(format!(
            "too many pending hosts for this bot (max {MAX_LIVE_PAIRINGS_PER_BOT}); revoke one first"
        )));
    }

    // Per-owner global cap (uses the partial index ix_enrollment_codes_live).
    let live_for_owner: i64 = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "value!" FROM host_pairing_codes
         WHERE created_by = $1 AND redeemed_at IS NULL AND NOT revoked AND expires_at > NOW()"#,
        &claims.sub,
    )
    .fetch_one(&mut *tx)
    .await?;
    if live_for_owner >= MAX_LIVE_PAIRINGS_PER_OWNER {
        return Err(AppError::Forbidden(format!(
            "too many pending hosts (max {MAX_LIVE_PAIRINGS_PER_OWNER} per user); revoke one first"
        )));
    }

    sqlx::query!(
        "INSERT INTO hosts
           (host_id, owner_user_id, device_name, status)
         VALUES ($1, $2, $3, 'pending')
         ON CONFLICT (host_id) DO NOTHING",
        &host_id,
        &claims.sub,
        &device_name
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "INSERT INTO bot_host_bindings
           (binding_id, bot_id, host_id, agent_type, status)
         VALUES ($1, $2, $3, $4, 'standby')
         ON CONFLICT (bot_id, host_id) DO NOTHING",
        &binding_id,
        &bot_id,
        &host_id,
        &agent_type
    )
    .execute(&mut *tx)
    .await?;

    let row = sqlx::query!(
        "INSERT INTO host_pairing_codes
            (code_id, bot_id, code_hash, created_by, agent_type, host_id, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, NOW() + make_interval(secs => $7))
         RETURNING expires_at",
        &pairing_id,
        &bot_id,
        &code_hash,
        &claims.sub,
        &agent_type,
        &host_id,
        PAIRING_TTL_SECS,
    )
    .fetch_one(&mut *tx)
    .await?;
    let expires_at: chrono::DateTime<chrono::Utc> = row.expires_at.clone();
    tx.commit().await?;

    crate::domain::bot_management_audit::record(
        &state.db,
        "host.created",
        Some(&bot_id),
        Some(&host_id),
        Some(&claims.sub),
        json!({ "device_name": device_name, "agent_type": agent_type, "status": "pending" }),
    )
    .await;

    let (public_base, configured) = resolve_public_base(&state);

    // Audit only the prefix + bot_id — never the code (it's a bearer secret).
    tracing::info!(
        %bot_id,
        code_prefix = &pairing_code[..pairing_code.len().min(12)],
        %agent_type,
        owner = %claims.sub,
        "pending host created with pairing code"
    );

    Ok(Json(json!({
        "pairing_code": pairing_code,
        "pairing_id": pairing_id,
        "bot_id": bot_id,
        "host_id": host_id,
        "binding_id": binding_id,
        "device_name": device_name,
        "agent_type": agent_type,
        "status": "pending",
        "expires_at": expires_at.to_rfc3339(),
        "ttl_secs": PAIRING_TTL_SECS as i64,
        "redeem_path": "/api/v1/hosts/redeem",
        "control_url": format!("{}?binding_id={binding_id}", control_url(&public_base)),
        "reachability": {
            "public_base": public_base,
            "configured": configured,
        },
        "live_pairings": live_for_bot + 1,
        "note": "Single-use, expires soon. Pass it to the target host via CHEERS_PAIRING_CODE (never a URL).",
    })))
}

#[derive(Deserialize)]
pub struct RedeemPairingRequest {
    pub pairing_code: String,
    #[serde(default)]
    pub device_name: Option<String>,
}

fn normalize_device_name(raw: Option<&str>, fallback: &str) -> Result<String, AppError> {
    let name = raw
        .map(str::trim)
        .filter(|v| {
            !v.is_empty()
                && !["unnamed terminal", "unnamed", "unknown"]
                    .contains(&v.to_ascii_lowercase().as_str())
        })
        .unwrap_or(fallback);
    if name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "device_name must be 1-128 printable characters".into(),
        ));
    }
    Ok(name.to_string())
}

/// POST /api/v1/hosts/redeem — PUBLIC. Authenticated by the code itself.
/// Atomically claims the code (single-use), activates the pending host, and
/// returns its credential + a ready-to-run connector config. Every failure mode (unknown /
/// expired / already-redeemed / revoked) returns the SAME opaque 400 so it isn't
/// an existence/状态 oracle.
pub async fn redeem_host_pairing(
    State(state): State<AppState>,
    connect_info: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(body): Json<RedeemPairingRequest>,
) -> Result<Json<Value>, AppError> {
    let limiter = crate::infra::ratelimit::pairing_redeem_limiter();
    let rl_key = crate::infra::ratelimit::client_key(
        &headers,
        connect_info.map(|axum::extract::ConnectInfo(a)| a),
        state.config.trust_proxy_headers,
    );
    if let Some(retry_after_secs) = limiter.retry_after(&rl_key) {
        return Err(AppError::TooManyRequests { retry_after_secs });
    }

    let code = body.pairing_code.trim();
    let opaque = || AppError::BadRequest("pairing code is invalid or expired".into());
    if code.is_empty() {
        limiter.record_failure(&rl_key);
        return Err(opaque());
    }
    let code_hash = hash_pairing_code(code);
    let credential = generate_host_credential();
    let credential_hash = hash_host_credential(&credential);
    let credential_prefix = credential[..credential.len().min(13)].to_string();
    let mut tx = state.db.begin().await?;

    // Atomic single-redemption: the WHERE clause guarantees exactly one caller
    // can flip redeemed_at; a replay sees zero rows. Same predicate as the table
    // comment in migration 0024.
    let claimed = sqlx::query!(
        "UPDATE host_pairing_codes SET redeemed_at = NOW()
         WHERE code_hash = $1 AND redeemed_at IS NULL AND NOT revoked AND expires_at > NOW()
         RETURNING bot_id, agent_type, host_id, created_by",
        &code_hash,
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = claimed else {
        limiter.record_failure(&rl_key);
        return Err(opaque());
    };
    let bot_id: String = row.bot_id.clone();
    let host_id: String = row.host_id.clone().ok_or_else(opaque)?;
    let device_name = normalize_device_name(
        body.device_name.as_deref(),
        &format!("Host {}", &host_id[..8]),
    )?;
    let created_by: Option<String> = Some(row.created_by.clone());
    let agent_type = normalize_agent_type(row.agent_type.clone().as_deref());

    // Fetch the bot's name for the TOML account id. If the bot vanished between
    // claim and here (CASCADE would have deleted the code, so this is rare), the
    // code is already spent — fail opaque rather than leak.
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtext($1)::bigint)",
            &bot_id,
        ),
    )
    .await?;
    let bot_row = sqlx::query!("SELECT username FROM bots WHERE bot_id = $1", &bot_id,)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(opaque)?;
    let username: String = bot_row.username.clone();
    let account_id = connector_config::sanitize_account_id(&username);

    // Render before committing: if it fails, the transaction rolls back and the
    // pairing code stays usable instead of being spent without a credential.
    let (public_base, configured) = resolve_public_base(&state);
    let token_file = token_file_path(&account_id);
    let binding_id = sqlx::query_scalar!(
        "SELECT binding_id FROM bot_host_bindings
         WHERE host_id = $1 AND bot_id = $2 AND revoked_at IS NULL FOR UPDATE",
        &host_id,
        &bot_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(opaque)?;
    let config_toml = render_config_toml(
        RenderParams {
            account_id: username,
            agent_type: agent_type.clone(),
            public_base: public_base.clone(),
            token_ref: TokenRef::HostFile(token_file.clone()),
        },
        Some(binding_id.clone()),
    )
    .await?;

    // Active/passive v1: pairing is an owner-authorized takeover. Preserve
    // old hosts for audit/reactivation, but only the new one may connect.
    sqlx::query!(
        "UPDATE bot_host_bindings SET status = 'standby', updated_at = NOW()
         WHERE bot_id = $1 AND status = 'active' AND revoked_at IS NULL",
        &bot_id
    )
    .execute(&mut *tx)
    .await?;
    let activated = sqlx::query!(
        "UPDATE hosts
         SET device_name = $1, credential_hash = $2, credential_prefix = $3,
             status = 'active', credential_rotated_at = NOW(), updated_at = NOW()
         WHERE host_id = $4 AND status = 'pending' AND revoked_at IS NULL",
        &device_name,
        &credential_hash,
        &credential_prefix,
        &host_id
    )
    .execute(&mut *tx)
    .await?;
    if activated.rows_affected() != 1 {
        return Err(opaque());
    }
    sqlx::query!(
        "UPDATE bot_host_bindings SET status = 'active', updated_at = NOW()
         WHERE host_id = $1 AND bot_id = $2 AND revoked_at IS NULL",
        &host_id,
        &bot_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    crate::domain::bot_management_audit::record(
        &state.db,
        "host.paired",
        Some(&bot_id),
        Some(&host_id),
        created_by.as_deref(),
        json!({ "device_name": device_name, "agent_type": agent_type }),
    )
    .await;

    // Disconnect the previously active host immediately. Its secret is
    // still independently valid but standby and therefore cannot reconnect.
    if let Ok(id) = Uuid::parse_str(&bot_id) {
        state.bot_registry.kick(id);
    }

    limiter.reset(&rl_key);
    tracing::info!(%bot_id, %host_id, %account_id, %agent_type, credential_prefix = %credential_prefix, "host pairing code redeemed");

    Ok(Json(json!({
        "bot_id": bot_id,
        "host_id": host_id,
        "binding_id": binding_id,
        "device_name": device_name,
        "account_id": account_id,
        "agent_type": agent_type,
        "credential": credential,
        "credential_prefix": credential_prefix,
        "credential_file": token_file,
        "control_url": format!("{}?binding_id={binding_id}", control_url(&public_base)),
        "data_url": format!("{}?binding_id={binding_id}", data_url(&public_base)),
        "config_toml": config_toml,
        "reachability": {
            "public_base": public_base,
            "configured": configured,
        },
        "note": "Write `credential` to <config_dir>/<token_file> (chmod 600), save config_toml, then start the connector. This credential belongs only to the returned host.",
    })))
}

#[derive(Deserialize)]
pub struct ConnectorConfigQuery {
    #[serde(default)]
    pub agent_type: Option<String>,
}

/// GET /api/v1/bots/{bot_id}/connector-config — owner/admin config preview.
/// The rendered file references a host credential sidecar, but no
/// credential is issued here; a terminal must still redeem its pairing code.
pub async fn get_connector_config(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(bot_id): Path<String>,
    Query(q): Query<ConnectorConfigQuery>,
) -> Result<Json<Value>, AppError> {
    ensure_bot_owner_or_admin(&state, &claims, &bot_id).await?;
    let row = sqlx::query!(
        "SELECT username, status_auto_update, status_update_prompt,
                status_update_interval_minutes
         FROM bots WHERE bot_id = $1",
        &bot_id,
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let username: String = row.username.clone();
    let account_id = connector_config::sanitize_account_id(&username);
    let agent_type = normalize_agent_type(q.agent_type.as_deref());

    let (public_base, configured) = resolve_public_base(&state);
    let token_file = token_file_path(&account_id);
    let config_toml = render_config_toml(
        RenderParams {
            account_id: username,
            agent_type: agent_type.clone(),
            public_base: public_base.clone(),
            token_ref: TokenRef::HostFile(token_file.clone()),
        },
        None,
    )
    .await?;

    Ok(Json(json!({
        "bot_id": bot_id,
        "account_id": account_id,
        "agent_type": agent_type,
        "credential_file": token_file,
        "control_url": control_url(&public_base),
        "data_url": data_url(&public_base),
        "config_toml": config_toml,
        "reachability": {
            "public_base": public_base,
            "configured": configured,
        },
        // Scheduled self-status: when enabled, the connector should, every
        // `interval_minutes`, run `prompt` through its agent and POST the answer to
        // /api/v1/bots/{bot_id}/self-status (Bearer = host credential). The gateway owns
        // the config; the connector owns the timer + the write-back.
        "status_schedule": {
            "enabled": row.status_auto_update.clone(),
            "prompt": row.status_update_prompt.clone(),
            "interval_minutes": row.status_update_interval_minutes.clone(),
            "self_status_path": format!("/api/v1/bots/{bot_id}/self-status"),
        },
        "note": "Redeem a host pairing code, then write the returned credential to <config_dir>/<credential_file> (chmod 600).",
    })))
}

/// The mode-2 installer, embedded at compile time so it ships inside the
/// gateway binary (the container has no repo checkout). `__CHEERS_API_BASE__`
/// is substituted per request from the caller's Host so the one-liner is
/// self-configuring.
const INSTALL_SCRIPT: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/install.sh"));
const WINDOWS_INSTALL_SCRIPT: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/install.ps1"));

/// Derive the gateway API base the installer should call, from the inbound
/// request's Host (set by nginx) + forwarded proto. Falls back to the
/// configured public base's host, then localhost.
fn resolve_api_base(state: &AppState, headers: &HeaderMap) -> String {
    // Reflect the Host into the served install.sh body, so only accept a strict
    // host:port charset (defense-in-depth; the HTTP layer already rejects CR/LF,
    // and the caller is piping the result into their own shell — but a clean host
    // keeps the script body free of anything surprising).
    fn safe_host(h: &str) -> bool {
        !h.is_empty()
            && h.len() <= 255
            && h.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| safe_host(h));
    let proto = match headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        Some("https") => "https",
        _ => "http",
    };
    match host {
        Some(h) => format!("{proto}://{h}/api/v1"),
        None => {
            // No Host (shouldn't happen behind nginx) — best-effort from config.
            let _ = state; // kept for future use of connector_public_base host
            "http://localhost:8000/api/v1".to_string()
        }
    }
}

/// GET /api/v1/install.sh — PUBLIC. Serves the mode-2 connector installer with
/// the API base baked in. No secrets here; the script reads the one-time code
/// from CHEERS_PAIRING_CODE at runtime and redeems it itself.
pub async fn install_script(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    // Refuse while a below-floor pin is set so a pairing code isn't redeemed
    // by an install that can only fail at binary download anyway.
    if let Some(pin) = &state.config.connector_release_version {
        if connector_version_below_floor(pin) {
            return Err(connector_floor_error(pin));
        }
    }
    let api_base = resolve_api_base(&state, &headers);
    let body = INSTALL_SCRIPT
        .replace("__CHEERS_API_BASE__", &api_base)
        .replace("__CHEERS_MIN_CONNECTOR_VERSION__", MIN_CONNECTOR_VERSION);
    Ok((
        [(header::CONTENT_TYPE, "text/x-shellscript; charset=utf-8")],
        body,
    ))
}

/// Windows pairing installer. The code is supplied through the process environment
/// or a secure prompt, never placed in the script URL.
pub async fn windows_install_script(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    if let Some(pin) = &state.config.connector_release_version {
        if version_below_floor(pin, MIN_WINDOWS_CONNECTOR_VERSION) {
            return Err(windows_connector_floor_error(pin));
        }
    }
    let body = WINDOWS_INSTALL_SCRIPT
        .replace("__CHEERS_API_BASE__", &resolve_api_base(&state, &headers))
        .replace(
            "__CHEERS_MIN_CONNECTOR_VERSION__",
            MIN_WINDOWS_CONNECTOR_VERSION,
        );
    Ok(([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body))
}

/// Allowlisted release-asset names the gateway will proxy — exactly the
/// connector binary for 2 OS × 2 arches published by the release workflow,
/// plus the ed25519-signed sha256 manifest pair the connector self-updater
/// verifies before swapping binaries. Anything else 404s, so the endpoint
/// can't be used as an open proxy.
fn is_known_connector_asset(name: &str) -> bool {
    if matches!(
        name,
        "connector-manifest.json" | "connector-manifest.json.sig"
    ) {
        return true;
    }
    let Some(rest) = name.strip_prefix("cce-acp-connector-") else {
        return false;
    };
    matches!(
        rest,
        "darwin-amd64" | "darwin-arm64" | "linux-amd64" | "linux-arm64" | "windows-amd64.exe"
    )
}

#[cfg(test)]
mod connector_asset_tests {
    use super::is_known_connector_asset;

    /// Release proxy exposes only the four Connector targets and signed
    /// manifests; the retired stdio MCP companion must stay unreachable.
    #[test]
    fn allowlist_excludes_retired_mcp_sidecar() {
        assert!(is_known_connector_asset("cce-acp-connector-darwin-arm64"));
        assert!(is_known_connector_asset(
            "cce-acp-connector-windows-amd64.exe"
        ));
        assert!(is_known_connector_asset("connector-manifest.json"));
        assert!(!is_known_connector_asset("cheers-mcp-server-darwin-arm64"));
    }

    #[cfg(test)]
    mod version_floor_tests {
        use crate::api::pairing::{
            connector_version_below_floor, version_below_floor, MIN_CONNECTOR_VERSION,
            MIN_WINDOWS_CONNECTOR_VERSION,
        };

        /// The prod incident (#538): 0.1.36 cannot parse the config schema
        /// 0.1.37 introduced. Each later rename is the same failure one step on:
        /// 0.1.40 rejects the `host_credential_*` keys first released in 0.1.41,
        /// and 0.1.41–0.1.48 reject `permission.auto_allow_cheers_mcp` first
        /// released in 0.1.49. All must be refused, along with anything
        /// unparsable.
        #[test]
        fn floor_rejects_older_and_malformed_versions() {
            assert!(connector_version_below_floor("0.1.39"));
            assert!(connector_version_below_floor("0.1.40"));
            assert!(connector_version_below_floor("0.1.36"));
            assert!(connector_version_below_floor("0.1.0"));
            assert!(connector_version_below_floor("0.1.41"));
            assert!(connector_version_below_floor("0.1.48"));
            assert!(connector_version_below_floor("0.1.51"));
            assert!(connector_version_below_floor("0.1.52"));
            assert!(connector_version_below_floor("0.1.53"));
            assert!(connector_version_below_floor("0.1.54"));
            assert!(connector_version_below_floor("latest"));
            assert!(connector_version_below_floor(""));
        }

        #[test]
        fn floor_accepts_current_and_newer_versions() {
            assert!(!connector_version_below_floor(MIN_CONNECTOR_VERSION));
            assert!(!connector_version_below_floor("0.1.55"));
            assert!(!connector_version_below_floor("0.1.56"));
            assert!(!connector_version_below_floor("v0.1.55"));
        }

        #[test]
        fn windows_install_requires_the_first_windows_release() {
            assert!(version_below_floor("0.1.63", MIN_WINDOWS_CONNECTOR_VERSION));
            assert!(!version_below_floor(
                "0.1.64",
                MIN_WINDOWS_CONNECTOR_VERSION
            ));
        }

        /// Every placeholder the serve-time substitution rewrites must exist in
        /// the script, and every one in the script must be rewritten. A
        /// `.replace()` for a token install.sh never mentions is a silent
        /// no-op; a token the script reads but the handler forgets ships an
        /// installer that configures itself with a literal sentinel.
        #[test]
        fn install_script_placeholders_round_trip() {
            use crate::api::pairing::{INSTALL_SCRIPT, MIN_CONNECTOR_VERSION};

            // Assignments the handler substitutes. Built without writing the
            // contiguous token, so this test cannot match its own source.
            let api_base = concat!("__CHEERS", "_API_BASE__");
            let floor = concat!("__CHEERS", "_MIN_CONNECTOR_VERSION__");

            for token in [api_base, floor] {
                assert!(
                    INSTALL_SCRIPT.contains(token),
                    "install.sh never uses {token}: the handler's replace() is a no-op"
                );
            }

            let served = INSTALL_SCRIPT
                .replace(api_base, "https://example.test/api/v1")
                .replace(floor, MIN_CONNECTOR_VERSION);

            // The un-substituted sentinels are split literals, so a served
            // script must carry no contiguous placeholder at all.
            assert!(
                !served.contains(concat!("__CHEERS", "_")),
                "served install.sh still contains an un-substituted placeholder"
            );
            assert!(served.contains(MIN_CONNECTOR_VERSION));
        }
    }
}

static DOWNLOAD_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

/// Minimum connector release compatible with this gateway's config and task
/// protocol. The config steps below are `deny_unknown_fields` breaks, so
/// an older binary does not ignore the new key — it refuses the whole config:
///
/// - 0.1.37 introduced `installation_credential_*`;
/// - 0.1.41 renamed that to `host_credential_*` (#538 shipped 0.1.36 here and
///   crash-looped);
/// - 0.1.49 added `[accounts.*.policy.permission] auto_allow_cheers_mcp`, which
///   `domain::connector_config` emits unconditionally
///   (`connector_config.rs:478`) — so 0.1.41–0.1.48 reject the current config.
///
/// - 0.1.52 adds workspace remote_terminal/remote_open policy fields.
/// - 0.1.54 requires a durable gateway grant before standard task execution.
/// - 0.1.55 requires execution-scoped terminal results and durable result receipts.
///
/// Bump it with incompatible config or mandatory execution protocol changes;
/// the download proxy refuses anything below it (#539) so a forgotten
/// `CHEERS_CONNECTOR_RELEASE_VERSION` bump fails loudly at the server instead
/// of crash-looping on user machines.
pub const MIN_CONNECTOR_VERSION: &str = "0.1.55";
const MIN_WINDOWS_CONNECTOR_VERSION: &str = "0.1.64";

/// True when `v` must not be distributed: strictly older than
/// [`MIN_CONNECTOR_VERSION`], or not a semver triple at all — a garbled pin
/// fails loud rather than guessing.
pub fn connector_version_below_floor(v: &str) -> bool {
    version_below_floor(v, MIN_CONNECTOR_VERSION)
}

fn version_below_floor(v: &str, required: &str) -> bool {
    match (version_triple(v), version_triple(required)) {
        (Some(pin), Some(floor)) => pin < floor,
        _ => true,
    }
}

fn windows_connector_floor_error(version: &str) -> AppError {
    AppError::ServiceUnavailable(format!(
        "connector release {version} cannot install on Windows; release {MIN_WINDOWS_CONNECTOR_VERSION} or newer is required"
    ))
}

fn connector_floor_error(version: &str) -> AppError {
    AppError::ServiceUnavailable(format!(
        "connector release {version} is below this gateway's config-schema floor \
         {MIN_CONNECTOR_VERSION}: bump CHEERS_CONNECTOR_RELEASE_VERSION (install.sh now \
         writes config the older binary cannot parse)"
    ))
}

/// GET /api/v1/connector/download/{asset} — PUBLIC. Same-origin proxy for the
/// prebuilt connector release binaries. A host onboarding a bot has already
/// proven it can reach this gateway (install.sh came from here), but GitHub may
/// be unreachable from it (firewalled networks) — while the gateway itself can
/// reach GitHub fine. So install.sh tries this URL first and the gateway
/// STREAMS the asset through (a redirect to GitHub would defeat the point).
/// Repo/version come from CHEERS_CONNECTOR_RELEASE_REPO / _VERSION (default:
/// this repo's latest release). No secrets, no auth — the assets are public.
pub async fn connector_download(
    State(state): State<AppState>,
    Path(asset): Path<String>,
) -> Result<axum::response::Response, AppError> {
    if !is_known_connector_asset(&asset) {
        return Err(AppError::NotFound);
    }
    let client = DOWNLOAD_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    });
    let repo = &state.config.connector_release_repo;
    let (version, url) = match &state.config.connector_release_version {
        Some(v) => (
            v.clone(),
            format!("https://github.com/{repo}/releases/download/connector-v{v}/{asset}"),
        ),
        // Do NOT use /releases/latest — that pointer is owned by the desktop
        // app (connector tags publish with make_latest:false). When unset, resolve
        // the newest connector-v* tag via the GitHub Releases API.
        None => resolve_latest_connector_asset_url(client, repo, &asset).await?,
    };
    // Schema/binary skew guard (#539): install.sh already writes config for the
    // current schema; an older binary crash-loops at TOML parse on the host.
    if asset == "cce-acp-connector-windows-amd64.exe"
        && version_below_floor(&version, MIN_WINDOWS_CONNECTOR_VERSION)
    {
        return Err(windows_connector_floor_error(&version));
    }
    if connector_version_below_floor(&version) {
        tracing::error!(
            version = %version,
            floor = MIN_CONNECTOR_VERSION,
            "connector release below config-schema floor: refusing to serve connector binaries"
        );
        return Err(connector_floor_error(&version));
    }
    let upstream = client
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("connector release fetch failed: {e}")))?;
    if !upstream.status().is_success() {
        return Err(AppError::Internal(format!(
            "connector release fetch returned HTTP {} for {asset}",
            upstream.status()
        )));
    }
    let mut resp = axum::response::Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{asset}\""),
        );
    if let Some(len) = upstream.content_length() {
        resp = resp.header(header::CONTENT_LENGTH, len);
    }
    resp.body(axum::body::Body::from_stream(upstream.bytes_stream()))
        .map_err(|e| AppError::Internal(format!("stream response: {e}")))
}

#[cfg(test)]
#[allow(
    clippy::items_after_test_module,
    reason = "normalization tests stay beside pairing redemption; release-discovery handlers follow"
)]
mod host_tests {
    use super::{normalize_device_name, validate_agent_type};

    #[test]
    fn device_name_is_bounded_and_rejects_controls() {
        assert_eq!(
            normalize_device_name(Some("  build host  "), "Host 12345678").unwrap(),
            "build host"
        );
        assert_eq!(
            normalize_device_name(None, "Host 12345678").unwrap(),
            "Host 12345678"
        );
        assert_eq!(
            normalize_device_name(Some("Unknown"), "Host 12345678").unwrap(),
            "Host 12345678"
        );
        assert!(normalize_device_name(Some("bad\nname"), "Host 12345678").is_err());
        assert!(normalize_device_name(Some(&"x".repeat(129)), "Host 12345678").is_err());
    }

    #[test]
    fn agent_type_is_required_and_strictly_validated() {
        assert_eq!(validate_agent_type(" Codex ").unwrap(), "codex");
        assert_eq!(validate_agent_type("gemini-2").unwrap(), "gemini-2");
        assert!(validate_agent_type("").is_err());
        assert!(validate_agent_type("custom agent").is_err());
        assert!(validate_agent_type("custom_agent").is_err());
    }
}

/// Pick `(version, https://github.com/{repo}/releases/download/connector-vX.Y.Z/{asset})`
/// for the newest non-draft, non-prerelease `connector-v*` tag. Avoids GitHub's
/// `releases/latest`, which tracks the desktop app.
async fn resolve_latest_connector_asset_url(
    client: &reqwest::Client,
    repo: &str,
    asset: &str,
) -> Result<(String, String), AppError> {
    let api = format!("https://api.github.com/repos/{repo}/releases?per_page=40");
    let resp = client
        .get(&api)
        .header(header::USER_AGENT, "cheers-gateway-connector-download")
        .header(header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("connector release list failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Internal(format!(
            "connector release list returned HTTP {} — set CHEERS_CONNECTOR_RELEASE_VERSION",
            resp.status()
        )));
    }
    let releases: Vec<serde_json::Value> = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("connector release list parse failed: {e}")))?;
    for rel in releases {
        if rel.get("draft").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        if rel.get("prerelease").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        let Some(tag) = rel.get("tag_name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(ver) = tag.strip_prefix("connector-v") else {
            continue;
        };
        if ver.is_empty() {
            continue;
        }
        return Ok((
            ver.to_string(),
            format!("https://github.com/{repo}/releases/download/connector-v{ver}/{asset}"),
        ));
    }
    Err(AppError::Internal(
        "no connector-v* GitHub release found — set CHEERS_CONNECTOR_RELEASE_VERSION".into(),
    ))
}

/// Natural-language prompt handed to a user's own agent (mode 1). `{INSTALL_URL}`
/// is filled server-side; `{PAIRING_CODE}` is filled client-side from a newly issued
/// code so the secret never rides in this GET. Mode 1 is honestly mode 2 driven
/// by the agent — hence the keep-alive emphasis.
const GUIDANCE_TEMPLATE: &str = r#"You are being connected to a Cheers chat workspace as a long-running bot connector. Please set yourself up on THIS machine:

1. Run this exact command in a terminal. It redeems a one-time code, writes a connector config + a 0600 token file, installs a keep-alive service, and starts the connector:

   CHEERS_PAIRING_CODE='{PAIRING_CODE}' bash <(curl -fsSL {INSTALL_URL})

   For headless Claude/Codex API-key auth (no browser login), export the vendor key in the SAME command so install.sh wires it into the systemd/launchd unit — interactive shell exports alone will NOT reach the connector:

   ANTHROPIC_API_KEY='…' CHEERS_PAIRING_CODE='{PAIRING_CODE}' bash <(curl -fsSL {INSTALL_URL})

2. The script finds `cce-acp-connector` on PATH, or downloads the prebuilt binary — first from this Cheers server itself (no GitHub access needed), then from the GitHub connector-v* release (https://github.com/haowei2000/Cheers/releases). Only if no downloaded binary runs on this platform, build it once from the Cheers repo (packages/cheers-acp-connector-rs: `cargo build --release`), then re-run with CHEERS_CONNECTOR_BIN=/path/to/target/release/cce-acp-connector.

3. The bot's agent adapter (e.g. `claude-agent-acp` for Claude) must be installed too — the script auto-installs it via npm when missing (needs node/npm). If the script reports the adapter missing, install it (`npm install -g @agentclientprotocol/claude-agent-acp`) and run the finish command the script printed — do NOT re-run the one-liner, the code is single-use.

4. Make sure the connector keeps running in the BACKGROUND after this task ends (the install script sets up a launchd/systemd unit for this). If it only runs while you are active, the bot will go offline the moment your turn finishes.

The code is single-use and expires in ~15 minutes. Do not echo it back or save it anywhere except by running the command above."#;

/// GET /api/v1/hosts/guidance — authed. Returns the mode-1 agent prompt
/// template (with the install URL baked in) plus the install URL, so the wizard
/// and any programmatic caller share one prompt. The client fills {PAIRING_CODE}.
pub async fn pairing_guidance(
    State(state): State<AppState>,
    Extension(_claims): Extension<Claims>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let api_base = resolve_api_base(&state, &headers);
    let install_url = format!("{api_base}/install.sh");
    let prompt_template = GUIDANCE_TEMPLATE.replace("{INSTALL_URL}", &install_url);
    Ok(Json(json!({
        "install_url": install_url,
        "prompt_template": prompt_template,
        "pairing_code_placeholder": "{PAIRING_CODE}",
        "note": "Fill {PAIRING_CODE} with a freshly created host pairing code before handing this to your agent.",
    })))
}

/// GET /api/v1/ops/connector-discovery — authed. Where should a connector dial?
/// Lets the wizard show the reachable control/data URLs (and whether the deploy
/// has an explicit public base configured vs. the port-forward fallback).
pub async fn connector_discovery(
    State(state): State<AppState>,
    Extension(_claims): Extension<Claims>,
    Query(_q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    let (public_base, configured) = resolve_public_base(&state);
    Ok(Json(json!({
        "public_base": public_base,
        "configured": configured,
        "control_url": control_url(&public_base),
        "data_url": data_url(&public_base),
        "hint": if configured {
            "Connector should dial these URLs."
        } else {
            "No CHEERS_CONNECTOR_PUBLIC_BASE set — using a localhost fallback that may require `kubectl port-forward svc/cheers-gateway 8000:8000` (or set it to the frontend NodePort ws://localhost:30080)."
        },
    })))
}

/// GET /api/v1/acp/agents — authed catalog of ACP agents Cheers can quick-setup.
/// Prefer npx-distributed entries from the live registry; always includes the
/// builtins from `agent_catalog` even if the registry is down.
pub async fn list_acp_agents(
    Extension(_claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    // Off the async runtime: registry fetch is blocking + cached.
    let agents = tokio::task::spawn_blocking(build_agent_catalog)
        .await
        .unwrap_or_else(|_| build_agent_catalog());
    Ok(Json(json!({ "agents": agents })))
}

fn build_agent_catalog() -> Vec<Value> {
    use crate::domain::acp_registry;
    let mut out = Vec::new();
    // Builtins first (stable short ids used by existing bots).
    for agent in agent_catalog::builtins() {
        let launch = agent.launch.as_ref();
        out.push(json!({
            "id": agent.profile.id,
            "name": agent.profile.display_name,
            "command": launch.map(|l| l.command),
            "args": launch.map(|l| l.args),
            "api_key_env": agent.api_key_env,
            "source": "builtin",
            "installable": true,
        }));
    }
    // Registry entries a builtin already covers (e.g. claude-acp) are skipped.
    let covered = |id: &str| agent_catalog::lookup(id).is_some_and(|a| a.launch.is_some());
    let mut seen = std::collections::HashSet::new();

    for launch in acp_registry::list_package_agents() {
        if covered(&launch.id) || !seen.insert(launch.id.clone()) {
            continue;
        }
        out.push(json!({
            "id": launch.id,
            "name": launch.name,
            "version": launch.version,
            "package": launch.package,
            "args": launch.args,
            "source": format!("registry-{}", launch.kind.as_str()),
            "installable": true,
        }));
    }
    for launch in acp_registry::list_binary_agents() {
        if covered(&launch.id) || !seen.insert(launch.id.clone()) {
            continue;
        }
        let (cmd, args) = acp_registry::representative_binary_target(&launch)
            .map(|t| (acp_registry::bin_name_from_cmd(&t.cmd), t.args.clone()))
            .unwrap_or_default();
        out.push(json!({
            "id": launch.id,
            "name": launch.name,
            "version": launch.version,
            "command": cmd,
            "args": args,
            "source": "registry-binary",
            "installable": true,
        }));
    }
    out.push(json!({
        "id": agent_catalog::GENERIC_ID,
        "name": "Something else",
        "source": "builtin",
        "installable": false,
    }));
    out
}
