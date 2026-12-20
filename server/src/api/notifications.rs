//! Durable actionable Notifications inbox and user-scoped delivery.
//!
//! Invitation rows remain the source of truth for actionable state; the
//! `notifications` table indexes delivery routing (`target_uri`, `actor_uri`)
//! and per-user `read_at` state so polling and live delivery both serialize the
//! same [`NotificationDto`].

use axum::{
    extract::{Path, State},
    Extension, Json,
};
use serde::Serialize;
use serde_json::{json, Value};

use std::collections::HashMap;
use uuid::Uuid;

use crate::{
    api::middleware::Claims, app_state::AppState, errors::AppError,
    gateway::realtime::frame::WireFrame,
};

#[derive(Debug, Clone, Serialize)]
pub struct NotificationDto {
    pub id: String,
    /// friend_request | workspace_invite | channel_invite | bot_channel_invite
    pub kind: String,
    pub title: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friendship_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requester_user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requested_additional_dirs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub read_at: Option<String>,
}

fn target_uri_for(item: &NotificationDto) -> String {
    match item.kind.as_str() {
        "friend_request" => item
            .requester_user_id
            .as_deref()
            .map(|id| format!("cheers:user/{id}"))
            .unwrap_or_else(|| format!("cheers:notification/{}", item.id)),
        "workspace_invite" => item
            .workspace_id
            .as_deref()
            .map(|id| format!("cheers:workspace/{id}"))
            .unwrap_or_else(|| format!("cheers:notification/{}", item.id)),
        "channel_invite" => item
            .channel_id
            .as_deref()
            .map(|id| format!("cheers:channel/{id}"))
            .unwrap_or_else(|| format!("cheers:notification/{}", item.id)),
        "bot_channel_invite" => match (item.channel_id.as_deref(), item.bot_id.as_deref()) {
            (Some(ch), Some(bot)) => format!("cheers:channel/{ch}?bot={bot}"),
            (Some(ch), None) => format!("cheers:channel/{ch}"),
            _ => format!("cheers:notification/{}", item.id),
        },
        _ => format!("cheers:notification/{}", item.id),
    }
}

async fn upsert_notification_index(db: &sqlx::PgPool, user_id: &str, item: &NotificationDto) {
    let target_uri = target_uri_for(item);
    let actor_uri = item
        .actor_id
        .as_deref()
        .map(|id| format!("cheers:user/{id}"));
    if let Err(err) = sqlx::query(
        "INSERT INTO notifications (notification_id, user_id, kind, target_uri, actor_uri)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (notification_id) DO NOTHING",
    )
    .bind(&item.id)
    .bind(user_id)
    .bind(&item.kind)
    .bind(&target_uri)
    .bind(actor_uri)
    .execute(db)
    .await
    {
        tracing::warn!(error = %err, notification_id = %item.id, "failed to index notification");
    }
}

/// User-scoped WS only.  Mentions and permission nudges call this helper and
/// choose their own Web Push/APNs kind separately; this prevents the historical
/// bug where every payload passed through `push_notification` became an APNs
/// invitation.
pub async fn broadcast_user_notification(state: &AppState, user_id: &str, data: Value) {
    if let Ok(uid) = Uuid::parse_str(user_id) {
        state
            .fanout
            .broadcast_user(uid, WireFrame::user("notification", data))
            .await;
    }
}

/// Backwards-compatible name for frame-hot-path callers.  Semantics are now
/// intentionally WS-only; Activity delivery uses [`deliver_activity`].
pub async fn push_notification(state: &AppState, user_id: &str, data: Value) {
    broadcast_user_notification(state, user_id, data).await;
}

pub fn spawn_notify_users_ws(state: &AppState, user_ids: Vec<String>, data: Value) {
    if user_ids.is_empty() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        for user_id in user_ids {
            broadcast_user_notification(&state, &user_id, data.clone()).await;
        }
    });
}

fn activity_push_copy(item: &NotificationDto) -> (&'static str, String) {
    match item.kind.as_str() {
        "friend_request" => ("New friend request", "Open Activity to respond".into()),
        "bot_channel_invite" => (
            "Bot invitation needs approval",
            format!(
                "Review the request for {}",
                item.bot_name.as_deref().unwrap_or("your bot")
            ),
        ),
        "channel_invite" => (
            "Channel invitation",
            format!("You're invited to #{}", item.title),
        ),
        _ => (
            "Workspace invitation",
            format!("You're invited to {}", item.title),
        ),
    }
}

/// Deliver one already-durable notification item over all configured transports.
pub async fn deliver_activity(state: &AppState, user_id: &str, item: &NotificationDto) {
    upsert_notification_index(&state.db, user_id, item).await;
    let Ok(uid) = Uuid::parse_str(user_id) else {
        return;
    };
    let (title, body) = activity_push_copy(item);
    crate::notify::push_to_user(
        state,
        uid,
        crate::notify::PushKind::Activity {
            notification_id: item.id.clone(),
            title: title.into(),
            body: body.clone(),
        },
    );
    crate::infra::web_push::spawn_push_to_users(
        state,
        vec![user_id.to_string()],
        json!({
            "kind": "activity",
            "notification_id": item.id,
            "title": title,
            "body": body,
        }),
    );
    state
        .fanout
        .broadcast_user(
            uid,
            WireFrame::user(
                "notification",
                serde_json::to_value(item).unwrap_or(Value::Null),
            ),
        )
        .await;
}

