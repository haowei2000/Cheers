#[derive(Debug)]
struct ConsentHostRow {
    host_id: String,
    device_name: String,
    bot_id: String,
    display_name: Option<String>,
    username: String,
    channel_id: Option<String>,
    channel_name: Option<String>,
}
use axum::{
    body::{Body, Bytes},
    extract::{Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Extension, Json,
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as _,
};
use cheers_mcp_server::{
    build_uri_resource_call, required_scope_for_tool, resource_content, resource_definitions,
    resource_help_text, resource_template_definitions,
    tools::{build_resource_call as build_tool_resource_call, definitions as tool_definitions},
    ALL_OAUTH_SCOPES, RESOURCE_GUIDE_URI, SCOPE_READ,
};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use jsonwebtoken::{decode, encode, Algorithm, Header, Validation};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use url::Url;
use uuid::Uuid;

use crate::{
    api::middleware::Claims,
    api::oauth::{pkce_challenge, random_url_secret},
    app_state::AppState,
    errors::AppError,
    infra::crypto::hash_host_credential,
    resource::{self, Principal},
};

pub(crate) const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
/// Initialization-based revisions still served for agents whose MCP clients predate
/// 2026-07-28, newest first. They are served statelessly: `initialize` is answered but
/// no `Mcp-Session-Id` is minted, so every later request is recognized by the
/// `MCP-Protocol-Version` header these revisions send after initialization.
/// 2025-03-26 is excluded: it has no such header and requires JSON-RPC batching.
pub(crate) const MCP_LEGACY_PROTOCOL_VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];
const MCP_INSTRUCTIONS: &str = "Read Cheers resources and call Cheers tools. Channel outputs share one Artifacts library: use artifact_list/get/read to discover and inspect, artifact_create for documents, HTML/TSX pages and canvases, artifact_update with the returned artifact ID and version to edit, and artifact_upload_prepare, a shell upload and artifact_upload_finish for binary files, or artifact_deliver when you have no shell. Reuse idempotency_key when retrying create or deliver. Reference the returned artifact.uri (cheers:artifact/<id>) in replies and resource_ref cards; cards are references, not separate content copies. Check availability before reading; expired files are not recoverable through metadata. Legacy desk tools are for remaining path/directory operations, not a private Bot space. Host workspace files stay remote until explicitly delivered. File names choose views: use compound suffixes from read_ui_contract.view_suffixes; ordinary JSON/YAML opens as source. View settings belong in the file, not Workbench bindings. For interactive UI, first call read_ui_contract or read cheers://help/interactive-ui and its catalog/example resources. Use the advertised Cheers catalog, create an artifact, and attach its resource_ref card to the current reply with set_resource_cards. Streaming card references are staged until completion. User interaction context is structured data, not an authorization grant; read the source and check its version before updating it. OAuth scopes are an upper bound; channel membership and role are enforced for every operation.";

const MCP_TOKEN_USE: &str = "mcp_access";
const GRANT_CLIENT_CREDENTIALS: &str = "client_credentials";
pub(crate) const DEFAULT_MCP_ACCESS_TOKEN_TTL_SECS: u64 = 86_400;
pub(crate) const DEFAULT_MCP_GATEWAY_ACCESS_TOKEN_TTL_SECS: u64 = 600;
const MCP_CATALOG_TTL_MS: u64 = 30_000;
const MCP_AUTH_CODE_TTL_MINUTES: i64 = 5;
const MCP_REFRESH_TOKEN_TTL_DAYS: i64 = 30;
const MCP_PROTOCOL_VERSION_HEADER: &str = "mcp-protocol-version";
const MCP_METHOD_HEADER: &str = "mcp-method";
const MCP_NAME_HEADER: &str = "mcp-name";

fn server_info() -> Value {
    json!({"name": "cheers", "version": env!("CARGO_PKG_VERSION")})
}

fn result_meta() -> Value {
    json!({"io.modelcontextprotocol/serverInfo": server_info()})
}

fn server_capabilities() -> Value {
    json!({
        "resources": {"subscribe": false, "listChanged": false},
        "tools": {"listChanged": false},
        "prompts": {"listChanged": false},
        "completions": {}
    })
}

/// RFC 9728 metadata for the stateless Cheers MCP protected resource.
pub async fn protected_resource_metadata(State(state): State<AppState>) -> Response {
    let resource = state.config.mcp_resource_url();
    let issuer = state.config.mcp_authorization_issuer();
    let metadata = protected_resource_metadata_document(&resource, Some(&issuer));
    let mut response = (StatusCode::OK, Json(metadata)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    response
}

fn protected_resource_metadata_document(resource: &str, issuer: Option<&str>) -> Value {
    let mut metadata = json!({
        "resource": resource,
        "resource_name": "Cheers MCP",
        "scopes_supported": ALL_OAUTH_SCOPES,
        "bearer_methods_supported": ["header"]
    });
    if let Some(issuer) = issuer {
        metadata["authorization_servers"] = json!([issuer]);
    }
    metadata
}

/// RFC 8414 metadata for Cheers' host-bound OAuth 2.1 issuer.
pub async fn authorization_server_metadata(State(state): State<AppState>) -> Response {
    let issuer = state.config.mcp_authorization_issuer();
    let resource = state.config.mcp_resource_url();
    let metadata = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{}/oauth/authorize", issuer),
        "token_endpoint": format!("{}/oauth/token", issuer),
        "grant_types_supported": ["authorization_code", "refresh_token", "client_credentials"],
        "response_types_supported": ["code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none", "client_secret_post", "client_secret_basic"],
        "scopes_supported": ALL_OAUTH_SCOPES,
        "resource_indicators_supported": true,
        "client_id_metadata_document_supported": true,
        "cheers_host_clients": true,
        "protected_resource": resource
    });
    let mut response = (StatusCode::OK, Json(metadata)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    response
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpAuthorizeRequest {
    response_type: String,
    client_id: String,
    redirect_uri: String,
    scope: String,
    state: Option<String>,
    code_challenge: String,
    code_challenge_method: String,
    resource: String,
    /// Optional consent-time channel narrowing selected by the resource owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cheers_channel: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct McpAuthorizeApproval {
    #[serde(flatten)]
    request: McpAuthorizeRequest,
    host_id: String,
    approved: bool,
}

#[derive(Debug, Deserialize)]
struct ClientMetadataDocument {
    client_id: String,
    client_name: Option<String>,
    redirect_uris: Vec<String>,
    grant_types: Option<Vec<String>>,
    response_types: Option<Vec<String>>,
}

/// OAuth authorization endpoint. Consent is rendered by the Cheers frontend so
/// it can reuse the existing authenticated user session without ever placing a
/// user JWT in the OAuth query string.
pub async fn authorize_start(
    State(state): State<AppState>,
    Query(request): Query<McpAuthorizeRequest>,
) -> Response {
    if let Err(message) = validate_authorize_shape(&state, &request) {
        return oauth_authorization_error(&request, "invalid_request", &message);
    }
    let encoded = match serde_urlencoded::to_string(&request) {
        Ok(value) => value,
        Err(_) => return mcp_http_error(StatusCode::BAD_REQUEST, "invalid authorization request"),
    };
    let resource = match Url::parse(&state.config.mcp_resource_url()) {
        Ok(value) => value,
        Err(_) => return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
    };
    Redirect::temporary(&format!(
        "{}/mcp-authorize?{encoded}",
        resource.origin().ascii_serialization()
    ))
    .into_response()
}

/// Authenticated consent preview. Only active hosts owned by this user
/// (or an administrator) may become the grant principal.
pub async fn authorize_inspect(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Query(request): Query<McpAuthorizeRequest>,
) -> Result<Json<Value>, AppError> {
    validate_authorize_shape(&state, &request).map_err(AppError::BadRequest)?;
    let client = fetch_client_metadata(&request.client_id)
        .await
        .map_err(AppError::BadRequest)?;
    validate_client_redirect(&client, &request).map_err(AppError::BadRequest)?;
    let rows = if crate::api::bots::is_admin(&claims) {
        sqlx::query_as!(
            ConsentHostRow,
            "SELECT i.host_id, i.device_name, b.bot_id, b.display_name, b.username,
                    c.channel_id AS \"channel_id?\", c.name AS \"channel_name?\"
             FROM connector_hosts i JOIN bot_accounts b ON b.bot_id = i.bot_id
             LEFT JOIN channel_memberships bm ON bm.member_id=b.bot_id AND bm.member_type='bot'
             LEFT JOIN channels c ON c.channel_id=bm.channel_id
             WHERE i.status = 'active' AND i.revoked_at IS NULL AND b.is_disabled = FALSE
             ORDER BY b.username, i.device_name, c.name",
        )
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as!(
            ConsentHostRow,
            "SELECT i.host_id, i.device_name, b.bot_id, b.display_name, b.username,
                    c.channel_id AS \"channel_id?\", c.name AS \"channel_name?\"
             FROM connector_hosts i JOIN bot_accounts b ON b.bot_id = i.bot_id
             LEFT JOIN channel_memberships bm ON bm.member_id=b.bot_id AND bm.member_type='bot'
             LEFT JOIN channels c ON c.channel_id=bm.channel_id
             WHERE i.status = 'active' AND i.revoked_at IS NULL AND b.is_disabled = FALSE
               AND b.created_by = $1
               AND (c.channel_id IS NULL OR EXISTS (
                   SELECT 1 AS present FROM channel_memberships um
                   WHERE um.member_id=$1 AND um.member_type='user' AND um.channel_id=c.channel_id
               ))
             ORDER BY b.username, i.device_name, c.name",
            &claims.sub,
        )
        .fetch_all(&state.db)
        .await?
    };
    let mut hosts: Vec<Value> = Vec::new();
    for row in rows {
        let host_id = row.host_id.clone();
        let index = match hosts.iter().position(|host| host["host_id"] == host_id) {
            Some(index) => index,
            None => {
                hosts.push(json!({
                    "host_id": host_id,
                    "device_name": row.device_name.clone(),
                    "bot_id": row.bot_id.clone(),
                    "bot_name": row.display_name.clone()
                        .or_else(|| Some(row.username.clone())).unwrap_or_default(),
                    "channels": []
                }));
                hosts.len() - 1
            }
        };
        if let Some(channel_id) = row.channel_id.clone() {
            hosts[index]["channels"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "channel_id": channel_id,
                    "name": row.channel_name.clone()
                }));
        }
    }
    Ok(Json(json!({
        "client":{"client_id":client.client_id,"client_name":client.client_name.unwrap_or_else(|| "MCP client".into())},
        "scopes":parse_requested_scopes(&request.scope).unwrap_or_default(),
        "hosts":hosts,
        "redirect_uri":request.redirect_uri
    })))
}

/// Mint a single-use authorization code after explicit resource-owner consent.
pub async fn authorize_approve(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(approval): Json<McpAuthorizeApproval>,
) -> Result<Json<Value>, AppError> {
    let request = approval.request;
    validate_authorize_shape(&state, &request).map_err(AppError::BadRequest)?;
    let client = fetch_client_metadata(&request.client_id)
        .await
        .map_err(AppError::BadRequest)?;
    validate_client_redirect(&client, &request).map_err(AppError::BadRequest)?;
    if !approval.approved {
        return Ok(Json(
            json!({"redirect_uri":authorization_redirect(&request, None, Some(("access_denied", "The resource owner denied the request")), &state.config.mcp_authorization_issuer())?}),
        ));
    }
    let host = Uuid::parse_str(&approval.host_id)
        .map_err(|_| AppError::BadRequest("invalid host_id".into()))?;
    let allowed: bool = if crate::api::bots::is_admin(&claims) {
        sqlx::query_scalar!(
            r#"SELECT EXISTS(SELECT 1 AS present FROM connector_hosts i JOIN bot_accounts b ON b.bot_id=i.bot_id
             WHERE i.host_id=$1 AND i.status='active' AND i.revoked_at IS NULL AND b.is_disabled=FALSE) AS "value!" "#,
            host.to_string(),
        ).fetch_one(&state.db).await?
    } else {
        sqlx::query_scalar!(
            r#"SELECT EXISTS(SELECT 1 AS present FROM connector_hosts i JOIN bot_accounts b ON b.bot_id=i.bot_id
             WHERE i.host_id=$1 AND i.status='active' AND i.revoked_at IS NULL
               AND b.is_disabled=FALSE AND b.created_by=$2) AS "value!" "#,
            host.to_string(),
            &claims.sub,
        )
        .fetch_one(&state.db)
        .await?
    };
    if !allowed {
        return Err(AppError::Forbidden("host is unavailable".into()));
    }

    let channel_id = match request.cheers_channel.as_deref() {
        Some(raw) => {
            let channel_id = Uuid::parse_str(raw)
                .map_err(|_| AppError::BadRequest("invalid cheers_channel".into()))?;
            let channel_allowed: bool = if crate::api::bots::is_admin(&claims) {
                sqlx::query_scalar!(
                    r#"SELECT EXISTS(SELECT 1 AS present FROM connector_hosts i
                     JOIN channel_memberships bm ON bm.member_id=i.bot_id AND bm.member_type='bot'
                     WHERE i.host_id=$1 AND bm.channel_id=$2 AND i.status='active'
                       AND i.revoked_at IS NULL) AS "value!" "#,
                    host.to_string(),
                    channel_id.to_string(),
                )
                .fetch_one(&state.db)
                .await?
            } else {
                sqlx::query_scalar!(
                    r#"SELECT EXISTS(SELECT 1 AS present FROM connector_hosts i
                     JOIN channel_memberships bm ON bm.member_id=i.bot_id AND bm.member_type='bot'
                     JOIN channel_memberships um ON um.channel_id=bm.channel_id
                       AND um.member_id=$3 AND um.member_type='user'
                     WHERE i.host_id=$1 AND bm.channel_id=$2 AND i.status='active'
                       AND i.revoked_at IS NULL) AS "value!" "#,
                    host.to_string(),
                    channel_id.to_string(),
                    &claims.sub,
                )
                .fetch_one(&state.db)
                .await?
            };
            if !channel_allowed {
                return Err(AppError::Forbidden("channel is unavailable".into()));
            }
            Some(channel_id.to_string())
        }
        None => {
            return Err(AppError::BadRequest(
                "choose a channel to bind this MCP authorization".into(),
            ));
        }
    };

    let code = random_url_secret()?;
    sqlx::query!(
        "INSERT INTO mcp_oauth_authorization_codes
         (code_id,code_hash,host_id,client_id,redirect_uri,scope,resource,code_challenge,created_by,expires_at,channel_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        Uuid::new_v4().to_string(),
        hash_oauth_secret(&code),
        host.to_string(),
        &request.client_id,
        &request.redirect_uri,
        canonical_scope(&request.scope).map_err(AppError::BadRequest)?,
        &request.resource,
        &request.code_challenge,
        &claims.sub,
        Utc::now() + Duration::minutes(MCP_AUTH_CODE_TTL_MINUTES),
        channel_id,
    )
    .execute(&state.db).await?;
    let redirect_uri = authorization_redirect(
        &request,
        Some(&code),
        None,
        &state.config.mcp_authorization_issuer(),
    )?;
    Ok(Json(json!({"redirect_uri":redirect_uri})))
}

fn validate_authorize_shape(state: &AppState, request: &McpAuthorizeRequest) -> Result<(), String> {
    if request.response_type != "code" {
        return Err("response_type must be code".into());
    }
    if request.code_challenge_method != "S256" {
        return Err("code_challenge_method must be S256".into());
    }
    if !valid_s256_challenge(&request.code_challenge) {
        return Err("code_challenge is invalid".into());
    }
    if request.resource != state.config.mcp_resource_url() {
        return Err("resource does not identify this MCP endpoint".into());
    }
    if request
        .cheers_channel
        .as_deref()
        .is_some_and(|channel| Uuid::parse_str(channel).is_err())
    {
        return Err("cheers_channel must be a channel UUID".into());
    }
    canonical_scope(&request.scope)?;
    Ok(())
}

