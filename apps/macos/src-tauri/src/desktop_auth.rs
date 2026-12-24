//! Native authentication boundary for the macOS shell.
//!
//! WKWebView receives only the ten-minute access token. Password/OAuth
//! responses and refresh rotation terminate here so refresh and CSRF secrets
//! can be persisted directly in the user's login Keychain.

use reqwest::header::{AUTHORIZATION, ORIGIN};
#[cfg(target_os = "macos")]
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

const KEYCHAIN_SERVICE: &str = "com.cheers.macos.auth";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AuthOutcome {
    pub status: String,
    pub transaction_id: Option<String>,
    #[serde(default, alias = "methods")]
    pub allowed_factors: Vec<String>,
    pub expires_in: Option<i64>,
    #[serde(default)]
    pub requires_2fa: bool,
    pub access_token: Option<String>,
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub role: Option<String>,
    #[serde(skip_serializing)]
    pub refresh_token: Option<String>,
    #[serde(skip_serializing)]
    pub csrf_token: Option<String>,
    #[serde(default, skip_serializing)]
    pub trusted_device: Option<String>,
}

fn origin(raw: &str) -> Result<String, String> {
    let mut url =
        Url::parse(raw).map_err(|_| "The configured server URL is invalid".to_string())?;
    if url.scheme() != "https"
        && !(url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1")))
    {
        return Err("Authentication requires HTTPS (HTTP is allowed only for localhost)".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.host_str().is_none() {
        return Err("The configured server URL is invalid".into());
    }
    url.set_path("");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string().trim_end_matches('/').to_string())
}

fn account(server: &str, secret: &str) -> String {
    format!("{server}:{secret}")
}

#[cfg(target_os = "macos")]
fn keychain_get(server: &str, secret: &str) -> Option<String> {
    get_generic_password(KEYCHAIN_SERVICE, &account(server, secret))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
}

#[cfg(target_os = "macos")]
fn keychain_set(server: &str, secret: &str, value: &str) -> Result<(), String> {
    let account = account(server, secret);
    let _ = delete_generic_password(KEYCHAIN_SERVICE, &account);
    set_generic_password(KEYCHAIN_SERVICE, &account, value.as_bytes())
        .map_err(|_| "Could not save the session in macOS Keychain".into())
}

#[cfg(target_os = "macos")]
fn keychain_delete(server: &str, secret: &str) {
    let _ = delete_generic_password(KEYCHAIN_SERVICE, &account(server, secret));
}

#[cfg(target_os = "windows")]
fn keychain_get(server: &str, secret: &str) -> Option<String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, &account(server, secret))
        .ok()?
        .get_password()
        .ok()
}

#[cfg(target_os = "windows")]
fn keychain_set(server: &str, secret: &str, value: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYCHAIN_SERVICE, &account(server, secret))
        .map_err(|_| "Could not access Windows Credential Manager".to_string())?;
    entry
        .set_password(value)
        .map_err(|_| "Could not save the session in Windows Credential Manager".into())
}

