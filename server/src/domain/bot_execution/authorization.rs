//! Live resource policy for Bot principals. A grant authorizes one exact
//! invocation only after the current policy and both channel roles pass.
use cheers_mcp_server::registry::{self, BotPermission};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

use crate::{
    domain::{
        acp_policy,
        bot_event_policy::Capability,
        mcp_approval::{self, Binding, Refusal},
    },
    errors::AppError,
    resource::{self, db_err, permission_denied, resource_error, Principal, PrincipalType},
};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "permission_effect", rename_all = "snake_case")]
pub enum PermissionEffect {
    Deny,
    Ask,
    Allow,
}

pub(crate) type Permissions = BTreeMap<BotPermission, PermissionEffect>;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "turn_profile", rename_all = "snake_case")]
pub enum TurnProfile {
    #[default]
    Default,
    ReadOnly,
    Edit,
    Custom,
}

/// Only human message admission accepts this input. Children receive the
/// parent's *resolved* ceiling, never a new interpretation of its preset.
#[derive(Default)]
pub(crate) struct TurnPolicy {
    pub profile: TurnProfile,
    requested: Permissions,
}

impl TurnPolicy {
    pub fn new(profile: TurnProfile, permissions: Option<Permissions>) -> Result<Self, AppError> {
        if (profile == TurnProfile::Custom) != permissions.is_some() {
            return Err(AppError::BadRequest(
                "turn_permissions is required only for custom turns".into(),
            ));
        }
        let requested = permissions.unwrap_or_default();
        if requested
            .iter()
            .any(|(key, value)| *value == PermissionEffect::Ask && !key.supports_approval())
        {
            return Err(AppError::BadRequest(
                "This operation cannot request approval".into(),
            ));
        }
        Ok(Self { profile, requested })
    }

    fn ceiling(&self, key: BotPermission) -> PermissionEffect {
        use BotPermission::*;
        use PermissionEffect::*;
        match (self.profile, key) {
            (TurnProfile::Default, _) => Allow,
            (TurnProfile::Custom, _) => self.requested.get(&key).copied().unwrap_or(Deny),
            (_, ChannelRead | FilesRead | WorkspaceRead) => Allow,
            (TurnProfile::Edit, MessagesWrite | FilesWrite) => Allow,
            (TurnProfile::Edit, FilesDelete) => Ask,
            _ => Deny,
        }
    }
}

pub(super) const KEYS: [BotPermission; 9] = {
    use BotPermission::*;
    [
        ChannelRead,
        ChannelWrite,
        MessagesWrite,
        FilesRead,
        FilesWrite,
        FilesDelete,
        WorkspaceRead,
        MembershipWrite,
        ProfileWrite,
    ]
};

pub(super) fn resolve(
    key: BotPermission,
    live: &Permissions,
    delegated: bool,
    role: &str,
    ceiling: PermissionEffect,
) -> PermissionEffect {
    effect(
        key,
        live.get(&key).copied(),
        delegated,
        key == BotPermission::FilesDelete,
    )
    .min(ceiling)
    .min(role_limit(key, role))
}

fn role_limit(key: BotPermission, role: &str) -> PermissionEffect {
    use BotPermission::*;
    match key {
        ChannelRead | FilesRead | WorkspaceRead => PermissionEffect::Allow,
        FilesDelete if !resource::role_can_admin(role) => PermissionEffect::Deny,
        _ if resource::role_can_write(role) => PermissionEffect::Allow,
        _ => PermissionEffect::Deny,
    }
}