fn valid_s256_challenge(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_pkce_verifier(value: &str) -> bool {
    (43..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'))
}

fn canonical_scope(raw: &str) -> Result<String, String> {
    parse_requested_scopes(raw)
        .map(|scopes| scopes.join(" "))
        .ok_or_else(|| "scope is empty or contains an unknown value".into())
}

fn validate_client_redirect(
    client: &ClientMetadataDocument,
    request: &McpAuthorizeRequest,
) -> Result<(), String> {
    if client.client_id != request.client_id {
        return Err("client metadata client_id mismatch".into());
    }
    if !client
        .redirect_uris
        .iter()
        .any(|uri| uri == &request.redirect_uri)
    {
        return Err("redirect_uri is not registered by the client".into());
    }
    validate_redirect_uri(&request.redirect_uri)?;
    if client
        .grant_types
        .as_ref()
        .is_some_and(|v| !v.iter().any(|x| x == "authorization_code"))
    {
        return Err("client does not register authorization_code".into());
    }
    if client
        .response_types
        .as_ref()
        .is_some_and(|v| !v.iter().any(|x| x == "code"))
    {
        return Err("client does not register code responses".into());
    }
    Ok(())
}

fn validate_redirect_uri(raw: &str) -> Result<(), String> {
    let uri = Url::parse(raw).map_err(|_| "redirect_uri is invalid")?;
    if !uri.username().is_empty() || uri.password().is_some() || uri.fragment().is_some() {
        return Err("redirect_uri must not contain userinfo or a fragment".into());
    }
    match uri.scheme() {
        "https" if uri.host().is_none() => {
            return Err("HTTPS redirect_uri must include a host".into());
        }
        "https" => {}
        "http" => {
            let loopback = match uri.host() {
                Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
                Some(url::Host::Ipv4(address)) => address.is_loopback(),
                Some(url::Host::Ipv6(address)) => address.is_loopback(),
                None => false,
            };
            if !loopback {
                return Err("HTTP redirect_uri is only allowed for loopback clients".into());
            }
        }
        // RFC 8252 allows private-use URI schemes for native apps. Explicitly
        // reject schemes that browsers can execute or expose as local content.
        "javascript" | "data" | "file" | "vbscript" | "about" | "blob" => {
            return Err("redirect_uri uses a prohibited scheme".into());
        }
        // Other schemes are native-app private-use redirects. URL parsing has
        // already constrained the scheme grammar; exact CIMD registration is
        // still required above.
        _ => {}
    }
    Ok(())
}

fn authorization_redirect(
    request: &McpAuthorizeRequest,
    code: Option<&str>,
    error: Option<(&str, &str)>,
    issuer: &str,
) -> Result<String, AppError> {
    let mut target = Url::parse(&request.redirect_uri)
        .map_err(|_| AppError::BadRequest("invalid redirect_uri".into()))?;
    {
        let mut pairs = target.query_pairs_mut();
        if let Some(code) = code {
            pairs.append_pair("code", code);
        }
        if let Some((error, description)) = error {
            pairs
                .append_pair("error", error)
                .append_pair("error_description", description);
        }
        if let Some(state) = &request.state {
            pairs.append_pair("state", state);
        }
        pairs.append_pair("iss", issuer);
    }
    Ok(target.to_string())
}

fn oauth_authorization_error(
    _request: &McpAuthorizeRequest,
    error: &str,
    description: &str,
) -> Response {
    // Never redirect until client metadata has authenticated redirect_uri.
    mcp_http_error(StatusCode::BAD_REQUEST, &format!("{error}: {description}"))
}

async fn fetch_client_metadata(client_id: &str) -> Result<ClientMetadataDocument, String> {
    let url = Url::parse(client_id).map_err(|_| "client_id must be an HTTPS metadata URL")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.host_str().is_none()
    {
        return Err("client_id must be a canonical HTTPS metadata URL".into());
    }
    let host = url.host_str().unwrap();
    if host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok() {
        return Err("client metadata host is not public".into());
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addresses = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "client metadata host could not be resolved")?
        .collect::<Vec<_>>();
    if addresses.is_empty() || addresses.iter().any(|address| !is_public_ip(address.ip())) {
        return Err("client metadata host resolves to a non-public address".into());
    }
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(5));
    for address in addresses {
        builder = builder.resolve(host, SocketAddr::new(address.ip(), port));
    }
    let response = builder
        .build()
        .map_err(|_| "client metadata fetch is unavailable")?
        .get(url.clone())
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| "client metadata fetch failed")?;
    if !response.status().is_success() {
        return Err("client metadata endpoint rejected the request".into());
    }
    if response
        .content_length()
        .is_some_and(|length| length > 64 * 1024)
    {
        return Err("client metadata document is too large".into());
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| "client metadata body is unavailable")?;
    if bytes.len() > 64 * 1024 {
        return Err("client metadata document is too large".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "client metadata document is invalid".into())
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_unspecified()
                || ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast()
                || ip.is_documentation()
                || a == 0
                || a >= 240
                || (a == 100 && (64..=127).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)))
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(mapped));
            }
            let segments = ip.segments();
            let first = segments[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first == 0x2001 && segments[1] == 0x0db8)
                || (first == 0x2001 && segments[1] == 0x0002 && segments[2] == 0)
                || (first == 0x2001 && (segments[1] & 0xfff0) == 0x0010)
                || (first == 0x0064 && segments[1] == 0xff9b && segments[2] == 1))
        }
    }
}

fn hash_oauth_secret(secret: &str) -> String {
    crate::infra::crypto::sha256_hex(secret)
}

#[derive(Debug, Serialize, Deserialize)]
struct McpAccessClaims {
    sub: String,
    host_id: String,
    credential_hash: String,
    scope: String,
    /// Channel this token is narrowed to, when the connector asked for one.
    /// Absent only on tokens from connectors that predate the request; the
    /// endpoint refuses every channel-bearing call they make.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chan: Option<String>,
    /// Task execution this token is bound to; it is refused once that
    /// execution ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    /// The human whose task this is: channel checks use bot ∩ this user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    obo: Option<String>,
    /// OAuth grant that minted the token. `client_credentials` tokens cannot
    /// step up, so a missing scope is refused as a tool error instead of a
    /// 403 challenge. Absent means a client that can step up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gty: Option<String>,
    aud: String,
    iss: String,
    token_use: String,
    exp: u64,
    iat: u64,
    nbf: u64,
}

#[derive(Serialize)]
struct McpTokenResponse {
    access_token: String,
    token_type: &'static str,
    expires_in: u64,
    scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
}

#[derive(Default, Deserialize)]
struct McpTokenRequest {
    grant_type: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    scope: Option<String>,
    resource: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    /// Cheers extension to `client_credentials`: the channel whose turn this
    /// token will serve. It only ever NARROWS the token — the bot's channel
    /// role still decides every operation — so a token minted for the wrong
    /// channel can be refused, never mistaken for authority it does not have.
    cheers_channel: Option<String>,
    /// Cheers extension: the task execution (from task acceptance) this token
    /// serves. Requires `cheers_channel`; the token then dies with the task,
    /// because every request re-checks that the execution is still running.
    cheers_execution: Option<String>,
}

/// Exchange an active host credential for a narrowly scoped MCP token.
/// Rotation, revocation, or demotion invalidates outstanding tokens immediately.
pub async fn issue_mcp_access_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let request = if content_type.starts_with("application/x-www-form-urlencoded") {
        match serde_urlencoded::from_bytes::<McpTokenRequest>(&body) {
            Ok(request) => request,
            Err(_) => return oauth_token_error("invalid_request", "invalid token request"),
        }
    } else if body.is_empty() {
        McpTokenRequest::default()
    } else {
        match serde_json::from_slice::<McpTokenRequest>(&body) {
            Ok(request) => request,
            Err(_) => return oauth_token_error("invalid_request", "invalid token request"),
        }
    };
    let Some(grant_type) = request.grant_type.as_deref() else {
        return oauth_token_error("invalid_request", "grant_type is required");
    };
    if grant_type == "authorization_code" {
        return exchange_authorization_code(&state, request).await;
    }
    if grant_type == "refresh_token" {
        return exchange_refresh_token(&state, request).await;
    }
    if grant_type != GRANT_CLIENT_CREDENTIALS {
        return oauth_token_error("unsupported_grant_type", "unsupported OAuth grant type");
    }
    if request.resource.as_deref() != Some(state.config.mcp_resource_url().as_str()) {
        return oauth_token_error(
            "invalid_target",
            "resource is required and must identify this MCP endpoint",
        );
    }
    let basic = basic_client_credentials(&headers);
    if basic.is_some() && (request.client_id.is_some() || request.client_secret.is_some()) {
        return oauth_token_error(
            "invalid_request",
            "use exactly one client authentication method",
        );
    }
    let client_id = request
        .client_id
        .as_deref()
        .or_else(|| basic.as_ref().map(|v| v.0.as_str()));
    let host_credential = request
        .client_secret
        .as_deref()
        .or_else(|| basic.as_ref().map(|v| v.1.as_str()));
    let (Some(client_id), Some(host_credential)) = (client_id, host_credential) else {
        return oauth_token_error(
            "invalid_client",
            "host client_id and credential are required",
        );
    };
    let credential_hash = hash_host_credential(host_credential);
    let row = match sqlx::query!(
        "SELECT i.host_id, i.bot_id, b.is_disabled
         FROM connector_hosts i
         JOIN bot_accounts b ON b.bot_id = i.bot_id
         WHERE i.host_id = $1 AND i.credential_hash = $2 AND i.status = 'active'
           AND i.revoked_at IS NULL",
        client_id,
        &credential_hash,
    )
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return unauthorized_response(),
        Err(error) => {
            tracing::error!(error = %error, "MCP token exchange lookup failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    if row.is_disabled {
        return unauthorized_response();
    }
    let bot_id = row.bot_id.clone();
    let host_id = row.host_id.clone();
    debug_assert_eq!(client_id, host_id);
    if Uuid::parse_str(&bot_id).is_err() {
        tracing::error!("MCP token exchange found invalid bot UUID");
        return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
    }

    let requested_scopes = request.scope.as_deref().unwrap_or(SCOPE_READ);
    let scopes = match parse_requested_scopes(requested_scopes) {
        Some(scopes) => scopes,
        None => return mcp_http_error(StatusCode::BAD_REQUEST, "invalid or unknown scope"),
    };
    let scope = scopes.join(" ");

    // Narrowing is checked here, not at call time: a token that names a channel
    // the bot is not in must never exist. Membership still decides each
    // operation later — this only refuses to mint a narrowing that could not be
    // honest.
    let channel = match request.cheers_channel.as_deref() {
        None => None,
        Some(raw) => {
            let Ok(channel_id) = Uuid::parse_str(raw) else {
                return oauth_token_error("invalid_request", "cheers_channel must be a uuid");
            };
            match bot_is_channel_member(&state, &bot_id, channel_id).await {
                Ok(true) => Some(channel_id.to_string()),
                Ok(false) => {
                    return oauth_token_error(
                        "invalid_target",
                        "bot is not a member of cheers_channel",
                    )
                }
                Err(error) => {
                    tracing::error!(error = %error, "MCP token channel-membership lookup failed");
                    return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
                }
            }
        }
    };
    if channel.is_none() {
        return oauth_token_error(
            "invalid_target",
            "cheers_channel is required when channel scoping is enforced",
        );
    }
    // Task binding: the execution must be this bot's, in this channel, and
    // still running. The connector's host credential plus an execution id is
    // the grant; neither alone mints a task-bound token.
    let (task, on_behalf_of) = match request.cheers_execution.as_deref() {
        None => (None, None),
        Some(raw) => {
            let (Ok(execution_id), Some(channel_id)) = (Uuid::parse_str(raw), channel.as_deref())
            else {
                return oauth_token_error(
                    "invalid_request",
                    "cheers_execution must be a uuid and needs cheers_channel",
                );
            };
            match running_execution(&state, &bot_id, channel_id, &execution_id.to_string()).await {
                Ok(Some(run)) => (Some(execution_id.to_string()), run.on_behalf_of),
                Ok(None) => {
                    return oauth_token_error(
                        "invalid_grant",
                        "cheers_execution is not a running task of this bot in cheers_channel",
                    )
                }
                Err(error) => {
                    tracing::error!(error = %error, "MCP token execution lookup failed");
                    return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
                }
            }
        }
    };

    let _ = mark_mcp_authorizing(&state, &host_id).await;

    mint_mcp_access_token(
        &state,
        bot_id,
        host_id,
        credential_hash,
        scope,
        TokenBinding {
            channel,
            task,
            on_behalf_of,
        },
        None,
    )
}

/// A running execution's delegation: the human whose task it is.
struct RunningExecution {
    on_behalf_of: Option<String>,
}

/// The running execution `execution_id` of this bot in this channel, and the
/// human it narrows to: the sender of its triggering message, or for a bot's
/// message in a task chain, the human whose message started the chain. None
/// when the bot's owner turned narrowing off, or no human started the work.
/// Taken from the run record, never from the request.
async fn running_execution(
    state: &AppState,
    bot_id: &str,
    channel_id: &str,
    execution_id: &str,
) -> Result<Option<RunningExecution>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT b.mcp_narrow_to_sender AS "narrow!",
                  CASE WHEN m.sender_type = 'user' THEN m.sender_id
                       WHEN root.sender_type = 'user' THEN root.sender_id END AS "human?"
         FROM bot_runs r
         JOIN bot_accounts b ON b.bot_id = r.bot_id
         LEFT JOIN messages m ON m.msg_id = r.trigger_msg_id
         LEFT JOIN task_chains c ON c.chain_id = r.chain_id
         LEFT JOIN messages root ON root.msg_id = c.root_msg_id
         WHERE r.execution_id = $1 AND r.bot_id = $2 AND r.channel_id = $3
           AND r.status = 'accepted' AND r.terminal_committed_at IS NULL"#,
        execution_id,
        bot_id,
        channel_id,
    )
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|row| RunningExecution {
        on_behalf_of: row.human.filter(|_| row.narrow),
    }))
}

/// Whether `execution_id` is a task of this bot in this channel that has been
/// accepted and has not committed a terminal result.
pub(crate) async fn execution_is_running(
    state: &AppState,
    bot_id: &str,
    channel_id: &str,
    execution_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(
            SELECT 1 AS present FROM bot_runs
            WHERE execution_id = $1 AND bot_id = $2 AND channel_id = $3
              AND status = 'accepted' AND terminal_committed_at IS NULL
         ) AS "value!" "#,
        execution_id,
        bot_id,
        channel_id,
    )
    .fetch_one(&state.db)
    .await
}

/// Whether this bot is a member of the channel, in any role.
async fn bot_is_channel_member(
    state: &AppState,
    bot_id: &str,
    channel_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(
            SELECT 1 AS present FROM channel_memberships
            WHERE member_id = $1 AND member_type = 'bot' AND channel_id = $2
         ) AS "value!" "#,
        bot_id,
        channel_id.to_string(),
    )
    .fetch_one(&state.db)
    .await
}

/// What a token is narrowed to: its channel, and on a task, the execution and
/// the human it acts for.
struct TokenBinding {
    channel: Option<String>,
    task: Option<String>,
    on_behalf_of: Option<String>,
}

impl TokenBinding {
    fn channel(channel: Option<String>) -> Self {
        Self {
            channel,
            task: None,
            on_behalf_of: None,
        }
    }
}

