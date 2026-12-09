//! App Store compliance surfaces: self-service account deletion, user reports,
//! blocking-adjacent moderation, and explicit external-agent data consent.

use axum::{
    extract::{Path, State},
    response::Response,
    Extension, Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use uuid::Uuid;

use crate::{
    api::{apple_auth, auth, bots::is_admin, middleware::Claims},
    app_state::AppState,
    domain::auth_sessions,
    errors::AppError,
    gateway::realtime::frame::WireFrame,
    infra::crypto,
};

#[derive(Deserialize)]
pub struct DeleteAccountRequest {
    pub confirmation: String,
    #[serde(default)]
    pub current_password: Option<String>,
    #[serde(default)]
    pub apple: Option<apple_auth::AppleAuthorizationRequest>,
}

pub async fn delete_account(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<DeleteAccountRequest>,
) -> Result<Json<Value>, AppError> {
    if body.confirmation != "DELETE" {
        return Err(AppError::BadRequest(
            "type DELETE to confirm account deletion".into(),
        ));
    }
    let row = sqlx::query!(
        "SELECT password_hash FROM users WHERE user_id = $1 AND is_deleted = FALSE",
        &claims.sub,
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let password_hash: Option<String> = row.password_hash.clone();
    match (password_hash, body.current_password, body.apple) {
        (Some(hash), Some(password), _) => {
            if !crypto::verify_password(password, hash)
                .await
                .unwrap_or(false)
            {
                return Err(AppError::Unauthorized(
                    "current password is incorrect".into(),
                ));
            }
        }
        (_, _, Some(apple)) => {
            apple_auth::verify_recent_for_user(&state, &claims.sub, &apple).await?
        }
        (None, _, None) => {
            // Provider-only accounts have no password to re-enter. Their
            // freshly-created unified session is the step-up proof, regardless
            // of whether it came from Apple, Google, or a Passkey.
            auth_sessions::require_recent_auth(&state.db, &claims.sub, &claims.sid).await?
        }
        _ => {
            return Err(AppError::Unauthorized(
                "current password is required".into(),
            ))
        }
    }

    // Revoke first. If Apple is temporarily unavailable, do not pretend the
    // identity was deleted while a working refresh token remains at Apple.
    apple_auth::revoke_for_user(&state, &claims.sub).await?;
    delete_user_data(&state, &claims.sub).await?;
    Ok(Json(json!({"deleted": true})))
}

pub(crate) async fn delete_user_data(state: &AppState, user_id: &str) -> Result<(), AppError> {
    let mut tx = state.db.begin().await?;

    // Workspace detach takes parent rows before channel guards. Keep that same
    // order before any ownership transfer or authority cleanup, so a concurrent
    // channel leave cannot count an owner that this transaction then removes.
    let workspace_ids = sqlx::query_scalar!(
        "SELECT w.workspace_id FROM workspaces w
         WHERE EXISTS (
             SELECT 1 FROM workspace_memberships wm
             WHERE wm.workspace_id = w.workspace_id AND wm.user_id = $1
         ) OR EXISTS (
             SELECT 1 FROM channels c
             JOIN channel_memberships cm ON cm.channel_id = c.channel_id
             WHERE c.workspace_id = w.workspace_id
               AND cm.member_id = $1 AND cm.member_type = 'user'
         ) ORDER BY w.workspace_id FOR UPDATE OF w",
        user_id,
    )
    .fetch_all(&mut *tx)
    .await?;
    let channel_ids = sqlx::query_scalar!(
        "SELECT c.channel_id FROM channels c
         WHERE c.workspace_id = ANY($1)
            OR EXISTS (
                SELECT 1 FROM channel_memberships cm
                WHERE cm.channel_id = c.channel_id
                  AND cm.member_id = $2 AND cm.member_type = 'user'
            ) OR EXISTS (
                SELECT 1 FROM channel_invites ci
                WHERE ci.channel_id = c.channel_id
                  AND (ci.user_id = $2 OR ci.invited_by = $2)
            ) OR EXISTS (
                SELECT 1 FROM approval_delegations ad
                WHERE ad.channel_id = c.channel_id
                  AND (ad.user_id = $2 OR ad.granted_by = $2)
            ) OR EXISTS (
                SELECT 1 FROM bot_event_access bea
                WHERE bea.channel_id = c.channel_id
                  AND bea.subject_kind = 'user' AND bea.subject_id = $2
            ) ORDER BY hashtext(c.channel_id),c.channel_id",
        &workspace_ids,
        user_id,
    )
    .fetch_all(&mut *tx)
    .await?;
    for channel_id in &channel_ids {
        crate::domain::channel_memberships::lock_channel(&mut tx, channel_id).await?;
    }

    // Transfer each owned workspace to the oldest active admin/member. If there
    // is nobody to receive it, archive it instead of leaving an active orphan.
    let workspaces = sqlx::query!(
        "SELECT workspace_id FROM workspace_memberships WHERE user_id = $1 AND role = 'owner' AND status = 'active'",
        user_id,
    ).fetch_all(&mut *tx).await?;
    for row in workspaces {
        let workspace_id: String = row.workspace_id.clone();
        let successor = sqlx::query!(
            "SELECT user_id FROM workspace_memberships
             WHERE workspace_id = $1 AND user_id <> $2 AND status = 'active'
             ORDER BY CASE role WHEN 'admin' THEN 0 WHEN 'member' THEN 1 ELSE 2 END, joined_at LIMIT 1",
            &workspace_id,
            user_id,
        ).fetch_optional(&mut *tx).await?;
        if let Some(successor) = successor {
            let successor_id: String = successor.user_id.clone();
            sqlx::query!(
                "UPDATE workspace_memberships SET role = 'owner' WHERE workspace_id = $1 AND user_id = $2",
                &workspace_id,
                successor_id,
            )
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query!(
                "UPDATE workspaces SET archived_at = NOW() WHERE workspace_id = $1",
                &workspace_id,
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!(
                "UPDATE channels SET archived_at = NOW() WHERE workspace_id = $1",
                &workspace_id,
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    let channels = sqlx::query!(
        "SELECT channel_id FROM channel_memberships WHERE member_id = $1 AND member_type = 'user' AND role = 'owner'",
        user_id,
    ).fetch_all(&mut *tx).await?;
    for row in channels {
        let channel_id: String = row.channel_id.clone();
        let successor = sqlx::query!(
            "SELECT member_id FROM channel_memberships
             WHERE channel_id = $1 AND member_id <> $2 AND member_type = 'user'
             ORDER BY CASE role WHEN 'admin' THEN 0 WHEN 'member' THEN 1 ELSE 2 END, joined_at LIMIT 1",
            &channel_id,
            user_id,
        ).fetch_optional(&mut *tx).await?;
        if let Some(successor) = successor {
            let successor_id: String = successor.member_id.clone();
            sqlx::query!(
                "UPDATE channel_memberships SET role = 'owner' WHERE channel_id = $1 AND member_id = $2",
                &channel_id,
                successor_id,
            )
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query!(
                "UPDATE channels SET archived_at = NOW() WHERE channel_id = $1",
                &channel_id,
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    sqlx::query!(
        "UPDATE bot_accounts SET is_disabled = TRUE WHERE created_by = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM approval_delegations WHERE user_id = $1 OR granted_by = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM bot_event_access WHERE subject_kind = 'user' AND subject_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM ai_data_consents WHERE user_id = $1", user_id,)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM push_subscriptions WHERE user_id = $1", user_id,)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM user_devices WHERE user_id = $1", user_id,)
        .execute(&mut *tx)
        .await?;
    sqlx::query!(
        "DELETE FROM user_blocks WHERE blocker_id = $1 OR blocked_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM friendships WHERE user_id = $1 OR friend_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM channel_invites WHERE user_id = $1 OR invited_by = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM auth_external_identities WHERE user_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM channel_memberships WHERE member_id = $1 AND member_type = 'user'",
        user_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM workspace_memberships WHERE user_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?;

    let deleted_username = format!("deleted_{}", user_id.replace('-', ""));
    sqlx::query!(
        "UPDATE users SET username = $2, email = NULL, password_hash = NULL,
         display_name = 'Deleted User', bio = NULL, avatar_url = NULL,
         is_deleted = TRUE, deleted_at = NOW(), token_version = token_version + 1
         WHERE user_id = $1 AND is_deleted = FALSE",
        user_id,
        deleted_username,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Ok(user_uuid) = user_id.parse::<Uuid>() {
        state.fanout.kick_user(user_uuid);
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct SetPasswordRequest {
    pub new_password: String,
    pub apple: apple_auth::AppleAuthorizationRequest,
}

pub async fn set_password(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<SetPasswordRequest>,
) -> Result<Response, AppError> {
    // Before the Apple check: verifying spends the one-time authorization code.
    if body.new_password.chars().count() < crypto::MIN_PASSWORD_CHARS {
        return Err(AppError::BadRequest(format!(
            "password must be at least {} characters",
            crypto::MIN_PASSWORD_CHARS
        )));
    }
    apple_auth::verify_recent_for_user(&state, &claims.sub, &body.apple).await?;
    auth::install_initial_password(&state, &claims, body.new_password).await
}

#[derive(Deserialize)]
pub struct CreateReportRequest {
    pub target_type: String,
    pub target_id: String,
    pub channel_id: Option<String>,
    pub reason: String,
    pub details: Option<String>,
}

pub async fn create_report(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CreateReportRequest>,
) -> Result<Json<Value>, AppError> {
    if body
        .details
        .as_deref()
        .map(str::chars)
        .map(Iterator::count)
        .unwrap_or(0)
        > 4_000
    {
        return Err(AppError::BadRequest(
            "report details must be 4000 characters or fewer".into(),
        ));
    }
    if !matches!(
        body.reason.as_str(),
        "harassment" | "spam" | "illegal" | "privacy" | "other"
    ) {
        return Err(AppError::BadRequest("invalid report reason".into()));
    }
    let channel_id = if body.target_type == "message" {
        let row = sqlx::query!(
            "SELECT channel_id FROM messages WHERE msg_id = $1 AND is_deleted = FALSE",
            &body.target_id,
        )
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
        Some(row.channel_id.clone())
    } else if body.target_type == "user" {
        if body.target_id == claims.sub {
            return Err(AppError::BadRequest("cannot report yourself".into()));
        }
        let channel_id = body.channel_id.clone().ok_or_else(|| {
            AppError::BadRequest("channel_id is required for a user report".into())
        })?;
        let target_visible = sqlx::query!(
            "SELECT 1 AS present FROM channel_memberships
             WHERE channel_id = $1 AND member_id = $2 AND member_type = 'user'",
            &channel_id,
            &body.target_id,
        )
        .fetch_optional(&state.db)
        .await?
        .is_some();
        if !target_visible {
            return Err(AppError::NotFound);
        }
        Some(channel_id)
    } else {
        return Err(AppError::BadRequest(
            "target_type must be message or user".into(),
        ));
    };
    if let Some(channel_id) = channel_id.as_deref() {
        let member = sqlx::query!(
            "SELECT 1 AS present FROM channel_memberships WHERE channel_id = $1 AND member_id = $2 AND member_type = 'user'",
            channel_id,
            &claims.sub,
        ).fetch_optional(&state.db).await?.is_some();
        if !member {
            return Err(AppError::Forbidden(
                "report target is not visible to you".into(),
            ));
        }
    }
    let report_id = Uuid::new_v4().to_string();
    sqlx::query!(
        "INSERT INTO content_reports (report_id, reporter_id, target_type, target_id, channel_id, reason, details)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        &report_id,
        &claims.sub,
        &body.target_type,
        &body.target_id,
        channel_id,
        &body.reason,
        body.details.as_deref().map(str::trim).filter(|v| !v.is_empty()),
    )
        .execute(&state.db).await?;
    spawn_new_report_alerts(
        state.clone(),
        report_id.clone(),
        body.reason.clone(),
        body.target_type.clone(),
        body.target_id.clone(),
        channel_id,
    );
    Ok(Json(json!({"report_id": report_id, "status": "open"})))
}

fn spawn_new_report_alerts(
    state: AppState,
    report_id: String,
    reason: String,
    target_type: String,
    target_id: String,
    channel_id: Option<String>,
) {
    tokio::spawn(async move {
        let admin_rows = sqlx::query(
            "SELECT user_id FROM users
             WHERE role IN ('admin', 'system_admin')
               AND is_deleted = FALSE
               AND is_suspended = FALSE",
        )
        .fetch_all(&state.db)
        .await;
        if let Ok(rows) = admin_rows {
            let payload = json!({
                "kind": "safety_report",
                "report_id": report_id,
                "reason": reason,
                "target_type": target_type,
                "status": "open",
            });
            for row in rows {
                if let Ok(admin_id) = row.try_get::<String, _>("user_id") {
                    crate::api::notifications::broadcast_user_notification(
                        &state,
                        &admin_id,
                        payload.clone(),
                    )
                    .await;
                }
            }
        }
        if let Some(alert_email) = state.config.moderation_alert_email.as_deref() {
            crate::infra::email::send_safety_report_alert(
                &state.config,
                alert_email,
                &report_id,
                &reason,
                &target_type,
                &target_id,
                channel_id.as_deref(),
            )
            .await;
        }
    });
}

pub async fn list_reports(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    ensure_admin(&claims)?;
    let rows = sqlx::query(
        "SELECT r.report_id, r.reporter_id, r.target_type, r.target_id, r.channel_id,
                r.reason, r.details, r.status, r.resolution, r.resolved_by,
                r.created_at, r.resolved_at,
                COALESCE(m.is_deleted, FALSE) AS target_deleted
         FROM content_reports r
         LEFT JOIN messages m
           ON r.target_type = 'message' AND r.target_id = m.msg_id
         ORDER BY CASE r.status WHEN 'open' THEN 0 WHEN 'reviewing' THEN 1 ELSE 2 END, r.created_at DESC
         LIMIT 200",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Value::Array(
        rows.into_iter()
            .map(|r| {
                let created_at: chrono::DateTime<chrono::Utc> = r.get("created_at");
                let resolved_at: Option<chrono::DateTime<chrono::Utc>> = r.get("resolved_at");
                json!({
                    "report_id": r.get::<String, _>("report_id"),
                    "reporter_id": r.get::<String, _>("reporter_id"),
                    "target_type": r.get::<String, _>("target_type"),
                    "target_id": r.get::<String, _>("target_id"),
                    "channel_id": r.get::<Option<String>, _>("channel_id"),
                    "reason": r.get::<String, _>("reason"),
                    "details": r.get::<Option<String>, _>("details"),
                    "status": r.get::<String, _>("status"),
                    "resolution": r.get::<Option<String>, _>("resolution"),
                    "resolved_by": r.get::<Option<String>, _>("resolved_by"),
                    "target_deleted": r.get::<bool, _>("target_deleted"),
                    "created_at": Some(created_at),
                    "resolved_at": resolved_at,
                })
            })
            .collect(),
    )))
}

#[derive(Deserialize)]
pub struct UpdateReportRequest {
    pub status: String,
    pub resolution: Option<String>,
}

pub async fn update_report(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(report_id): Path<String>,
    Json(body): Json<UpdateReportRequest>,
) -> Result<Json<Value>, AppError> {
    ensure_admin(&claims)?;
    if !matches!(body.status.as_str(), "reviewing" | "resolved" | "dismissed") {
        return Err(AppError::BadRequest("invalid report status".into()));
    }
    let resolved = matches!(body.status.as_str(), "resolved" | "dismissed");
    let has_resolution = body.resolution.is_some();
    let trimmed_resolution = normalize_resolution(body.resolution.as_deref());
    let result = sqlx::query(
        "UPDATE content_reports
         SET status = $2,
             resolution = CASE WHEN $3 THEN $4 ELSE resolution END,
             resolved_by = CASE WHEN $5 THEN $6 ELSE NULL END,
             resolved_at = CASE WHEN $5 THEN NOW() ELSE NULL END
         WHERE report_id = $1",
    )
    .bind(&report_id)
    .bind(&body.status)
    .bind(has_resolution)
    .bind(trimmed_resolution)
    .bind(resolved)
    .bind(&claims.sub)
    .execute(&state.db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({
        "report_id": report_id,
        "status": body.status,
        "resolution": trimmed_resolution,
    })))
}

/// Remove the message targeted by a content report (admin-only moderation action).
/// Marks `messages.is_deleted = TRUE` and broadcasts `message_deleted` to the channel.
pub async fn delete_reported_message(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(report_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    ensure_admin(&claims)?;
    let report = sqlx::query(
        "SELECT target_type, target_id FROM content_reports WHERE report_id = $1",
    )
    .bind(&report_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;

    let target_type: String = report.get("target_type");
    if target_type != "message" {
        return Err(AppError::BadRequest(
            "report target is not a message".into(),
        ));
    }
    let target_id: String = report.get("target_id");

    let deleted_row = sqlx::query(
        "UPDATE messages SET is_deleted = TRUE
         WHERE msg_id = $1 AND is_deleted = FALSE
         RETURNING channel_id",
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(row) = deleted_row {
        let channel_id: String = row.get("channel_id");
        if let Ok(channel_uuid) = Uuid::parse_str(&channel_id) {
            let frame = WireFrame::channel(
                channel_uuid,
                "message_deleted",
                json!({ "msg_id": target_id, "channel_id": channel_id }),
            );
            state.fanout.broadcast_channel(channel_uuid, frame).await;
        }
        return Ok(Json(json!({
            "deleted": true,
            "already_deleted": false,
            "msg_id": target_id,
            "channel_id": channel_id,
        })));
    }

    let existing = sqlx::query("SELECT channel_id, is_deleted FROM messages WHERE msg_id = $1")
        .bind(&target_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let channel_id: String = existing.get("channel_id");
    Ok(Json(json!({
        "deleted": true,
        "already_deleted": true,
        "msg_id": target_id,
        "channel_id": channel_id,
    })))
}

fn normalize_resolution(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|value| !value.is_empty())
}

fn ensure_admin(claims: &Claims) -> Result<(), AppError> {
    if is_admin(claims) {
        Ok(())
    } else {
        Err(AppError::Forbidden("admin only".into()))
    }
}

pub async fn disclosures(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    ensure_channel_member(&state, &channel_id, &claims.sub).await?;
    let rows = sqlx::query!(
        "SELECT b.bot_id, COALESCE(b.display_name, b.username) AS bot_name, b.processor_name,
                b.processor_privacy_url, b.processor_data_use, b.processor_policy_version,
                EXISTS(SELECT 1 AS present FROM ai_data_consents c WHERE c.user_id = $2 AND c.channel_id = $1
                       AND c.bot_id = b.bot_id AND c.policy_version = b.processor_policy_version AND c.revoked_at IS NULL) AS consented
         FROM channel_memberships m JOIN bot_accounts b ON b.bot_id = m.member_id
         WHERE m.channel_id = $1 AND m.member_type = 'bot' AND b.external_processor = TRUE",
        &channel_id,
        &claims.sub,
    ).fetch_all(&state.db).await?;
    Ok(Json(Value::Array(
        rows.into_iter()
            .map(|r| {
                json!({
                    "bot_id": r.bot_id.clone(),
                    "bot_name": r.bot_name.clone().unwrap_or_default(),
                    "provider_name": r.processor_name.clone(),
                    "privacy_url": r.processor_privacy_url.clone(),
                    "data_use": r.processor_data_use.clone(),
                    "policy_version": r.processor_policy_version.clone(),
                    "consented": r.consented.clone().unwrap_or(false),
                })
            })
            .collect(),
    )))
}

pub async fn my_consents(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    let rows = sqlx::query!(
        "SELECT c.channel_id, ch.name AS channel_name, b.bot_id,
                COALESCE(b.display_name,b.username) AS bot_name, b.processor_name,
                b.processor_privacy_url, b.processor_data_use, c.policy_version
         FROM ai_data_consents c
         JOIN channels ch ON ch.channel_id = c.channel_id
         JOIN bot_accounts b ON b.bot_id = c.bot_id
         WHERE c.user_id = $1 AND c.revoked_at IS NULL ORDER BY ch.name, bot_name",
        &claims.sub,
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Value::Array(
        rows.into_iter()
            .map(|r| {
                json!({
                    "channel_id": r.channel_id.clone(),
                    "channel_name": r.channel_name.clone(),
                    "bot_id": r.bot_id.clone(),
                    "bot_name": r.bot_name.clone().unwrap_or_default(),
                    "provider_name": r.processor_name.clone(),
                    "privacy_url": r.processor_privacy_url.clone(),
                    "data_use": r.processor_data_use.clone(),
                    "policy_version": r.policy_version.clone(),
                })
            })
            .collect(),
    )))
}

#[derive(Deserialize)]
pub struct ConsentRequest {
    pub policy_version: String,
}

pub async fn grant_consent(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, bot_id)): Path<(String, String)>,
    Json(body): Json<ConsentRequest>,
) -> Result<Json<Value>, AppError> {
    ensure_channel_member(&state, &channel_id, &claims.sub).await?;
    let current: String = sqlx::query!(
        "SELECT b.processor_policy_version FROM channel_memberships m JOIN bot_accounts b ON b.bot_id = m.member_id
         WHERE m.channel_id = $1 AND m.member_id = $2 AND m.member_type = 'bot' AND b.external_processor = TRUE",
        &channel_id,
        &bot_id,
    ).fetch_optional(&state.db).await?
        .and_then(|r| Some(r.processor_policy_version.clone())).ok_or(AppError::NotFound)?;
    if current != body.policy_version {
        return Err(AppError::Conflict(
            "AI disclosure changed; review the latest version".into(),
        ));
    }
    sqlx::query!(
        "INSERT INTO ai_data_consents (user_id, channel_id, bot_id, policy_version) VALUES ($1,$2,$3,$4)
         ON CONFLICT (user_id, channel_id, bot_id, policy_version) DO UPDATE SET granted_at = NOW(), revoked_at = NULL",
        &claims.sub,
        &channel_id,
        &bot_id,
        &current,
    ).execute(&state.db).await?;
    Ok(Json(json!({"consented": true, "policy_version": current})))
}

pub async fn revoke_consent(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, bot_id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    ensure_channel_member(&state, &channel_id, &claims.sub).await?;
    sqlx::query!(
        "UPDATE ai_data_consents SET revoked_at = NOW() WHERE user_id = $1 AND channel_id = $2 AND bot_id = $3 AND revoked_at IS NULL",
        &claims.sub,
        &channel_id,
        &bot_id,
    ).execute(&state.db).await?;
    Ok(Json(json!({"consented": false})))
}

async fn ensure_channel_member(
    state: &AppState,
    channel_id: &str,
    user_id: &str,
) -> Result<(), AppError> {
    let exists = sqlx::query!(
        "SELECT 1 AS present FROM channel_memberships WHERE channel_id = $1 AND member_id = $2 AND member_type = 'user'",
        channel_id,
        user_id,
    ).fetch_optional(&state.db).await?.is_some();
    if exists {
        Ok(())
    } else {
        Err(AppError::Forbidden("not a channel member".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_resolution;

    #[test]
    fn normalize_resolution_trims_and_drops_empty_values() {
        assert_eq!(normalize_resolution(None), None);
        assert_eq!(normalize_resolution(Some("")), None);
        assert_eq!(normalize_resolution(Some("   \n\t ")), None);
        assert_eq!(
            normalize_resolution(Some("  Removed message and warned sender  ")),
            Some("Removed message and warned sender")
        );
    }
}
