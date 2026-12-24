//! Native authentication boundary for the desktop shell.
//!
//! The webview receives only the short-lived access token. Password/OAuth
//! responses and refresh rotation terminate here so refresh and CSRF secrets
//! can be persisted in the OS secret store (Keychain / Credential Manager).

use keyring::Entry;
use reqwest::header::{AUTHORIZATION, ORIGIN};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

const KEYRING_SERVICE: &str = "com.cheers.desktop.auth";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AuthOutcome {
    pub status: String,
    pub transaction_id: Option<String>,
    #[serde(default)]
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

fn secret_get(server: &str, secret: &str) -> Option<String> {
    Entry::new(KEYRING_SERVICE, &account(server, secret))
        .ok()
        .and_then(|entry| entry.get_password().ok())
}

fn secret_set(server: &str, secret: &str, value: &str) -> Result<(), String> {
    let entry = Entry::new(KEYRING_SERVICE, &account(server, secret))
        .map_err(|_| "Could not open the OS secret store".to_string())?;
    entry
        .set_password(value)
        .map_err(|_| "Could not save the session in the OS secret store".into())
}

fn clear_secrets(server: &str) {
    for secret in ["refresh", "csrf", "trusted"] {
        if let Ok(entry) = Entry::new(KEYRING_SERVICE, &account(server, secret)) {
            let _ = entry.delete_credential();
        }
    }
}

fn persist_session(server: &str, outcome: &mut AuthOutcome) -> Result<(), String> {
    if let Some(refresh) = outcome.refresh_token.take() {
        secret_set(server, "refresh", &refresh)?;
    }
    if let Some(csrf) = outcome.csrf_token.take() {
        secret_set(server, "csrf", &csrf)?;
    }
    if let Some(trusted) = outcome.trusted_device.take() {
        secret_set(server, "trusted", &trusted)?;
    }
    Ok(())
}

async fn post(server: &str, path: &str, body: Value) -> Result<AuthOutcome, String> {
    let response = reqwest::Client::new()
        .post(format!("{server}/api/v1{path}"))
        .header(ORIGIN, "tauri://localhost")
        .json(&body)
        .send()
        .await
        .map_err(|error| format!("Could not reach the Cheers server: {error}"))?;
    if !response.status().is_success() {
        let status = response.status();
        let detail = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|value| {
                value
                    .get("detail")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| format!("Authentication failed (HTTP {status})"));
        return Err(detail);
    }
    response
        .json::<AuthOutcome>()
        .await
        .map_err(|_| "The server returned an invalid authentication response".into())
}

#[tauri::command]
pub async fn desktop_password_login(
    server_base: String,
    login: String,
    password: String,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let trusted = secret_get(&server, "trusted");
    let mut body = json!({
        "login": login,
        "password": password,
        "client": crate::platform::auth_client(),
        "device_name": crate::platform::auth_device_name(),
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
    remember_device: Option<bool>,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut outcome = post(
        &server,
        "/auth/2fa/login",
        json!({
            "transaction_id": transaction_id,
            "code": code,
            "remember_device": remember_device.unwrap_or(true),
        }),
    )
    .await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_oauth_handoff(
    server_base: String,
    code: String,
) -> Result<AuthOutcome, String> {
    let server = origin(&server_base)?;
    let mut body = json!({"code": code, "client": crate::platform::auth_client()});
    if let Some(trusted) = secret_get(&server, "trusted") {
        body["trusted_device"] = json!(trusted);
    }
    let mut outcome = post(&server, "/auth/oauth/handoff", body).await?;
    persist_session(&server, &mut outcome)?;
    Ok(outcome)
}

#[tauri::command]
pub async fn desktop_refresh_session(server_base: String) -> Result<Option<AuthOutcome>, String> {
    let server = origin(&server_base)?;
    let Some(refresh) = secret_get(&server, "refresh") else {
        return Ok(None);
    };
    let csrf = secret_get(&server, "csrf");
    match post(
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
        Err(error) => {
            clear_secrets(&server);
            Err(error)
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
    clear_secrets(&server);
    Ok(())
}

#[tauri::command]
pub fn desktop_open_oauth_url(url: String) -> Result<(), String> {
    let parsed = Url::parse(&url).map_err(|_| "The OAuth URL is invalid".to_string())?;
    if parsed.scheme() != "https" {
        return Err("OAuth must open an HTTPS URL".into());
    }
    crate::platform::open_https_url(parsed.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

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