fn mint_mcp_access_token(
    state: &AppState,
    bot_id: String,
    host_id: String,
    credential_hash: String,
    scope: String,
    binding: TokenBinding,
    refresh_token: Option<String>,
) -> Response {
    let now = chrono::Utc::now().timestamp().max(0) as u64;
    let ttl_secs = match Uuid::parse_str(&host_id)
        .ok()
        .and_then(|host| state.mcp_delivery.mode(host))
    {
        // The connector holds and renews these; nothing waits on them mid-turn.
        Some(
            cheers_bridge_protocol::McpDeliveryMode::Gateway
            | cheers_bridge_protocol::McpDeliveryMode::Acp,
        ) => state.config.mcp_gateway_access_token_ttl_secs,
        _ => state.config.mcp_access_token_ttl_secs,
    };
    let claims = McpAccessClaims {
        sub: bot_id,
        host_id,
        credential_hash,
        scope: scope.clone(),
        chan: binding.channel,
        task: binding.task,
        obo: binding.on_behalf_of,
        // Only the client_credentials grant mints without a refresh token.
        gty: refresh_token
            .is_none()
            .then(|| GRANT_CLIENT_CREDENTIALS.to_string()),
        aud: state.config.mcp_resource_url(),
        iss: state.config.mcp_authorization_issuer(),
        token_use: MCP_TOKEN_USE.to_string(),
        exp: now + ttl_secs,
        iat: now,
        nbf: now,
    };
    let token = match encode(
        &Header::new(Algorithm::RS256),
        &claims,
        &state.config.jwt.encoding,
    ) {
        Ok(token) => token,
        Err(error) => {
            tracing::error!(error = %error, "MCP access-token signing failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    if let (Ok(host), Some(channel)) = (
        Uuid::parse_str(&claims.host_id),
        claims
            .chan
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
    ) {
        state
            .mcp_delivery
            .record_mint(host, channel, claims.iat, std::time::Instant::now());
    }
    private_json_response(
        StatusCode::OK,
        json!(McpTokenResponse {
            access_token: token,
            token_type: "Bearer",
            expires_in: ttl_secs,
            scope,
            refresh_token,
        }),
    )
}

async fn exchange_authorization_code(state: &AppState, request: McpTokenRequest) -> Response {
    if request.resource.as_deref() != Some(state.config.mcp_resource_url().as_str()) {
        return oauth_token_error(
            "invalid_target",
            "resource is required and must identify this MCP endpoint",
        );
    }
    let (Some(code), Some(client_id), Some(redirect_uri), Some(verifier)) = (
        request.code.as_deref(),
        request.client_id.as_deref(),
        request.redirect_uri.as_deref(),
        request.code_verifier.as_deref(),
    ) else {
        return oauth_token_error(
            "invalid_request",
            "code, client_id, redirect_uri and code_verifier are required",
        );
    };
    if !valid_pkce_verifier(verifier) {
        return oauth_token_error("invalid_grant", "code_verifier is invalid");
    }
    let challenge = pkce_challenge(verifier);
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(_) => return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
    };
    let row = match sqlx::query!(
        "UPDATE mcp_oauth_authorization_codes SET used_at=NOW()
         WHERE code_hash=$1 AND used_at IS NULL AND expires_at>NOW()
           AND client_id=$2 AND redirect_uri=$3 AND resource=$4 AND code_challenge=$5
         RETURNING host_id, scope, channel_id",
        hash_oauth_secret(code),
        client_id,
        redirect_uri,
        state.config.mcp_resource_url(),
        challenge,
    )
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return oauth_token_error("invalid_grant", "authorization code is invalid or expired")
        }
        Err(error) => {
            tracing::error!(%error, "MCP authorization-code exchange failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    let host_id: String = row.host_id.clone();
    let scope: String = row.scope.clone();
    let channel_id: Option<String> = row.channel_id.clone();
    let host = match active_host(&mut tx, &host_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return oauth_token_error("invalid_grant", "host is no longer active"),
        Err(error) => {
            tracing::error!(%error, "connector host lookup failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    let refresh_token = match random_url_secret() {
        Ok(value) => value,
        Err(_) => return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
    };
    let refresh_token_id = Uuid::new_v4().to_string();
    if let Err(error) = sqlx::query!(
        "INSERT INTO mcp_oauth_refresh_tokens
         (refresh_token_id,family_id,token_hash,host_id,credential_hash,client_id,scope,resource,expires_at,channel_id)
         VALUES ($1,$1,$2,$3,$4,$5,$6,$7,$8,$9)",
        refresh_token_id,
        hash_oauth_secret(&refresh_token),
        &host_id,
        &host.1,
        client_id,
        &scope,
        state.config.mcp_resource_url(),
        Utc::now() + Duration::days(MCP_REFRESH_TOKEN_TTL_DAYS),
        channel_id.as_deref(),
    )
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, "MCP refresh-token persistence failed");
        return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
    }
    if tx.commit().await.is_err() {
        return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
    }
    let _ = mark_mcp_authorizing(state, &host_id).await;
    mint_mcp_access_token(
        state,
        host.0,
        host_id,
        host.1,
        scope,
        TokenBinding::channel(channel_id),
        Some(refresh_token),
    )
}

async fn exchange_refresh_token(state: &AppState, request: McpTokenRequest) -> Response {
    if request.resource.as_deref() != Some(state.config.mcp_resource_url().as_str()) {
        return oauth_token_error(
            "invalid_target",
            "resource is required and must identify this MCP endpoint",
        );
    }
    let (Some(refresh_token), Some(client_id)) = (
        request.refresh_token.as_deref(),
        request.client_id.as_deref(),
    ) else {
        return oauth_token_error(
            "invalid_request",
            "refresh_token and client_id are required",
        );
    };
    let replacement = match random_url_secret() {
        Ok(value) => value,
        Err(_) => return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
    };
    let replacement_id = Uuid::new_v4().to_string();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(_) => return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
    };
    let row = match sqlx::query!(
        "SELECT refresh_token_id, family_id, host_id, credential_hash, scope, channel_id
         FROM mcp_oauth_refresh_tokens
         WHERE token_hash=$1 AND client_id=$2 AND resource=$3
           AND rotated_at IS NULL AND revoked_at IS NULL AND expires_at>NOW()
         FOR UPDATE",
        hash_oauth_secret(refresh_token),
        client_id,
        state.config.mcp_resource_url(),
    )
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            // A replay of a rotated token revokes the complete token family.
            // The response remains opaque for random or expired tokens.
            let _ = sqlx::query!(
                "UPDATE mcp_oauth_refresh_tokens SET revoked_at=COALESCE(revoked_at,NOW())
                 WHERE family_id=(SELECT family_id FROM mcp_oauth_refresh_tokens
                                  WHERE token_hash=$1 AND client_id=$2 AND resource=$3 LIMIT 1)",
                hash_oauth_secret(refresh_token),
                client_id,
                state.config.mcp_resource_url(),
            )
            .execute(&mut *tx)
            .await;
            let known_host = sqlx::query_scalar!(
                "SELECT host_id FROM mcp_oauth_refresh_tokens
                 WHERE token_hash=$1 AND client_id=$2 AND resource=$3 LIMIT 1",
                hash_oauth_secret(refresh_token),
                client_id,
                state.config.mcp_resource_url(),
            )
            .fetch_optional(&mut *tx)
            .await
            .ok()
            .flatten();
            let _ = tx.commit().await;
            if let Some(host_id) = known_host {
                let _ = mark_mcp_refresh_failed(state, &host_id).await;
            }
            return oauth_token_error("invalid_grant", "refresh token is invalid or expired");
        }
        Err(error) => {
            tracing::error!(%error, "MCP refresh-token rotation failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    let decoded = (
        row.refresh_token_id.clone(),
        row.family_id.clone(),
        row.host_id.clone(),
        row.credential_hash.clone(),
        row.scope.clone(),
        row.channel_id.clone(),
    );
    let (
        original_id,
        family_id,
        host_id,
        grant_credential_hash,
        original_scope,
        original_channel_id,
    ) = decoded;
    if original_channel_id.is_none() {
        return oauth_token_error(
            "invalid_grant",
            "this refresh grant has no channel binding; authorize again and choose a channel",
        );
    }
    let scope = match request.scope.as_deref() {
        None => original_scope,
        Some(raw) => match narrowed_scope(&original_scope, raw) {
            Ok(value) => value,
            Err(message) => return oauth_token_error("invalid_scope", &message),
        },
    };
    let host = match active_host(&mut tx, &host_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return oauth_token_error("invalid_grant", "host is no longer active"),
        Err(error) => {
            tracing::error!(%error, "connector host lookup during refresh failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    if grant_credential_hash != host.1 {
        if let Err(error) = sqlx::query!(
            "UPDATE mcp_oauth_refresh_tokens
             SET revoked_at=COALESCE(revoked_at,NOW()) WHERE family_id=$1",
            &family_id,
        )
        .execute(&mut *tx)
        .await
        {
            tracing::error!(%error, "MCP stale refresh-token family revocation failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
        if tx.commit().await.is_err() {
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
        return oauth_token_error(
            "invalid_grant",
            "refresh token was invalidated by credential rotation",
        );
    }
    if let Err(error) = sqlx::query!(
        "INSERT INTO mcp_oauth_refresh_tokens
         (refresh_token_id,family_id,token_hash,host_id,credential_hash,client_id,scope,resource,expires_at,channel_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        &replacement_id,
        &family_id,
        hash_oauth_secret(&replacement),
        &host_id,
        &host.1,
        client_id,
        &scope,
        state.config.mcp_resource_url(),
        Utc::now() + Duration::days(MCP_REFRESH_TOKEN_TTL_DAYS),
        original_channel_id.as_deref(),
    )
    .execute(&mut *tx)
    .await
    {
        tracing::error!(%error, "MCP rotated refresh-token persistence failed");
        return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
    }
    let rotation = match sqlx::query!(
        "UPDATE mcp_oauth_refresh_tokens SET rotated_at=NOW(), replaced_by_id=$1
         WHERE refresh_token_id=$2 AND rotated_at IS NULL AND revoked_at IS NULL",
        &replacement_id,
        &original_id,
    )
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result,
        Err(error) => {
            tracing::error!(%error, "MCP old refresh-token finalization failed");
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    if rotation.rows_affected() != 1 {
        tracing::error!(
            rows = rotation.rows_affected(),
            "MCP refresh-token rotation lost its locked row"
        );
        return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
    }
    if tx.commit().await.is_err() {
        return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
    }
    let _ = mark_mcp_authorizing(state, &host_id).await;
    mint_mcp_access_token(
        state,
        host.0,
        host_id,
        host.1,
        scope,
        TokenBinding::channel(original_channel_id),
        Some(replacement),
    )
}

async fn active_host(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    host_id: &str,
) -> Result<Option<(String, String)>, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT i.bot_id, i.credential_hash
         FROM connector_hosts i JOIN bot_accounts b ON b.bot_id=i.bot_id
         WHERE i.host_id=$1 AND i.status='active' AND i.revoked_at IS NULL
           AND i.credential_hash IS NOT NULL AND b.is_disabled=FALSE",
        host_id,
    )
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.and_then(|row| Some((Some(row.bot_id.clone())?, row.credential_hash.clone()?))))
}

fn narrowed_scope(original: &str, requested: &str) -> Result<String, String> {
    let original =
        parse_requested_scopes(original).ok_or_else(|| "stored scope is invalid".to_string())?;
    let requested = parse_requested_scopes(requested)
        .ok_or_else(|| "requested scope is invalid".to_string())?;
    if requested.iter().any(|scope| !original.contains(scope)) {
        return Err("refresh requests may only narrow the existing grant".into());
    }
    Ok(requested.join(" "))
}

/// Stateless MCP HTTP endpoint. 2026-07-28 requests carry protocol and client
/// capability metadata on every call. Initialization-based 2025-06-18/2025-11-25
/// clients are served without sessions too: `initialize` is answered, no
/// `Mcp-Session-Id` is minted, and later requests are recognized by their
/// `MCP-Protocol-Version` header, so any replica can serve any request.
pub async fn mcp_http(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    if !origin_allowed(&state, &headers) {
        return mcp_http_error(StatusCode::FORBIDDEN, "origin is not allowed");
    }
    if !is_json_content_type(&headers) {
        return rpc_error_response(
            StatusCode::BAD_REQUEST,
            Value::Null,
            -32600,
            "Content-Type must be application/json",
            None,
        );
    }
    let identity = match authenticate_mcp(&state, &headers).await {
        Ok(identity) => identity,
        Err(AuthMcpError::Unauthorized) => return unauthorized_mcp_response(&state),
        Err(AuthMcpError::Internal) => {
            return mcp_http_error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
        }
    };
    tracing::debug!(bot_id=%identity.bot_id, host_id=%identity.host_id, "authorized MCP request");
    observe_mcp_delivery(&state, &identity);
    // After the delivery check, so a stale Agent still presenting an ended
    // task's token is judged before it is refused.
    if let Some(refusal) = refuse_ended_task(&state, &identity).await {
        return refusal;
    }

    let host_id = identity.host_id;
    let request: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => {
            return reject_request(
                &state,
                host_id,
                StatusCode::BAD_REQUEST,
                Value::Null,
                -32700,
                "Parse error",
                None,
            )
            .await
        }
    };
    let Some(object) = request.as_object() else {
        return reject_request(
            &state,
            host_id,
            StatusCode::BAD_REQUEST,
            Value::Null,
            -32600,
            "Invalid Request",
            None,
        )
        .await;
    };
    let method = object.get("method").and_then(Value::as_str);
    let era = request_era(&headers, method, object.get("params"));
    // Initialization-based clients post lifecycle notifications such as
    // `notifications/initialized`. No per-client state exists to update, so
    // acknowledge them as that transport binding requires.
    if era == ProtocolEra::Legacy
        && method.is_some()
        && !object.contains_key("id")
        && object.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
    {
        return StatusCode::ACCEPTED.into_response();
    }
    let id = object.get("id").cloned().unwrap_or(Value::Null);
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || !matches!(id, Value::String(_) | Value::Number(_))
    {
        return reject_request(
            &state,
            host_id,
            StatusCode::BAD_REQUEST,
            id,
            -32600,
            "Invalid Request",
            None,
        )
        .await;
    }
    let Some(method) = method else {
        return reject_request(
            &state,
            host_id,
            StatusCode::BAD_REQUEST,
            id,
            -32600,
            "Invalid Request",
            None,
        )
        .await;
    };
    let no_params = Map::new();
    let params = match (object.get("params"), era) {
        (Some(Value::Object(params)), _) => params,
        // Initialization-based requests such as `ping` may omit params entirely.
        (None, ProtocolEra::Legacy) => &no_params,
        (_, ProtocolEra::Legacy) => {
            return reject_request(
                &state,
                host_id,
                StatusCode::BAD_REQUEST,
                id,
                -32602,
                "params must be an object",
                None,
            )
            .await
        }
        (_, ProtocolEra::Modern) => {
            return reject_request(
                &state,
                host_id,
                StatusCode::BAD_REQUEST,
                id,
                -32602,
                "params and params._meta are required",
                None,
            )
            .await
        }
    };

    let metadata = match era {
        ProtocolEra::Modern => validate_request_metadata(&headers, method, params),
        ProtocolEra::Legacy => validate_mirrored_headers(&headers, method, params, false),
    };
    if let Err(error) = metadata {
        return reject_request(
            &state,
            host_id,
            StatusCode::BAD_REQUEST,
            id,
            error.code,
            error.message,
            error.data,
        )
        .await;
    }

    let required_scope = if method == "tools/call" {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return invalid_params(era, id, "name is required");
        };
        let scope = required_scope_for_tool(name).or_else(|| {
            (era == ProtocolEra::Modern
                && conformance_fixtures_enabled()
                && is_conformance_tool(name))
            .then_some(SCOPE_READ)
        });
        let Some(scope) = scope else {
            return method_error_response(
                era,
                StatusCode::NOT_FOUND,
                id,
                -32602,
                "Unknown tool",
                None,
            );
        };
        scope
    } else {
        SCOPE_READ
    };
    if !identity.scopes.contains(required_scope) {
        let message = format!("Insufficient OAuth scope {required_scope}");
        record_mcp_rejection(&state, host_id, -32003, &message, None).await;
        // A client_credentials token cannot step up, and most clients hide a
        // 403 from the model, so tell the model as a tool error instead: a
        // deliberate deviation from the spec's SHOULD (MCP_AUTH_ISOLATION.md §6).
        if method == "tools/call" && identity.client_credentials {
            let mut result = tool_error_result(
                "SCOPE_REQUIRED",
                &format!("This tool needs the {required_scope} scope, which your MCP token lacks."),
            );
            result["structuredContent"]["requiredScopes"] = json!([required_scope]);
            let result = match era {
                ProtocolEra::Modern => result,
                ProtocolEra::Legacy => legacy_result(result),
            };
            return private_json_response(
                StatusCode::OK,
                json!({"jsonrpc": "2.0", "id": id, "result": result}),
            );
        }
        return insufficient_scope_response(&state, id, required_scope);
    }

    let result = match method {
        "server/discover" if era == ProtocolEra::Modern => json!({
            "resultType": "complete",
            "supportedVersions": [MCP_PROTOCOL_VERSION],
            "capabilities": server_capabilities(),
            "instructions": MCP_INSTRUCTIONS,
            "ttlMs": MCP_CATALOG_TTL_MS,
            "cacheScope": "private",
            "_meta": result_meta()
        }),
        "initialize" if era == ProtocolEra::Legacy => match legacy_initialize_result(params) {
            Ok(result) => result,
            Err(message) => {
                return method_error_response(
                    era,
                    StatusCode::BAD_REQUEST,
                    id,
                    -32602,
                    message,
                    Some(json!({"supported": MCP_LEGACY_PROTOCOL_VERSIONS})),
                )
            }
        },
        "ping" if era == ProtocolEra::Legacy => json!({}),
        "resources/list" => {
            if params.contains_key("cursor") {
                return invalid_params(era, id, "cursor is not valid for this unpaginated catalog");
            }
            json!({
                "resultType": "complete",
                "resources": mcp_resource_definitions(),
                "ttlMs": MCP_CATALOG_TTL_MS,
                "cacheScope": "private",
                "_meta": result_meta()
            })
        }
        "resources/templates/list" => {
            if params.contains_key("cursor") {
                return invalid_params(era, id, "cursor is not valid for this unpaginated catalog");
            }
            json!({
                "resultType": "complete",
                "resourceTemplates": mcp_resource_template_definitions(),
                "ttlMs": MCP_CATALOG_TTL_MS,
                "cacheScope": "private",
                "_meta": result_meta()
            })
        }
        "resources/read" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return invalid_params(era, id, "uri is required");
            };
            match read_resource(&state, &identity, uri).await {
                Ok(content) => json!({
                    "resultType": "complete",
                    "contents": [content],
                    "ttlMs": 0,
                    "cacheScope": "private",
                    "_meta": result_meta()
                }),
                Err(ResourceReadError::Invalid(message)) => {
                    return invalid_params(era, id, &message)
                }
                Err(ResourceReadError::Unavailable) => {
                    return method_error_response(
                        era,
                        StatusCode::OK,
                        id,
                        -32602,
                        "resource is unavailable",
                        None,
                    )
                }
                Err(ResourceReadError::NotFound(uri)) => {
                    // 2026-07-28 moved resource-not-found from -32002 to -32602.
                    let code = match era {
                        ProtocolEra::Modern => -32602,
                        ProtocolEra::Legacy => -32002,
                    };
                    return method_error_response(
                        era,
                        StatusCode::OK,
                        id,
                        code,
                        "Resource not found",
                        Some(json!({"uri": uri})),
                    );
                }
                Err(ResourceReadError::Internal) => {
                    return method_error_response(
                        era,
                        StatusCode::INTERNAL_SERVER_ERROR,
                        id,
                        -32603,
                        "Internal error",
                        None,
                    )
                }
            }
        }
        "tools/list" => {
            if params.contains_key("cursor") {
                return invalid_params(era, id, "cursor is not valid for this unpaginated catalog");
            }
            json!({
                "resultType": "complete",
                "tools": mcp_tool_definitions(),
                "ttlMs": MCP_CATALOG_TTL_MS,
                "cacheScope": "private",
                "_meta": result_meta()
            })
        }
        "prompts/list" => {
            if params.contains_key("cursor") {
                return invalid_params(era, id, "cursor is not valid for this unpaginated catalog");
            }
            json!({
                "resultType": "complete",
                "prompts": prompt_definitions(),
                "ttlMs": MCP_CATALOG_TTL_MS,
                "cacheScope": "private",
                "_meta": result_meta()
            })
        }
        "prompts/get" => match get_prompt(&state, &identity, params).await {
            Ok(result) => result,
            Err(message) => return invalid_params(era, id, &message),
        },
        "completion/complete" => match complete_argument(&state, &identity, params).await {
            Ok(result) => result,
            Err(message) => return invalid_params(era, id, &message),
        },
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .expect("validated above");
            let arguments = match params.get("arguments") {
                None => Map::new(),
                Some(Value::Object(arguments)) => arguments.clone(),
                Some(_) => return invalid_params(era, id, "arguments must be an object"),
            };
            // Conformance fixtures model 2026-07-28 behaviour (input_required
            // results), so initialization-based clients only reach real tools.
            if era == ProtocolEra::Modern && conformance_fixtures_enabled() {
                match conformance_tool_result(&state, name, params, &headers) {
                    Ok(Some(result)) => result,
                    Err(error) => {
                        return rpc_error_response(
                            error.status,
                            id,
                            error.code,
                            error.message,
                            error.data,
                        )
                    }
                    Ok(None) => match call_tool(&state, &identity, name, &arguments).await {
                        Ok(data) => complete_tool_result(data),
                        Err(ToolCallFailure::Invalid(message)) => {
                            return invalid_params(era, id, &message)
                        }
                        Err(ToolCallFailure::Domain { code, message }) => {
                            tool_error_result(&code, &message)
                        }
                    },
                }
            } else {
                match call_tool(&state, &identity, name, &arguments).await {
                    Ok(data) => complete_tool_result(data),
                    Err(ToolCallFailure::Invalid(message)) => {
                        return invalid_params(era, id, &message)
                    }
                    Err(ToolCallFailure::Domain { code, message }) => {
                        tool_error_result(&code, &message)
                    }
                }
            }
        }
        _ => {
            return method_error_response(
                era,
                StatusCode::NOT_FOUND,
                id,
                -32601,
                "Method not found",
                None,
            )
        }
    };

    // This is the only transition that establishes connected: the Gateway has
    // validated a host-bound token and handled a recognized MCP method.
    let seen = client_seen(era, &headers, method, params, &result);
    if let Err(error) = mark_mcp_connected(&state, identity.host_id, &seen).await {
        tracing::warn!(%error, host_id=%identity.host_id, "MCP connection-state update failed");
    }

    let result = match era {
        ProtocolEra::Modern => result,
        ProtocolEra::Legacy => legacy_result(result),
    };
    let final_response = json!({"jsonrpc": "2.0", "id": id, "result": result});
    // Real tools report no intermediate progress: they finish before a response
    // exists, so a `progressToken` gets the plain JSON result. Only the conformance
    // fixtures replay canned progress over SSE, as their scenarios expect.
    if method == "tools/call" && era == ProtocolEra::Modern && conformance_fixtures_enabled() {
        let name = params.get("name").and_then(Value::as_str);
        if name.is_some_and(is_conformance_tool) {
            if let Some(progress_token) = params
                .get("_meta")
                .and_then(Value::as_object)
                .and_then(|meta| meta.get("progressToken"))
            {
                return progress_sse_response(progress_token, final_response);
            }
        }
        if name == Some("test_streaming_elicitation") {
            return progress_sse_response(&json!("token-abc"), final_response);
        }
    }
    private_json_response(StatusCode::OK, final_response)
}

