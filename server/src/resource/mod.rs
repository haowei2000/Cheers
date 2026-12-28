pub mod activity;
pub mod activity_stacks;
pub mod artifact_backfill;
pub mod artifact_store;
mod artifact_views;
pub mod artifacts;
pub mod bot_status;
pub mod channel_info;
pub mod channel_profile;
pub mod commands;
pub mod context;
pub mod dms;
pub mod files;
pub mod fs;
pub mod idempotency;
pub mod members;
pub mod messages;
pub mod plan;
pub mod sessions;
pub mod tags;
pub mod task_claims;
pub mod uploads;
pub mod usage;
pub mod voice;

use serde_json::{json, Value};
use sqlx::{Executor, PgConnection, PgPool, Postgres, Transaction};
use std::sync::Arc;
use uuid::Uuid;

use crate::gateway::registry::BotLocator;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalType {
    User,
    Bot,
}

impl PrincipalType {
    pub fn as_member_type(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Bot => "bot",
        }
    }

    pub fn as_sender_type(self) -> &'static str {
        self.as_member_type()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Principal {
    pub principal_type: PrincipalType,
    pub principal_id: Uuid,
    /// A bot working on this user's task: every channel check uses the lower
    /// of the bot's and the user's role there, and the user must be a member.
    /// It only narrows; the bot never gains what the user has and it lacks.
    pub on_behalf_of: Option<Uuid>,
    /// The task execution a task-bound token serves. Work that outlives the call, such as an
    /// upload ticket, must stop when this task does.
    pub task: Option<Uuid>,
    pub(crate) execution: Option<crate::domain::bot_execution::execution_context::ExecutionContext>,
}

impl Principal {
    pub fn bot(bot_id: Uuid) -> Self {
        Self {
            principal_type: PrincipalType::Bot,
            principal_id: bot_id,
            on_behalf_of: None,
            task: None,
            execution: None,
        }
    }

    /// The bot, narrowed to what `user_id` may do (see `on_behalf_of`).
    pub fn bot_for(bot_id: Uuid, user_id: Option<Uuid>) -> Self {
        Self {
            on_behalf_of: user_id,
            ..Self::bot(bot_id)
        }
    }

    #[allow(dead_code)]
    pub fn for_task(self, task: Option<Uuid>) -> Self {
        Self {
            task,
            execution: None,
            ..self
        }
    }

    pub fn user(user_id: Uuid) -> Self {
        Self {
            principal_type: PrincipalType::User,
            principal_id: user_id,
            on_behalf_of: None,
            task: None,
            execution: None,
        }
    }

    pub fn member_type(self) -> &'static str {
        self.principal_type.as_member_type()
    }

    pub fn sender_type(self) -> &'static str {
        self.principal_type.as_sender_type()
    }
}

#[derive(Debug, Clone)]
pub struct ChannelMembership {
    pub role: String,
}