#[cfg(target_os = "windows")]
fn keychain_delete(server: &str, secret: &str) {
    if let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, &account(server, secret)) {
        let _ = entry.delete_credential();
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn keychain_get(_server: &str, _secret: &str) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn keychain_set(_server: &str, _secret: &str, _value: &str) -> Result<(), String> {
    Err("Secure credential storage is not supported on this platform".into())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn keychain_delete(_server: &str, _secret: &str) {}

fn clear_keychain(server: &str) {
    keychain_delete(server, "refresh");
    keychain_delete(server, "csrf");
    keychain_delete(server, "trusted");
}

fn persist_session(server: &str, outcome: &mut AuthOutcome) -> Result<(), String> {
    if let Some(refresh) = outcome.refresh_token.take() {
        keychain_set(server, "refresh", &refresh)?;
    }
    if let Some(csrf) = outcome.csrf_token.take() {
        keychain_set(server, "csrf", &csrf)?;
    }
    if let Some(trusted) = outcome.trusted_device.take() {
        keychain_set(server, "trusted", &trusted)?;
    }
    Ok(())
}

async fn post(server: &str, path: &str, body: Value) -> Result<AuthOutcome, String> {
    post_auth(server, path, body)
        .await
        .map_err(|(_, message)| message)
}

// Keep the HTTP verdict separate from its human-readable detail. A transport
// failure must never erase credentials, and a rejected session is independent
// of the device-trust credential.
async fn post_auth(
    server: &str,
    path: &str,
    body: Value,
) -> Result<AuthOutcome, (Option<reqwest::StatusCode>, String)> {
    let response = send(auth_request(server, path), body)
        .await
        .map_err(|error| (None, error))?;
    if !response.status().is_success() {
        let status = response.status();
        return Err((
            Some(status),
            error_detail(response, "Authentication failed").await,
        ));
    }
    response.json::<AuthOutcome>().await.map_err(|_| {
        (
            None,
            "The server returned an invalid authentication response".into(),
        )
    })
}

fn auth_request(server: &str, path: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new()
        .post(format!("{server}/api/v1{path}"))
        .header(ORIGIN, "tauri://localhost")
}

async fn send(request: reqwest::RequestBuilder, body: Value) -> Result<reqwest::Response, String> {
    request.json(&body).send().await.map_err(|error| {
        // The OAuth handoff runs in native reqwest rather than WKWebView.
        // Keep its transport diagnosis (TLS, DNS, timeout, connection)
        // visible to the UI; the request body and its secrets are not part
        // of reqwest's Display output.
        format!("Could not reach the Cheers server: {error}")
    })
}

/// The server's `detail` message, or `<failure> (HTTP <status>)` without one.
async fn error_detail(response: reqwest::Response, failure: &str) -> String {
    let status = response.status();
    response
        .json::<Value>()
        .await
        .ok()
        .and_then(|value| {
            value
                .get("detail")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("{failure} (HTTP {status})"))
}

async fn post_json(
    request: reqwest::RequestBuilder,
    body: Value,
    failure: &str,
    invalid: &str,
) -> Result<Value, String> {
    let response = send(request, body).await?;
    if !response.status().is_success() {
        return Err(error_detail(response, failure).await);
    }
    response
        .json::<Value>()
        .await
        .map_err(|_| invalid.to_string())
}

async fn post_value(server: &str, path: &str, body: Value) -> Result<Value, String> {
    post_json(
        auth_request(server, path),
        body,
        "Authentication failed",
        "The server returned an invalid authentication response",
    )
    .await
}

async fn post_step_up(
    server: &str,
    path: &str,
    access_token: &str,
    body: Value,
) -> Result<Value, String> {
    post_json(
        auth_request(server, path).header(AUTHORIZATION, format!("Bearer {access_token}")),
        body,
        "Identity confirmation failed",
        "The server returned an invalid identity confirmation response",
    )
    .await
}

/// Step-up commands deliberately never call persist_session: they prove the
/// current Bearer session and must not replace Keychain refresh or CSRF state.
#[tauri::command]
pub async fn desktop_start_step_up(
    server_base: String,
    access_token: String,
    action_class: Option<String>,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        "/auth/flows/start",
        &access_token,
        json!({
            "purpose": "step_up",
            "client": "macos",
            "device_name": "Mac",
            "action_class": action_class,
        }),
    )
    .await
}

#[tauri::command]
pub async fn desktop_step_up_password(
    server_base: String,
    access_token: String,
    transaction_id: String,
    password: String,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        &format!("/auth/flows/{transaction_id}/password"),
        &access_token,
        json!({ "password": password }),
    )
    .await
}

#[tauri::command]
pub async fn desktop_step_up_code(
    server_base: String,
    access_token: String,
    transaction_id: String,
    method: String,
    code: String,
) -> Result<Value, String> {
    let suffix = match method.as_str() {
        "email" => "email/verify",
        "totp" | "recovery_code" => "totp/verify",
        _ => return Err("Unsupported identity confirmation method".into()),
    };
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        &format!("/auth/flows/{transaction_id}/{suffix}"),
        &access_token,
        json!({ "code": code }),
    )
    .await
}