/// A task-bound token works only while its execution runs. Refused with 403,
/// not 401: re-minting cannot help, so a client that re-authorizes on 401 must
/// not be invited to.
async fn refuse_ended_task(state: &AppState, identity: &McpIdentity) -> Option<Response> {
    let task = identity.task.as_deref()?;
    let Some(channel) = identity.channel_scope else {
        return Some(mcp_http_error(
            StatusCode::FORBIDDEN,
            "task-bound token without a channel",
        ));
    };
    match execution_is_running(
        state,
        &identity.bot_id.to_string(),
        &channel.to_string(),
        task,
    )
    .await
    {
        Ok(true) => None,
        Ok(false) => Some(mcp_http_error(
            StatusCode::FORBIDDEN,
            "the task this token was minted for has ended",
        )),
        Err(error) => {
            tracing::error!(error = %error, "MCP task-binding lookup failed");
            Some(mcp_http_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal error",
            ))
        }
    }
}

/// Judge `direct` delivery from the token generation this request presents
/// (`gateway::mcp_delivery`). The verdict is recorded on the host and pushed to
/// the connector, which caches it per Agent build and, for a stale Agent, can
/// move it to `gateway` delivery before the old token expires. Off the request
/// path: neither write delays the call.
fn observe_mcp_delivery(state: &AppState, identity: &McpIdentity) {
    let Some(seen) = state.mcp_delivery.observe(
        identity.host_id,
        identity.channel_scope,
        identity.issued_at,
        std::time::Instant::now(),
    ) else {
        return;
    };
    let state = state.clone();
    let (bot_id, host_id) = (identity.bot_id, identity.host_id);
    tokio::spawn(async move {
        let refreshes = seen.refresh == crate::gateway::mcp_delivery::HeaderRefresh::Refreshes;
        tracing::info!(%host_id, agent = %seen.agent, refreshes, "MCP direct delivery judged");
        let agent = truncated(&seen.agent, 160);
        if let Err(error) = sqlx::query!(
            "UPDATE connector_hosts
             SET mcp_header_refresh = $2, mcp_header_refresh_agent = $3,
                 mcp_header_refresh_at = NOW()
             WHERE host_id = $1",
            host_id.to_string(),
            refreshes,
            agent.clone(),
        )
        .execute(&state.db)
        .await
        {
            tracing::warn!(%error, %host_id, "MCP header-refresh fact persist failed");
        }
        if let Err(error) = sqlx::query(
            "UPDATE user_hosts
             SET mcp_header_refresh = $2, mcp_header_refresh_agent = $3,
                 mcp_header_refresh_at = NOW(), updated_at = NOW()
             WHERE host_id = $1",
        )
        .bind(host_id.to_string())
        .bind(refreshes)
        .bind(agent)
        .execute(&state.db)
        .await
        {
            tracing::warn!(%error, %host_id, "MCP header-refresh fact mirror to user_hosts failed");
        }
        let frame = crate::gateway::bridge_frames::mcp_delivery_observed_frame(
            seen.channel_id.to_string(),
            seen.agent,
            refreshes,
        );
        if !state.bot_locator.dispatch_task(bot_id, frame).await {
            tracing::warn!(%bot_id, "could not deliver mcp_delivery_observed");
        }
    });
}

/// What a handled MCP request showed about the client that sent it.
struct McpClientSeen<'a> {
    protocol_version: &'a str,
    client_name: Option<&'a str>,
    client_version: Option<&'a str>,
}

/// Legacy clients identify themselves only in `initialize`; 2026-07-28 clients SHOULD
/// on every request. The protocol version is the one this request was served under.
fn client_seen<'a>(
    era: ProtocolEra,
    headers: &'a HeaderMap,
    method: &str,
    params: &'a Map<String, Value>,
    result: &'a Value,
) -> McpClientSeen<'a> {
    let info = match era {
        ProtocolEra::Modern => params
            .get("_meta")
            .and_then(|meta| meta.get("io.modelcontextprotocol/clientInfo")),
        ProtocolEra::Legacy => params.get("clientInfo"),
    };
    let field = |name: &str| info.and_then(|info| info.get(name)).and_then(Value::as_str);
    let protocol_version = match era {
        ProtocolEra::Modern => MCP_PROTOCOL_VERSION,
        ProtocolEra::Legacy if method == "initialize" => result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(MCP_LEGACY_PROTOCOL_VERSIONS[0]),
        ProtocolEra::Legacy => header_string(headers, MCP_PROTOCOL_VERSION_HEADER)
            .unwrap_or(MCP_LEGACY_PROTOCOL_VERSIONS[0]),
    };
    McpClientSeen {
        protocol_version,
        client_name: field("name"),
        client_version: field("version"),
    }
}