/// Rewrite a `cheers:` locator frame into the `{resource, params}` call it names.
///
/// Returns the frame's own resource/params untouched when it is not a locator, so every
/// existing caller is unaffected.
///
/// **The safety argument, and why it holds.** Resolution happens BEFORE any authorization
/// and produces exactly a call the caller could have sent directly — same resource, same
/// params, same handler, same channel-role check inside it. A URI therefore reaches
/// nothing a verb call could not; it is sugar over an already-authorized request, not a
/// new path. Two things keep that true and must not be loosened:
///
/// 1. `cheers_mcp_server::locator::resolve` is a pure function of (locator, channel), and
///    a test there asserts every resource it can name is declared in the registry catalog.
/// 2. A locator frame carries only the params the spelling needs. Anything else is refused
///    rather than ignored — a frame whose extra params silently did nothing would be a
///    frame saying something the reader disregards, which is how callers come to believe
///    they set a limit or a range that was never applied.
///
/// Two spellings, one output. The resource may BE the URI (`cheers:plan`), which is what
/// the browser and the Agent Bridge send; or it may be `locator.read` with the URI in a
/// `uri` param, which is what an MCP client calling the `read_locator` tool sends. They
/// normalize identically, so there is one code path and one set of refusals.
fn resolve_frame(resource: &str, params: &Value) -> Result<(String, Value), (String, String)> {
    use cheers_mcp_server::locator;

    /// The resource whose `uri` param is the locator. Declared `Routing::Normalized`, so
    /// it is tool-exposed but never routed under its own name — it always becomes the
    /// call its URI names, right here.
    const LOCATOR_RESOURCE: &str = "locator.read";

    let by_param = resource == LOCATOR_RESOURCE;
    if !by_param && !resource.starts_with(locator::SCHEME) {
        return Ok((resource.to_string(), params.clone()));
    }

    let uri = if by_param {
        params
            .get("uri")
            .and_then(|v| v.as_str())
            .ok_or_else(|| resource_error("INVALID_PARAMS", "locator.read needs a uri"))?
    } else {
        resource
    };

    let parsed = locator::parse(uri)
        .ok_or_else(|| resource_error("INVALID_LOCATOR", format!("malformed locator: {uri}")))?;

    // Channel scope is deliberately absent from the URI (locators are channel-implicit and
    // the shipped, agent-writable format has no channel segment), so it rides in params
    // exactly as it does for every other call.
    let channel_id = params
        .get("channel_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| resource_error("INVALID_PARAMS", "a locator needs channel_id"))?;

    // `uri` is a legitimate param of the `locator.read` spelling — there the URI IS a
    // param — and never of the URI-as-resource one.
    if let Some(extra) = params.as_object().and_then(|o| {
        o.keys()
            .find(|k| k.as_str() != "channel_id" && !(by_param && k.as_str() == "uri"))
            .cloned()
    }) {
        return Err(resource_error(
            "INVALID_PARAMS",
            format!("a locator names its own params; `{extra}` would be ignored"),
        ));
    }

    let (resolved, resolved_params) = locator::resolve(&parsed, channel_id).map_err(|why| {
        // Each reason gets its own message: "this cannot be read" and "this needs more
        // than a locator can carry" are different problems, and a caller who is told the
        // wrong one will try the wrong fix.
        let detail = match why {
            locator::Unresolvable::MessageIdHasNoReadResource => {
                "a message locator addresses a message by id, which no read resource accepts"
            }
            locator::Unresolvable::WorkspacePathNeedsMoreThanALocator => {
                "a workspace locator cannot carry the browse root, the bot id, or the \
                 channel a workspace read needs — open it from the workspace browser"
            }
            locator::Unresolvable::ChannelMismatch => {
                "the locator targets a different channel than the scoped request channel"
            }
            locator::Unresolvable::FederatedInstallationUnsupported => {
                "federated URIs with an explicit installation cannot be resolved locally"
            }
            locator::Unresolvable::UnsupportedCanonicalUri => {
                "this canonical URI kind has no registered read resource handler"
            }
        };
        resource_error("UNRESOLVABLE_LOCATOR", detail)
    })?;
    Ok((resolved.to_string(), resolved_params))
}

async fn handle_annotation_read(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> ResourceResult {
    let channel_id = channel_id_or_bad_request(params)?;
    authorize_channel_read(db, principal, channel_id).await?;
    let channel = channel_id.to_string();
    let annotation_id = params
        .get("annotation_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("INVALID_PARAMS", "annotation_id is required"))?;
    let row = sqlx::query!(
        "SELECT id,channel_id,author_id,target,label,note,revision,created_at,updated_at FROM channel_annotations WHERE channel_id=$1 AND id=$2 AND deleted_at IS NULL",
        channel,
        annotation_id,
    )
    .fetch_optional(db)
    .await
    .map_err(db_err("annotations.read"))?
    .ok_or_else(|| resource_error("NOT_FOUND", "annotation not found"))?;
    Ok(json!({
        "id": row.id,
        "channel_id": row.channel_id,
        "author_id": row.author_id,
        "target": row.target,
        "label": row.label,
        "note": row.note,
        "revision": row.revision,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    }))
}

async fn resolve_resource(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel = uuid_param(params, "channel_id")?;
    crate::api::resources::resolve_descriptor(
        db,
        principal,
        params.get("uri").and_then(Value::as_str).unwrap_or(""),
        Some(channel),
        Some(channel),
    )
    .await
    .map_err(|e| resource_error("RESOURCE_ERROR", e.to_string()))
}

/// resource_req 的入口分发器。
/// 收到帧后按 resource 字段路由到对应 handler。
pub async fn dispatch(
    db: &PgPool,
    principal: Principal,
    frame: &Value,
    bot_locator: &Arc<dyn BotLocator>,
) -> Value {
    let req_id = frame.get("req_id").and_then(|v| v.as_str()).unwrap_or("");
    let raw_resource = frame.get("resource").and_then(|v| v.as_str()).unwrap_or("");
    let raw_params = frame.get("params").cloned().unwrap_or(Value::Null);

    // A `cheers:` URI becomes the call it names before anything else looks at it, so the
    // match below — and every handler's authorization — sees only resources it already
    // knew. See resolve_frame.
    let (resource, mut params) = match resolve_frame(raw_resource, &raw_params) {
        Ok(pair) => pair,
        Err((code, msg)) => return err_res(req_id, &code, &msg),
    };
    let resource = resource.as_str();

    if principal.principal_type == PrincipalType::Bot {
        let approval = params
            .as_object_mut()
            .and_then(|args| args.remove("approval_id"));
        if let Err((code, message)) = crate::domain::bot_execution::authorization::enforce(
            db,
            &principal,
            resource,
            &params,
            approval.as_ref().and_then(Value::as_str),
        )
        .await
        {
            return err_res(req_id, &code, &message);
        }
    }

    let result = match resource {
        "resource.resolve" => resolve_resource(db, &principal, &params).await,
        "ui.contract.read" => Ok(if principal.principal_type == PrincipalType::Bot {
            cheers_mcp_server::interactive::contract_for_bot(&principal.principal_id.to_string())
        } else {
            cheers_mcp_server::interactive::contract()
        }),
        // ── 读操作（频道成员可读）──────────────────────────────────────
        "channel.info" => channel_info::handle(db, &principal, &params).await,
        "channel.members" => members::handle(db, &principal, &params).await,
        "channel.messages" => messages::handle_read(db, &principal, &params).await,
        "channel.files" => files::handle_list(db, &principal, &params).await,
        "channel.files.read" => files::handle_read(db, &principal, &params).await,
        "channel.artifacts.list" => artifacts::handle_list(db, &principal, &params).await,
        "channel.artifacts.get" => artifacts::handle_get(db, &principal, &params).await,
        "channel.artifacts.resolve" => artifacts::handle_resolve(db, &principal, &params).await,
        "channel.artifacts.read" => artifacts::handle_read(db, &principal, &params).await,
        "channel.artifacts.create" => artifacts::handle_create(db, &principal, &params).await,
        "channel.artifacts.update" => artifacts::handle_update(db, &principal, &params).await,
        "channel.artifacts.patch" => artifacts::handle_patch(db, &principal, &params).await,
        "channel.artifacts.delete" => artifacts::handle_delete(db, &principal, &params).await,
        "channel.artifacts.rename" => artifacts::handle_rename(db, &principal, &params).await,
        "channel.artifacts.deliver" => artifacts::handle_deliver(db, &principal, &params).await,
        "channel.artifacts.upload_prepare" => {
            uploads::handle_prepare(db, &principal, &params).await
        }
        "channel.artifacts.upload_finish" => uploads::handle_finish(db, &principal, &params).await,
        "channel.context" => context::handle(db, &principal, &params).await,

        // ── mesh step 6：新增读操作 ───────────────────────────────────────
        "channel.activity.read" => activity::handle_read(db, &principal, &params).await,
        "channel.annotations.read" => handle_annotation_read(db, &principal, &params).await,
        "channel.stacks.list" => activity_stacks::handle_list(db, &principal, &params).await,
        "channel.stacks.get" => activity_stacks::handle_get(db, &principal, &params).await,
        "channel.stacks.create" => activity_stacks::handle_create(db, &principal, &params).await,
        "channel.stacks.update_meta" => {
            activity_stacks::handle_update_meta(db, &principal, &params).await
        }
        "channel.stacks.attach_node" => {
            activity_stacks::handle_attach_node(db, &principal, &params).await
        }
        "channel.stacks.link_nodes" => {
            activity_stacks::handle_link_nodes(db, &principal, &params).await
        }
        "channel.stacks.export" => activity_stacks::handle_export(db, &principal, &params).await,
        "channel.stacks.apply" => activity_stacks::handle_apply(db, &principal, &params).await,
        "channel.task_claims.list" => task_claims::handle_list(db, &principal, &params).await,
        "channel.voice.transcript" | "channel.voice.transcript.by-seq" => {
            voice::handle_transcript(db, &principal, &params).await
        }
        "channel.messages.index" => activity::handle_index(db, &principal, &params).await,
        "channel.messages.by-seq" => messages::handle_by_seq(db, &principal, &params).await,
        "channel.messages.search" => messages::handle_search(db, &principal, &params).await,
        "fs.ls" => fs::handle_ls(db, &principal, &params).await,
        "fs.read" => fs::handle_read(db, &principal, &params).await,
        "tags.list" => tags::handle_list(db, &principal, &params).await,
        "tags.items" => tags::handle_items(db, &principal, &params).await,
        "tags.by_target" => tags::handle_by_target(db, &principal, &params).await,
        "tags.create" => tags::handle_create(db, &principal, &params).await,
        "tags.attach" => tags::handle_attach(db, &principal, &params).await,
        "tags.detach" => tags::handle_detach(db, &principal, &params).await,

        // ── Phase A：promoted session/update artifacts（计划/成本/命令读侧）──
        "channel.plan.read" => plan::handle_read(db, &principal, &params).await,
        "channel.usage.read" => usage::handle_read(db, &principal, &params).await,
        "channel.commands.read" => commands::handle_read(db, &principal, &params).await,
        "channel.sessions.read" => sessions::handle_read(db, &principal, &params).await,

        // ── 写操作（频道成员 role 可写）────────────────────────────────
        "channel.messages.create" => {
            messages::handle_create(db, &principal, &params, bot_locator).await
        }
        "channel.messages.suggestions.write" => {
            messages::handle_suggestions_write(db, &principal, &params).await
        }
        "channel.messages.cards.write" => {
            messages::handle_cards_write(db, &principal, &params).await
        }
        "channel.code.status.write" => {
            channel_profile::handle_code_status(db, &principal, &params).await
        }
        "channel.task_claims.evaluate" => {
            task_claims::handle_evaluate(db, &principal, &params).await
        }
        // Agent writes its OWN status card (set_status tool); live broadcast is
        // emitted at the WS boundary (agent_bridge), which holds the fanout.
        "bot.status.write" => bot_status::handle_write(db, &principal, &params).await,
        "dm.open" => dms::handle_open(db, &principal, &params).await,
        "channel.leave" => members::handle_leave(db, &principal, &params).await,
        "channel.files.create" => files::handle_create(db, &principal, &params).await,

        // ── mesh step 6：新增写操作（fs.*）───────────────────────────────
        "fs.write" => fs::handle_write(db, &principal, &params).await,
        "fs.patch" => fs::handle_patch(db, &principal, &params).await,
        "fs.edit" => fs::handle_edit(db, &principal, &params).await,
        "fs.append" => fs::handle_append(db, &principal, &params).await,
        "fs.rm" => fs::handle_rm(db, &principal, &params).await,
        "fs.mv" => fs::handle_mv(db, &principal, &params).await,

        _ => Err(resource_error(
            "UNKNOWN_RESOURCE",
            format!("unknown resource: {resource}"),
        )),
    };

    match result {
        Ok(data) => ok_res(req_id, data),
        Err((code, msg)) => err_res(req_id, &code, &msg),
    }
}

/// 浏览器用户经 WS 发起的 resource_req 入口。在通用 `dispatch` 之上加「用户路径」
/// 专属策略：注册表中标记 `destructive` 的资源（当前 `fs.rm` / `fs.mv`）需 owner/admin
/// （Bot 由执行域检查角色、资源策略和审批）。其余 verb 沿用 `dispatch` 内的
/// channel-role 鉴权。
///
/// 门控名单来自 `cheers_mcp_server::registry`，不再是本文件里的字面量——新增破坏性
/// 资源时只需在注册表里声明，不会漏掉这一侧。
pub async fn dispatch_user(
    db: &PgPool,
    user_id: Uuid,
    frame: &Value,
    bot_locator: &Arc<dyn BotLocator>,
) -> Value {
    let resource = frame.get("resource").and_then(|v| v.as_str()).unwrap_or("");
    let req_id = frame.get("req_id").and_then(|v| v.as_str()).unwrap_or("");
    let principal = Principal::user(user_id);

    // Resolve BEFORE the destructive gate. Checking the raw string would let a locator
    // slip past it the moment any kind resolves to a destructive resource — none does
    // today, and this is what keeps that from becoming a hole when one does.
    let raw_params = frame.get("params").cloned().unwrap_or(Value::Null);
    let (resource, params) = match resolve_frame(resource, &raw_params) {
        Ok(pair) => pair,
        Err((code, msg)) => return err_res(req_id, &code, &msg),
    };

    if cheers_mcp_server::registry::by_resource(&resource).is_some_and(|spec| spec.destructive) {
        if let Err((code, msg)) = require_channel_admin(db, &principal, &params).await {
            return err_res(req_id, &code, &msg);
        }
    }
    // `dispatch` resolves the frame again. That is intentional rather than wasteful
    // plumbing: `resolve_frame` is pure, so both calls agree by construction, and
    // handing `dispatch` a rebuilt frame would create a second place where the
    // resolved call could diverge from the one this gate just inspected.
    dispatch(db, principal, frame, bot_locator).await
}

/// 破坏性 fs 操作的门控：principal 在目标频道须为 owner/admin。
async fn require_channel_admin(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> Result<(), (String, String)> {
    let channel_id = uuid_param(params, "channel_id")?;
    let membership = authorize_channel_read(db, principal, channel_id).await?;
    if role_can_admin(&membership.role) {
        Ok(())
    } else {
        Err(permission_denied(
            "destructive fs ops (rm/mv) require admin or owner",
        ))
    }
}

// ── 辅助函数 ──────────────────────────────────────────────────────────────────

/// Build the transport-neutral response envelope used by Browser WS and HTTP MCP.
pub(crate) fn ok_res(req_id: &str, data: Value) -> Value {
    json!({ "type": "resource_res", "v": 1, "req_id": req_id, "ok": true, "data": data })
}

/// Build a failed transport-neutral response envelope used by Browser WS and HTTP MCP.
pub(crate) fn err_res(req_id: &str, code: &str, message: &str) -> Value {
    json!({
        "type": "resource_res",
        "v": 1,
        "req_id": req_id,
        "ok": false,
        "error": { "code": code, "message": message }
    })
}

pub type ResourceResult = Result<Value, (String, String)>;

pub fn resource_error(code: &str, msg: impl Into<String>) -> (String, String) {
    (code.to_string(), msg.into())
}

/// Map an internal failure (DB/IO/etc.) to an opaque client-facing error while
/// logging the real cause server-side with `ctx` for debugging. The returned
/// (code, message) is identical to the previous hard-coded form — no client
/// behavior change.
pub fn internal_err<E: std::fmt::Display>(
    code: &'static str,
    client_msg: &'static str,
    ctx: &'static str,
) -> impl FnOnce(E) -> (String, String) {
    move |e| {
        tracing::error!(error = %e, ctx = ctx, "resource internal error");
        resource_error(code, client_msg)
    }
}

/// Convenience for the common ("INTERNAL_ERROR", "db error") case.
pub fn db_err<E: std::fmt::Display>(ctx: &'static str) -> impl FnOnce(E) -> (String, String) {
    internal_err("INTERNAL_ERROR", "db error", ctx)
}

pub fn not_member() -> (String, String) {
    resource_error("NOT_MEMBER", "principal is not a member of this channel")
}

pub fn permission_denied(reason: &str) -> (String, String) {
    resource_error("PERMISSION_DENIED", reason)
}

pub fn not_found(what: &str) -> (String, String) {
    resource_error("NOT_FOUND", format!("{what} not found"))
}

/// A required UUID param; absent or malformed is `INVALID_PARAMS` "`{key} required`".
pub(crate) fn uuid_param(params: &Value, key: &str) -> Result<Uuid, (String, String)> {
    params
        .get(key)
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| resource_error("INVALID_PARAMS", format!("{key} required")))
}

/// The required `channel_id` as the activity/board/fs verbs report it:
/// `BAD_REQUEST` "missing channel_id".
fn channel_id_or_bad_request(params: &Value) -> Result<Uuid, (String, String)> {
    params
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing channel_id"))
}

pub async fn authorize_channel_read(
    db: &PgPool,
    principal: &Principal,
    channel_id: Uuid,
) -> Result<ChannelMembership, (String, String)> {
    authorize_channel_read_with_executor(db, principal, channel_id).await
}

pub(crate) async fn authorize_channel_read_tx(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    channel_id: Uuid,
) -> Result<ChannelMembership, (String, String)> {
    authorize_channel_read_with_executor(&mut **tx, principal, channel_id).await
}

async fn authorize_channel_read_with_executor<'a, E>(
    executor: E,
    principal: &Principal,
    channel_id: Uuid,
) -> Result<ChannelMembership, (String, String)>
where
    E: Executor<'a, Database = Postgres>,
{
    // One query, so the executor (a pool, connection or transaction) is used
    // once; the delegating user's role joins in only when there is one.
    let row = sqlx::query!(
        r#"SELECT b.role AS "role!", u.role AS "user_role?"
         FROM channel_memberships b
         LEFT JOIN channel_memberships u
           ON u.channel_id = b.channel_id AND u.member_type = 'user' AND u.member_id = $4
         WHERE b.channel_id = $1 AND b.member_id = $2 AND b.member_type = $3"#,
        channel_id.to_string(),
        principal.principal_id.to_string(),
        principal.member_type(),
        principal.on_behalf_of.map(|user| user.to_string()),
    )
    .fetch_optional(executor)
    .await
    .map_err(db_err("authorize_channel_read: select membership role"))?
    .ok_or_else(not_member)?;

    match (principal.on_behalf_of, row.user_role) {
        (None, _) => Ok(ChannelMembership { role: row.role }),
        (Some(_), Some(user_role)) => Ok(ChannelMembership {
            role: narrower_role(&row.role, &user_role).to_string(),
        }),
        (Some(_), None) => Err(resource_error(
            "NOT_MEMBER",
            "the user this task acts for is not a member of this channel",
        )),
    }
}

/// The less privileged of two channel roles.
pub fn narrower_role<'a>(a: &'a str, b: &'a str) -> &'a str {
    fn rank(role: &str) -> u8 {
        match role {
            "owner" => 3,
            "admin" => 2,
            "member" => 1,
            _ => 0,
        }
    }
    if rank(a) <= rank(b) {
        a
    } else {
        b
    }
}

pub async fn authorize_channel_write(
    db: &PgPool,
    principal: &Principal,
    channel_id: Uuid,
) -> Result<ChannelMembership, (String, String)> {
    authorize_channel_write_with_executor(db, principal, channel_id).await
}

pub(crate) async fn authorize_channel_write_with_connection(
    connection: &mut PgConnection,
    principal: &Principal,
    channel_id: Uuid,
) -> Result<ChannelMembership, (String, String)> {
    authorize_channel_write_with_executor(connection, principal, channel_id).await
}

async fn authorize_channel_write_with_executor<'a, E>(
    executor: E,
    principal: &Principal,
    channel_id: Uuid,
) -> Result<ChannelMembership, (String, String)>
where
    E: Executor<'a, Database = Postgres>,
{
    let membership = authorize_channel_read_with_executor(executor, principal, channel_id).await?;

    if role_can_write(&membership.role) {
        Ok(membership)
    } else {
        Err(permission_denied("channel role is read-only"))
    }
}

pub fn role_can_write(role: &str) -> bool {
    matches!(role, "owner" | "admin" | "member")
}

/// owner/admin —— 破坏性操作（user 路径的 `fs.rm` / `fs.mv`）门控用。
pub fn role_can_admin(role: &str) -> bool {
    matches!(role, "owner" | "admin")
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── locator frames ──────────────────────────────────────────────────────────
    // resolve_frame is pure, so the interesting properties are testable without a DB.

    #[test]
    fn narrower_role_takes_the_less_privileged() {
        assert_eq!(narrower_role("owner", "member"), "member");
        assert_eq!(narrower_role("member", "admin"), "member");
        assert_eq!(narrower_role("admin", "readonly"), "readonly");
        assert_eq!(narrower_role("readonly", "owner"), "readonly");
        // An unknown role ranks lowest, so it can never widen.
        assert_eq!(narrower_role("owner", "guest"), "guest");
    }

    #[test]
    fn a_plain_resource_frame_passes_through_untouched() {
        let params = json!({ "channel_id": "c-1", "limit": 20 });
        let (resource, resolved) = resolve_frame("channel.messages", &params).unwrap();
        assert_eq!(resource, "channel.messages");
        assert_eq!(
            resolved, params,
            "a non-locator frame must not be rewritten"
        );
    }

    #[test]
    fn a_locator_becomes_the_call_it_names() {
        let (resource, params) = resolve_frame(
            "cheers:desk/dev/plan.yaml#L3-L9",
            &json!({ "channel_id": "c-1" }),
        )
        .unwrap();
        assert_eq!(resource, "fs.read");
        assert_eq!(
            params,
            json!({ "channel_id": "c-1", "path": "dev/plan.yaml", "start_line": 3, "end_line": 9 })
        );
    }

    #[test]
    fn both_spellings_of_a_locator_produce_the_same_call() {
        // The URI can be the resource (browser, Agent Bridge) or a `uri` param on
        // `locator.read` (an MCP client calling read_locator). If these ever diverged,
        // an agent and a human clicking the same link would read different things.
        for uri in [
            "cheers:plan",
            "cheers:activity",
            "cheers:desk/dev/plan.yaml#L3-L9",
            "cheers:inbox/f-1",
        ] {
            let as_resource = resolve_frame(uri, &json!({ "channel_id": "c-1" }));
            let as_param =
                resolve_frame("locator.read", &json!({ "channel_id": "c-1", "uri": uri }));
            assert_eq!(as_resource, as_param, "{uri}");
        }
    }

    #[test]
    fn the_locator_resource_needs_a_uri() {
        assert_eq!(
            resolve_frame("locator.read", &json!({ "channel_id": "c-1" }))
                .unwrap_err()
                .0,
            "INVALID_PARAMS"
        );
    }

    #[test]
    fn both_spellings_refuse_the_same_things() {
        // One code path, one set of refusals — an agent gets the same answer a human does.
        for (uri, code) in [
            ("cheers:desk/../etc/passwd", "INVALID_LOCATOR"),
            ("cheers:msg/abc", "UNRESOLVABLE_LOCATOR"),
            ("cheers:ws/@x/y.rs", "UNRESOLVABLE_LOCATOR"),
        ] {
            for frame in [
                resolve_frame(uri, &json!({ "channel_id": "c-1" })),
                resolve_frame("locator.read", &json!({ "channel_id": "c-1", "uri": uri })),
            ] {
                assert_eq!(frame.unwrap_err().0, code, "{uri}");
            }
        }
    }

    #[test]
    fn a_locator_frame_refuses_params_it_would_ignore() {
        // Silently dropping them would let a caller believe a limit or a range applied.
        let err = resolve_frame(
            "cheers:activity",
            &json!({ "channel_id": "c-1", "limit": 5 }),
        )
        .unwrap_err();
        assert_eq!(err.0, "INVALID_PARAMS");
        assert!(
            err.1.contains("limit"),
            "the refusal should name the offending key"
        );
    }

    #[test]
    fn a_locator_needs_a_channel() {
        // Channel scope is deliberately not in the URI, so it has to arrive in params.
        assert_eq!(
            resolve_frame("cheers:plan", &json!({})).unwrap_err().0,
            "INVALID_PARAMS"
        );
    }

    #[test]
    fn a_malformed_or_unresolvable_locator_fails_loudly() {
        assert_eq!(
            resolve_frame("cheers:desk/../etc/passwd", &json!({ "channel_id": "c" }))
                .unwrap_err()
                .0,
            "INVALID_LOCATOR"
        );
        assert_eq!(
            resolve_frame("cheers:msg/abc", &json!({ "channel_id": "c" }))
                .unwrap_err()
                .0,
            "UNRESOLVABLE_LOCATOR"
        );
    }

    #[test]
    fn no_locator_resolves_to_a_brokered_resource() {
        // `dispatch_with_effects` intercepts brokered resources — today `workspace.read`,
        // answered by the owner Bot's live Connector — by matching the frame's RAW
        // resource string. A locator that resolved to one would sail past that check and
        // die in dispatch's match as UNKNOWN_RESOURCE, because brokered resources are
        // deliberately not arms there.
        //
        // `cheers:ws/...` looked like it should resolve and does not, for reasons that
        // are about the locator rather than about routing: it cannot carry the browse
        // root, cannot turn @handle into a bot id without a member lookup, and carries no
        // channel. This is the alarm if some future kind reaches a brokered resource.
        for uri in [
            "cheers:desk/a.md",
            "cheers:ws/bot/a.rs",
            "cheers:inbox/f-1",
            "cheers:plan",
            "cheers:sessions",
            "cheers:cost",
            "cheers:activity",
        ] {
            let Ok((resource, _)) = resolve_frame(uri, &json!({ "channel_id": "c-1" })) else {
                continue; // does not resolve at all — nothing can be brokered
            };
            assert_ne!(
                resource, "workspace.read",
                "{uri} resolves to a brokered resource; dispatch_with_effects matches the \
                 raw string and would not intercept it"
            );
        }
    }

    #[test]
    fn no_locator_reaches_a_destructive_resource_behind_the_user_gate() {
        // dispatch_user gates destructive resources on owner/admin. It resolves the
        // locator BEFORE that check, so a locator cannot slip past it — but only as long
        // as resolution keeps landing on reads. This is the alarm for the day someone
        // adds a kind that does not.
        for uri in [
            "cheers:desk/a.md",
            "cheers:ws/bot/a.rs",
            "cheers:inbox/f-1",
            "cheers:plan",
            "cheers:sessions",
            "cheers:cost",
            "cheers:activity",
        ] {
            let Ok((resource, _)) = resolve_frame(uri, &json!({ "channel_id": "c-1" })) else {
                continue; // does not resolve — it can reach nothing at all
            };
            let destructive = cheers_mcp_server::registry::by_resource(&resource)
                .is_some_and(|spec| spec.destructive);
            assert!(
                !destructive,
                "{uri} resolves to the destructive {resource}; dispatch_user's gate must be \
                 re-examined before allowing this"
            );
        }
    }

    /// I8：owner/admin/member 可写。
    #[test]
    fn writer_roles_can_write() {
        for role in ["owner", "admin", "member"] {
            assert!(role_can_write(role), "{role} 应可写");
        }
    }

    /// 其余角色只读；匹配区分大小写（不接受 "Owner"/"ADMIN"）。
    #[test]
    fn other_roles_are_read_only() {
        for role in [
            "viewer", "guest", "observer", "", "Owner", "ADMIN", "members",
        ] {
            assert!(!role_can_write(role), "{role} 必须只读");
        }
    }
}

#[cfg(test)]
mod registry_contract {
    //! `dispatch` routes with a `match`, which cannot be enumerated at runtime,
    //! so this reads the arms out of its own source. The same trick guards the
    //! frontend's ActionKey call sites; it is exact enough because the arms are
    //! plain string literals and drift is the only thing being checked.

    use std::collections::BTreeSet;

    #[test]
    fn a_locator_only_ever_names_a_resource_dispatch_already_routes() {
        // The safety property in one assertion: a URI reaches nothing a verb call could
        // not. If a future locator kind named an unrouted resource, this fails here
        // rather than as an UNKNOWN_RESOURCE at runtime.
        for uri in [
            "cheers:desk/a.md",
            "cheers:inbox/f-1",
            "cheers:plan",
            "cheers:sessions",
            "cheers:cost",
            "cheers:activity",
        ] {
            let (resource, _) =
                super::resolve_frame(uri, &serde_json::json!({ "channel_id": "c-1" })).unwrap();
            assert!(
                routed_resources().contains(resource.as_str()),
                "{uri} resolves to {resource}, which dispatch does not route"
            );
        }
    }

    /// Resource literals in `dispatch`'s match, in source order.
    fn routed_resources() -> BTreeSet<&'static str> {
        let source = include_str!("mod.rs");
        let body_start = source
            .find("    let result = match resource {")
            .expect("dispatch match header moved");
        let body_end = source[body_start..]
            .find("        _ => Err(resource_error(")
            .expect("dispatch fallthrough arm moved")
            + body_start;

        let mut found = BTreeSet::new();
        let mut rest = &source[body_start..body_end];
        while let Some(open) = rest.find('"') {
            rest = &rest[open + 1..];
            let close = rest.find('"').expect("unterminated literal in dispatch");
            found.insert(&rest[..close]);
            rest = &rest[close + 1..];
        }
        found
    }

    #[test]
    fn dispatch_routes_exactly_the_registry_vocabulary() {
        let declared: BTreeSet<&str> = cheers_mcp_server::registry::database_resources().collect();
        let routed = routed_resources();

        let unrouted: Vec<_> = declared.difference(&routed).collect();
        assert!(
            unrouted.is_empty(),
            "declared in the registry but never routed by dispatch: {unrouted:?}"
        );

        let undeclared: Vec<_> = routed.difference(&declared).collect();
        assert!(
            undeclared.is_empty(),
            "routed by dispatch but absent from the registry: {undeclared:?}"
        );
    }

    #[test]
    fn brokered_resources_never_reach_the_database_dispatcher() {
        // `workspace.read` is intercepted by `gateway::resource_effects` and
        // answered by the owner Bot's Connector. If it ever appears in the
        // match, a Bot could reach a db handler that cannot serve it.
        assert!(!routed_resources().contains("workspace.read"));
    }

    #[test]
    fn normalized_resources_never_reach_the_database_dispatcher() {
        // `locator.read` is rewritten into the call its `uri` names before the match, so
        // it must not appear there. If it did, an MCP client's read_locator call would
        // fall through to a db handler that has no idea what a URI is — and the routing
        // contract above would not catch it, since a routed arm is exactly what it wants.
        assert!(!routed_resources().contains("locator.read"));
        assert!(
            cheers_mcp_server::registry::by_resource("locator.read").is_some(),
            "declared in the catalog, so the tool exists"
        );
        assert!(
            !cheers_mcp_server::registry::database_resources().any(|r| r == "locator.read"),
            "and excluded from the routing contract, like workspace.read"
        );
    }

    #[test]
    fn the_destructive_gate_covers_every_delete_and_move() {
        let gated: Vec<_> = cheers_mcp_server::registry::destructive_resources().collect();
        assert_eq!(
            gated,
            vec![
                "channel.artifacts.delete",
                "channel.artifacts.rename",
                "fs.rm",
                "fs.mv"
            ]
        );
    }
}
