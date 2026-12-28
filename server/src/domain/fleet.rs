//! Fleet view aggregation queries (docs/design/FLEET_VIEW.md). The primary
//! cockpit is user-level; workspace-scoped helpers remain for explicit slices.
//!
//! Read-only SQL for the two Fleet zones — the caller's pending-approval inbox
//! and the bot roster with session/cost rollups. Policy (SEE / may-answer) is
//! deliberately NOT evaluated here: the API layer resolves it per row in Rust,
//! same shape as `api::approval::filter_traces_by_see`. Pending volume is small;
//! pushing policy into SQL isn't worth the coupling.

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// One unresolved permission card in a channel the user is a member of.
pub struct FleetPending {
    pub msg_id: Uuid,
    pub channel_id: Uuid,
    pub channel_name: String,
    pub bot_id: Uuid,
    pub content_data: Value,
    pub created_at: String,
}

/// Unresolved permission cards across every channel of `workspace_id` that
/// `user_id` is a member of, newest first. Membership is the only gate applied
/// here — the caller must still apply SEE + may-answer per row.
pub async fn find_pending_for_user(
    db: &PgPool,
    workspace_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<FleetPending>, sqlx::Error> {
    let rows = sqlx::query_as!(
        crate::infra::db::query_rows::FleetPermissionRow,
        r###"SELECT m.msg_id AS "msg_id!", m.channel_id AS "channel_id!", c.name AS channel_name, m.bot_id AS "sender_id!",
                m.card AS "content_data?", m.created_at AS "created_at!"
         FROM interaction_cards m
         JOIN channels c ON c.channel_id = m.channel_id
         JOIN channel_memberships cm
           ON cm.channel_id = m.channel_id
          AND cm.member_id = $2 AND cm.member_type = 'user'
         WHERE c.workspace_id = $1
           AND m.msg_type = 'permission'
           AND m.state='pending' AND NOT m.is_deleted AND m.expires_at>clock_timestamp()
         ORDER BY m.created_at DESC
         LIMIT 100"###,
        workspace_id.to_string(),
        user_id.to_string(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().filter_map(row_to_fleet_pending).collect())
}

fn row_to_fleet_pending(
    r: crate::infra::db::query_rows::FleetPermissionRow,
) -> Option<FleetPending> {
    Some(FleetPending {
        msg_id: r.msg_id.parse().ok()?,
        channel_id: r.channel_id.parse().ok()?,
        channel_name: r.channel_name,
        bot_id: r.sender_id.parse().ok()?,
        content_data: r.content_data.unwrap_or(Value::Null),
        created_at: r.created_at.to_rfc3339(),
    })
}

/// Unresolved permission cards across ALL channels `user_id` is a member of
/// (every workspace) — feeds the rail badge, which is workspace-agnostic.
/// Same contract as [`find_pending_for_user`]: membership-gated only.
pub async fn find_pending_for_user_all(
    db: &PgPool,
    user_id: Uuid,
) -> Result<Vec<FleetPending>, sqlx::Error> {
    let rows = sqlx::query_as!(
        crate::infra::db::query_rows::FleetPermissionRow,
        r###"SELECT m.msg_id AS "msg_id!", m.channel_id AS "channel_id!", c.name AS channel_name, m.bot_id AS "sender_id!",
                m.card AS "content_data?", m.created_at AS "created_at!"
         FROM interaction_cards m
         JOIN channels c ON c.channel_id = m.channel_id
         JOIN channel_memberships cm
           ON cm.channel_id = m.channel_id
          AND cm.member_id = $1 AND cm.member_type = 'user'
         WHERE m.msg_type = 'permission'
           AND m.state='pending' AND NOT m.is_deleted AND m.expires_at>clock_timestamp()
         ORDER BY m.created_at DESC
         LIMIT 100"###,
        user_id.to_string(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().filter_map(row_to_fleet_pending).collect())
}

/// One bot × channel roster row (before liveness/cost/pending decoration).
pub struct FleetBotRow {
    pub bot_id: Uuid,
    pub channel_id: Uuid,
    pub channel_name: String,
    pub bot_name: String,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
}

/// Every bot that shares a channel with `user_id` inside `workspace_id`.
pub async fn list_fleet_bots(
    db: &PgPool,
    workspace_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<FleetBotRow>, sqlx::Error> {
    let rows = sqlx::query_as!(
        crate::infra::db::query_rows::FleetAgentRow,
        r###"SELECT cm.member_id AS bot_id, cm.channel_id, c.name AS channel_name,
                COALESCE(ba.display_name, ba.username) AS bot_name,
                ba.status_text, ba.status_emoji
         FROM channel_memberships cm
         JOIN channels c ON c.channel_id = cm.channel_id
         JOIN channel_memberships me
           ON me.channel_id = cm.channel_id
          AND me.member_id = $2 AND me.member_type = 'user'
         JOIN bots ba ON ba.bot_id = cm.member_id
         WHERE c.workspace_id = $1 AND cm.member_type = 'bot'
         ORDER BY c.name, bot_name"###,
        workspace_id.to_string(),
        user_id.to_string(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().filter_map(row_to_fleet_bot).collect())
}

/// Every bot that shares any channel with `user_id`, across all workspaces.
/// Channel membership remains the visibility gate; this is not a global bot
/// directory.
pub async fn list_fleet_bots_all(
    db: &PgPool,
    user_id: Uuid,
) -> Result<Vec<FleetBotRow>, sqlx::Error> {
    let rows = sqlx::query_as!(
        crate::infra::db::query_rows::FleetAgentRow,
        r###"SELECT cm.member_id AS bot_id, cm.channel_id, c.name AS channel_name,
                COALESCE(ba.display_name, ba.username) AS bot_name,
                ba.status_text, ba.status_emoji
         FROM channel_memberships cm
         JOIN channels c ON c.channel_id = cm.channel_id
         JOIN channel_memberships me
           ON me.channel_id = cm.channel_id
          AND me.member_id = $1 AND me.member_type = 'user'
         JOIN bots ba ON ba.bot_id = cm.member_id
         WHERE cm.member_type = 'bot'
         ORDER BY c.name, bot_name"###,
        user_id.to_string(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().filter_map(row_to_fleet_bot).collect())
}

fn row_to_fleet_bot(r: crate::infra::db::query_rows::FleetAgentRow) -> Option<FleetBotRow> {
    Some(FleetBotRow {
        bot_id: r.bot_id.parse().ok()?,
        channel_id: r.channel_id.parse().ok()?,
        channel_name: r.channel_name,
        bot_name: r.bot_name.unwrap_or_default(),
        status_text: r.status_text,
        status_emoji: r.status_emoji,
    })
}

/// (busy, idle) live-session counts keyed by `(bot_id, channel_id)`.
/// Same liveness rule as `resource/sessions.rs`: terminated/revoked/expired are
/// closed; of the live ones, `busy` is the connector-reported in-flight status.
pub async fn session_counts(
    db: &PgPool,
    channel_ids: &[String],
) -> Result<std::collections::HashMap<(Uuid, Uuid), (i64, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT b.bot_id, b.scope_id AS channel_id,
                COUNT(*) FILTER (WHERE s.state IN ('running','requires_action')) AS busy,
                COUNT(*) FILTER (WHERE s.state = 'idle') AS idle
         FROM agent_session_bindings b
         JOIN agent_sessions s ON s.session_id = b.session_id
         WHERE b.scope_type = 'channel' AND b.scope_id = ANY($1)
           AND b.detached_at IS NULL AND s.closed_at IS NULL AND b.bot_id=s.bot_id
         GROUP BY b.bot_id, b.scope_id",
        channel_ids,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let bot: Uuid = r.bot_id.parse().ok()?;
            let ch: Uuid = r.channel_id.parse().ok()?;
            Some(((bot, ch), (r.busy.unwrap_or(0), r.idle.unwrap_or(0))))
        })
        .collect())
}

/// Today's (UTC) cost keyed by `(bot_id, channel_id)`.
///
/// `cost_usd` is a cumulative per-session snapshot (see `resource/usage.rs`), so
/// this sums each session's latest snapshot *among today's events*. Sessions
/// spanning midnight therefore attribute their whole cumulative cost to today —
/// a documented P1 approximation, matching the Cost panel's aggregation grain.
pub async fn cost_today(
    db: &PgPool,
    channel_ids: &[String],
) -> Result<std::collections::HashMap<(Uuid, Uuid), f64>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT channel_id, bot_id, SUM(max_cost) AS cost
         FROM (
             SELECT channel_id, bot_id, session_id, MAX(cost_usd) AS max_cost
             FROM bot_usage_events
             WHERE channel_id = ANY($1)
               AND created_at >= date_trunc('day', now() AT TIME ZONE 'utc')
             GROUP BY channel_id, bot_id, session_id
         ) per_session
         GROUP BY channel_id, bot_id",
        channel_ids,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let bot: Uuid = r.bot_id.parse().ok()?;
            let ch: Uuid = r.channel_id.parse().ok()?;
            Some(((bot, ch), r.cost.unwrap_or(0.0)))
        })
        .collect())
}

/// Is `user_id` an *active* member of `workspace_id`? A `pending` membership
/// (an invite not yet accepted) grants no access, matching the rest of the
/// workspace reads (`status = 'active'`); serving Fleet on a pending row would
/// leak the bot roster + pending approvals to an invitee who hasn't joined.
/// Older personal workspaces may still lack an owner membership until their
/// next lookup or channel creation. Accept `workspaces.owner_user_id` as well
/// so their owner can still reach Fleet during that repair window.
pub async fn is_workspace_member(
    db: &PgPool,
    workspace_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT (EXISTS(
            SELECT 1 AS present FROM workspace_memberships
            WHERE workspace_id = $1 AND user_id = $2 AND status = 'active'
        ) OR EXISTS(
            SELECT 1 AS present FROM workspaces
            WHERE workspace_id = $1 AND owner_user_id = $2
        )) AS ok",
        workspace_id.to_string(),
        user_id.to_string(),
    )
    .fetch_one(db)
    .await?;
    Ok(row.ok.unwrap_or(false))
}