/// Client-supplied text is stored within its column width (characters, as Postgres
/// counts VARCHAR length).
fn truncated(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

/// Records a successfully authenticated and handled MCP method as connectivity evidence,
/// along with the protocol version and client identity the MCP check reports.
/// Unchanged evidence is rewritten at most every 30 seconds so steady traffic does not
/// write the host row on every request; a rejection newer than the last stamp, or any
/// changed field, still writes immediately.
async fn mark_mcp_connected(
    state: &AppState,
    host_id: Uuid,
    seen: &McpClientSeen<'_>,
) -> Result<(), sqlx::Error> {
    let state_value = mcp_state_for_evidence(McpConnectionEvidence::AuthenticatedRequest);
    let protocol_version = truncated(seen.protocol_version, 16);
    let client_name = seen.client_name.map(|name| truncated(name, 128));
    let client_version = seen.client_version.map(|version| truncated(version, 64));
    let host_id_s = host_id.to_string();
    sqlx::query!(
        "UPDATE connector_hosts
         SET mcp_connection_state = $2,
             mcp_state_updated_at = CASE WHEN mcp_connection_state = 'connected'
                                         THEN mcp_state_updated_at ELSE NOW() END,
             mcp_connected_at = COALESCE(mcp_connected_at, NOW()),
             mcp_last_seen_at = NOW(),
             mcp_protocol_version = $3,
             mcp_client_name = COALESCE($4, mcp_client_name),
             mcp_client_version = COALESCE($5, mcp_client_version)
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL
           AND (mcp_last_seen_at IS NULL
                OR mcp_last_seen_at < NOW() - INTERVAL '30 seconds'
                OR mcp_rejected_at >= mcp_last_seen_at
                OR mcp_connection_state IS DISTINCT FROM $2
                OR mcp_protocol_version IS DISTINCT FROM $3
                OR ($4::TEXT IS NOT NULL AND mcp_client_name IS DISTINCT FROM $4)
                OR ($5::TEXT IS NOT NULL AND mcp_client_version IS DISTINCT FROM $5))",
        host_id_s,
        state_value,
        protocol_version,
        client_name,
        client_version,
    )
    .execute(&state.db)
    .await?;
    sqlx::query(
        "UPDATE user_hosts
         SET mcp_connection_state = $2,
             mcp_state_updated_at = CASE WHEN mcp_connection_state = 'connected'
                                         THEN mcp_state_updated_at ELSE NOW() END,
             mcp_connected_at = COALESCE(mcp_connected_at, NOW()),
             mcp_last_seen_at = NOW(),
             mcp_protocol_version = $3,
             mcp_client_name = COALESCE($4, mcp_client_name),
             mcp_client_version = COALESCE($5, mcp_client_version),
             updated_at = NOW()
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL
           AND (mcp_last_seen_at IS NULL
                OR mcp_last_seen_at < NOW() - INTERVAL '30 seconds'
                OR mcp_rejected_at >= mcp_last_seen_at
                OR mcp_connection_state IS DISTINCT FROM $2
                OR mcp_protocol_version IS DISTINCT FROM $3
                OR ($4::TEXT IS NOT NULL AND mcp_client_name IS DISTINCT FROM $4)
                OR ($5::TEXT IS NOT NULL AND mcp_client_version IS DISTINCT FROM $5))",
    )
    .bind(&host_id_s)
    .bind(state_value)
    .bind(&protocol_version)
    .bind(&client_name)
    .bind(&client_version)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Records successful OAuth token issuance without claiming MCP connectivity, and
/// stamps when the host last received a token for the MCP check to report.
async fn mark_mcp_authorizing(state: &AppState, host_id: &str) -> Result<(), sqlx::Error> {
    let state_value = mcp_state_for_evidence(McpConnectionEvidence::TokenIssued);
    sqlx::query!(
        "UPDATE connector_hosts
         SET mcp_token_issued_at = NOW(),
             mcp_connection_state = CASE WHEN mcp_connection_state = 'connected'
                                         THEN mcp_connection_state ELSE $2 END,
             mcp_state_updated_at = CASE WHEN mcp_connection_state = 'connected'
                                         THEN mcp_state_updated_at ELSE NOW() END
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
        host_id,
        state_value,
    )
    .execute(&state.db)
    .await?;
    sqlx::query(
        "UPDATE user_hosts
         SET mcp_token_issued_at = NOW(),
             mcp_connection_state = CASE WHEN mcp_connection_state = 'connected'
                                         THEN mcp_connection_state ELSE $2 END,
             mcp_state_updated_at = CASE WHEN mcp_connection_state = 'connected'
                                         THEN mcp_state_updated_at ELSE NOW() END,
             updated_at = NOW()
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
    )
    .bind(host_id)
    .bind(state_value)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Records why an authenticated request was refused before any method ran. It is the
/// only trace a client that cannot speak this endpoint leaves for the MCP check.
/// A client retrying the same refusal rewrites the row at most every 30 seconds; a new
/// reason, or a refusal after a later success, still writes immediately.
async fn record_mcp_rejection(
    state: &AppState,
    host_id: Uuid,
    code: i64,
    message: &str,
    data: Option<&Value>,
) {
    let reason = match data
        .and_then(|data| data.get("requested"))
        .and_then(Value::as_str)
    {
        Some(requested) => format!("{message} {requested} ({code})"),
        None => format!("{message} ({code})"),
    };
    let reason_trunc = truncated(&reason, 255);
    let host_id_s = host_id.to_string();
    let recorded = sqlx::query!(
        "UPDATE connector_hosts SET mcp_rejected_at = NOW(), mcp_rejection = $2
         WHERE host_id = $1 AND revoked_at IS NULL
           AND (mcp_rejected_at IS NULL
                OR mcp_rejected_at < NOW() - INTERVAL '30 seconds'
                OR mcp_rejection IS DISTINCT FROM $2
                OR mcp_rejected_at < mcp_last_seen_at)",
        host_id_s,
        reason_trunc,
    )
    .execute(&state.db)
    .await;
    if let Err(error) = recorded {
        tracing::warn!(%error, %host_id, "MCP rejection could not be recorded");
    }
    if let Err(error) = sqlx::query(
        "UPDATE user_hosts SET mcp_rejected_at = NOW(), mcp_rejection = $2, updated_at = NOW()
         WHERE host_id = $1 AND revoked_at IS NULL
           AND (mcp_rejected_at IS NULL
                OR mcp_rejected_at < NOW() - INTERVAL '30 seconds'
                OR mcp_rejection IS DISTINCT FROM $2
                OR mcp_rejected_at < mcp_last_seen_at)",
    )
    .bind(&host_id_s)
    .bind(&reason_trunc)
    .execute(&state.db)
    .await
    {
        tracing::warn!(%error, %host_id, "MCP rejection mirror to user_hosts failed");
    }
}

/// Refuses an authenticated request that cannot be handled, recording why.
async fn reject_request(
    state: &AppState,
    host_id: Uuid,
    status: StatusCode,
    id: Value,
    code: i64,
    message: &str,
    data: Option<Value>,
) -> Response {
    record_mcp_rejection(state, host_id, code, message, data.as_ref()).await;
    rpc_error_response(status, id, code, message, data)
}

/// Records a known host's rejected refresh token.
async fn mark_mcp_refresh_failed(state: &AppState, host_id: &str) -> Result<(), sqlx::Error> {
    let state_value = mcp_state_for_evidence(McpConnectionEvidence::RefreshFailed);
    sqlx::query!(
        "UPDATE connector_hosts
         SET mcp_connection_state = $2, mcp_state_updated_at = NOW()
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
        host_id,
        state_value,
    )
    .execute(&state.db)
    .await?;
    sqlx::query(
        "UPDATE user_hosts
         SET mcp_connection_state = $2, mcp_state_updated_at = NOW(), updated_at = NOW()
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
    )
    .bind(host_id)
    .bind(state_value)
    .execute(&state.db)
    .await?;
    Ok(())
}

fn complete_tool_result(data: Value) -> Value {
    json!({
        "resultType": "complete",
        "content": tool_content(&data),
        "structuredContent": data,
        "isError": false,
        "ttlMs": 0,
        "cacheScope": "private",
        "_meta": result_meta()
    })
}

/// What the model should do after a refused tool call. Static text only: it
/// is advisory and grants nothing (the server re-checks every call), it never
/// names another channel, and it never interpolates user-supplied text
/// (docs/arch/MCP_AUTH_ISOLATION.md §6).
struct ToolErrorGuidance {
    next: &'static str,
    /// Whether calling again (with fixed arguments, or once after a transient
    /// failure) can succeed. False stops loops on refusals no retry can change.
    retryable: bool,
}

fn tool_error_guidance(code: &str) -> Option<ToolErrorGuidance> {
    let (next, retryable) = match code {
        "OUT_OF_CHANNEL" => (
            "This task can act only in the channel it was started from. To act in another channel, ask the user to mention you there.",
            false,
        ),
        "CHANNEL_SCOPE_REQUIRED" => (
            "Your connector sent an MCP token without a channel. Tell the user the bot's owner needs to upgrade the Cheers connector.",
            false,
        ),
        "STATUS_OWNER_DM_ONLY" => (
            "Do not set your status from this channel. Ask your owner to request the status update in their direct message with you.",
            false,
        ),
        "NOT_MEMBER" => (
            "You are not a member of that channel. Ask a channel member to invite you, or tell the user you cannot reach it.",
            false,
        ),
        "PERMISSION_DENIED" | "FORBIDDEN" => (
            "Your role does not allow this here. Tell the user what you could not do; a channel admin can change your role.",
            false,
        ),
        "SCOPE_REQUIRED" => (
            "Your connector's MCP token was issued without this permission, usually because the Gateway gained it after the connector started. Tell the user the bot's owner should restart the Cheers connector.",
            false,
        ),
        "NOT_FOUND" => (
            "Check the id or path. It may not exist, or you may not have access to it.",
            false,
        ),
        "INVALID_PARAMS" | "BAD_REQUEST" | "INVALID_LOCATOR" | "UNRESOLVABLE_LOCATOR"
        | "INVALID_PATCH" | "INVALID_UI" => (
            "Fix the arguments described above, then call again.",
            true,
        ),
        "E_TOO_LARGE" => ("Send less data per call, for example by splitting it.", true),
        "E_UPLOAD_INCOMPLETE" => (
            "Run the upload command from artifact_upload_prepare and check it succeeded, then call again.",
            true,
        ),
        "E_UPLOAD_EXPIRED" => (
            "Call artifact_upload_prepare again for a new upload, then run its command.",
            true,
        ),
        "E_TOO_MANY_UPLOADS" => (
            "Finish the uploads you started, or wait for them to expire, then call again.",
            true,
        ),
        "E_CONTENT_MISMATCH" => (
            "The data no longer matches the source file. Encode the file again and resend it; if this keeps failing, tell the user the file could not be delivered intact.",
            true,
        ),
        "CONFLICT" | "E_CONFLICT" | "INVALID_STATE" => (
            "The resource changed since you read it. Read it again, then retry.",
            true,
        ),
        "INTERNAL" | "INTERNAL_ERROR" => (
            "A temporary server error. Retry once; if it fails again, tell the user.",
            true,
        ),
        _ => return None,
    };
    Some(ToolErrorGuidance { next, retryable })
}

/// A refused tool call as an `isError` result, so the model sees it (most
/// clients hide protocol errors from the model). `structuredContent` carries
/// the same guidance for clients that act on it.
fn tool_error_result(code: &str, message: &str) -> Value {
    let guidance = tool_error_guidance(code);
    let mut text = format!("[{code}] {message}");
    let mut structured = json!({ "code": code });
    if let Some(guidance) = &guidance {
        text.push_str("\nNext: ");
        text.push_str(guidance.next);
        if !guidance.retryable {
            text.push_str("\nDo not retry this call unchanged.");
        }
        structured["retryable"] = json!(guidance.retryable);
    }
    json!({
        "resultType": "complete",
        "content": [{"type": "text", "text": text}],
        "structuredContent": structured,
        "isError": true,
        "ttlMs": 0,
        "cacheScope": "private",
        "_meta": result_meta()
    })
}

const TEST_PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const TEST_WAV_BASE64: &str = "UklGRiQAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQAAAAA=";

fn is_conformance_tool(name: &str) -> bool {
    matches!(
        name,
        "test_simple_text"
            | "test_image_content"
            | "test_audio_content"
            | "test_embedded_resource"
            | "test_multiple_content_types"
            | "test_error_handling"
            | "test_tool_with_progress"
            | "json_schema_2020_12_tool"
            | "test_headers"
            | "test_missing_capability"
            | "test_streaming_elicitation"
            | "test_logging_tool"
            | "test_input_required_result_elicitation"
            | "test_input_required_result_sampling"
            | "test_input_required_result_list_roots"
            | "test_input_required_result_request_state"
            | "test_input_required_result_multiple_inputs"
            | "test_input_required_result_multi_round"
            | "test_input_required_result_tampered_state"
            | "test_input_required_result_capabilities"
    )
}

fn fixture_tool(name: &str, description: &str) -> Value {
    json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":{},"additionalProperties":false}})
}

fn mcp_tool_definitions() -> Vec<Value> {
    let tools = tool_definitions();
    if !conformance_fixtures_enabled() {
        return tools;
    }
    let mut fixtures = vec![
        fixture_tool("test_simple_text", "Tests simple text content response"),
        fixture_tool("test_image_content", "Tests image content response"),
        fixture_tool("test_audio_content", "Tests audio content response"),
        fixture_tool(
            "test_embedded_resource",
            "Tests embedded resource content response",
        ),
        fixture_tool(
            "test_multiple_content_types",
            "Tests mixed content response",
        ),
        fixture_tool("test_error_handling", "Tests tool error result"),
        fixture_tool("test_tool_with_progress", "Tests request-scoped progress"),
        fixture_tool(
            "test_missing_capability",
            "Requires the sampling client capability",
        ),
        fixture_tool(
            "test_streaming_elicitation",
            "Tests response stream framing",
        ),
        fixture_tool("test_logging_tool", "Tests request-scoped logging"),
    ];
    for name in [
        "test_input_required_result_elicitation",
        "test_input_required_result_sampling",
        "test_input_required_result_list_roots",
        "test_input_required_result_request_state",
        "test_input_required_result_multiple_inputs",
        "test_input_required_result_multi_round",
        "test_input_required_result_tampered_state",
        "test_input_required_result_capabilities",
    ] {
        fixtures.push(fixture_tool(name, "Tests stateless input-required results"));
    }
    fixtures.push(json!({
        "name":"test_headers",
        "description":"Tests SEP-2243 custom parameter headers",
        "inputSchema":{"type":"object","properties":{"value":{"type":"string","x-mcp-header":"Value"}},"required":["value"],"additionalProperties":false}
    }));
    fixtures.push(json!({
        "name":"json_schema_2020_12_tool",
        "description":"Tool with JSON Schema 2020-12 features",
        "inputSchema":{
            "$schema":"https://json-schema.org/draft/2020-12/schema","type":"object",
            "$defs":{"address":{"$anchor":"addressDef","type":"object","properties":{"street":{"type":"string"},"city":{"type":"string"}}}},
            "properties":{"name":{"type":"string"},"address":{"$ref":"#/$defs/address"},"contactMethod":{"type":"string","enum":["phone","email"]},"phone":{"type":"string"},"email":{"type":"string"}},
            "allOf":[{"anyOf":[{"required":["phone"]},{"required":["email"]}]}],
            "if":{"properties":{"contactMethod":{"const":"phone"}},"required":["contactMethod"]},
            "then":{"required":["phone"]},"else":{"required":["email"]},"additionalProperties":false
        }
    }));
    // The standard-header scenario invokes the first listed tool with no
    // arguments, so keep a harmless fixture first in conformance mode.
    fixtures.extend(tools);
    fixtures
}

struct ConformanceRpcError {
    status: StatusCode,
    code: i64,
    message: &'static str,
    data: Option<Value>,
}

fn conformance_complete(content: Vec<Value>) -> Value {
    json!({"resultType":"complete","content":content,"isError":false,"ttlMs":0,"cacheScope":"private","_meta":result_meta()})
}

fn input_required(requests: Value, state: Option<String>) -> Value {
    let mut value =
        json!({"resultType":"input_required","inputRequests":requests,"_meta":result_meta()});
    if let Some(state) = state {
        value["requestState"] = Value::String(state);
    }
    value
}

fn elicitation_request(message: &str, property: &str, property_type: &str) -> Value {
    json!({"method":"elicitation/create","params":{"message":message,"requestedSchema":{"type":"object","properties":{property:{"type":property_type}},"required":[property]}}})
}

fn signed_request_state(state: &AppState, payload: Value) -> String {
    let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap_or_default());
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(state.config.jwt_private_key_pem.as_bytes())
        .expect("HMAC accepts arbitrary keys");
    mac.update(encoded.as_bytes());
    format!(
        "{encoded}.{}",
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    )
}

fn verify_request_state(state: &AppState, signed: &str) -> Option<Value> {
    let (encoded, signature) = signed.split_once('.')?;
    let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
    let mut mac =
        Hmac::<sha2::Sha256>::new_from_slice(state.config.jwt_private_key_pem.as_bytes()).ok()?;
    mac.update(encoded.as_bytes());
    mac.verify_slice(&signature).ok()?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()
}

fn conformance_tool_result(
    state: &AppState,
    name: &str,
    params: &Map<String, Value>,
    headers: &HeaderMap,
) -> Result<Option<Value>, ConformanceRpcError> {
    let responses = params.get("inputResponses").and_then(Value::as_object);
    let request_state = params.get("requestState").and_then(Value::as_str);
    let text = |value: &str| conformance_complete(vec![json!({"type":"text","text":value})]);
    let result = match name {
        "test_simple_text" => text("This is a simple text response for testing."),
        "test_image_content" => conformance_complete(vec![
            json!({"type":"image","data":TEST_PNG_BASE64,"mimeType":"image/png"}),
        ]),
        "test_audio_content" => conformance_complete(vec![
            json!({"type":"audio","data":TEST_WAV_BASE64,"mimeType":"audio/wav"}),
        ]),
        "test_embedded_resource" => conformance_complete(vec![
            json!({"type":"resource","resource":{"uri":"test://embedded-resource","mimeType":"text/plain","text":"This is an embedded resource content."}}),
        ]),
        "test_multiple_content_types" => conformance_complete(vec![
            json!({"type":"text","text":"Multiple content types test:"}),
            json!({"type":"image","data":TEST_PNG_BASE64,"mimeType":"image/png"}),
            json!({"type":"resource","resource":{"uri":"test://mixed-content-resource","mimeType":"application/json","text":"{\"test\":\"data\",\"value\":123}"}}),
        ]),
        "test_error_handling" => {
            json!({"resultType":"complete","content":[{"type":"text","text":"Intentional test error"}],"isError":true,"_meta":result_meta()})
        }
        "test_tool_with_progress"
        | "test_streaming_elicitation"
        | "test_logging_tool"
        | "json_schema_2020_12_tool" => text("Success"),
        "test_headers" => {
            let body = params
                .get("arguments")
                .and_then(Value::as_object)
                .and_then(|a| a.get("value"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw = headers
                .get("mcp-param-value")
                .and_then(|h| h.to_str().ok())
                .ok_or(ConformanceRpcError {
                    status: StatusCode::BAD_REQUEST,
                    code: -32020,
                    message: "Mcp-Param-Value is required",
                    data: None,
                })?;
            let decoded = decode_mcp_param(raw).ok_or(ConformanceRpcError {
                status: StatusCode::BAD_REQUEST,
                code: -32020,
                message: "invalid Mcp-Param Base64 value",
                data: None,
            })?;
            if decoded != body {
                return Err(ConformanceRpcError {
                    status: StatusCode::BAD_REQUEST,
                    code: -32020,
                    message: "Mcp-Param-Value does not match arguments.value",
                    data: None,
                });
            }
            text("Headers validated")
        }
        "test_missing_capability" => {
            let caps = params
                .get("_meta")
                .and_then(Value::as_object)
                .and_then(|m| m.get("io.modelcontextprotocol/clientCapabilities"))
                .and_then(Value::as_object);
            if !caps.is_some_and(|caps| caps.contains_key("sampling")) {
                return Err(ConformanceRpcError {
                    status: StatusCode::BAD_REQUEST,
                    code: -32021,
                    message: "MissingRequiredClientCapabilityError",
                    data: Some(json!({"requiredCapabilities":{"sampling":{}}})),
                });
            }
            text("Success")
        }
        "test_input_required_result_elicitation" => {
            if responses.is_some_and(|r| r.contains_key("user_name")) {
                text("Hello, Alice!")
            } else {
                input_required(
                    json!({"user_name":elicitation_request("What is your name?","name","string")}),
                    None,
                )
            }
        }
        "test_input_required_result_sampling" => {
            if responses.is_some_and(|r| r.contains_key("capital_question")) {
                text("Sampling result received")
            } else {
                input_required(
                    json!({"capital_question":{"method":"sampling/createMessage","params":{"messages":[{"role":"user","content":{"type":"text","text":"What is the capital of France?"}}],"maxTokens":100}}}),
                    None,
                )
            }
        }
        "test_input_required_result_list_roots" => {
            if responses.is_some_and(|r| r.contains_key("client_roots")) {
                text("Roots received")
            } else {
                input_required(
                    json!({"client_roots":{"method":"roots/list","params":{}}}),
                    None,
                )
            }
        }
        "test_input_required_result_request_state" => {
            if let (Some(signed), Some(r)) = (request_state, responses) {
                if verify_request_state(state, signed).is_some() && r.contains_key("confirm") {
                    text("state-ok: requestState validated")
                } else {
                    return Err(ConformanceRpcError {
                        status: StatusCode::BAD_REQUEST,
                        code: -32602,
                        message: "requestState integrity check failed",
                        data: None,
                    });
                }
            } else {
                input_required(
                    json!({"confirm":elicitation_request("Please confirm","ok","boolean")}),
                    Some(signed_request_state(state, json!({"kind":"request-state"}))),
                )
            }
        }
        "test_input_required_result_multiple_inputs" => {
            if request_state
                .and_then(|s| verify_request_state(state, s))
                .is_some()
                && responses.is_some_and(|r| {
                    r.contains_key("user_name")
                        && r.contains_key("greeting")
                        && r.contains_key("client_roots")
                })
            {
                text("All inputs received")
            } else {
                input_required(
                    json!({"user_name":elicitation_request("What is your name?","name","string"),"greeting":{"method":"sampling/createMessage","params":{"messages":[{"role":"user","content":{"type":"text","text":"Generate a greeting"}}],"maxTokens":50}},"client_roots":{"method":"roots/list","params":{}}}),
                    Some(signed_request_state(
                        state,
                        json!({"kind":"multiple-inputs"}),
                    )),
                )
            }
        }
        "test_input_required_result_multi_round" => {
            match request_state
                .and_then(|s| verify_request_state(state, s))
                .and_then(|v| v.get("round").and_then(Value::as_u64))
            {
                None => input_required(
                    json!({"step1":elicitation_request("Step 1: What is your name?","name","string")}),
                    Some(signed_request_state(state, json!({"round":1}))),
                ),
                Some(1) if responses.is_some_and(|r| r.contains_key("step1")) => input_required(
                    json!({"step2":elicitation_request("Step 2: What is your favorite color?","color","string")}),
                    Some(signed_request_state(state, json!({"round":2}))),
                ),
                Some(2) if responses.is_some_and(|r| r.contains_key("step2")) => {
                    text("Multi-round complete")
                }
                _ => {
                    return Err(ConformanceRpcError {
                        status: StatusCode::BAD_REQUEST,
                        code: -32602,
                        message: "invalid requestState",
                        data: None,
                    })
                }
            }
        }
        "test_input_required_result_tampered_state" => {
            if let Some(signed) = request_state {
                if verify_request_state(state, signed).is_none() {
                    return Err(ConformanceRpcError {
                        status: StatusCode::BAD_REQUEST,
                        code: -32602,
                        message: "requestState integrity check failed",
                        data: None,
                    });
                }
                text("integrity-ok: state verified")
            } else {
                input_required(
                    json!({"confirm":elicitation_request("Please confirm","ok","boolean")}),
                    Some(signed_request_state(state, json!({"kind":"tamper-test"}))),
                )
            }
        }
        "test_input_required_result_capabilities" => {
            if responses.is_some_and(|r| !r.is_empty()) {
                text("capabilities-ok")
            } else {
                let caps = params
                    .get("_meta")
                    .and_then(Value::as_object)
                    .and_then(|m| m.get("io.modelcontextprotocol/clientCapabilities"))
                    .and_then(Value::as_object);
                let mut requests = Map::new();
                if caps.is_some_and(|c| c.contains_key("elicitation")) {
                    requests.insert(
                        "elicit_input".into(),
                        elicitation_request("Elicitation input", "value", "string"),
                    );
                }
                if caps.is_some_and(|c| c.contains_key("sampling")) {
                    requests.insert("sample_input".into(),json!({"method":"sampling/createMessage","params":{"messages":[{"role":"user","content":{"type":"text","text":"Sample request"}}],"maxTokens":50}}));
                }
                input_required(
                    Value::Object(requests),
                    Some(signed_request_state(
                        state,
                        json!({"kind":"capabilities-test"}),
                    )),
                )
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

fn decode_mcp_param(raw: &str) -> Option<String> {
    if let Some(encoded) = raw
        .strip_prefix("=?base64?")
        .and_then(|v| v.strip_suffix("?="))
    {
        if encoded.len() % 4 != 0
            || !encoded
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        {
            return None;
        }
        String::from_utf8(STANDARD.decode(encoded).ok()?).ok()
    } else {
        Some(raw.to_string())
    }
}

fn prompt_definitions() -> Vec<Value> {
    let mut prompts = vec![
        json!({
            "name": "channel_brief",
            "title": "Channel brief",
            "description": "Prepare a concise brief from a Cheers channel's current messages and context.",
            "arguments": [{
                "name": "channel_id",
                "description": "Cheers channel UUID",
                "required": true
            }]
        }),
        json!({
            "name": "review_artifact",
            "title": "Review channel artifact",
            "description": "Review a document or delivered file using its unified artifact resource content.",
            "arguments": [
                {"name": "channel_id", "description": "Cheers channel UUID", "required": true},
                {"name": "artifact_id", "description": "Artifact UUID", "required": true}
            ]
        }),
    ];
    if conformance_fixtures_enabled() {
        prompts.extend([
            json!({"name":"test_simple_prompt","description":"A simple prompt with no arguments"}),
            json!({
                "name":"test_prompt_with_arguments",
                "description":"A prompt with arguments",
                "arguments":[
                    {"name":"arg1","description":"First argument","required":true},
                    {"name":"arg2","description":"Second argument","required":false}
                ]
            }),
            json!({"name":"test_prompt_with_embedded_resource","description":"A prompt with an embedded resource","arguments":[{"name":"resourceUri","required":true}]}),
            json!({"name":"test_prompt_with_image","description":"A prompt with image content"}),
            json!({"name":"test_input_required_result_prompt","description":"A prompt requiring ephemeral client input"}),
        ]);
    }
    prompts.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    prompts
}

async fn get_prompt(
    state: &AppState,
    identity: &McpIdentity,
    params: &Map<String, Value>,
) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "name is required".to_string())?;
    let args = match params.get("arguments") {
        None => Map::new(),
        Some(Value::Object(value)) if value.values().all(Value::is_string) => value.clone(),
        _ => return Err("arguments must be an object of strings".into()),
    };
    let text_message = |text: String| {
        json!({
            "resultType":"complete",
            "messages":[{"role":"user","content":{"type":"text","text":text}}],
            "_meta":result_meta()
        })
    };
    match name {
        "test_simple_prompt" if conformance_fixtures_enabled() => Ok(text_message(
            "This is a simple prompt without arguments.".into(),
        )),
        "test_prompt_with_arguments" if conformance_fixtures_enabled() => {
            let arg1 = required_string(&args, "arg1")?;
            let arg2 = args.get("arg2").and_then(Value::as_str).unwrap_or("");
            Ok(text_message(format!("Arguments: arg1={arg1}, arg2={arg2}")))
        }
        "test_prompt_with_embedded_resource" if conformance_fixtures_enabled() => {
            let uri = required_string(&args, "resourceUri")?;
            Ok(json!({"resultType":"complete","messages":[
                {"role":"user","content":{"type":"resource","resource":{"uri":uri,"mimeType":"text/plain","text":"Embedded resource content for testing."}}},
                {"role":"user","content":{"type":"text","text":"Please process the embedded resource above."}}
            ],"_meta":result_meta()}))
        }
        "test_prompt_with_image" if conformance_fixtures_enabled() => Ok(json!({
            "resultType":"complete","messages":[
                {"role":"user","content":{"type":"image","data":TEST_PNG_BASE64,"mimeType":"image/png"}},
                {"role":"user","content":{"type":"text","text":"Please analyze the image above."}}
            ],"_meta":result_meta()
        })),
        "test_input_required_result_prompt" if conformance_fixtures_enabled() => {
            if params
                .get("inputResponses")
                .and_then(Value::as_object)
                .is_some_and(|r| r.contains_key("user_context"))
            {
                Ok(text_message("Prompt with supplied context".into()))
            } else {
                Ok(input_required(
                    json!({"user_context":elicitation_request("What context should the prompt use?","context","string")}),
                    None,
                ))
            }
        }
        "channel_brief" => {
            let channel_id = required_uuid_string(&args, "channel_id")?;
            // Authorize now, rather than returning a prompt that points at a
            // channel the Bot cannot read.
            read_resource(
                state,
                identity,
                &format!("cheers://channel/{channel_id}/info"),
            )
            .await
            .map_err(|_| "channel is unavailable".to_string())?;
            Ok(text_message(format!(
                "Prepare a concise brief using cheers://channel/{channel_id}/context and cheers://channel/{channel_id}/messages?limit=100. Distinguish facts, open decisions, risks, and next actions."
            )))
        }
        "review_artifact" | "review_attachment" => {
            let channel_id = required_uuid_string(&args, "channel_id")?;
            // Old prompt calls remain valid; new discovery uses stable artifact IDs.
            let uri = if name == "review_artifact" {
                let artifact_id = required_uuid_string(&args, "artifact_id")?;
                format!("cheers://channel/{channel_id}/artifacts/{artifact_id}?as_base64=true")
            } else {
                let file_id = required_uuid_string(&args, "file_id")?;
                format!("cheers://channel/{channel_id}/files/{file_id}?as_base64=true")
            };
            let resource = read_resource(state, identity, &uri)
                .await
                .map_err(|_| "artifact is unavailable".to_string())?;
            let content = resource_prompt_content(resource);
            Ok(json!({
                "resultType":"complete",
                "description":"Review the channel artifact.",
                "messages":[
                    {"role":"user","content":{"type":"text","text":"Review this artifact. Summarize it, identify risks, and propose concrete next actions."}},
                    {"role":"user","content":content}
                ],
                "_meta":result_meta()
            }))
        }
        _ => Err("unknown prompt".into()),
    }
}

/// Suggests argument values. Suggestions are bounded by the token, not only by the
/// bot: a channel-narrowed token is offered only its own channel, so completion
/// cannot disclose channels the token could never act on. Requests past the
/// per-host rate limit get an empty suggestion list, which clients already handle.
async fn complete_argument(
    state: &AppState,
    identity: &McpIdentity,
    params: &Map<String, Value>,
) -> Result<Value, String> {
    const MAX_VALUES: usize = 100;
    let argument = params
        .get("argument")
        .and_then(Value::as_object)
        .ok_or_else(|| "argument is required".to_string())?;
    let name = argument
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "argument.name is required".to_string())?;
    let prefix = argument
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| "argument.value is required".to_string())?;
    let mut values = Vec::new();
    let limited =
        !crate::infra::ratelimit::mcp_completion_limiter().try_hit(&identity.host_id.to_string());
    if limited {
        tracing::debug!(host_id = %identity.host_id, "MCP completion rate limited");
    } else if name == "channel_id" {
        // One row past the cap tells whether more matches exist.
        let rows = sqlx::query_scalar!(
            "SELECT channel_id FROM channel_memberships
             WHERE member_type = 'bot' AND member_id = $1
               AND starts_with(channel_id, $2)
               AND ($3::TEXT IS NULL OR channel_id = $3)
             ORDER BY channel_id LIMIT $4",
            identity.bot_id.to_string(),
            prefix,
            identity.channel_scope.map(|channel| channel.to_string()),
            (MAX_VALUES + 1) as i64,
        )
        .fetch_all(&state.db)
        .await
        .map_err(|_| "completion is unavailable".to_string())?;
        values.extend(rows);
    } else if conformance_fixtures_enabled() {
        values.extend(
            ["apple", "apricot", "banana"]
                .into_iter()
                .map(str::to_string),
        );
    }
    values.retain(|value| value.starts_with(prefix));
    values.sort();
    values.dedup();
    let has_more = values.len() > MAX_VALUES;
    values.truncate(MAX_VALUES);
    let count = values.len();
    let mut completion = json!({"values": values, "hasMore": has_more});
    if !has_more {
        completion["total"] = json!(count);
    }
    Ok(json!({
        "resultType":"complete",
        "completion":completion,
        "_meta":result_meta()
    }))
}

fn required_string<'a>(args: &'a Map<String, Value>, name: &str) -> Result<&'a str, String> {
    args.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("argument {name} is required"))
}

fn required_uuid_string(args: &Map<String, Value>, name: &str) -> Result<String, String> {
    let value = required_string(args, name)?;
    Uuid::parse_str(value).map_err(|_| format!("argument {name} must be a UUID"))?;
    Ok(value.to_string())
}

fn resource_prompt_content(resource: Value) -> Value {
    if let (Some(blob), Some(mime)) = (
        resource.get("blob").and_then(Value::as_str),
        resource.get("mimeType").and_then(Value::as_str),
    ) {
        if mime.starts_with("image/") {
            return json!({"type":"image","data":blob,"mimeType":mime});
        }
        if mime.starts_with("audio/") {
            return json!({"type":"audio","data":blob,"mimeType":mime});
        }
    }
    json!({"type":"resource","resource":resource})
}

fn tool_content(data: &Value) -> Vec<Value> {
    if data.get("data_b64").and_then(Value::as_str).is_some() {
        let resource = resource_content("cheers://tool-result", data);
        return vec![resource_prompt_content(resource)];
    }
    vec![json!({
        "type":"text",
        "text":serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string())
    })]
}

