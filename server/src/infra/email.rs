//! Outbound transactional email (registration codes, password reset, …).
//!
//! Delivery goes through Brevo's (ex-Sendinblue) transactional email HTTP API when
//! configured (`BREVO_API_KEY` + `EMAIL_FROM_EMAIL`, see [`crate::config::Config`]);
//! otherwise — dev, or if the send fails — the code is written to the log so the
//! flow stays fully exercisable without a mail provider. Delivery is best-effort
//! from the caller's perspective (forgot-password always returns 200 regardless, to
//! avoid leaking which emails exist).
use serde_json::json;

use crate::config::Config;

const BREVO_ENDPOINT: &str = "https://api.brevo.com/v3/smtp/email";
/// Keep the "expires in" wording in sync with the 15-minute `expires_at` set by the
/// callers in `api::auth`.
const CODE_TTL_TEXT: &str = "It expires in 10 minutes.";

/// Deliver a one-time email-verification code for self-service sign-up.
pub async fn send_registration_code(config: &Config, to_email: &str, code: &str) {
    deliver(
        config,
        to_email,
        "Your Cheers verification code",
        "Welcome to Cheers! Enter this code to finish creating your account:",
        code,
        "registration",
    )
    .await;
}

/// Deliver a one-time password-reset code to `to_email`.
pub async fn send_password_reset_code(config: &Config, to_email: &str, code: &str) {
    deliver(
        config,
        to_email,
        "Your Cheers password reset code",
        "Use this code to reset your Cheers password:",
        code,
        "password reset",
    )
    .await;
}

/// Deliver a one-time code for the login 2FA step (password already verified).
pub async fn send_login_2fa_code(config: &Config, to_email: &str, code: &str) {
    deliver(
        config,
        to_email,
        "Your Cheers sign-in code",
        "Use this code to finish signing in to Cheers:",
        code,
        "login 2fa",
    )
    .await;
}

/// Deliver a one-time email verification code to confirm an email update or initial email link.
pub async fn send_email_verification_code(config: &Config, to_email: &str, code: &str) {
    deliver(
        config,
        to_email,
        "Your Cheers email verification code",
        "Use this code to verify your Cheers email address:",
        code,
        "email verification",
    )
    .await;
}

/// Deliver a one-time code to enroll email as a two-factor authentication method.
pub async fn send_enroll_2fa_code(config: &Config, to_email: &str, code: &str) {
    deliver(
        config,
        to_email,
        "Your Cheers two-factor verification code",
        "Use this code to turn on email verification for two-step sign-in:",
        code,
        "enroll 2fa",
    )
    .await;
}

/// Notify the moderation inbox when a new safety report is filed.
/// Intentionally omits message body and reporter details (audit IDs only).
pub async fn send_safety_report_alert(
    config: &Config,
    to_email: &str,
    report_id: &str,
    reason: &str,
    target_type: &str,
    target_id: &str,
    channel_id: Option<&str>,
) {
    let subject = format!("[Cheers Safety] New {reason} report ({target_type})");
    let channel_line = channel_id
        .map(|cid| format!("\nChannel ID: {cid}"))
        .unwrap_or_default();
    let text = format!(
        "A new safety report was submitted in Cheers.\n\n\
         Report ID: {report_id}\n\
         Reason: {reason}\n\
         Target type: {target_type}\n\
         Target ID: {target_id}{channel_line}\n\n\
         Open /settings/reports in Cheers to review and resolve it."
    );
    let html = format!(
        "<p>A new safety report was submitted in Cheers.</p>\
         <ul>\
           <li><strong>Report ID:</strong> <code>{report_id}</code></li>\
           <li><strong>Reason:</strong> {reason}</li>\
           <li><strong>Target type:</strong> {target_type}</li>\
           <li><strong>Target ID:</strong> <code>{target_id}</code></li>\
           {channel_html}\
         </ul>\
         <p>Open <code>/settings/reports</code> in Cheers to review and resolve it.</p>",
        channel_html = channel_id
            .map(|cid| format!("<li><strong>Channel ID:</strong> <code>{cid}</code></li>"))
            .unwrap_or_default()
    );
    if config.brevo_api_key.is_some() && config.email_from_email.is_some() {
        match post_brevo(config, to_email, &subject, &html, &text).await {
            Ok(()) => {
                tracing::info!(target: "cheers::email", to = %to_email, kind = "safety_report", report_id = %report_id, "safety report alert sent via Brevo");
            }
            Err(e) => {
                tracing::error!(
                    target: "cheers::email",
                    to = %to_email,
                    kind = "safety_report",
                    report_id = %report_id,
                    error = %e,
                    "Brevo safety report alert failed"
                );
            }
        }
        return;
    }
    tracing::info!(
        target: "cheers::email",
        to = %to_email,
        kind = "safety_report",
        subject,
        "safety report alert (dev delivery via log — set BREVO_API_KEY + EMAIL_FROM_EMAIL for real email):\n{text}"
    );
}