pub async fn resolve_notification(state: &AppState, user_id: &str, notification_id: &str) {
    if let Err(err) = sqlx::query(
        "UPDATE notifications
         SET read_at = COALESCE(read_at, NOW())
         WHERE notification_id = $1 AND user_id = $2",
    )
    .bind(notification_id)
    .bind(user_id)
    .execute(&state.db)
    .await
    {
        tracing::warn!(error = %err, notification_id, "failed to mark resolved notification read");
    }
    if let Ok(uid) = Uuid::parse_str(user_id) {
        state
            .fanout
            .broadcast_user(
                uid,
                WireFrame::user("notification_resolved", json!({ "id": notification_id })),
            )
            .await;
    }
}

pub async fn deliver_notification_by_id(
    state: &AppState,
    user_id: &str,
    notification_id: &str,
) -> Result<(), AppError> {
    if let Some(item) = load_notifications(&state.db, user_id)
        .await?
        .into_iter()
        .find(|item| item.id == notification_id)
    {
        deliver_activity(state, user_id, &item).await;
    }
    Ok(())
}

/// Called whenever a pending workspace membership becomes active. Queued
/// private-channel invitations become visible only now.
pub async fn deliver_unlocked_channel_invites(
    state: &AppState,
    user_id: &str,
    workspace_id: &str,
) -> Result<(), AppError> {
    let items = load_notifications(&state.db, user_id).await?;
    for item in items.into_iter().filter(|item| {
        item.kind == "channel_invite" && item.workspace_id.as_deref() == Some(workspace_id)
    }) {
        deliver_activity(state, user_id, &item).await;
    }
    Ok(())
}