fn progress_sse_response(progress_token: &Value, final_response: Value) -> Response {
    let progress = |value: u8, message: &str| {
        json!({
            "jsonrpc":"2.0",
            "method":"notifications/progress",
            "params":{"progressToken":progress_token,"progress":value,"total":100,"message":message}
        })
    };
    let body = [
        progress(0, "Request accepted"),
        progress(50, "Request in progress"),
        progress(100, "Request completed"),
        final_response,
    ]
    .into_iter()
    .map(|message| format!("data: {}\n\n", message))
    .collect::<String>();
    let mut response = Response::new(Body::from(body));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

enum AuthMcpError {
    Unauthorized,
    Internal,
}

struct McpIdentity {
    bot_id: Uuid,
    host_id: Uuid,
    scopes: HashSet<String>,
    /// Channel this token was narrowed to at mint time, when it named one.
    channel_scope: Option<Uuid>,
    /// Minted by `client_credentials`, so it cannot answer a step-up challenge.
    client_credentials: bool,
    /// The token's `iat`: its generation, for the `direct` delivery check.
    issued_at: u64,
    /// Task execution the token is bound to, re-checked on every request.
    task: Option<String>,
    /// The human this task acts for; channel checks narrow to bot ∩ them.
    on_behalf_of: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum McpConnectionEvidence {
    TokenIssued,
    AuthenticatedRequest,
    RefreshFailed,
}

/// Maps server-side evidence to a host state.
fn mcp_state_for_evidence(evidence: McpConnectionEvidence) -> &'static str {
    match evidence {
        McpConnectionEvidence::TokenIssued => "authorizing",
        McpConnectionEvidence::AuthenticatedRequest => "connected",
        McpConnectionEvidence::RefreshFailed => "refresh_failed",
    }
}

fn parse_requested_scopes(raw: &str) -> Option<Vec<&str>> {
    let mut scopes = Vec::new();
    let mut seen = HashSet::new();
    for scope in raw.split_ascii_whitespace() {
        if !ALL_OAUTH_SCOPES.contains(&scope) || !seen.insert(scope) {
            return None;
        }
        scopes.push(scope);
    }
    if scopes.is_empty() {
        None
    } else {
        scopes.sort_unstable();
        Some(scopes)
    }
}

impl McpIdentity {
    fn principal(&self, bot_id: Uuid) -> Principal {
        Principal::bot_for(bot_id, self.on_behalf_of)
            .for_task(self.task.as_deref().and_then(|task| task.parse().ok()))
    }
}

async fn authenticate_mcp(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<McpIdentity, AuthMcpError> {
    let token = bearer_token(headers).ok_or(AuthMcpError::Unauthorized)?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.validate_exp = true;
    validation.validate_nbf = true;
    let issuer = state.config.mcp_authorization_issuer();
    validation.set_issuer(&[issuer]);
    let audience = state.config.mcp_resource_url();
    validation.set_audience(&[audience]);
    let claims = match decode::<McpAccessClaims>(token, &state.config.jwt.decoding, &validation) {
        Ok(token_data) => token_data.claims,
        Err(err) => {
            tracing::warn!(error = %err, "MCP access-token JWT verification failed");
            return Err(AuthMcpError::Unauthorized);
        }
    };
    let Some(scopes) = parse_requested_scopes(&claims.scope) else {
        return Err(AuthMcpError::Unauthorized);
    };
    if claims.token_use != MCP_TOKEN_USE {
        return Err(AuthMcpError::Unauthorized);
    }
    let bot_id = Uuid::parse_str(&claims.sub).map_err(|_| AuthMcpError::Unauthorized)?;
    let host_id = Uuid::parse_str(&claims.host_id).map_err(|_| AuthMcpError::Unauthorized)?;
    // Unlike `chan`, a malformed `obo` rejects the token: dropping it would
    // widen the token back to the bot's own role.
    let on_behalf_of = match claims.obo.as_deref() {
        None => None,
        Some(value) => Some(Uuid::parse_str(value).map_err(|_| AuthMcpError::Unauthorized)?),
    };
    let row = sqlx::query!(
        "SELECT b.is_disabled
         FROM connector_hosts i
         JOIN bot_accounts b ON b.bot_id = i.bot_id
         WHERE i.host_id = $1 AND i.bot_id = $2
           AND i.credential_hash = $3 AND i.status = 'active'
           AND i.revoked_at IS NULL",
        host_id.to_string(),
        bot_id.to_string(),
        &claims.credential_hash,
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "MCP access-token revocation lookup failed");
        AuthMcpError::Internal
    })?;
    match row {
        Some(row) if !row.is_disabled => Ok(McpIdentity {
            bot_id,
            host_id,
            scopes: scopes.into_iter().map(str::to_string).collect(),
            // An unparseable `chan` is treated as absent rather than rejected:
            // the claim only ever narrows, so a malformed one can cost the
            // token its narrowing but must not be able to widen it.
            channel_scope: claims
                .chan
                .as_deref()
                .and_then(|value| Uuid::parse_str(value).ok()),
            client_credentials: claims.gty.as_deref() == Some(GRANT_CLIENT_CREDENTIALS),
            issued_at: claims.iat,
            task: claims.task,
            on_behalf_of,
        }),
        _ => Err(AuthMcpError::Unauthorized),
    }
}

struct MetadataError {
    code: i64,
    message: &'static str,
    data: Option<Value>,
}

/// The protocol era of one request. A dual-era server decides per request
/// (2026-07-28 versioning): per-request `_meta` is modern, `initialize` opens the
/// initialization-based lifecycle, and later legacy requests carry a legacy
/// `MCP-Protocol-Version` header. Anything else is validated as 2026-07-28.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProtocolEra {
    Modern,
    Legacy,
}

fn request_era(headers: &HeaderMap, method: Option<&str>, params: Option<&Value>) -> ProtocolEra {
    let declares_modern_version = params
        .and_then(|params| params.get("_meta"))
        .and_then(|meta| meta.get("io.modelcontextprotocol/protocolVersion"))
        .is_some();
    if declares_modern_version {
        return ProtocolEra::Modern;
    }
    if method == Some("initialize") {
        return ProtocolEra::Legacy;
    }
    match header_string(headers, MCP_PROTOCOL_VERSION_HEADER) {
        Some(version) if MCP_LEGACY_PROTOCOL_VERSIONS.contains(&version) => ProtocolEra::Legacy,
        _ => ProtocolEra::Modern,
    }
}

/// Answers an initialization-based `initialize` without opening a session. A supported
/// requested version is echoed; otherwise the newest legacy version is offered and,
/// per the legacy negotiation rules, a client that cannot speak it disconnects.
fn legacy_initialize_result(params: &Map<String, Value>) -> Result<Value, &'static str> {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .ok_or("protocolVersion is required")?;
    let negotiated = MCP_LEGACY_PROTOCOL_VERSIONS
        .into_iter()
        .find(|version| *version == requested)
        .unwrap_or(MCP_LEGACY_PROTOCOL_VERSIONS[0]);
    Ok(json!({
        "protocolVersion": negotiated,
        "capabilities": server_capabilities(),
        "serverInfo": server_info(),
        "instructions": MCP_INSTRUCTIONS
    }))
}

/// Initialization-based revisions predate the 2026-07-28 result envelope: drop its
/// fields, and keep `structuredContent` only in the object form those revisions allow
/// (the text content block still carries the full JSON).
fn legacy_result(mut result: Value) -> Value {
    let Some(object) = result.as_object_mut() else {
        return result;
    };
    for key in ["resultType", "ttlMs", "cacheScope"] {
        object.remove(key);
    }
    let meta_is_empty = match object.get_mut("_meta") {
        Some(Value::Object(meta)) => {
            meta.remove("io.modelcontextprotocol/serverInfo");
            meta.is_empty()
        }
        _ => false,
    };
    if meta_is_empty {
        object.remove("_meta");
    }
    if object
        .get("structuredContent")
        .is_some_and(|content| !content.is_object())
    {
        object.remove("structuredContent");
    }
    result
}

/// Checks the `Mcp-Method`/`Mcp-Name` headers that mirror body fields. 2026-07-28
/// requires them; initialization-based clients never send them, but any that are sent
/// must still agree with the body so header-routing intermediaries cannot be misled.
fn validate_mirrored_headers(
    headers: &HeaderMap,
    method: &str,
    params: &Map<String, Value>,
    required: bool,
) -> Result<(), MetadataError> {
    match header_string(headers, MCP_METHOD_HEADER) {
        Some(header_method) if header_method != method => {
            return Err(MetadataError {
                code: -32020,
                message: "Mcp-Method header does not match the request method",
                data: None,
            })
        }
        None if required => {
            return Err(MetadataError {
                code: -32020,
                message: "Mcp-Method header is required",
                data: None,
            })
        }
        _ => {}
    }
    let expected_name = match method {
        "resources/read" => params.get("uri").and_then(Value::as_str),
        "tools/call" | "prompts/get" => params.get("name").and_then(Value::as_str),
        _ => None,
    };
    // Names and URIs that are not header-safe ASCII arrive in the Base64 sentinel
    // form, which must be decoded before comparison; an undecodable value is
    // malformed and counts as a mismatch.
    let header_name = header_string(headers, MCP_NAME_HEADER).map(decode_mcp_param);
    match (expected_name, header_name) {
        (Some(expected), Some(Some(actual))) if expected == actual => Ok(()),
        (Some(_), None) if !required => Ok(()),
        (Some(_), _) => Err(MetadataError {
            code: -32020,
            message: "Mcp-Name header is missing or does not match the requested name",
            data: None,
        }),
        (None, Some(_)) => Err(MetadataError {
            code: -32020,
            message: "Mcp-Name is not valid for this method",
            data: None,
        }),
        (None, None) => Ok(()),
    }
}

fn validate_request_metadata(
    headers: &HeaderMap,
    method: &str,
    params: &Map<String, Value>,
) -> Result<(), MetadataError> {
    let header_version =
        header_string(headers, MCP_PROTOCOL_VERSION_HEADER).ok_or(MetadataError {
            code: -32020,
            message: "MCP-Protocol-Version header is required",
            data: None,
        })?;
    validate_mirrored_headers(headers, method, params, true)?;
    let meta = params
        .get("_meta")
        .and_then(Value::as_object)
        .ok_or(MetadataError {
            code: -32602,
            message: "params._meta is required",
            data: None,
        })?;
    let body_version = meta
        .get("io.modelcontextprotocol/protocolVersion")
        .and_then(Value::as_str)
        .ok_or(MetadataError {
            code: -32602,
            message: "request protocolVersion metadata is required",
            data: None,
        })?;
    if header_version != body_version {
        return Err(MetadataError {
            code: -32020,
            message: "protocol version header does not match request metadata",
            data: None,
        });
    }
    if body_version != MCP_PROTOCOL_VERSION {
        return Err(MetadataError {
            code: -32022,
            message: "Unsupported protocol version",
            data: Some(json!({
                "supported": [MCP_PROTOCOL_VERSION],
                "requested": body_version
            })),
        });
    }
    if !matches!(
        meta.get("io.modelcontextprotocol/clientCapabilities"),
        Some(Value::Object(_))
    ) {
        return Err(MetadataError {
            code: -32602,
            message: "clientCapabilities metadata is required",
            data: None,
        });
    }
    if let Some(client_info) = meta.get("io.modelcontextprotocol/clientInfo") {
        let valid = client_info
            .as_object()
            .map(|info| {
                info.get("name").and_then(Value::as_str).is_some()
                    && info.get("version").and_then(Value::as_str).is_some()
            })
            .unwrap_or(false);
        if !valid {
            return Err(MetadataError {
                code: -32602,
                message: "clientInfo metadata is malformed",
                data: None,
            });
        }
    }
    Ok(())
}

enum ResourceReadError {
    Invalid(String),
    NotFound(String),
    Unavailable,
    Internal,
}

enum ToolCallFailure {
    Invalid(String),
    Domain { code: String, message: String },
}

/// Tracing target every channel-scope event carries, so a deployment can
/// aggregate the baseline (`verdict` counts) without filtering on message text.
const MCP_SCOPE_AUDIT: &str = "cheers::mcp::channel_scope";

/// Where an MCP call landed relative to the channel its token was minted for.
///
/// A bot's MCP token authorizes the bot *account*, and the channel it acts on
/// comes from a model-supplied `channel_id` argument, re-checked against channel
/// membership. The token's `chan` claim is what ties a call to the turn that
/// provoked it: it can only ever narrow, so a mismatch means "refuse", never
/// "this call is someone else".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelScopeVerdict {
    /// The call names the channel its token was minted for.
    InScope,
    /// The token names a channel and the call names a different one.
    OutOfScope,
    /// The token carries no channel — a connector that predates narrowing.
    Unnarrowed,
    /// The call carries no channel at all (`dm.open`, `bot.status.write`).
    Channelless,
}

impl ChannelScopeVerdict {
    fn as_str(self) -> &'static str {
        match self {
            Self::InScope => "in_scope",
            Self::OutOfScope => "out_of_scope",
            Self::Unnarrowed => "unnarrowed",
            Self::Channelless => "channelless",
        }
    }

    /// Whether this verdict is a refusal.
    ///
    /// `Channelless` is never refused here: a resource that takes no channel
    /// cannot leave one, and refusing it would break `dm.open` for every bot.
    /// `bot.status.write` has its own rule ([`enforce_status_channel`]).
    fn is_refused(self) -> bool {
        matches!(self, Self::OutOfScope | Self::Unnarrowed)
    }
}

/// Classify one call against its token's channel. Pure so the decision table is
/// testable without a token, a registry or a database.
fn classify_channel_scope(
    token_channel: Option<Uuid>,
    call_channel: Option<Uuid>,
) -> ChannelScopeVerdict {
    let Some(call_channel) = call_channel else {
        return ChannelScopeVerdict::Channelless;
    };
    match token_channel {
        None => ChannelScopeVerdict::Unnarrowed,
        Some(token_channel) if token_channel == call_channel => ChannelScopeVerdict::InScope,
        Some(_) => ChannelScopeVerdict::OutOfScope,
    }
}

/// Hold an MCP call to the channel its token names, and record what happened.
///
/// Returns the refusal when the call must not proceed.
///
/// This narrowing never *grants*: the bot's channel role is still checked for
/// every operation downstream. A token whose channel is wrong therefore costs
/// its holder access, and can never buy any.
fn enforce_channel_scope(
    identity: &McpIdentity,
    resource: &str,
    params: &Map<String, Value>,
) -> Option<ToolCallFailure> {
    let call_channel = params
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok());
    let verdict = classify_channel_scope(identity.channel_scope, call_channel);
    let refused = verdict.is_refused();

    if refused || verdict == ChannelScopeVerdict::OutOfScope {
        tracing::warn!(
            target: MCP_SCOPE_AUDIT,
            verdict = verdict.as_str(),
            refused,
            bot_id = %identity.bot_id,
            resource,
            call_channel = ?call_channel,
            token_channel = ?identity.channel_scope,
            "MCP call left the channel its token was minted for"
        );
    } else {
        tracing::info!(
            target: MCP_SCOPE_AUDIT,
            verdict = verdict.as_str(),
            refused,
            bot_id = %identity.bot_id,
            resource,
            call_channel = ?call_channel,
            token_channel = ?identity.channel_scope,
        );
    }

    refused.then(|| match verdict {
        ChannelScopeVerdict::Unnarrowed => ToolCallFailure::Domain {
            code: "CHANNEL_SCOPE_REQUIRED".to_string(),
            message: "this gateway requires a channel-scoped MCP token".to_string(),
        },
        _ => ToolCallFailure::Domain {
            code: "OUT_OF_CHANNEL".to_string(),
            message: "this token is scoped to a different channel".to_string(),
        },
    })
}

/// The approval a destructive call needs, or `None` when it needs none: only
/// on a human's task (a token with `task` and `obo`) do destructive resources
/// ask that human first (`domain::mcp_approval`).
fn approval_binding<'a>(
    identity: &'a McpIdentity,
    resource: &'a str,
    params: &Map<String, Value>,
) -> Result<Option<crate::domain::mcp_approval::Binding<'a>>, ToolCallFailure> {
    let destructive =
        cheers_mcp_server::registry::by_resource(resource).is_some_and(|spec| spec.destructive);
    let (true, Some(task), Some(approver)) =
        (destructive, identity.task.as_deref(), identity.on_behalf_of)
    else {
        return Ok(None);
    };
    let channel_id = params
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| ToolCallFailure::Invalid("channel_id is required".into()))?;
    Ok(Some(crate::domain::mcp_approval::Binding {
        bot_id: identity.bot_id,
        channel_id,
        task,
        approver,
        resource,
        args_hash: crate::domain::mcp_approval::args_hash(params),
    }))
}

