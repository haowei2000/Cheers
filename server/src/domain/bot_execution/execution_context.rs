//! Request-local execution authority. Rebuild on every mint and every call.
//! Session identity is diagnostic only and never selects a grant.
use super::{
    authorization::{resolve, PermissionEffect, Permissions, TurnProfile, KEYS},
    turns::TurnOrigin,
};
use crate::resource;
use cheers_mcp_server::registry::{self, BotPermission};
use sqlx::{types::Json, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExecutionContext {
    pub bot_id: Uuid,
    pub channel_id: Uuid,
    pub host_id: Option<Uuid>,
    pub turn_id: Uuid,
    pub session_id: Option<Uuid>,
    pub execution_id: Uuid,
    pub initiator: Option<Uuid>,
    pub origin: TurnOrigin,
    pub profile: TurnProfile,
    permissions: [PermissionEffect; KEYS.len()],
}

impl ExecutionContext {
    pub async fn load(
        db: &PgPool,
        bot: Uuid,
        execution: Uuid,
        channel: Option<Uuid>,
        host: Option<Uuid>,
    ) -> Result<Option<Self>, sqlx::Error> {
        let Some(row) = sqlx::query!(
            r#"SELECT r.bot_run_id, r.session_id, r.channel_id, r.host_id, r.initiator_user_id,
                      r.origin AS "origin!: TurnOrigin", r.profile AS "profile!: TurnProfile",
                      r.permissions AS "frozen!: Json<Permissions>", b.permissions AS "live!: Json<Permissions>",
                      m.role, u.role AS "user_role?"
               FROM bot_runs r JOIN bots b ON b.bot_id=r.bot_id AND NOT b.is_disabled
               JOIN channel_memberships m ON m.member_type='bot' AND m.member_id=r.bot_id AND m.channel_id=r.channel_id
               LEFT JOIN channel_memberships u ON u.member_type='user' AND u.member_id=r.initiator_user_id AND u.channel_id=r.channel_id
               WHERE r.execution_id=$1 AND r.bot_id=$2 AND ($3::varchar IS NULL OR r.channel_id=$3)
                 AND ($4::varchar IS NULL OR r.host_id=$4)
                 AND (r.origin NOT IN ('user','bot') OR r.initiator_user_id IS NOT NULL)
                 AND (r.initiator_user_id IS NULL OR u.member_id IS NOT NULL)
                 AND r.status='accepted' AND r.terminal_committed_at IS NULL"#,
            execution.to_string(), bot.to_string(), channel.map(|id| id.to_string()), host.map(|id| id.to_string())
        )
        .fetch_optional(db)
        .await? else { return Ok(None) };
        let role = row
            .user_role
            .as_deref()
            .map_or(row.role.as_str(), |r| resource::narrower_role(&row.role, r));
        let permissions = KEYS.map(|key| {
            resolve(
                key,
                &row.live,
                row.initiator_user_id.is_some(),
                role,
                row.frozen
                    .get(&key)
                    .copied()
                    .unwrap_or(PermissionEffect::Deny),
            )
        });
        let parse = |raw: &str| Uuid::parse_str(raw).map_err(|e| sqlx::Error::Decode(Box::new(e)));
        Ok(Some(Self {
            bot_id: bot,
            execution_id: execution,
            channel_id: parse(&row.channel_id)?,
            host_id: row.host_id.as_deref().map(parse).transpose()?,
            turn_id: parse(&row.bot_run_id)?,
            session_id: row.session_id.as_deref().map(parse).transpose()?,
            initiator: row.initiator_user_id.as_deref().map(parse).transpose()?,
            origin: row.origin,
            profile: row.profile,
            permissions,
        }))
    }

    pub fn decision(&self, key: BotPermission) -> PermissionEffect {
        KEYS.iter()
            .position(|k| *k == key)
            .map_or(PermissionEffect::Deny, |i| self.permissions[i])
    }

    pub fn visible_tool(&self, name: &str, scopes: &std::collections::HashSet<String>) -> bool {
        let Some(spec) = registry::by_tool(name) else {
            return false;
        };
        if !spec.tool.is_some_and(|tool| scopes.contains(tool.scope)) {
            return false;
        }
        match spec.resource {
            "approval.request" => registry::catalog().iter().any(|target| {
                target
                    .permission()
                    .is_some_and(|key| self.decision(key) == PermissionEffect::Ask)
                    && target.tool.is_some_and(|tool| scopes.contains(tool.scope))
            }),
            "locator.read" => [
                BotPermission::ChannelRead,
                BotPermission::FilesRead,
                BotPermission::WorkspaceRead,
            ]
            .iter()
            .any(|key| self.decision(*key) != PermissionEffect::Deny),
            _ => spec
                .permission()
                .is_some_and(|key| self.decision(key) != PermissionEffect::Deny),
        }
    }

    /// OAuth groups several resources under a single scope. Retain only
    /// requested scopes with a reachable target. Recheck that exact target
    /// (including the nested target of request_approval) at dispatch.
    pub fn narrow_scopes(&self, requested: &[&str]) -> String {
        let mut allowed = std::collections::BTreeSet::new();
        for spec in registry::catalog() {
            let (Some(tool), Some(key)) = (spec.tool, spec.permission()) else {
                continue;
            };
            let decision = self.decision(key);
            if decision == PermissionEffect::Deny || !requested.contains(&tool.scope) {
                continue;
            }
            allowed.insert(tool.scope);
            if decision == PermissionEffect::Ask
                && requested.contains(&cheers_mcp_server::SCOPE_WORKSPACE_WRITE)
            {
                allowed.insert(cheers_mcp_server::SCOPE_WORKSPACE_WRITE);
            }
        }
        allowed.into_iter().collect::<Vec<_>>().join(" ")
    }
}