/// Build the canonical durable Activity snapshot. Keeping this at the database
/// seam lets integration tests verify the same DTOs used by REST, WS, Web Push,
/// and APNs rather than reproducing their joins in test-only code.
pub async fn load_notifications(
    db: &sqlx::PgPool,
    user_id: &str,
) -> Result<Vec<NotificationDto>, AppError> {
    let friend_rows = sqlx::query!(
        "SELECT f.friendship_id, f.user_id AS actor_id,
                COALESCE(u.display_name, u.username) AS actor_name,
                f.message,
                f.created_at::text AS created_at,
                b.bot_id AS \"bot_id?\",
                b.display_name AS bot_name
         FROM friendships f
         JOIN users u ON u.user_id = f.user_id
         LEFT JOIN bot_accounts b ON b.bot_id = f.friend_id
         WHERE (f.friend_id = $1 OR (b.created_by = $1 AND b.friend_policy = 'require_approval'))
           AND f.status = 'pending'",
        user_id,
    )
    .fetch_all(db)
    .await?;

    let workspace_rows = sqlx::query!(
        "SELECT w.workspace_id, w.name AS title, wm.role, wm.invited_by AS actor_id,
                COALESCE(iu.display_name, iu.username) AS actor_name,
                wm.invited_at::text AS created_at
         FROM workspace_memberships wm
         JOIN workspaces w ON w.workspace_id = wm.workspace_id
         LEFT JOIN users iu ON iu.user_id = wm.invited_by
         WHERE wm.user_id = $1 AND wm.status = 'pending'",
        user_id,
    )
    .fetch_all(db)
    .await?;

    // Queued two-stage invitations are intentionally hidden until the target
    // has accepted the workspace invitation.
    let channel_rows = sqlx::query!(
        "SELECT c.channel_id, c.workspace_id, c.name AS title, ci.role,
                ci.invited_by AS actor_id,
                COALESCE(iu.display_name, iu.username) AS actor_name,
                ci.invited_at::text AS created_at
         FROM channel_invites ci
         JOIN channels c ON c.channel_id = ci.channel_id
         JOIN workspace_memberships wm
           ON wm.workspace_id = c.workspace_id
          AND wm.user_id = ci.user_id AND wm.status = 'active'
         LEFT JOIN users iu ON iu.user_id = ci.invited_by
         WHERE ci.user_id = $1",
        user_id,
    )
    .fetch_all(db)
    .await?;

    let bot_rows = sqlx::query!(
        "SELECT bci.channel_id, c.workspace_id, c.name AS title, bci.bot_id,
                COALESCE(b.display_name, b.username) AS bot_name, bci.role,
                bci.invited_by AS actor_id,
                COALESCE(iu.display_name, iu.username) AS actor_name,
                bci.cwd, bci.additional_dirs, bci.invited_at::text AS created_at
         FROM bot_channel_invites bci
         JOIN channels c ON c.channel_id = bci.channel_id
         JOIN bot_accounts b ON b.bot_id = bci.bot_id
         LEFT JOIN users iu ON iu.user_id = bci.invited_by
         WHERE bci.owner_user_id = $1",
        user_id,
    )
    .fetch_all(db)
    .await?;

    let mut items = Vec::with_capacity(
        friend_rows.len() + workspace_rows.len() + channel_rows.len() + bot_rows.len(),
    );
    for row in friend_rows {
        let friendship_id: String = row.friendship_id.clone();
        let actor_id: String = row.actor_id.clone();
        let actor_name: Option<String> = row.actor_name.clone();
        let bot_name: Option<String> = row.bot_name.clone();
        let bot_id: Option<String> = row.bot_id.clone();
        let title = if let Some(ref bname) = bot_name {
            format!(
                "{} 申请添加 Bot [{}] 为好友",
                actor_name.as_deref().unwrap_or("Someone"),
                bname
            )
        } else {
            actor_name.clone().unwrap_or_else(|| "Someone".into())
        };
        items.push(NotificationDto {
            id: format!("friend:{friendship_id}"),
            kind: "friend_request".into(),
            title,
            actor_id: Some(actor_id.clone()),
            actor_name,
            created_at: row.created_at.clone(),
            friendship_id: Some(friendship_id),
            workspace_id: None,
            channel_id: None,
            requester_user_id: Some(actor_id),
            bot_id,
            bot_name,
            role: None,
            requested_cwd: None,
            requested_additional_dirs: Vec::new(),
            message: row.message.clone(),
            read_at: None,
        });
    }
    for row in workspace_rows {
        let workspace_id: String = row.workspace_id.clone();
        items.push(NotificationDto {
            id: format!("workspace:{workspace_id}"),
            kind: "workspace_invite".into(),
            title: row.title.clone(),
            actor_id: row.actor_id.clone(),
            actor_name: row.actor_name.clone(),
            created_at: row.created_at.clone(),
            friendship_id: None,
            workspace_id: Some(workspace_id),
            channel_id: None,
            requester_user_id: None,
            bot_id: None,
            bot_name: None,
            role: Some(row.role.clone()),
            requested_cwd: None,
            requested_additional_dirs: Vec::new(),
            message: None,
            read_at: None,
        });
    }
    for row in channel_rows {
        let channel_id: String = row.channel_id.clone();
        items.push(NotificationDto {
            id: format!("channel:{channel_id}"),
            kind: "channel_invite".into(),
            title: row.title.clone(),
            actor_id: row.actor_id.clone(),
            actor_name: row.actor_name.clone(),
            created_at: row.created_at.clone(),
            friendship_id: None,
            workspace_id: Some(row.workspace_id.clone()),
            channel_id: Some(channel_id),
            requester_user_id: None,
            bot_id: None,
            bot_name: None,
            role: Some(row.role.clone()),
            requested_cwd: None,
            requested_additional_dirs: Vec::new(),
            message: None,
            read_at: None,
        });
    }
    for row in bot_rows {
        let channel_id: String = row.channel_id.clone();
        let bot_id: String = row.bot_id.clone();
        let dirs: Value = row.additional_dirs.clone();
        items.push(NotificationDto {
            id: format!("bot-channel:{channel_id}:{bot_id}"),
            kind: "bot_channel_invite".into(),
            title: row.title.clone(),
            actor_id: Some(row.actor_id.clone()),
            actor_name: row.actor_name.clone(),
            created_at: row.created_at.clone(),
            friendship_id: None,
            workspace_id: Some(row.workspace_id.clone()),
            channel_id: Some(channel_id),
            requester_user_id: None,
            bot_id: Some(bot_id),
            bot_name: row.bot_name.clone(),
            role: Some(row.role.clone()),
            requested_cwd: row.cwd.clone(),
            requested_additional_dirs: dirs
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            message: None,
            read_at: None,
        });
    }
    if !items.is_empty() {
        let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let read_rows: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT notification_id, read_at::text
             FROM notifications
             WHERE user_id = $1 AND notification_id = ANY($2)",
        )
        .bind(user_id)
        .bind(&ids)
        .fetch_all(db)
        .await?;
        let read_map: HashMap<String, Option<String>> = read_rows.into_iter().collect();
        for item in &mut items {
            if let Some(read_at) = read_map.get(&item.id) {
                item.read_at = read_at.clone();
            }
        }
    }
    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(items)
}

pub async fn list_notifications(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Vec<NotificationDto>>, AppError> {
    Ok(Json(load_notifications(&state.db, &claims.sub).await?))
}

/// POST /api/v1/notifications/:notification_id/read
pub async fn mark_notification_read(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(notification_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    sqlx::query(
        "UPDATE notifications
         SET read_at = COALESCE(read_at, NOW())
         WHERE notification_id = $1 AND user_id = $2",
    )
    .bind(&notification_id)
    .bind(&claims.sub)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "id": notification_id, "read": true })))
}

/// POST /api/v1/notifications/read-all
pub async fn mark_all_notifications_read(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    let result = sqlx::query(
        "UPDATE notifications
         SET read_at = NOW()
         WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(&claims.sub)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "updated": result.rows_affected() })))
}