fn approval_refusal(tool: &str, refusal: crate::domain::mcp_approval::Refusal) -> ToolCallFailure {
    use crate::domain::mcp_approval::Refusal;
    let message = match refusal {
        Refusal::Missing => format!(
            "{tool} on this task needs the person's approval. Call request_approval with tool \"{tool}\" and these exact arguments as arguments_json, then call {tool} again with the returned approval_id."
        ),
        Refusal::NotApproved => {
            "that approval was not granted; do not retry unless the person asks again".to_string()
        }
        Refusal::Mismatch => format!(
            "that approval_id is not for this exact {tool} call on this task; request a new approval for these arguments"
        ),
        Refusal::Used => {
            "that approval was already used; each approval allows one call".to_string()
        }
    };
    ToolCallFailure::Domain {
        code: "APPROVAL_REQUIRED".to_string(),
        message,
    }
}

/// `request_approval`: posts the approval card for one destructive call and
/// waits for the person whose task this is.
async fn request_approval(
    state: &AppState,
    identity: &McpIdentity,
    params: &Map<String, Value>,
) -> Result<Value, ToolCallFailure> {
    let text = |name: &str| params.get(name).and_then(Value::as_str);
    let tool = text("tool").unwrap_or_default();
    let arguments: Map<String, Value> = text("arguments_json")
        .and_then(|raw| serde_json::from_str(raw).ok())
        .ok_or_else(|| ToolCallFailure::Invalid("arguments_json must be a JSON object".into()))?;
    let call = build_tool_resource_call(tool, &arguments)
        .map_err(|error| ToolCallFailure::Invalid(error.message))?;
    if call.params.get("channel_id") != params.get("channel_id") {
        return Err(ToolCallFailure::Invalid(
            "arguments_json must name the same channel_id".into(),
        ));
    }
    let Some(binding) = approval_binding(identity, call.resource, &call.params)? else {
        return Err(ToolCallFailure::Domain {
            code: "APPROVAL_NOT_NEEDED".to_string(),
            message: format!(
                "{tool} needs no approval here: it is not a destructive tool, or this is not a person's task. Call it directly."
            ),
        });
    };
    let summary = match text("reason") {
        Some(reason) => format!(
            "{}\n\nReason given by the bot: {reason}",
            describe(&call.params)
        ),
        None => describe(&call.params),
    };
    let approval_id = crate::domain::mcp_approval::request(state, &binding, tool, &summary)
        .await
        .map_err(|error| {
            tracing::error!(%error, "mcp approval: card insert failed");
            ToolCallFailure::Domain {
                code: "INTERNAL_ERROR".to_string(),
                message: "could not post the approval request".to_string(),
            }
        })?;
    let decision =
        crate::domain::mcp_approval::wait(state, &approval_id, crate::domain::mcp_approval::WAIT)
            .await;
    let decision = match decision {
        crate::domain::mcp_approval::Decision::Approved => "approved",
        crate::domain::mcp_approval::Decision::Denied => "denied",
        crate::domain::mcp_approval::Decision::Expired => "expired",
    };
    Ok(json!({ "approval_id": approval_id, "decision": decision }))
}

/// The arguments of the call being approved, as the person will read them.
fn describe(params: &Map<String, Value>) -> String {
    params
        .iter()
        .filter(|(key, _)| key.as_str() != "channel_id")
        .map(|(key, value)| match value {
            Value::String(text) => format!("{key}: {text}"),
            other => format!("{key}: {other}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `set_status` writes the bot's single status card, which every channel shows.
/// Written during a shared channel's turn, it can carry that channel's content
/// into all the others, so only a token narrowed to the owner's DM with the bot
/// (where the status-refresh prompt runs) may write it.
async fn enforce_status_channel(
    state: &AppState,
    identity: &McpIdentity,
) -> Result<(), ToolCallFailure> {
    let owner_dm = match identity.channel_scope {
        Some(_) => crate::domain::dms::owner_dm_channel(&state.db, identity.bot_id)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, bot_id = %identity.bot_id, "owner DM lookup failed");
                ToolCallFailure::Domain {
                    code: "INTERNAL_ERROR".to_string(),
                    message: "could not check where set_status may run".to_string(),
                }
            })?,
        None => None,
    };
    if status_write_allowed(identity.channel_scope, owner_dm) {
        return Ok(());
    }
    tracing::warn!(
        target: MCP_SCOPE_AUDIT,
        verdict = "status_outside_owner_dm",
        refused = true,
        bot_id = %identity.bot_id,
        token_channel = ?identity.channel_scope,
        "set_status refused outside the owner's DM"
    );
    Err(ToolCallFailure::Domain {
        code: "STATUS_OWNER_DM_ONLY".to_string(),
        message: "set_status only works in your owner's direct message with you: your status \
                  is shown in every channel, so it cannot be set from a shared one."
            .to_string(),
    })
}

/// Pure half of [`enforce_status_channel`].
fn status_write_allowed(token_channel: Option<Uuid>, owner_dm: Option<Uuid>) -> bool {
    matches!((token_channel, owner_dm), (Some(token), Some(dm)) if token == dm)
}

async fn call_tool(
    state: &AppState,
    identity: &McpIdentity,
    name: &str,
    arguments: &Map<String, Value>,
) -> Result<Value, ToolCallFailure> {
    let mut call = build_tool_resource_call(name, arguments)
        .map_err(|error| ToolCallFailure::Invalid(error.message))?;
    if let Some(refusal) = enforce_channel_scope(identity, call.resource, &call.params) {
        return Err(refusal);
    }
    if call.resource == "bot.status.write" {
        enforce_status_channel(state, identity).await?;
    }
    if call.resource == "approval.request" {
        return request_approval(state, identity, &call.params).await;
    }
    // Never forwarded: it is an argument to this gate, not to the resource.
    let approval_id = call.params.remove("approval_id");
    if let Some(binding) = approval_binding(identity, call.resource, &call.params)? {
        let approval_id = approval_id.as_ref().and_then(Value::as_str);
        if let Err(refusal) =
            crate::domain::mcp_approval::consume(state, approval_id, &binding).await
        {
            return Err(approval_refusal(name, refusal));
        }
    }
    let bot_id = identity.bot_id;
    let frame = json!({
        "type": "resource_req",
        "v": 1,
        "req_id": Uuid::new_v4().to_string(),
        "resource": call.resource,
        "params": call.params
    });
    let response = crate::gateway::resource_effects::dispatch_with_effects(
        state,
        identity.principal(bot_id),
        &frame,
    )
    .await;
    if response.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(response.get("data").cloned().unwrap_or(Value::Null));
    }
    Err(ToolCallFailure::Domain {
        code: resource_res_error(&response, "code")
            .unwrap_or("TOOL_ERROR")
            .to_string(),
        message: resource_res_error(&response, "message")
            .unwrap_or("tool call failed")
            .to_string(),
    })
}

/// A field of a failed `resource_res` frame, which nests `code` and `message` under
/// `error` (see `resource::err_res`).
fn resource_res_error<'a>(response: &'a Value, field: &str) -> Option<&'a str> {
    response.get("error")?.get(field)?.as_str()
}

async fn read_resource(
    state: &AppState,
    identity: &McpIdentity,
    uri: &str,
) -> Result<Value, ResourceReadError> {
    let bot_id = identity.bot_id;
    if conformance_fixtures_enabled() {
        match uri {
            "test://static-text" => {
                return Ok(json!({
                    "uri": uri,
                    "mimeType": "text/plain",
                    "text": "This is the content of the static text resource."
                }))
            }
            "test://static-binary" => {
                return Ok(json!({
                    "uri": uri,
                    "mimeType": "image/png",
                    // A valid 1x1 transparent PNG. This fixture is reachable
                    // only when the explicit conformance switch is enabled.
                    "blob": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
                }));
            }
            "test://template/123/data" => {
                return Ok(json!({
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": "{\"id\":\"123\",\"templateTest\":true,\"data\":\"Data for ID: 123\"}"
                }))
            }
            _ => {}
        }
    }
    if let Some(content) = cheers_mcp_server::interactive::resource_content(uri) {
        return Ok(content);
    }
    if uri == RESOURCE_GUIDE_URI {
        return Ok(json!({
            "uri": uri,
            "mimeType": "text/markdown",
            "text": resource_help_text()
        }));
    }
    let call = build_uri_resource_call(uri).map_err(|error| {
        if error.code == "UNSUPPORTED_URI" {
            ResourceReadError::NotFound(uri.to_string())
        } else {
            ResourceReadError::Invalid(error.message)
        }
    })?;
    if enforce_channel_scope(identity, call.resource, &call.params).is_some() {
        // Same opaque result as a missing channel: a refusal must not tell the
        // caller whether the resource exists in a channel it cannot reach.
        return Err(ResourceReadError::Unavailable);
    }
    let req_id = Uuid::new_v4().to_string();
    let frame = json!({
        "type": "resource_req",
        "v": 1,
        "req_id": req_id,
        "resource": call.resource,
        "params": call.params
    });
    let response = resource::dispatch(
        &state.db,
        identity.principal(bot_id),
        &frame,
        &state.bot_locator,
    )
    .await;
    if response.get("ok").and_then(Value::as_bool) == Some(true) {
        let data = response.get("data").cloned().unwrap_or(Value::Null);
        return Ok(resource_content(uri, &data));
    }
    let code = resource_res_error(&response, "code").unwrap_or("");
    if code == "INTERNAL_ERROR" {
        Err(ResourceReadError::Internal)
    } else {
        // Do not disclose whether the channel/file exists or the caller simply
        // lacks membership. The same opaque result prevents resource probing.
        Err(ResourceReadError::Unavailable)
    }
}

fn conformance_fixtures_enabled() -> bool {
    std::env::var("CHEERS_MCP_CONFORMANCE_FIXTURES").as_deref() == Ok("1")
}

fn mcp_resource_definitions() -> Vec<Value> {
    let mut resources = resource_definitions();
    if conformance_fixtures_enabled() {
        resources.extend([
            json!({
                "uri": "test://static-text",
                "name": "Conformance static text",
                "description": "Official MCP Resources text fixture.",
                "mimeType": "text/plain"
            }),
            json!({
                "uri": "test://static-binary",
                "name": "Conformance static binary",
                "description": "Official MCP Resources binary fixture.",
                "mimeType": "image/png"
            }),
        ]);
    }
    resources
}

fn mcp_resource_template_definitions() -> Vec<Value> {
    let mut templates = resource_template_definitions();
    if conformance_fixtures_enabled() {
        templates.push(json!({
            "uriTemplate": "test://template/{id}/data",
            "name": "Conformance template",
            "description": "Official MCP Resources URI-template fixture."
        }));
    }
    templates
}

/// The credentials of an `Authorization` header using `scheme`. Scheme names are
/// case-insensitive (RFC 9110 §11.1), so `bearer x` is as valid as `Bearer x`.
fn authorization_credentials<'a>(headers: &'a HeaderMap, scheme: &str) -> Option<&'a str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (name, credentials) = value.split_once(' ')?;
    let credentials = credentials.trim();
    (name.eq_ignore_ascii_case(scheme) && !credentials.is_empty()).then_some(credentials)
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    authorization_credentials(headers, "Bearer")
}

fn basic_client_credentials(headers: &HeaderMap) -> Option<(String, String)> {
    let encoded = authorization_credentials(headers, "Basic")?;
    let decoded = STANDARD.decode(encoded).ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    let (client_id, client_secret) = decoded.split_once(':')?;
    if client_id.is_empty() || client_secret.is_empty() {
        return None;
    }
    Some((client_id.to_string(), client_secret.to_string()))
}

fn header_string<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn is_json_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .is_some_and(|value| value.eq_ignore_ascii_case("application/json"))
}

fn origin_allowed(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    state
        .config
        .allowed_origins()
        .iter()
        .any(|allowed| allowed == origin)
}

fn invalid_params(era: ProtocolEra, id: Value, message: &str) -> Response {
    method_error_response(era, StatusCode::BAD_REQUEST, id, -32602, message, None)
}

/// Sends a JSON-RPC error raised while handling a method. The 2026-07-28 binding maps
/// these onto HTTP statuses; initialization-based clients expect them in a 200 body and
/// treat any non-2xx response as a transport failure, losing the JSON-RPC error.
fn method_error_response(
    era: ProtocolEra,
    modern_status: StatusCode,
    id: Value,
    code: i64,
    message: &str,
    data: Option<Value>,
) -> Response {
    let status = match era {
        ProtocolEra::Modern => modern_status,
        ProtocolEra::Legacy => StatusCode::OK,
    };
    rpc_error_response(status, id, code, message, data)
}

fn rpc_error_response(
    status: StatusCode,
    id: Value,
    code: i64,
    message: &str,
    data: Option<Value>,
) -> Response {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    private_json_response(status, json!({"jsonrpc": "2.0", "id": id, "error": error}))
}

fn unauthorized_response() -> Response {
    let mut response = mcp_http_error(StatusCode::UNAUTHORIZED, "unauthorized");
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"cheers-mcp\""),
    );
    response
}

fn oauth_token_error(error: &str, description: &str) -> Response {
    let mut response = private_json_response(
        StatusCode::BAD_REQUEST,
        json!({"error": error, "error_description": description}),
    );
    if error == "invalid_client" {
        *response.status_mut() = StatusCode::UNAUTHORIZED;
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"cheers-mcp-oauth\""),
        );
    }
    response
}

fn unauthorized_mcp_response(state: &AppState) -> Response {
    let mut response = mcp_http_error(StatusCode::UNAUTHORIZED, "unauthorized");
    let challenge = unauthorized_mcp_challenge(&state.config.mcp_resource_metadata_url());
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

fn insufficient_scope_response(state: &AppState, id: Value, required_scope: &str) -> Response {
    let mut response = rpc_error_response(
        StatusCode::FORBIDDEN,
        id,
        -32003,
        "Insufficient OAuth scope",
        Some(json!({"requiredScopes": [required_scope]})),
    );
    let challenge =
        insufficient_scope_challenge(&state.config.mcp_resource_metadata_url(), required_scope);
    if let Ok(challenge) = HeaderValue::from_str(&challenge) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, challenge);
    }
    response
}

fn unauthorized_mcp_challenge(metadata_url: &str) -> String {
    format!("Bearer resource_metadata=\"{metadata_url}\", scope=\"{SCOPE_READ}\"")
}

fn insufficient_scope_challenge(metadata_url: &str, required_scope: &str) -> String {
    format!(
        "Bearer error=\"insufficient_scope\", scope=\"{required_scope}\", resource_metadata=\"{metadata_url}\""
    )
}

fn mcp_http_error(status: StatusCode, detail: &str) -> Response {
    private_json_response(status, json!({"detail": detail}))
}