#[tauri::command]
pub async fn desktop_step_up_email_send(
    server_base: String,
    access_token: String,
    transaction_id: String,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        &format!("/auth/flows/{transaction_id}/email/send"),
        &access_token,
        json!({}),
    )
    .await
}

#[tauri::command]
pub async fn desktop_step_up_passkey_options(
    server_base: String,
    access_token: String,
    transaction_id: String,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        &format!("/auth/flows/{transaction_id}/passkey/options"),
        &access_token,
        json!({}),
    )
    .await
}

#[tauri::command]
pub async fn desktop_step_up_passkey_verify(
    server_base: String,
    access_token: String,
    transaction_id: String,
    credential: Value,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        &format!("/auth/flows/{transaction_id}/passkey/verify"),
        &access_token,
        json!({ "credential": credential }),
    )
    .await
}

#[tauri::command]
pub async fn desktop_cancel_step_up(
    server_base: String,
    access_token: String,
    transaction_id: String,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_step_up(
        &server,
        &format!("/auth/flows/{transaction_id}/cancel"),
        &access_token,
        json!({}),
    )
    .await
}

#[tauri::command]
pub async fn desktop_password_login(
    server_base: String,
    login: String,
    password: String,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let trusted = keychain_get(&server, "trusted");
    let mut body = json!({
        "login": login,
        "password": password,
        "client": "macos",
        "device_name": "Mac",
        "remember_device": true,
    });
    if let Some(trusted) = trusted {
        body["trusted_device"] = json!(trusted);
    }
    let mut outcome = post(&server, "/auth/login", body).await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_verify_factor(
    server_base: String,
    transaction_id: String,
    code: String,
    method: Option<String>,
    remember_device: Option<bool>,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut outcome = post(
        &server,
        "/auth/2fa/login",
        json!({
            "transaction_id": transaction_id,
            "code": code,
            "method": method,
            "remember_device": remember_device.unwrap_or(true),
        }),
    )
    .await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_verify_passkey_factor(
    server_base: String,
    transaction_id: String,
    credential: Value,
    remember_device: Option<bool>,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut outcome = post(
        &server,
        "/auth/2fa/passkey/verify",
        json!({
            "transaction_id": transaction_id,
            "credential": credential,
            "remember_device": remember_device.unwrap_or(false),
        }),
    )
    .await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_login_flow_passkey_verify(
    server_base: String,
    transaction_id: String,
    credential: Value,
    remember_device: Option<bool>,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut outcome = post(
        &server,
        &format!("/auth/flows/{transaction_id}/passkey/verify"),
        json!({ "credential": credential, "remember_device": remember_device.unwrap_or(false), "trusted_device": keychain_get(&server, "trusted") }),
    )
    .await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_login_flow_password(
    server_base: String,
    transaction_id: String,
    password: String,
    remember_device: Option<bool>,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut outcome = post(
        &server,
        &format!("/auth/flows/{transaction_id}/password"),
        json!({ "password": password, "remember_device": remember_device.unwrap_or(false), "trusted_device": keychain_get(&server, "trusted") }),
    )
    .await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_login_flow_code(
    server_base: String,
    transaction_id: String,
    method: String,
    code: String,
    remember_device: Option<bool>,
) -> Result<AuthOutcome, String> {
    let suffix = match method.as_str() {
        "email" => "email/verify",
        "totp" | "recovery_code" => "totp/verify",
        _ => return Err("Unsupported authentication method".into()),
    };
    let server = origin(&server_base)?;
    let mut outcome = post(
        &server,
        &format!("/auth/flows/{transaction_id}/{suffix}"),
        json!({ "code": code, "remember_device": remember_device.unwrap_or(false), "trusted_device": keychain_get(&server, "trusted") }),
    )
    .await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_login_flow_email_send(
    server_base: String,
    transaction_id: String,
) -> Result<Value, String> {
    let server = origin(&server_base)?;
    post_value(
        &server,
        &format!("/auth/flows/{transaction_id}/email/send"),
        json!({}),
    )
    .await
}

#[tauri::command]
pub async fn desktop_oauth_handoff(
    server_base: String,
    code: String,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut body = json!({"code": code, "client": "macos"});
    if let Some(trusted) = keychain_get(&server, "trusted") {
        body["trusted_device"] = json!(trusted);
    }
    let mut outcome = post(&server, "/auth/oauth/handoff", body).await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_refresh_session(server_base: String) -> Result<Option<AuthOutcome>, String> {
    // Main and quick-panel windows share Keychain refresh tokens. Serialize
    // their rotations so simultaneous opens cannot trigger reuse revocation.
    static REFRESH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = REFRESH_LOCK.lock().await;
    let server = origin(&server_base)?;
    let Some(refresh) = keychain_get(&server, "refresh") else {
        return Ok(None);
    };
    let csrf = keychain_get(&server, "csrf");
    match post_auth(
        &server,
        "/auth/refresh",
        json!({"refresh_token": refresh, "csrf_token": csrf}),
    )
    .await
    {
        Ok(mut outcome) => {
            persist_session(&server, &mut outcome)?;
            Ok(Some(outcome))
        }
        Err((status, message)) => {
            if status == Some(reqwest::StatusCode::UNAUTHORIZED) {
                keychain_delete(&server, "refresh");
                keychain_delete(&server, "csrf");
            }
            Err(message)
        }
    }
}

#[tauri::command]
pub async fn desktop_logout_session(
    server_base: String,
    access_token: Option<String>,
) -> Result<(), String> {
    let server = origin(&server_base)?;
    if let Some(token) = access_token {
        let _ = reqwest::Client::new()
            .post(format!("{server}/api/v1/auth/logout-current"))
            .header(ORIGIN, "tauri://localhost")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .send()
            .await;
    }
    clear_keychain(&server);
    Ok(())
}

#[tauri::command]
pub fn desktop_open_oauth_url(url: String) -> Result<(), String> {
    let parsed = Url::parse(&url).map_err(|_| "The OAuth URL is invalid".to_string())?;
    if parsed.scheme() != "https" {
        return Err("OAuth must open an HTTPS URL".into());
    }
    #[cfg(target_os = "macos")]
    std::process::Command::new("/usr/bin/open")
        .arg(parsed.as_str())
        .spawn()
        .map_err(|_| "Could not open the system browser".to_string())?;
    #[cfg(target_os = "windows")]
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", parsed.as_str()])
        .spawn()
        .map_err(|_| "Could not open the system browser".to_string())?;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    std::process::Command::new("xdg-open")
        .arg(parsed.as_str())
        .spawn()
        .map_err(|_| "Could not open the system browser".to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_auth_outcomes_never_expose_persisted_secrets_to_webview() {
        let outcome: AuthOutcome = serde_json::from_value(json!({
            "status": "authenticated", "access_token": "short-lived",
            "refresh_token": "refresh-secret", "csrf_token": "csrf-secret",
            "trusted_device": "device-secret"
        }))
        .unwrap();
        let public = serde_json::to_value(outcome).unwrap();
        assert_eq!(public["access_token"], "short-lived");
        for key in ["refresh_token", "csrf_token", "trusted_device"] {
            assert!(public.get(key).is_none());
        }
    }

    #[test]
    fn server_origin_is_strict() {
        assert_eq!(
            origin("https://example.com/path").unwrap(),
            "https://example.com"
        );
        assert!(origin("http://example.com").is_err());
        assert!(origin("https://user@example.com").is_err());
        assert!(origin("http://localhost:8000").is_ok());
    }
}
