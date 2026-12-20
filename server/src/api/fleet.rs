//! Fleet view: global `GET /fleet` plus the retained workspace-scoped
//! `GET /workspaces/:workspace_id/fleet` (docs/design/FLEET_VIEW.md).
//!
//! The primary response is user-level and bot-centric: it answers "who is
//! waiting on me?" and "what is my fleet doing?" across every accessible
//! workspace. The retained workspace route uses the same policy checks for
//! consumers that intentionally need one slice.
//!
//! SECURITY: policy errors drop affected rows, matching the in-channel live
//! fanout's fail-closed policy reads. A DB hiccup must not reveal every pending
//! approval in the workspace to every member.

use axum::{
    extract::{Path, Query, State},
    Extension, Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use uuid::Uuid;

use std::collections::HashMap;

use crate::{
    api::{
        approval::{channel_role, user_id},
        bots::is_admin,
        middleware::Claims,
    },
    app_state::AppState,
    domain::{
        approval,
        bot_event_policy::{self, AccessBatch, Capability},
        fleet,
    },
    errors::AppError,
};

#[derive(Deserialize)]
pub struct FleetAuditQuery {
    pub cursor: Option<chrono::DateTime<chrono::Utc>>,
    pub bot_id: Option<String>,
    pub host_id: Option<String>,
    pub event_type: Option<String>,
    pub limit: Option<i64>,
}

/// Resolve (may_see, may_answer) for one pending card — the same SEE gate and
/// 3-way answer compose as `resolve_permission`. Fail-closed on errors.
///
/// One operation-local batch shares rule/group reads across cards and both gates.
/// Platform admins bypass SEE only; answering still requires a real approver or
/// an explicit RESPOND grant.
async fn see_and_answer(
    state: &AppState,
    p: &crate::domain::fleet::FleetPending,
    uid: Uuid,
    role: &str,
    is_platform_admin: bool,
    access: &mut AccessBatch<'_>,
) -> (bool, bool) {
    let bot_id = p.bot_id.to_string();
    let channel_id = p.channel_id.to_string();
    let user_id = uid.to_string();
    let may_see = access
        .may_see(
            &bot_id,
            &channel_id,
            &user_id,
            role,
            is_platform_admin,
            bot_event_policy::EV_PERMISSION_REQUEST,
        )
        .await
        .unwrap_or(false);
    if !may_see {
        return (false, false);
    }
    let op_kind = p
        .content_data
        .get("tool")
        .and_then(|t| t.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("*");
    let actionable = approval::is_approver(&state.db, p.bot_id, p.channel_id, uid, op_kind)
        .await
        .unwrap_or(false)
        || access
            .allows(
                &bot_id,
                &channel_id,
                &user_id,
                role,
                bot_event_policy::EV_PERMISSION_REQUEST,
                Capability::Respond,
            )
            .await
            .unwrap_or(false);
    (true, actionable)
}

/// The caller's role in `channel_id`, read once per channel per request. `None`
/// when the caller is not a member (or the read failed) — the card is skipped.
async fn cached_channel_role(
    state: &AppState,
    roles: &mut HashMap<Uuid, String>,
    channel_id: Uuid,
    uid: Uuid,
) -> Option<String> {
    if let Some(role) = roles.get(&channel_id) {
        return Some(role.clone());
    }
    let role = channel_role(state, channel_id, uid).await.ok()?;
    roles.insert(channel_id, role.clone());
    Some(role)
}

// ── GET /fleet/badge ─────────────────────────────────────────────────────────

/// Workspace-agnostic count of pending approvals the caller may answer —
/// feeds the rail badge. Cheap by construction: pending volume is small.
pub async fn get_fleet_badge(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    let uid = user_id(&claims)?;
    let pending = fleet::find_pending_for_user_all(&state.db, uid).await?;
    let mut access = AccessBatch::new(&state.db);
    let admin = is_admin(&claims);
    let mut roles: HashMap<Uuid, String> = HashMap::new();
    let mut count: i64 = 0;
    for p in pending {
        let Some(role) = cached_channel_role(&state, &mut roles, p.channel_id, uid).await else {
            continue;
        };
        let (_, actionable) = see_and_answer(&state, &p, uid, &role, admin, &mut access).await;
        if actionable {
            count += 1;
        }
    }
    Ok(Json(json!({ "count": count })))
}

// ── GET /workspaces/:workspace_id/fleet ─────────────────────────────────────

pub async fn get_fleet(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(workspace_id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let uid = user_id(&claims)?;
    if !fleet::is_workspace_member(&state.db, workspace_id, uid).await? {
        return Err(AppError::Forbidden("not a workspace member".into()));
    }

    build_fleet(&state, uid, is_admin(&claims), Some(workspace_id)).await
}

/// Workspace-agnostic fleet for the primary Fleet page. Visibility remains
/// channel-membership scoped; this does not expose a global bot directory.
pub async fn get_fleet_all(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    let uid = user_id(&claims)?;
    build_fleet(&state, uid, is_admin(&claims), None).await
}

/// Every registered host belonging to a bot the caller may manage.
/// Shared bots remain visible in the roster, but their device and credential
/// metadata never crosses this owner/admin boundary.
pub async fn list_hosts_all(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, AppError> {
    let admin = is_admin(&claims);
    // A revoked pending host never held a credential and is not a runtime
    // location — it is an abandoned pairing attempt, kept only until the reaper
    // clears it with its code (up to a day). Listing it as a device is noise, and
    // replacing a code in the setup wizard leaves one behind every time. The
    // management audit log keeps the trail.
    let rows = sqlx::query(
        "SELECT uh.host_id, bhb.bot_id,
                COALESCE(b.display_name, b.username) AS bot_name,
                b.username AS bot_username, uh.device_name, bhb.agent_type,
                uh.credential_prefix,
                CASE WHEN uh.status = 'pending' THEN 'pending' ELSE bhb.status END AS status,
                uh.connector_version,
                uh.last_seen_at, uh.connected_at, uh.created_at,
                COALESCE(bhb.revoked_at, uh.revoked_at) AS revoked_at,
                uh.mcp_connection_state, uh.mcp_state_updated_at,
                uh.mcp_connected_at, uh.mcp_last_seen_at
         FROM user_hosts uh
         JOIN bot_host_bindings bhb ON bhb.host_id = uh.host_id
         JOIN bot_accounts b ON b.bot_id = bhb.bot_id
         WHERE ($1 OR uh.owner_user_id = $2 OR b.created_by = $2)
           AND NOT (uh.status = 'pending' AND COALESCE(bhb.revoked_at, uh.revoked_at) IS NOT NULL)
         ORDER BY uh.created_at DESC",
    )
    .bind(admin)
    .bind(&claims.sub)
    .fetch_all(&state.db)
    .await?;

    let mut hosts = Vec::with_capacity(rows.len());
    for row in rows {
        let host_id: String = row.try_get("host_id")?;
        let bot_id: String = row.try_get("bot_id")?;
        let bot_name: Option<String> = row.try_get("bot_name")?;
        let bot_username: String = row.try_get("bot_username")?;
        let device_name: String = row.try_get("device_name")?;
        let agent_type: String = row.try_get("agent_type")?;
        let credential_prefix: Option<String> = row.try_get("credential_prefix")?;
        let status: String = row.try_get("status")?;
        let connector_version: Option<String> = row.try_get("connector_version")?;
        let last_seen_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("last_seen_at")?;
        let connected_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("connected_at")?;
        let created_at: chrono::DateTime<chrono::Utc> = row.try_get("created_at")?;
        let revoked_at: Option<chrono::DateTime<chrono::Utc>> = row.try_get("revoked_at")?;
        let mcp_connection_state: String = row.try_get("mcp_connection_state")?;
        let mcp_state_updated_at: chrono::DateTime<chrono::Utc> =
            row.try_get("mcp_state_updated_at")?;
        let mcp_connected_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("mcp_connected_at")?;
        let mcp_last_seen_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("mcp_last_seen_at")?;
        let online = match Uuid::parse_str(&bot_id) {
            Ok(id) => state.bot_locator.is_online(id).await,
            Err(_) => false,
        } && status == "active"
            && revoked_at.is_none();
        hosts.push(json!({
            "host_id": host_id,
            "bot_id": bot_id,
            "bot_name": bot_name.unwrap_or_default(),
            "bot_username": bot_username,
            "device_name": device_name,
            "agent_type": agent_type,
            "credential_prefix": credential_prefix.unwrap_or_default(),
            "status": status,
            "online": online,
            "connector_version": connector_version,
            "last_seen_at": last_seen_at,
            "connected_at": connected_at,
            "created_at": Some(created_at),
            "revoked_at": revoked_at,
            "mcp_connection_state": mcp_connection_state,
            "mcp_state_updated_at": Some(mcp_state_updated_at),
            "mcp_connected_at": mcp_connected_at,
            "mcp_last_seen_at": mcp_last_seen_at,
        }));
    }
    Ok(Json(json!({ "hosts": hosts })))
}

/// Owner/admin-only, cursor-paginated audit across every manageable bot.
pub async fn list_audit_all(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Query(query): Query<FleetAuditQuery>,
) -> Result<Json<Value>, AppError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 250);
    // Each source contributes at most its newest `limit + 1` matching rows, read
    // in order from a (bot_id, created_at) index, and only then are the sources
    // merged. Sorting the whole union instead scanned every logged event of every
    // bot (acp_event_log grows with all agent activity) on each Fleet load.
    // Every filter is applied inside each source so the per-source cap stays exact.
    let rows = sqlx::query!(
        r#"WITH visible AS (
           SELECT bot_id FROM bot_accounts
           WHERE ($1 OR created_by = $2) AND ($4::text IS NULL OR bot_id = $4)
         )
         SELECT source AS "source?", event_id AS "event_id?", event_type AS "event_type?",
                bot_id AS "bot_id?", host_id AS "host_id?", actor_id AS "actor_id?",
                detail AS "detail?", created_at AS "created_at?"
         FROM (
           (SELECT 'management'::text AS source, a.id AS event_id, a.event_type,
                   a.bot_id, a.host_id, a.actor_id, a.detail, a.created_at
            FROM audit_bot_management a
            WHERE ($1 OR a.actor_id = $2 OR EXISTS (
                    SELECT 1 AS present FROM bot_accounts b
                    WHERE b.bot_id = a.bot_id AND b.created_by = $2))
              AND ($3::timestamptz IS NULL OR a.created_at < $3)
              AND ($4::text IS NULL OR a.bot_id = $4)
              AND ($5::text IS NULL OR a.host_id = $5)
              AND ($6::text IS NULL OR a.event_type = $6)
            ORDER BY a.created_at DESC, a.id DESC
            LIMIT $7)
           UNION ALL
           (SELECT 'connection', e.event_id, e.event_type, e.bot_id, NULL, NULL,
                   e.detail, e.created_at
            FROM visible v CROSS JOIN LATERAL (
              SELECT e.id::text AS event_id, 'connection.' || e.event AS event_type,
                     e.bot_id, jsonb_build_object('stream', e.stream, 'reason', e.reason,
                     'connection_id', e.connection_id) AS detail, e.created_at
              FROM bot_connection_events e
              WHERE e.bot_id = v.bot_id AND $5::text IS NULL
                AND ($3::timestamptz IS NULL OR e.created_at < $3)
                AND ($6::text IS NULL OR 'connection.' || e.event = $6)
              ORDER BY e.created_at DESC, e.id::text DESC
              LIMIT $7) e)
           UNION ALL
           (SELECT 'acp', l.event_id, l.event_type, l.bot_id, NULL, NULL,
                   l.detail, l.created_at
            FROM visible v CROSS JOIN LATERAL (
              SELECT l.id::text AS event_id, l.name AS event_type, l.bot_id,
                     jsonb_build_object('home', l.home, 'channel_id', l.channel_id,
                     'session_id', l.session_id, 'payload', l.payload) AS detail,
                     l.created_at
              FROM acp_event_log l
              WHERE l.bot_id = v.bot_id AND $5::text IS NULL
                AND ($3::timestamptz IS NULL OR l.created_at < $3)
                AND ($6::text IS NULL OR l.name = $6)
              ORDER BY l.created_at DESC, l.id::text DESC
              LIMIT $7) l)
           UNION ALL
           (SELECT 'approval', a.event_id, a.event_type, a.bot_id, NULL, a.actor_id,
                   a.detail, a.created_at
            FROM visible v CROSS JOIN LATERAL (
              SELECT a.id AS event_id, 'approval.' || a.event_type AS event_type,
                     a.bot_id, a.actor_id, jsonb_build_object('channel_id', a.channel_id,
                     'request_id', a.request_id, 'decision', a.decision,
                     'detail', a.detail) AS detail, a.created_at
              FROM audit_approvals a
              WHERE a.bot_id = v.bot_id AND $5::text IS NULL
                AND ($3::timestamptz IS NULL OR a.created_at < $3)
                AND ($6::text IS NULL OR 'approval.' || a.event_type = $6)
              ORDER BY a.created_at DESC, a.id DESC
              LIMIT $7) a)
         ) events
         ORDER BY created_at DESC, event_id DESC
         LIMIT $7"#,
        is_admin(&claims),
        &claims.sub,
        query.cursor,
        query.bot_id,
        query.host_id,
        query.event_type,
        limit + 1,
    )
    .fetch_all(&state.db)
    .await?;

    let has_more = rows.len() as i64 > limit;
    let events: Vec<Value> = rows
        .into_iter()
        .take(limit as usize)
        .map(|row| {
            json!({
                "id": row.event_id.clone().unwrap_or_default(),
                "source": row.source.clone().unwrap_or_default(),
                "event_type": row.event_type.clone().unwrap_or_default(),
                "bot_id": row.bot_id.clone(),
                "host_id": row.host_id.clone(),
                "actor_id": row.actor_id.clone(),
                "detail": row.detail.clone().unwrap_or(Value::Null),
                "created_at": row.created_at.clone().map(|v| v.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect();
    let next_cursor = if has_more {
        events
            .last()
            .and_then(|event| event.get("created_at"))
            .cloned()
    } else {
        None
    };
    Ok(Json(
        json!({ "events": events, "next_cursor": next_cursor }),
    ))
}

async fn build_fleet(
    state: &AppState,
    uid: Uuid,
    admin: bool,
    workspace_id: Option<Uuid>,
) -> Result<Json<Value>, AppError> {
    // ── Zone A: pending approvals (SEE-gated, flagged with may-answer) ──────
    let pending = match workspace_id {
        Some(workspace_id) => fleet::find_pending_for_user(&state.db, workspace_id, uid).await?,
        None => fleet::find_pending_for_user_all(&state.db, uid).await?,
    };
    let mut access = AccessBatch::new(&state.db);
    // Channel roles are shared by both policy checks below; resolve each once.
    let mut roles: HashMap<Uuid, String> = HashMap::new();
    let mut approvals: Vec<Value> = Vec::with_capacity(pending.len());
    let mut pending_counts: HashMap<(Uuid, Uuid), i64> = HashMap::new();
    for p in pending {
        let Some(role) = cached_channel_role(state, &mut roles, p.channel_id, uid).await else {
            continue;
        };
        // SEE gate — fail-closed: on error, drop the row (see module docs).
        let (may_see, actionable) = see_and_answer(state, &p, uid, &role, admin, &mut access).await;
        if !may_see {
            continue;
        }
        *pending_counts.entry((p.bot_id, p.channel_id)).or_insert(0) += 1;
        approvals.push(json!({
            "message_id": p.msg_id.to_string(),
            "channel_id": p.channel_id.to_string(),
            "channel_name": p.channel_name,
            "bot_id": p.bot_id.to_string(),
            "created_at": p.created_at,
            "actionable": actionable,
            "content_data": p.content_data,
        }));
    }

    // ── Zone B: bot roster with liveness / sessions / cost decoration ───────
    let bots = match workspace_id {
        Some(workspace_id) => fleet::list_fleet_bots(&state.db, workspace_id, uid).await?,
        None => fleet::list_fleet_bots_all(&state.db, uid).await?,
    };
    let channel_ids: Vec<String> = {
        let mut ids: Vec<String> = bots.iter().map(|b| b.channel_id.to_string()).collect();
        ids.sort();
        ids.dedup();
        ids
    };
    let sessions = fleet::session_counts(&state.db, &channel_ids).await?;
    let costs = fleet::cost_today(&state.db, &channel_ids).await?;
    // Liveness once per unique bot (a bot may sit in several channels).
    let mut online: HashMap<Uuid, bool> = HashMap::new();
    for b in &bots {
        if let std::collections::hash_map::Entry::Vacant(e) = online.entry(b.bot_id) {
            e.insert(state.bot_locator.is_online(b.bot_id).await);
        }
    }

    // The personal cockpit is bot-centric: include owned bots even before they
    // join a channel and collapse every bot×channel row into one bot summary.
    if workspace_id.is_none() {
        let catalog = sqlx::query!(
            "SELECT b.bot_id, COALESCE(b.display_name, b.username) AS bot_name,
                    b.username, b.created_by, b.is_disabled, b.status_text, b.status_emoji
             FROM bot_accounts b
             WHERE $2 OR b.created_by = $1 OR EXISTS (
               SELECT 1 AS present FROM channel_memberships bcm
               JOIN channel_memberships me ON me.channel_id = bcm.channel_id
               WHERE bcm.member_id = b.bot_id AND bcm.member_type = 'bot'
                 AND me.member_id = $1 AND me.member_type = 'user'
             )
             ORDER BY bot_name",
            uid.to_string(),
            admin,
        )
        .fetch_all(&state.db)
        .await?;
        let host_counts: HashMap<String, i64> = sqlx::query(
            "SELECT bhb.bot_id, COUNT(*) FILTER (WHERE COALESCE(bhb.revoked_at, uh.revoked_at) IS NULL) AS count
             FROM bot_host_bindings bhb
             JOIN user_hosts uh ON uh.host_id = bhb.host_id
             JOIN bot_accounts b ON b.bot_id = bhb.bot_id
             WHERE $2 OR uh.owner_user_id = $1 OR b.created_by = $1
             GROUP BY bhb.bot_id",
        )
        .bind(uid.to_string())
        .bind(admin)
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .filter_map(|row| {
            let bot_id: String = row.try_get("bot_id").ok()?;
            let count: i64 = row.try_get("count").ok()?;
            Some((bot_id, count))
        })
        .collect();

        let mut bot_rows: HashMap<Uuid, Vec<&crate::domain::fleet::FleetBotRow>> = HashMap::new();
        for row in &bots {
            bot_rows.entry(row.bot_id).or_default().push(row);
        }
        let mut summaries = Vec::with_capacity(catalog.len());
        let mut online_count = 0_i64;
        let mut working_count = 0_i64;
        let mut offline_count = 0_i64;
        for row in catalog {
            let bot_id_s: String = row.bot_id.clone();
            let Ok(bot_id) = Uuid::parse_str(&bot_id_s) else {
                continue;
            };
            let rows = bot_rows.get(&bot_id).cloned().unwrap_or_default();
            let mut busy = 0_i64;
            let mut idle = 0_i64;
            let mut cost = 0.0_f64;
            let mut pending = 0_i64;
            let mut channels = Vec::new();
            for item in rows {
                let key = (item.bot_id, item.channel_id);
                let counts = sessions.get(&key).copied().unwrap_or((0, 0));
                busy += counts.0;
                idle += counts.1;
                cost += costs.get(&key).copied().unwrap_or(0.0);
                pending += pending_counts.get(&key).copied().unwrap_or(0);
                channels.push(json!({
                    "channel_id": item.channel_id.to_string(),
                    "channel_name": item.channel_name,
                }));
            }
            let is_online = match online.get(&bot_id).copied() {
                Some(value) => value,
                None => state.bot_locator.is_online(bot_id).await,
            };
            if !is_online {
                offline_count += 1;
            } else if busy > 0 {
                working_count += 1;
            } else {
                online_count += 1;
            }
            let can_manage =
                admin || row.created_by.clone().as_deref() == Some(uid.to_string().as_str());
            summaries.push(json!({
                "bot_id": bot_id_s,
                "bot_name": row.bot_name.clone().unwrap_or_default(),
                "username": row.username.clone(),
                "can_manage": can_manage,
                "relationship": if can_manage { "mine" } else { "shared" },
                "is_disabled": row.is_disabled.clone(),
                "online": is_online,
                "busy_sessions": busy,
                "idle_sessions": idle,
                "status_text": row.status_text.clone(),
                "status_emoji": row.status_emoji.clone(),
                "cost_today_usd": cost,
                "pending_count": pending,
                "host_count": host_counts.get(&bot_id_s).copied().unwrap_or(0),
                "channels": channels,
            }));
        }
        return Ok(Json(json!({
            "summary": {
                "online": online_count,
                "working": working_count,
                "offline": offline_count,
                "waiting": approvals.iter().filter(|item| item.get("actionable") == Some(&Value::Bool(true))).count(),
            },
            "approvals": approvals,
            "bots": summaries,
        })));
    }
    let bots_json: Vec<Value> = bots
        .iter()
        .map(|b| {
            let key = (b.bot_id, b.channel_id);
            let (busy, idle) = sessions.get(&key).copied().unwrap_or((0, 0));
            json!({
                "bot_id": b.bot_id.to_string(),
                "bot_name": b.bot_name,
                "channel_id": b.channel_id.to_string(),
                "channel_name": b.channel_name,
                "online": online.get(&b.bot_id).copied().unwrap_or(false),
                "busy_sessions": busy,
                "idle_sessions": idle,
                "status_text": b.status_text,
                "status_emoji": b.status_emoji,
                "cost_today_usd": costs.get(&key).copied().unwrap_or(0.0),
                "pending_count": pending_counts.get(&key).copied().unwrap_or(0),
            })
        })
        .collect();

    Ok(Json(json!({ "approvals": approvals, "bots": bots_json })))
}