/// Send the code to `to_email`, preferring Brevo and falling back to log delivery so
/// the flow still works in dev (or if the provider is briefly unreachable). `kind`
/// is a short label for the logs (e.g. `registration`).
async fn deliver(
    config: &Config,
    to_email: &str,
    subject: &str,
    intro: &str,
    code: &str,
    kind: &str,
) {
    let text = format!(
        "{intro}\n\n    {code}\n\n{CODE_TTL_TEXT}\nIf you didn't request this, you can ignore this email."
    );
    if config.brevo_api_key.is_some() && config.email_from_email.is_some() {
        // A provider IS configured — never write the code to the logs on this path,
        // even on a send failure (a transient 5xx/429/timeout must not leak the live
        // code into logs in prod). Log success/failure without the code and return.
        match send_brevo(config, to_email, subject, intro, code, &text).await {
            Ok(()) => {
                tracing::info!(target: "cheers::email", to = %to_email, kind, "email sent via Brevo");
            }
            Err(e) => {
                tracing::error!(
                    target: "cheers::email",
                    to = %to_email,
                    kind,
                    error = %e,
                    "Brevo delivery failed — code NOT delivered (no log fallback when a provider is configured)"
                );
            }
        }
        return;
    }
    // Local-dev delivery: NO email provider is configured at all, so the code is
    // written to the gateway logs to keep the flow exercisable
    // (`docker logs cheers-gateway-1 | grep cheers::email`). This branch is never
    // reached once BREVO_API_KEY + EMAIL_FROM_EMAIL are set, so the code is never
    // logged in a provider-configured (prod/staging) environment.
    tracing::info!(
        target: "cheers::email",
        to = %to_email,
        kind,
        subject,
        "email (dev delivery via log — set BREVO_API_KEY + EMAIL_FROM_EMAIL for real email):\n{text}"
    );
}

/// POST one transactional message to Brevo. Returns Err (to trigger log fallback)
/// on any transport error or non-2xx response.
async fn send_brevo(
    config: &Config,
    to_email: &str,
    subject: &str,
    intro: &str,
    code: &str,
    text: &str,
) -> Result<(), String> {
    // `code` is our own generated token (uppercase alphanumerics) and the other
    // parts are static, so no user input is interpolated into this HTML.
    let html = format!(
        "<p>{intro}</p>\
         <p style=\"font-size:24px;font-weight:700;letter-spacing:3px;font-family:monospace;\">{code}</p>\
         <p style=\"color:#666;\">{CODE_TTL_TEXT} If you didn't request this, you can ignore this email.</p>"
    );
    post_brevo(config, to_email, subject, &html, text).await
}

async fn post_brevo(
    config: &Config,
    to_email: &str,
    subject: &str,
    html: &str,
    text: &str,
) -> Result<(), String> {
    let api_key = config
        .brevo_api_key
        .as_deref()
        .ok_or("BREVO_API_KEY not set")?;
    let from_email = config
        .email_from_email
        .as_deref()
        .ok_or("EMAIL_FROM_EMAIL not set")?;

    let payload = json!({
        "sender": { "name": config.email_from_name, "email": from_email },
        "to": [{ "email": to_email }],
        "subject": subject,
        "htmlContent": html,
        "textContent": text,
    });

    let resp = reqwest::Client::new()
        .post(BREVO_ENDPOINT)
        .header("api-key", api_key)
        .header("accept", "application/json")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;

    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else {
        let body = resp.text().await.unwrap_or_default();
        Err(format!(
            "Brevo returned {status}: {}",
            body.chars().take(300).collect::<String>()
        ))
    }
}