/// Capture the ceiling in the same transaction as the message and durable
/// offer. A later policy or role promotion cannot expand an existing turn.
pub(crate) async fn snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    bot: Uuid,
    channel: Uuid,
    initiator: Option<Uuid>,
    policy: &TurnPolicy,
    parent: Option<(Uuid, Uuid)>,
) -> Result<(TurnProfile, Value, Option<String>), AppError> {
    let inherited = if let Some((author, execution)) = parent {
        Some(sqlx::query!(
            r#"SELECT profile AS "profile!: TurnProfile", permissions AS "permissions!: sqlx::types::Json<Permissions>", initiator_user_id
            FROM bot_runs WHERE execution_id=$1 AND bot_id=$2 AND channel_id=$3"#,
            execution.to_string(),author.to_string(),channel.to_string()
        ).fetch_one(&mut **tx).await?)
    } else {
        None
    };
    let user = inherited
        .as_ref()
        .and_then(|row| row.initiator_user_id.clone())
        .or_else(|| initiator.map(|id| id.to_string()));
    let row = sqlx::query!(
        r#"SELECT b.permissions AS "permissions!: sqlx::types::Json<Permissions>", m.role, u.role AS "user_role?"
           FROM bots b JOIN channel_memberships m ON m.member_type='bot' AND m.member_id=b.bot_id AND m.channel_id=$2
           LEFT JOIN channel_memberships u ON u.member_type='user' AND u.member_id=$3 AND u.channel_id=m.channel_id
           WHERE b.bot_id=$1"#, bot.to_string(),channel.to_string(),user.as_deref()
    ).fetch_one(&mut **tx).await?;
    let role = match (&user, row.user_role.as_deref()) {
        (None, _) => &row.role,
        (Some(_), Some(role)) => resource::narrower_role(&row.role, role),
        _ => {
            return Err(AppError::Forbidden(
                "delegating user no longer a channel member".into(),
            ))
        }
    };
    let mut resolved = Permissions::new();
    for key in KEYS {
        let ceiling = match &inherited {
            Some(run) => run
                .permissions
                .get(&key)
                .copied()
                .unwrap_or(PermissionEffect::Deny),
            None => policy.ceiling(key),
        };
        resolved.insert(
            key,
            resolve(key, &row.permissions, user.is_some(), role, ceiling),
        );
    }
    Ok((
        inherited.map_or(policy.profile, |row| row.profile),
        json!(resolved),
        user,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyChange {
    permission: BotPermission,
    effect: PermissionEffect,
}

type Denial = (String, String);

fn default_effect(key: BotPermission) -> PermissionEffect {
    match key {
        BotPermission::FilesDelete => PermissionEffect::Ask,
        BotPermission::ChannelRead
        | BotPermission::ChannelWrite
        | BotPermission::MessagesWrite
        | BotPermission::FilesRead
        | BotPermission::FilesWrite
        | BotPermission::WorkspaceRead
        | BotPermission::MembershipWrite
        | BotPermission::ProfileWrite => PermissionEffect::Allow,
    }
}

fn describe(bot: &str, overrides: Value) -> Value {
    let mut defaults = BTreeMap::new();
    for key in KEYS {
        defaults.insert(key, default_effect(key));
    }
    let approvable: Vec<_> = defaults
        .keys()
        .filter(|key| key.supports_approval())
        .collect();
    json!({"bot_id":bot,"permissions":overrides,"defaults":defaults,"approvable":approvable})
}

pub async fn policy(db: &PgPool, bot: &str) -> Result<Value, AppError> {
    let current = sqlx::query_scalar!("SELECT permissions FROM bots WHERE bot_id=$1", bot)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(describe(bot, current))
}

pub async fn update(db: &PgPool, bot: &str, change: PolicyChange) -> Result<Value, AppError> {
    if change.effect == PermissionEffect::Ask && !change.permission.supports_approval() {
        return Err(AppError::BadRequest(
            "This operation cannot request approval".into(),
        ));
    }
    // Merge one typed key under the row lock so simultaneous edits to
    // different groups cannot silently overwrite one another.
    let patch = json!(BTreeMap::from([(change.permission, change.effect)]));
    let mut tx = db.begin().await?;
    let current = sqlx::query_scalar!(
        "UPDATE bots SET permissions=permissions || $2::jsonb WHERE bot_id=$1 RETURNING permissions",
        bot,
        patch
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    // A ticket already fixes the file digest. Invalidate outstanding tickets
    // when an owner now requires a fresh, approved prepare or denies writes.
    if change.permission == BotPermission::FilesWrite && change.effect != PermissionEffect::Allow {
        sqlx::query!(
            "UPDATE agent_file_uploads SET expires_at=NOW()
             WHERE bot_id=$1 AND status='pending' AND expires_at>NOW()",
            bot
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(describe(bot, current))
}

fn effect(
    key: BotPermission,
    configured: Option<PermissionEffect>,
    delegated: bool,
    destructive: bool,
) -> PermissionEffect {
    use PermissionEffect::*;
    match configured.unwrap_or_else(|| default_effect(key)) {
        Deny => Deny,
        Ask if !delegated => Deny,
        Allow if delegated && destructive => Ask,
        other => other,
    }
}

/// Bridge image uploads use the Connector's task_id:content_key as a
/// correlation hint. Only a unique live grant on the authenticated device
/// supplies the execution and user. A stale hint must never become a bot-only call.
pub(crate) async fn upload_principal(
    db: &PgPool,
    bot: Uuid,
    host: Uuid,
    channel: &str,
    client_file_id: &str,
) -> Result<Principal, Denial> {
    let Some((task, _)) = client_file_id.rsplit_once(':') else {
        // Standalone uploads still pass through the delegated-turn guard.
        return Ok(Principal::bot(bot));
    };
    let invalid = || permission_denied("upload requires a unique active task on this host");
    let rows = sqlx::query!(
        "SELECT execution_id, initiator_user_id FROM bot_runs
         WHERE task_id=$1 AND bot_id=$2 AND channel_id=$3 AND host_id=$4
           AND status='accepted' AND terminal_committed_at IS NULL LIMIT 2",
        task,
        bot.to_string(),
        channel,
        host.to_string()
    )
    .fetch_all(db)
    .await
    .map_err(db_err("bridge attachment task"))?;
    let [run] = rows.as_slice() else {
        return Err(invalid());
    };
    let execution = run
        .execution_id
        .as_deref()
        .and_then(|id| id.parse().ok())
        .ok_or_else(invalid)?;
    let user = run
        .initiator_user_id
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(|_| invalid())?;
    Ok(Principal::bot_for(bot, user).for_task(Some(execution)))
}

/// A missing execution cannot stand in for any active delegated Turn. Never
/// infer a user from the latest message or the most recent session.
pub(crate) async fn check<'a>(
    db: &PgPool,
    principal: &Principal,
    name: &'a str,
    params: &Value,
) -> Result<Option<Binding<'a>>, Denial> {
    use BotPermission::*;
    let spec = registry::by_resource(name)
        .ok_or_else(|| resource_error("UNKNOWN_RESOURCE", "unknown resource"))?;
    let key = spec
        .permission()
        .ok_or_else(|| permission_denied("resource has no bot policy"))?;
    let channel = match name {
        "dm.open" | "bot.status.write" | "ui.contract.read" => None,
        _ => Some(resource::uuid_param(params, "channel_id")?),
    };
    let invalid = || permission_denied("bot disabled or missing matching execution identity");
    let (decision, channel) = if let Some(task) = principal.task {
        // MCP resolves once at authentication. Upload tickets and Bridge
        // attachments reconstruct the very same context from their task.
        let run = match principal.execution {
            Some(run) => run,
            None => super::execution_context::ExecutionContext::load(
                db,
                principal.principal_id,
                task,
                channel,
                None,
            )
            .await
            .map_err(db_err("execution context"))?
            .ok_or_else(invalid)?,
        };
        if run.initiator != principal.on_behalf_of
            || run.bot_id != principal.principal_id
            || run.execution_id != task
            || channel.is_some_and(|id| id != run.channel_id)
        {
            return Err(invalid());
        }
        (run.decision(key), Some(run.channel_id))
    } else {
        if principal.on_behalf_of.is_some() {
            return Err(invalid());
        }
        let current = sqlx::query_scalar!(
            r#"SELECT b.permissions AS "permissions!: sqlx::types::Json<Permissions>"
               FROM bots b WHERE b.bot_id=$1 AND NOT b.is_disabled AND NOT EXISTS (
                 SELECT FROM bot_runs active WHERE active.bot_id=b.bot_id
                   AND ($2::varchar IS NULL OR active.channel_id=$2)
                   AND active.status='accepted' AND active.terminal_committed_at IS NULL
               )"#,
            principal.principal_id.to_string(),
            channel.map(|id| id.to_string())
        )
        .fetch_optional(db)
        .await
        .map_err(db_err("standalone bot policy"))?
        .ok_or_else(invalid)?;
        (
            effect(key, current.get(&key).copied(), false, spec.destructive),
            channel,
        )
    };
    if decision == PermissionEffect::Deny {
        return Err(permission_denied(
            "bot resource policy does not allow this operation",
        ));
    }
    if let Some(channel) = channel {
        // A task context already joined both live memberships in this request.
        if principal.task.is_none() {
            let membership = resource::authorize_channel_read(db, principal, channel).await?;
            if role_limit(key, &membership.role) == PermissionEffect::Deny {
                return Err(permission_denied(
                    "channel role does not permit this operation",
                ));
            }
        }
        if let (WorkspaceRead, Some(user)) = (key, principal.on_behalf_of) {
            let owner = resource::uuid_param(params, "bot_id")?;
            let role =
                resource::authorize_channel_read(db, &Principal::user(user), channel).await?;
            if !acp_policy::allows(
                db,
                &owner.to_string(),
                &channel.to_string(),
                &user.to_string(),
                &role.role,
                "workspace/read",
                Capability::Initiate,
            )
            .await
            .unwrap_or(false)
            {
                return Err(permission_denied(
                    "workspace read denied for the delegating user",
                ));
            }
        }
    }
    if decision == PermissionEffect::Allow {
        return Ok(None);
    }
    let (Some(task), Some(approver), Some(channel_id), Some(args)) = (
        principal.task,
        principal.on_behalf_of,
        channel,
        params.as_object(),
    ) else {
        return Err(permission_denied(
            "approval requires a delegated channel execution",
        ));
    };
    Ok(Some(Binding {
        bot_id: principal.principal_id,
        channel_id,
        task: task.to_string(),
        approver,
        resource: name,
        args_hash: mcp_approval::args_hash(args),
    }))
}

pub(crate) async fn enforce(
    db: &PgPool,
    principal: &Principal,
    name: &str,
    params: &Value,
    approval_id: Option<&str>,
) -> Result<(), Denial> {
    if principal.principal_type != PrincipalType::Bot {
        return Ok(());
    }
    if let Some(binding) = check(db, principal, name, params).await? {
        let tool = registry::by_resource(name)
            .and_then(|spec| spec.tool_name())
            .unwrap_or(name);
        if let Err(refusal) = mcp_approval::consume(db, approval_id, &binding).await {
            let message = match refusal {
                Refusal::Missing => format!(
                    "Call request_approval with tool {tool} and these exact arguments as arguments_json, then retry with the returned approval_id."
                ),
                Refusal::NotApproved => "Approval was denied or expired.".into(),
                Refusal::Mismatch => format!("Approval does not match this {tool} call on this task."),
                Refusal::Used => "Approval already used. Each approval allows one call.".into(),
            };
            return Err(resource_error("APPROVAL_REQUIRED", message));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_requires_an_explicit_policy_for_every_target() {
        for spec in registry::catalog() {
            if matches!(spec.resource, "locator.read" | "approval.request") {
                continue;
            }
            let key = spec
                .permission()
                .unwrap_or_else(|| panic!("no policy for {}", spec.resource));
            assert!(KEYS.contains(&key));
            assert_eq!(spec.destructive, key == BotPermission::FilesDelete);
        }
    }
    #[test]
    fn presets_are_closed_and_custom_is_an_explicit_allowlist() {
        use BotPermission::*;
        use PermissionEffect::*;
        let read = TurnPolicy::new(TurnProfile::ReadOnly, None).unwrap();
        let edit = TurnPolicy::new(TurnProfile::Edit, None).unwrap();
        assert_eq!(
            KEYS.map(|key| read.ceiling(key)),
            [Allow, Deny, Deny, Allow, Deny, Deny, Allow, Deny, Deny]
        );
        assert_eq!(
            KEYS.map(|key| edit.ceiling(key)),
            [Allow, Deny, Allow, Allow, Allow, Ask, Allow, Deny, Deny]
        );
        assert!(TurnPolicy::new(TurnProfile::Default, Some(Permissions::new())).is_err());
        assert!(TurnPolicy::new(TurnProfile::Custom, None).is_err());
        assert!(TurnPolicy::new(
            TurnProfile::Custom,
            Some(Permissions::from([(FilesRead, Ask)]))
        )
        .is_err());
        let custom = TurnPolicy::new(
            TurnProfile::Custom,
            Some(Permissions::from([(FilesWrite, Ask)])),
        )
        .unwrap();
        assert_eq!(custom.ceiling(FilesRead), Deny);
        assert_eq!(
            resolve(
                FilesWrite,
                &Permissions::new(),
                true,
                "owner",
                custom.ceiling(FilesWrite)
            ),
            Ask
        );
        assert_eq!(
            resolve(
                FilesWrite,
                &Permissions::from([(FilesWrite, Deny)]),
                true,
                "owner",
                Allow
            ),
            Deny
        );
        assert_eq!(
            resolve(MessagesWrite, &Permissions::new(), true, "readonly", Allow),
            Deny
        );
    }

    #[test]
    fn denial_and_approval_ceilings() {
        use PermissionEffect::*;
        let key = BotPermission::FilesDelete;
        assert_eq!(effect(key, Some(Allow), true, true), Ask);
        assert_eq!(effect(key, Some(Deny), true, true), Deny);
        assert_eq!(effect(key, None, false, true), Deny);
        assert_eq!(effect(key, Some(Allow), false, true), Allow);
        assert_eq!(
            effect(BotPermission::FilesWrite, Some(Ask), false, false),
            Deny
        );
        assert_eq!(
            effect(BotPermission::FilesWrite, Some(Ask), true, false),
            Ask
        );
    }
}