fn private_json_response(status: StatusCode, body: Value) -> Response {
    let mut response = (status, Json(body)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("pragma"),
        HeaderValue::from_static("no-cache"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    #[test]
    fn only_authenticated_mcp_request_is_connected_evidence() {
        assert_eq!(
            mcp_state_for_evidence(McpConnectionEvidence::TokenIssued),
            "authorizing"
        );
        assert_eq!(
            mcp_state_for_evidence(McpConnectionEvidence::AuthenticatedRequest),
            "connected"
        );
        assert_eq!(
            mcp_state_for_evidence(McpConnectionEvidence::RefreshFailed),
            "refresh_failed"
        );
    }

    fn modern_headers(method: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            MCP_PROTOCOL_VERSION_HEADER,
            HeaderValue::from_static(MCP_PROTOCOL_VERSION),
        );
        headers.insert(MCP_METHOD_HEADER, HeaderValue::from_static(method));
        headers
    }

    fn modern_params() -> Map<String, Value> {
        json!({
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": MCP_PROTOCOL_VERSION,
                "io.modelcontextprotocol/clientInfo": {
                    "name": "test-client",
                    "version": "1.0.0"
                },
                "io.modelcontextprotocol/clientCapabilities": {}
            }
        })
        .as_object()
        .unwrap()
        .clone()
    }

    #[test]
    fn accepts_stateless_request_metadata() {
        let headers = modern_headers("resources/list");
        assert!(validate_request_metadata(&headers, "resources/list", &modern_params()).is_ok());
    }

    #[test]
    fn validates_resource_name_header_against_uri() {
        let mut headers = modern_headers("resources/read");
        headers.insert(MCP_NAME_HEADER, HeaderValue::from_static("test://resource"));
        let mut params = modern_params();
        params.insert("uri".to_string(), json!("test://resource"));
        assert!(validate_request_metadata(&headers, "resources/read", &params).is_ok());

        headers.insert(MCP_NAME_HEADER, HeaderValue::from_static("test://other"));
        assert_eq!(
            validate_request_metadata(&headers, "resources/read", &params)
                .unwrap_err()
                .code,
            -32020
        );
    }

    #[test]
    fn decodes_base64_name_header_before_comparing() {
        let uri = "cheers:desk/报告.md";
        let mut headers = modern_headers("resources/read");
        let encoded = format!("=?base64?{}?=", STANDARD.encode(uri));
        headers.insert(MCP_NAME_HEADER, HeaderValue::from_str(&encoded).unwrap());
        let mut params = modern_params();
        params.insert("uri".to_string(), json!(uri));
        assert!(validate_request_metadata(&headers, "resources/read", &params).is_ok());

        // A sentinel that does not decode is malformed, not a literal name.
        headers.insert(MCP_NAME_HEADER, HeaderValue::from_static("=?base64?!!!?="));
        assert_eq!(
            validate_request_metadata(&headers, "resources/read", &params)
                .unwrap_err()
                .code,
            -32020
        );
    }

    #[test]
    fn authorization_scheme_is_case_insensitive() {
        let mut headers = HeaderMap::new();
        for value in ["Bearer abc", "bearer abc", "BEARER  abc "] {
            headers.insert(header::AUTHORIZATION, HeaderValue::from_static(value));
            assert_eq!(bearer_token(&headers), Some("abc"), "{value}");
        }
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearerabc"));
        assert_eq!(bearer_token(&headers), None);
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer_token(&headers), None);

        let basic = format!("basic {}", STANDARD.encode("host:secret"));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&basic).unwrap(),
        );
        assert_eq!(
            basic_client_credentials(&headers),
            Some(("host".to_string(), "secret".to_string()))
        );
    }

    #[test]
    fn validates_tool_name_header_against_call_name() {
        let mut headers = modern_headers("tools/call");
        headers.insert(MCP_NAME_HEADER, HeaderValue::from_static("post_message"));
        let mut params = modern_params();
        params.insert("name".to_string(), json!("post_message"));
        params.insert("arguments".to_string(), json!({}));
        assert!(validate_request_metadata(&headers, "tools/call", &params).is_ok());

        headers.insert(MCP_NAME_HEADER, HeaderValue::from_static("desk_rm"));
        assert_eq!(
            validate_request_metadata(&headers, "tools/call", &params)
                .unwrap_err()
                .code,
            -32020
        );
    }

    #[test]
    fn oauth_token_scope_parser_is_allowlisted_and_canonical() {
        assert_eq!(
            parse_requested_scopes("cheers:workspace:write cheers:read"),
            Some(vec!["cheers:read", "cheers:workspace:write"])
        );
        assert!(parse_requested_scopes("cheers:read cheers:read").is_none());
        assert!(parse_requested_scopes("admin").is_none());
        assert!(parse_requested_scopes("").is_none());
    }

    #[test]
    fn pkce_s256_values_are_strictly_validated() {
        let verifier = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~";
        assert!(valid_pkce_verifier(verifier));
        assert!(!valid_pkce_verifier("short"));
        assert!(!valid_pkce_verifier(&format!("{}!", "a".repeat(42))));

        let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge.len(), 43);
        assert!(valid_s256_challenge(&challenge));
        assert!(!valid_s256_challenge(&format!("{}~", &challenge[..42])));
        assert!(!valid_s256_challenge(&format!("{challenge}a")));
    }

    #[test]
    fn oauth_redirects_reject_executable_and_non_loopback_http_schemes() {
        for uri in [
            "javascript:alert(1)",
            "data:text/html,owned",
            "file:///etc/passwd",
            "http://example.com/callback",
            "https://user@example.com/callback",
            "https://example.com/callback#fragment",
        ] {
            assert!(validate_redirect_uri(uri).is_err(), "{uri}");
        }
        for uri in [
            "https://client.example/callback",
            "http://127.0.0.1:49152/callback",
            "http://[::1]:49152/callback",
            "com.example.client:/oauth/callback",
        ] {
            assert!(validate_redirect_uri(uri).is_ok(), "{uri}");
        }
    }

    #[test]
    fn validates_prompt_name_header_against_prompt_name() {
        let mut headers = modern_headers("prompts/get");
        headers.insert(MCP_NAME_HEADER, HeaderValue::from_static("channel_brief"));
        let mut params = modern_params();
        params.insert("name".to_string(), json!("channel_brief"));
        assert!(validate_request_metadata(&headers, "prompts/get", &params).is_ok());
    }

    #[test]
    fn custom_mcp_parameter_decoder_is_strict() {
        assert_eq!(decode_mcp_param("plain"), Some("plain".into()));
        assert_eq!(
            decode_mcp_param("=?base64?SGVsbG8=?="),
            Some("Hello".into())
        );
        assert_eq!(decode_mcp_param("=?base64?SGVsbG8?="), None);
        assert_eq!(decode_mcp_param("=?base64?SGVs!!!bG8=?="), None);
    }

    #[test]
    fn cimd_ssrf_filter_rejects_private_and_ipv4_mapped_addresses() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "192.168.1.1",
            "198.18.0.1",
            "0.0.0.1",
            "240.0.0.1",
            "::1",
            "fc00::1",
            "2001:db8::1",
            "2001:2::1",
            "64:ff9b:1::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!is_public_ip(address.parse().unwrap()), "{address}");
        }
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn scope_challenges_include_protected_resource_metadata() {
        assert_eq!(
            insufficient_scope_challenge(
                "https://cheers.example/.well-known/oauth-protected-resource",
                "cheers:messages:write"
            ),
            "Bearer error=\"insufficient_scope\", scope=\"cheers:messages:write\", resource_metadata=\"https://cheers.example/.well-known/oauth-protected-resource\""
        );
        assert_eq!(
            unauthorized_mcp_challenge(
                "https://cheers.example/.well-known/oauth-protected-resource"
            ),
            "Bearer resource_metadata=\"https://cheers.example/.well-known/oauth-protected-resource\", scope=\"cheers:read\""
        );
    }

    #[test]
    fn protected_resource_metadata_is_rfc9728_shaped() {
        let metadata = protected_resource_metadata_document(
            "https://cheers.example/mcp",
            Some("https://auth.cheers.example"),
        );
        assert_eq!(metadata["resource"], "https://cheers.example/mcp");
        assert_eq!(
            metadata["authorization_servers"],
            json!(["https://auth.cheers.example"])
        );
        assert_eq!(metadata["bearer_methods_supported"], json!(["header"]));
        assert_eq!(metadata["scopes_supported"], json!(ALL_OAUTH_SCOPES));

        let without_issuer =
            protected_resource_metadata_document("http://localhost:8000/mcp", None);
        assert!(without_issuer.get("authorization_servers").is_none());
    }

    #[test]
    fn rejects_header_body_version_mismatch() {
        let headers = modern_headers("resources/list");
        let mut params = modern_params();
        params["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2025-11-25");
        let error = validate_request_metadata(&headers, "resources/list", &params).unwrap_err();
        assert_eq!(error.code, -32020);
    }

    #[test]
    fn rejects_unsupported_matching_version_with_supported_list() {
        let mut headers = modern_headers("resources/list");
        headers.insert(
            MCP_PROTOCOL_VERSION_HEADER,
            HeaderValue::from_static("2099-01-01"),
        );
        let mut params = modern_params();
        params["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2099-01-01");
        let error = validate_request_metadata(&headers, "resources/list", &params).unwrap_err();
        assert_eq!(error.code, -32022);
        assert_eq!(
            error.data.unwrap()["supported"],
            json!([MCP_PROTOCOL_VERSION])
        );
    }

    #[test]
    fn catalog_results_are_private_and_cacheable() {
        let result = json!({
            "resultType": "complete",
            "resources": mcp_resource_definitions(),
            "ttlMs": MCP_CATALOG_TTL_MS,
            "cacheScope": "private"
        });
        assert_eq!(result["resultType"], "complete");
        assert!(result["ttlMs"].as_u64().is_some());
        assert_eq!(result["cacheScope"], "private");
    }

    #[test]
    fn remote_tool_catalog_exposes_scoped_reads_and_writes() {
        let tools = tool_definitions();
        let find = |name: &str| {
            tools
                .iter()
                .find(|tool| tool["name"] == name)
                .expect("tool should be present")
        };
        assert_eq!(
            find("read_messages")["_meta"]["io.cheers/requiredScopes"],
            json!(["cheers:read"])
        );
        assert_eq!(
            find("post_message")["_meta"]["io.cheers/requiredScopes"],
            json!(["cheers:messages:write"])
        );
        assert_eq!(
            find("desk_rm")["_meta"]["io.cheers/requiredScopes"],
            json!(["cheers:workspace:write"])
        );
        assert_eq!(
            find("artifact_create")["_meta"]["io.cheers/requiredScopes"],
            json!(["cheers:workspace:write"])
        );
        assert!(!tools.iter().any(|tool| tool["name"] == "inbox_deliver"));
        let prompts = prompt_definitions();
        let review = prompts
            .iter()
            .find(|prompt| prompt["name"] == "review_artifact")
            .unwrap();
        assert!(review["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg["name"] == "artifact_id" && arg["required"] == true));
        assert!(!prompts
            .iter()
            .any(|prompt| prompt["name"] == "review_attachment"));
    }

    #[test]
    fn unsupported_resource_uri_is_not_found_not_an_empty_result() {
        let error = build_uri_resource_call("test://missing").unwrap_err();
        assert_eq!(error.code, "UNSUPPORTED_URI");
    }

    fn legacy_headers(version: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            MCP_PROTOCOL_VERSION_HEADER,
            HeaderValue::from_static(version),
        );
        headers
    }

    #[test]
    fn request_era_follows_modern_meta_then_initialize_then_legacy_header() {
        let modern = Value::Object(modern_params());
        // Per-request metadata wins even when a legacy version header is present.
        assert_eq!(
            request_era(
                &legacy_headers("2025-11-25"),
                Some("tools/list"),
                Some(&modern)
            ),
            ProtocolEra::Modern
        );
        // Legacy clients send `initialize` before they know a version to put in a header.
        assert_eq!(
            request_era(
                &HeaderMap::new(),
                Some("initialize"),
                Some(&json!({"protocolVersion": "2025-06-18"}))
            ),
            ProtocolEra::Legacy
        );
        for version in MCP_LEGACY_PROTOCOL_VERSIONS {
            assert_eq!(
                request_era(&legacy_headers(version), Some("tools/list"), None),
                ProtocolEra::Legacy
            );
        }
        // Without a legacy signal the request is validated (and rejected) as 2026-07-28.
        for headers in [
            HeaderMap::new(),
            legacy_headers("2025-03-26"),
            modern_headers("tools/list"),
        ] {
            assert_eq!(
                request_era(&headers, Some("tools/list"), None),
                ProtocolEra::Modern
            );
        }
    }

    #[test]
    fn legacy_initialize_echoes_supported_versions_and_offers_the_newest_otherwise() {
        for requested in MCP_LEGACY_PROTOCOL_VERSIONS {
            let params = json!({
                "protocolVersion": requested,
                "capabilities": {},
                "clientInfo": {"name": "legacy-client", "version": "1.0.0"}
            });
            let result = legacy_initialize_result(params.as_object().unwrap()).unwrap();
            assert_eq!(result["protocolVersion"], requested);
            assert_eq!(result["serverInfo"]["name"], "cheers");
            assert_eq!(result["capabilities"], server_capabilities());
        }
        for requested in ["2025-03-26", "2024-11-05", MCP_PROTOCOL_VERSION] {
            let params = json!({"protocolVersion": requested});
            let result = legacy_initialize_result(params.as_object().unwrap()).unwrap();
            assert_eq!(result["protocolVersion"], MCP_LEGACY_PROTOCOL_VERSIONS[0]);
        }
        assert!(legacy_initialize_result(&Map::new()).is_err());
    }

    #[test]
    fn legacy_results_drop_the_modern_envelope() {
        let posted = legacy_result(complete_tool_result(json!({"msg_id": "m1"})));
        assert_eq!(posted["structuredContent"], json!({"msg_id": "m1"}));
        assert_eq!(posted["isError"], false);
        for key in ["resultType", "ttlMs", "cacheScope", "_meta"] {
            assert!(posted.get(key).is_none(), "{key}");
        }

        // Legacy structuredContent must be an object; the text block still carries arrays.
        let listed = legacy_result(complete_tool_result(json!([{"member_id": "u1"}])));
        assert!(listed.get("structuredContent").is_none());
        assert!(listed["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("u1"));

        let catalog = legacy_result(json!({
            "resultType": "complete",
            "tools": tool_definitions(),
            "ttlMs": MCP_CATALOG_TTL_MS,
            "cacheScope": "private",
            "_meta": result_meta()
        }));
        assert!(catalog.get("_meta").is_none());
        assert!(catalog["tools"][0]["_meta"]["io.cheers/requiredScopes"].is_array());
    }

    #[test]
    fn legacy_requests_validate_mirrored_headers_only_when_sent() {
        let mut params = Map::new();
        params.insert("name".to_string(), json!("post_message"));
        let headers = legacy_headers("2025-06-18");
        assert!(validate_mirrored_headers(&headers, "tools/call", &params, false).is_ok());
        assert_eq!(
            validate_mirrored_headers(&headers, "tools/call", &params, true)
                .unwrap_err()
                .code,
            -32020
        );

        let mut wrong_method = headers.clone();
        wrong_method.insert(MCP_METHOD_HEADER, HeaderValue::from_static("tools/list"));
        assert_eq!(
            validate_mirrored_headers(&wrong_method, "tools/call", &params, false)
                .unwrap_err()
                .code,
            -32020
        );

        let mut wrong_name = headers;
        wrong_name.insert(MCP_NAME_HEADER, HeaderValue::from_static("desk_rm"));
        assert_eq!(
            validate_mirrored_headers(&wrong_name, "tools/call", &params, false)
                .unwrap_err()
                .code,
            -32020
        );
    }

    #[test]
    fn tool_errors_read_the_nested_resource_error_frame() {
        let frame = resource::err_res(
            "r1",
            "E_IDEMPOTENCY_KEY_REUSED",
            "idempotency_key was already used for a different request",
        );
        assert_eq!(
            resource_res_error(&frame, "code"),
            Some("E_IDEMPOTENCY_KEY_REUSED")
        );
        assert_eq!(
            resource_res_error(&frame, "message"),
            Some("idempotency_key was already used for a different request")
        );
        assert_eq!(resource_res_error(&json!({"ok": true}), "code"), None);
    }

    #[test]
    fn legacy_method_errors_travel_in_a_200_body() {
        let legacy = method_error_response(
            ProtocolEra::Legacy,
            StatusCode::NOT_FOUND,
            json!(1),
            -32601,
            "Method not found",
            None,
        );
        assert_eq!(legacy.status(), StatusCode::OK);
        let modern = method_error_response(
            ProtocolEra::Modern,
            StatusCode::NOT_FOUND,
            json!(1),
            -32601,
            "Method not found",
            None,
        );
        assert_eq!(modern.status(), StatusCode::NOT_FOUND);
    }

    // ── channel-scope：token 的频道声明只收窄，不授权 ──────────────────────

    /// 调用的频道与 token 声明一致 → in_scope。
    #[test]
    fn scope_accepts_a_call_inside_its_tokens_channel() {
        let channel = Uuid::new_v4();
        assert_eq!(
            classify_channel_scope(Some(channel), Some(channel)),
            ChannelScopeVerdict::InScope
        );
    }

    /// token 声明了频道，调用指向另一个 → out_of_scope（要挡的就是这个）。
    #[test]
    fn scope_flags_a_call_outside_its_tokens_channel() {
        assert_eq!(
            classify_channel_scope(Some(Uuid::new_v4()), Some(Uuid::new_v4())),
            ChannelScopeVerdict::OutOfScope
        );
    }

    /// token 没有频道声明（旧连接器）→ unnarrowed，单独归类以便灰度。
    #[test]
    fn scope_separates_a_token_that_carries_no_channel() {
        assert_eq!(
            classify_channel_scope(None, Some(Uuid::new_v4())),
            ChannelScopeVerdict::Unnarrowed
        );
    }

    /// 无频道参数的资源（dm.open / bot.status.write）不受收窄影响。
    #[test]
    fn scope_leaves_channelless_resources_alone() {
        assert_eq!(
            classify_channel_scope(Some(Uuid::new_v4()), None),
            ChannelScopeVerdict::Channelless
        );
        assert_eq!(
            classify_channel_scope(None, None),
            ChannelScopeVerdict::Channelless
        );
    }

    /// set_status 只允许在 owner↔bot 私聊的 token 下写；无 chan、别的频道、
    /// 没有私聊都拒。
    #[test]
    fn status_write_needs_the_owner_dm() {
        let dm = Uuid::new_v4();
        let other = Uuid::new_v4();
        assert!(status_write_allowed(Some(dm), Some(dm)));
        assert!(!status_write_allowed(Some(other), Some(dm)));
        assert!(!status_write_allowed(Some(dm), None));
        assert!(!status_write_allowed(None, Some(dm)));
        assert!(!status_write_allowed(None, None));
    }

    /// 拒绝结果要让模型看得见、知道下一步，且明确是否可重试，避免死循环。
    #[test]
    fn refused_tool_calls_carry_next_steps_and_retryability() {
        let refused = tool_error_result(
            "OUT_OF_CHANNEL",
            "this token is scoped to a different channel",
        );
        assert_eq!(refused["isError"], true);
        assert_eq!(refused["structuredContent"]["code"], "OUT_OF_CHANNEL");
        assert_eq!(refused["structuredContent"]["retryable"], false);
        let text = refused["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("[OUT_OF_CHANNEL] this token is scoped"),
            "{text}"
        );
        assert!(text.contains("\nNext: "), "{text}");
        assert!(
            text.ends_with("Do not retry this call unchanged."),
            "{text}"
        );

        let invalid = tool_error_result("INVALID_PARAMS", "channel_id is required");
        assert_eq!(invalid["structuredContent"]["retryable"], true);
        assert!(!invalid["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Do not retry"));

        let mismatch = tool_error_result("E_CONTENT_MISMATCH", "sha256 does not match");
        assert_eq!(mismatch["structuredContent"]["retryable"], true);
        assert!(mismatch["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Next: The data no longer matches the source file."));

        let status = tool_error_result("STATUS_OWNER_DM_ONLY", "set_status only works in the DM");
        assert_eq!(status["structuredContent"]["retryable"], false);
        assert!(status["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Next: Do not set your status from this channel."));

        // Unknown codes keep the plain shape: no guessed advice.
        let unknown = tool_error_result("TOOL_ERROR", "tool call failed");
        assert_eq!(
            unknown["content"][0]["text"],
            "[TOOL_ERROR] tool call failed"
        );
        assert!(unknown["structuredContent"].get("retryable").is_none());
    }

    /// 越界与无声明都拒；无频道资源在这里不拒，否则每个 bot 的 dm.open
    /// 都会被打断（bot.status.write 另有规则）。
    #[test]
    fn refuses_out_of_scope_and_unnarrowed_only() {
        assert!(ChannelScopeVerdict::OutOfScope.is_refused());
        assert!(ChannelScopeVerdict::Unnarrowed.is_refused());
        assert!(!ChannelScopeVerdict::InScope.is_refused());
        assert!(!ChannelScopeVerdict::Channelless.is_refused());
    }

    /// task 声明可缺省：老 token 照常解析，新 token 不带 task 时也不序列化该字段。
    #[test]
    fn task_claim_is_optional_on_the_wire() {
        let legacy: McpAccessClaims = serde_json::from_value(json!({
            "sub": "b", "host_id": "h", "credential_hash": "c", "scope": "s",
            "chan": "11111111-2222-4333-8444-555555555555",
            "aud": "a", "iss": "i", "token_use": MCP_TOKEN_USE,
            "exp": 2, "iat": 1, "nbf": 1
        }))
        .unwrap();
        assert!(legacy.task.is_none());
        let encoded = serde_json::to_value(&legacy).unwrap();
        assert!(encoded.get("task").is_none());
    }

    #[test]
    fn default_mcp_access_token_ttl_is_at_least_one_day() {
        // `const {}`: both operands are compile-time constants, so a plain
        // `assert!` here is dead at runtime (and clippy rejects it). Evaluating
        // it in a const block makes a regression a build failure instead.
        const { assert!(DEFAULT_MCP_ACCESS_TOKEN_TTL_SECS >= 86_400) };
    }
}
