//! The single declaration of the resource vocabulary.
//!
//! Before this module the same vocabulary was hand-maintained in four places
//! across two crates: the Gateway's `resource::dispatch` match, this crate's
//! `tools::definitions`, `tools::build_resource_call`, and
//! `required_scope_for_tool`. They drifted — a resource could exist with no
//! tool, a tool could name a resource the Gateway never routed, and nothing
//! failed until an Agent called it.
//!
//! Everything is now derived from [`catalog`]. Adding a resource means adding
//! one [`ResourceSpec`]; the tool schema, the scope, the argument mapping, and
//! the Gateway's routing check all follow from it, and tests in both crates
//! fail if any consumer falls out of sync.

use crate::{
    SCOPE_FILES_WRITE, SCOPE_MEMBERSHIP_WRITE, SCOPE_MESSAGES_WRITE, SCOPE_PROFILE_WRITE,
    SCOPE_READ, SCOPE_TASK_CLAIMS_WRITE, SCOPE_WORKSPACE_WRITE,
};

/// JSON Schema type of one tool argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    String,
    Integer,
    Boolean,
    Number,
    /// `array` of `string` — the only array shape any tool takes.
    StringArray,
}

impl ParamKind {
    pub fn json_type(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Boolean => "boolean",
            Self::Number => "number",
            Self::StringArray => "array",
        }
    }
}

/// One tool argument and where it lands in the resource params.
#[derive(Debug, Clone, Copy)]
pub struct Param {
    /// Name in the MCP tool input schema.
    pub tool: &'static str,
    /// Name in the `resource_req` params. Differs from `tool` where the two
    /// protocols disagree (`post_message.text` is `channel.messages.create`'s
    /// `content`).
    pub resource: &'static str,
    pub kind: ParamKind,
    pub required: bool,
}

impl Param {
    const fn req(tool: &'static str, kind: ParamKind) -> Self {
        Self {
            tool,
            resource: tool,
            kind,
            required: true,
        }
    }

    const fn opt(tool: &'static str, kind: ParamKind) -> Self {
        Self {
            tool,
            resource: tool,
            kind,
            required: false,
        }
    }

    const fn renamed(tool: &'static str, resource: &'static str, kind: ParamKind) -> Self {
        Self {
            tool,
            resource,
            kind,
            required: true,
        }
    }
}

/// Argument reshaping a flat rename cannot express.
///
/// Deliberately an enum of named cases rather than a template language: a
/// mapping that needs more than this belongs in an out-of-process connector,
/// not in a bigger expression evaluator here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shaping {
    None,
    /// `post_message`: a non-empty `context` array becomes
    /// `context_bundle: { items: [...] }`.
    ContextBundle,
}

/// How the Gateway reaches the handler for a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routing {
    /// Handled inside `resource::dispatch` against the database.
    Database,
    /// Intercepted before `dispatch` and brokered elsewhere (currently only
    /// `workspace.read`, which is answered by the owner Bot's live Connector).
    Brokered,
    /// Rewritten into a different call before `dispatch`'s match sees it, so the
    /// resource is declared and tool-exposed but never routed under its own name
    /// (currently only `locator.read`, which resolves a `cheers:` URI into the call
    /// it names). Like [`Routing::Brokered`], excluded from [`database_resources`].
    Normalized,
}

/// The MCP tool that exposes a resource. Not every resource has one — some are
/// reachable only over the browser WS path.
#[derive(Debug, Clone, Copy)]
pub struct ToolBinding {
    /// False for callable compatibility aliases omitted from tools/list.
    pub discoverable: bool,
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub scope: &'static str,
    pub read_only: bool,
    /// MCP `destructiveHint`. Independent of [`ResourceSpec::destructive`],
    /// which is the Gateway's owner/admin gate: `fs.mv` is gated but not
    /// hinted, and `channel.leave` is hinted but not gated. Both values are
    /// frozen wire behaviour and must not be "harmonised".
    pub destructive_hint: bool,
    pub params: &'static [Param],
    /// Params inserted with a fixed value regardless of the caller's arguments.
    pub constants: &'static [(&'static str, &'static str)],
    pub shaping: Shaping,
}

#[derive(Debug, Clone, Copy)]
pub struct ResourceSpec {
    pub resource: &'static str,
    pub routing: Routing,
    /// Destructive operations are gated for the user path: `dispatch_user`
    /// requires owner/admin. This flag is what drives that gate.
    pub destructive: bool,
    pub tool: Option<ToolBinding>,
}

/// Policy groups are explicit. New tools have no implicit grant, including
/// tools added under a familiar namespace.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum BotPermission {
    #[serde(rename = "channel.read")]
    ChannelRead,
    #[serde(rename = "channel.write")]
    ChannelWrite,
    #[serde(rename = "messages.write")]
    MessagesWrite,
    #[serde(rename = "files.read")]
    FilesRead,
    #[serde(rename = "files.write")]
    FilesWrite,
    #[serde(rename = "files.delete")]
    FilesDelete,
    #[serde(rename = "workspace.read")]
    WorkspaceRead,
    #[serde(rename = "membership.write")]
    MembershipWrite,
    #[serde(rename = "profile.write")]
    ProfileWrite,
}

impl BotPermission {
    pub fn supports_approval(self) -> bool {
        matches!(
            self,
            Self::FilesWrite | Self::FilesDelete | Self::MessagesWrite
        )
    }
}

impl ResourceSpec {
    pub fn permission(&self) -> Option<BotPermission> {
        use BotPermission::*;
        Some(match self.resource {
            "channel.info"
            | "channel.members"
            | "channel.messages"
            | "channel.messages.index"
            | "channel.messages.by-seq"
            | "channel.messages.search"
            | "channel.activity.read"
            | "channel.stacks.list"
            | "channel.stacks.get"
            | "channel.stacks.export"
            | "channel.context"
            | "channel.plan.read"
            | "channel.sessions.read"
            | "channel.usage.read"
            | "tags.list"
            | "tags.items"
            | "tags.by_target"
            | "channel.task_claims.list"
            | "channel.voice.transcript"
            | "channel.voice.transcript.by-seq"
            | "channel.commands.read"
            | "channel.annotations.read"
            | "resource.resolve"
            | "ui.contract.read" => ChannelRead,
            "channel.stacks.create"
            | "channel.stacks.update_meta"
            | "channel.stacks.attach_node"
            | "channel.stacks.link_nodes"
            | "channel.stacks.apply"
            | "channel.code.status.write"
            | "tags.create"
            | "tags.attach"
            | "tags.detach"
            | "channel.task_claims.evaluate" => ChannelWrite,
            "channel.messages.create"
            | "channel.messages.suggestions.write"
            | "channel.messages.cards.write" => MessagesWrite,
            "channel.files"
            | "channel.files.read"
            | "channel.artifacts.resolve"
            | "channel.artifacts.list"
            | "channel.artifacts.get"
            | "channel.artifacts.read"
            | "fs.ls"
            | "fs.read" => FilesRead,
            "channel.artifacts.patch"
            | "channel.artifacts.create"
            | "channel.artifacts.update"
            | "channel.artifacts.deliver"
            | "channel.artifacts.upload_prepare"
            | "channel.artifacts.upload_finish"
            | "channel.files.create"
            | "fs.write"
            | "fs.edit"
            | "fs.append"
            | "fs.patch" => FilesWrite,
            "channel.artifacts.delete" | "channel.artifacts.rename" | "fs.rm" | "fs.mv" => {
                FilesDelete
            }
            "workspace.read" => WorkspaceRead,
            "channel.leave" | "dm.open" => MembershipWrite,
            "bot.status.write" => ProfileWrite,
            // locator.read and approval.request use their resolved target.
            _ => return None,
        })
    }

    pub fn tool_name(&self) -> Option<&'static str> {
        self.tool.map(|t| t.name)
    }
}

const fn db(resource: &'static str, tool: Option<ToolBinding>) -> ResourceSpec {
    ResourceSpec {
        resource,
        routing: Routing::Database,
        destructive: false,
        tool,
    }
}

const fn destructive(resource: &'static str, tool: Option<ToolBinding>) -> ResourceSpec {
    ResourceSpec {
        resource,
        routing: Routing::Database,
        destructive: true,
        tool,
    }
}

const fn read_tool(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    params: &'static [Param],
) -> Option<ToolBinding> {
    Some(ToolBinding {
        discoverable: true,
        name,
        title,
        description,
        scope: SCOPE_READ,
        read_only: true,
        destructive_hint: false,
        params,
        constants: &[],
        shaping: Shaping::None,
    })
}

const fn write_tool(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    scope: &'static str,
    params: &'static [Param],
) -> Option<ToolBinding> {
    Some(ToolBinding {
        discoverable: true,
        name,
        title,
        description,
        scope,
        read_only: false,
        destructive_hint: false,
        params,
        constants: &[],
        shaping: Shaping::None,
    })
}

/// Keep old clients callable without advertising a second product vocabulary.
const fn compatibility_only(tool: Option<ToolBinding>) -> Option<ToolBinding> {
    match tool {
        Some(mut binding) => {
            binding.discoverable = false;
            Some(binding)
        }
        None => None,
    }
}

const CHANNEL_ONLY: &[Param] = &[Param::req("channel_id", ParamKind::String)];

/// The vocabulary.
///
/// Order is **frozen**: [`crate::tools::definitions`] projects this list in
/// sequence, and MCP clients display tools in the order the server sends them.
/// The tail holds resources with no tool, whose position is not observable.
pub fn catalog() -> &'static [ResourceSpec] {
    const CATALOG: &[ResourceSpec] = &[
        db(
            "channel.info",
            read_tool(
                "get_channel_info",
                "Get channel info",
                "Metadata for a channel.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.members",
            read_tool(
                "list_members",
                "List channel members",
                "Users and Agents in a channel.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.messages",
            read_tool(
                "read_messages",
                "Read recent messages",
                "Read channel messages by cursor.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::opt("limit", ParamKind::Integer),
                    Param::opt("before", ParamKind::String),
                    Param::opt("after", ParamKind::String),
                    Param::opt("since_seq", ParamKind::Integer),
                ],
            ),
        ),
        db(
            "channel.messages.index",
            read_tool(
                "messages_index",
                "Get message sequence index",
                "Get channel message sequence bounds.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.messages.by-seq",
            read_tool(
                "messages_by_seq",
                "Read messages by channel sequence",
                "Read messages in a channel sequence range.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("min_seq", ParamKind::Integer),
                    Param::opt("max_seq", ParamKind::Integer),
                    Param::opt("limit", ParamKind::Integer),
                ],
            ),
        ),
        db(
            "channel.messages.search",
            read_tool(
                "search_messages",
                "Search channel messages",
                "Search finalized message content.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("query", ParamKind::String),
                    Param::opt("limit", ParamKind::Integer),
                    Param::opt("before", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.activity.read",
            read_tool(
                "read_activity",
                "Read channel activity",
                "Read the ordered channel activity stream.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::opt("since_seq", ParamKind::Integer),
                    Param::opt("limit", ParamKind::Integer),
                ],
            ),
        ),
        db(
            "channel.stacks.list",
            read_tool(
                "list_activity_stacks",
                "List channel activity stacks",
                "List typed activity stacks, items, links, and custom types in a channel.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.stacks.get",
            read_tool(
                "get_activity_stack",
                "Get activity stack detail",
                "Read one activity stack with its attached nodes and cross-stack links.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("stack_id", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.stacks.create",
            write_tool(
                "create_activity_stack",
                "Create activity stack",
                "Create a typed activity stack (e.g. requirement, development, discussion, or custom) in a channel.",
                SCOPE_TASK_CLAIMS_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("type_key", ParamKind::String),
                    Param::req("title", ParamKind::String),
                    Param::opt("status", ParamKind::String),
                    Param::opt("meta_json", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.stacks.update_meta",
            write_tool(
                "update_activity_stack_meta",
                "Update activity stack metadata",
                "Patch metadata (JSON object string), title, status, or type on an activity stack.",
                SCOPE_TASK_CLAIMS_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("stack_id", ParamKind::String),
                    Param::opt("title", ParamKind::String),
                    Param::opt("status", ParamKind::String),
                    Param::opt("type_key", ParamKind::String),
                    Param::opt("meta_json", ParamKind::String),
                    Param::opt("expected_revision", ParamKind::Integer),
                ],
            ),
        ),
        db(
            "channel.stacks.attach_node",
            write_tool(
                "attach_activity_stack_node",
                "Attach node to activity stack",
                "Attach a message, trace, artifact, discussion, session, or note to an activity stack.",
                SCOPE_TASK_CLAIMS_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("stack_id", ParamKind::String),
                    Param::req("node_kind", ParamKind::String),
                    Param::req("target_id", ParamKind::String),
                    Param::opt("title_override", ParamKind::String),
                    Param::opt("meta_json", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.stacks.link_nodes",
            write_tool(
                "link_activity_stack_nodes",
                "Link activity stack nodes",
                "Create a semantic link (e.g. implements, blocks, derives_from, references) between two stack items.",
                SCOPE_TASK_CLAIMS_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("source_item_id", ParamKind::String),
                    Param::req("target_item_id", ParamKind::String),
                    Param::opt("relation", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.stacks.export",
            read_tool(
                "export_activity_graph",
                "Export activity graph DSL",
                "Export a channel's activity stacks, parent-child groups, content, related items, and edges as a canonical JSON DSL (version 1).",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.stacks.apply",
            write_tool(
                "apply_activity_graph",
                "Apply activity graph DSL",
                "Idempotently apply a declarative JSON activity graph DSL (version 1) to create/update stacks, groups, content, related URIs, and edges. Pass dry_run=true to preview changes first.",
                SCOPE_TASK_CLAIMS_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("graph_json", ParamKind::String),
                    Param::opt("dry_run", ParamKind::Boolean),
                ],
            ),
        ),
        db(
            "channel.context",
            read_tool(
                "get_context",
                "Get channel context",
                "Read the condensed channel context.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.plan.read",
            read_tool(
                "read_plan",
                "Read channel plan",
                "Read the live channel plan.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.sessions.read",
            read_tool(
                "read_sessions",
                "List channel Agent sessions",
                "Read Agent sessions in a channel.",
                CHANNEL_ONLY,
            ),
        ),
        db(
            "channel.usage.read",
            read_tool(
                "read_cost",
                "Read channel usage",
                "Read token usage and cost totals.",
                CHANNEL_ONLY,
            ),
        ),
        ResourceSpec {
            resource: "channel.leave",
            routing: Routing::Database,
            // `leave_channel` carries destructiveHint: true in the MCP catalog,
            // but it is not an fs mutation and is not owner/admin gated.
            destructive: false,
            tool: Some(ToolBinding {
                discoverable: true,
                name: "leave_channel",
                title: "Leave a channel",
                description: "Remove this Bot from a non-DM channel.",
                scope: SCOPE_MEMBERSHIP_WRITE,
                read_only: false,
                destructive_hint: true,
                params: CHANNEL_ONLY,
                constants: &[],
                shaping: Shaping::None,
            }),
        },
        db(
            "dm.open",
            write_tool(
                "open_direct_message",
                "Open a direct message",
                "Open an eligible one-to-one DM.",
                SCOPE_MEMBERSHIP_WRITE,
                &[Param::req("target_user_id", ParamKind::String)],
            ),
        ),
        db(
            "channel.files",
            compatibility_only(read_tool(
                "inbox_list",
                "List channel attachments",
                "List files uploaded to channel chat.",
                CHANNEL_ONLY,
            )),
        ),
        db("channel.artifacts.resolve", None),
        db("channel.artifacts.patch", None),
        db(
            "channel.artifacts.list",
            read_tool("artifact_list", "List channel artifacts",
                "List documents, interactive pages, canvases and delivered files together. Filter by a built-in view type from read_ui_contract.view_suffixes (for example canvas or table). Follow next_cursor with before. Internal configuration files are hidden by default.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::opt("limit", ParamKind::Integer),
                    Param::opt("before", ParamKind::String),
                    Param::opt("include_internal", ParamKind::Boolean),
                    Param::opt("type", ParamKind::String),
                ]),
        ),
        db(
            "channel.artifacts.create",
            write_tool("artifact_create", "Create an artifact",
                "Create a channel document, HTML/React page or canvas. Supply path and content; reuse idempotency_key for retries. Existing paths are never overwritten; use artifact_update with the returned ID and version. Reference the returned artifact.uri in your reply.",
                SCOPE_WORKSPACE_WRITE,
                &[Param::req("channel_id", ParamKind::String), Param::req("path", ParamKind::String), Param::req("content", ParamKind::String), Param::opt("idempotency_key", ParamKind::String)]),
        ),
        db(
            "channel.artifacts.update",
            write_tool("artifact_update", "Update an artifact",
                "Update an available text artifact by stable ID. if_version is the artifact version returned by artifact_get/read. A stale version fails without overwriting concurrent edits.",
                SCOPE_WORKSPACE_WRITE,
                &[Param::req("channel_id", ParamKind::String), Param::req("artifact_id", ParamKind::String), Param::req("content", ParamKind::String), Param::req("if_version", ParamKind::Integer)]),
        ),
        destructive(
            "channel.artifacts.delete",
            Some(ToolBinding {
                discoverable: true,
                name: "artifact_delete",
                title: "Delete an artifact",
                description: "Delete a text artifact by stable ID. if_version is the artifact version returned by artifact_get/read; a stale version fails. artifact_get still returns it, marked deleted. On a person's task this needs their approval first: call request_approval with this tool and the same arguments, then pass the returned approval_id.",
                scope: SCOPE_WORKSPACE_WRITE,
                read_only: false,
                destructive_hint: true,
                params: &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("artifact_id", ParamKind::String),
                    Param::req("if_version", ParamKind::Integer),
                ],
                constants: &[],
                shaping: Shaping::None,
            }),
        ),
        destructive(
            "channel.artifacts.rename",
            write_tool("artifact_rename", "Rename an artifact",
                "Move a text artifact to new_path. Its ID and links keep working. if_version is the artifact version returned by artifact_get/read; a stale version fails, and an existing new_path is never overwritten. On a person's task this needs their approval first: call request_approval with this tool and the same arguments, then pass the returned approval_id.",
                SCOPE_WORKSPACE_WRITE,
                &[Param::req("channel_id", ParamKind::String), Param::req("artifact_id", ParamKind::String), Param::req("new_path", ParamKind::String), Param::req("if_version", ParamKind::Integer)]),
        ),
        db(
            "channel.artifacts.deliver",
            write_tool("artifact_deliver", "Deliver an artifact file",
                "Deliver binary or exported content as a channel artifact when you have no shell; otherwise use artifact_upload_prepare, which keeps file bytes out of the conversation. Supply base64 bytes and filename; reuse idempotency_key for retries. Copying long base64 can silently damage it, so compute the source file's SHA-256 with a command and pass the hex digest as sha256: a damaged copy is then refused instead of stored. Reference the returned artifact.uri. The response includes the actual expiry policy.",
                SCOPE_FILES_WRITE,
                &[Param::req("channel_id", ParamKind::String), Param::req("filename", ParamKind::String), Param::req("data_b64", ParamKind::String), Param::opt("sha256", ParamKind::String), Param::opt("content_type", ParamKind::String), Param::opt("idempotency_key", ParamKind::String)]),
        ),
        db(
            "channel.artifacts.upload_prepare",
            write_tool("artifact_upload_prepare", "Prepare a file upload",
                "Start delivering a file as a channel artifact. Use this for any file you did not just type yourself. Compute size_bytes and the hex sha256 with a command, then run the returned command in your shell to send the raw file, and call artifact_upload_finish. The upload expires after 15 minutes and needs network access to Cheers from your shell.",
                SCOPE_FILES_WRITE,
                &[Param::req("channel_id", ParamKind::String), Param::req("filename", ParamKind::String), Param::req("size_bytes", ParamKind::Integer), Param::req("sha256", ParamKind::String), Param::opt("content_type", ParamKind::String)]),
        ),
        db(
            "channel.artifacts.upload_finish",
            write_tool("artifact_upload_finish", "Publish an uploaded file",
                "Publish a file sent with artifact_upload_prepare's command as a channel artifact. Safe to repeat: it returns the same artifact. Reference the returned artifact.uri.",
                SCOPE_FILES_WRITE,
                &[Param::req("channel_id", ParamKind::String), Param::req("upload_id", ParamKind::String)]),
        ),
        db(
            "channel.artifacts.get",
            read_tool("artifact_get", "Inspect an artifact",
                "Get canonical artifact metadata and availability by stable ID, including deleted or expired items.",
                &[Param::req("channel_id", ParamKind::String), Param::req("artifact_id", ParamKind::String)]),
        ),
        db(
            "channel.artifacts.read",
            read_tool("artifact_read", "Read an artifact",
                "Read a document or delivered file by stable artifact ID. Text returns content; binary bytes require as_base64. Use the returned cheers:artifact URI when referencing this output.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("artifact_id", ParamKind::String),
                    Param::opt("as_base64", ParamKind::Boolean),
                ]),
        ),
        db(
            "channel.files.read",
            compatibility_only(read_tool(
                "inbox_open",
                "Open a channel attachment",
                "Read one channel attachment.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("file_id", ParamKind::String),
                    Param::opt("as_base64", ParamKind::Boolean),
                ],
            )),
        ),
        // Brokered through the owner Bot's live Connector, not the database.
        ResourceSpec {
            resource: "workspace.read",
            routing: Routing::Brokered,
            destructive: false,
            tool: read_tool(
                "read_workspace",
                "Read another Bot's workspace file",
                "Resolve a shared workspace reference through the owner Bot's live Connector.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("bot_id", ParamKind::String),
                    Param::req("path", ParamKind::String),
                    Param::opt("session_id", ParamKind::String),
                    Param::opt("root", ParamKind::String),
                ],
            ),
        },
        // Answered by the Gateway's MCP endpoint itself (domain::mcp_approval): it
        // posts an approval card and waits for the person's decision.
        ResourceSpec {
            resource: "approval.request",
            routing: Routing::Brokered,
            destructive: false,
            tool: write_tool(
                "request_approval",
                "Ask for approval",
                "Ask the person whose task this is to approve one call that returned APPROVAL_REQUIRED with these exact arguments. Waits for their answer (up to 10 minutes) and returns decision approved, denied or expired, plus approval_id to pass to that call.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("tool", ParamKind::String),
                    Param::req("arguments_json", ParamKind::String),
                    Param::opt("reason", ParamKind::String),
                ],
            ),
        },
        // Normalized into the call its `uri` names before `dispatch`'s match, so this
        // resource never routes under its own name. It exists so an MCP client that calls
        // tools rather than raw resources can act on a locator it read in a message
        // WITHOUT knowing the URI-to-verb mapping — which is the knowledge the URI exists
        // to remove.
        //
        // SCOPE_READ grants nothing new: every resource a locator resolves to is already
        // exposed by a read-only tool at this same scope, asserted by
        // `tests::the_locator_tool_grants_no_more_than_the_tools_it_stands_in_for`.
        db("resource.resolve", None),
        ResourceSpec {
            resource: "locator.read",
            routing: Routing::Normalized,
            destructive: false,
            tool: read_tool(
                "read_locator",
                "Read a cheers: resource locator",
                "Resolve a `cheers:` resource locator and return what it names. \
                 Accepts the same locator form that appears in channel text.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("uri", ParamKind::String),
                ],
            ),
        },
        db(
            "channel.messages.create",
            Some(ToolBinding {
                discoverable: true,
                name: "post_message",
                title: "Post a message",
                description: "Send or reply to a channel message. Optional cards_json is a JSON array of up to three read-only {v:1,kind:'resource_ref',uri:'cheers:...',title?,description?} cards; text remains the fallback. Reuse one idempotency_key when retrying so it posts once.",
                scope: SCOPE_MESSAGES_WRITE,
                read_only: false,
                destructive_hint: false,
                params: &[
                    Param::req("channel_id", ParamKind::String),
                    Param::renamed("text", "content", ParamKind::String),
                    Param::opt("mention_ids", ParamKind::StringArray),
                    Param::opt("mention_names", ParamKind::StringArray),
                    Param::opt("reply_to_msg_id", ParamKind::String),
                    Param::opt("context", ParamKind::StringArray),
                    Param::opt("cards_json", ParamKind::String),
                    Param::opt("idempotency_key", ParamKind::String),
                ],
                constants: &[("msg_type", "text")],
                shaping: Shaping::ContextBundle,
            }),
        ),
        db(
            "channel.messages.suggestions.write",
            write_tool(
                "set_suggested_questions",
                "Suggest follow-up questions",
                "Attach up to three structured questions to your own reply. Pass questions_json as a JSON array. Each item has text and slots; slot markers use {{mention:key}}, {{file:key}}, or {{panel:key}} and each marker has a matching {key,kind} slot. Use the current reply's msg_id.",
                SCOPE_MESSAGES_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("msg_id", ParamKind::String),
                    Param::req("questions_json", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.messages.cards.write",
            write_tool(
                "set_resource_cards",
                "Attach resource cards",
                "Attach one to three read-only Cheers resource cards to your own reply. During streaming, validated cards are staged and published when the reply completes. Pass cards_json as a JSON array of {v:1,kind:'resource_ref',uri:'cheers:...',title?,description?}. Replaces previous cards; do not post a duplicate reply.",
                SCOPE_MESSAGES_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("msg_id", ParamKind::String),
                    Param::req("cards_json", ParamKind::String),
                ],
            ),
        ),
        db(
            "bot.status.write",
            write_tool(
                "set_status",
                "Update Bot status",
                "Update this Bot's own status/profile card. It is shown in every channel, so it only works in your owner's direct message with you; elsewhere it is refused.",
                SCOPE_PROFILE_WRITE,
                &[
                    Param::opt("status_text", ParamKind::String),
                    Param::opt("status_emoji", ParamKind::String),
                    Param::opt("info", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.code.status.write",
            write_tool(
                "report_code_workspace",
                "Report Code workspace",
                "Report repository import or sync state for this Bot's Code Channel.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::opt("state", ParamKind::String),
                    Param::opt("workspace_path", ParamKind::String),
                    Param::opt("head_commit", ParamKind::String),
                    Param::opt("last_error", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.files.create",
            compatibility_only(write_tool(
                "inbox_deliver",
                "Deliver a channel attachment",
                "Upload a base64-encoded attachment. Reuse one idempotency_key when retrying so it uploads once.",
                SCOPE_FILES_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("filename", ParamKind::String),
                    Param::req("data_b64", ParamKind::String),
                    Param::opt("sha256", ParamKind::String),
                    Param::opt("content_type", ParamKind::String),
                    Param::opt("idempotency_key", ParamKind::String),
                ],
            )),
        ),
        db(
            "fs.ls",
            compatibility_only(read_tool(
                "desk_list",
                "List Desk files",
                "List Cheers Desk files under a path.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::opt("path", ParamKind::String),
                ],
            )),
        ),
        db(
            "fs.read",
            compatibility_only(read_tool(
                "desk_read",
                "Read a Desk file",
                "Read a Cheers Desk file.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("path", ParamKind::String),
                ],
            )),
        ),
        db(
            "fs.write",
            compatibility_only(write_tool(
                "desk_write",
                "Write a Desk file",
                "Legacy path/directory operation. For generated documents and pages use artifact_create or artifact_update and return artifact.uri.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("path", ParamKind::String),
                    Param::req("content", ParamKind::String),
                    Param::opt("if_version", ParamKind::Integer),
                    Param::opt("is_dir", ParamKind::Boolean),
                ],
            )),
        ),
        db(
            "fs.edit",
            compatibility_only(write_tool(
                "desk_edit",
                "Edit a Desk file",
                "Legacy path-based exact replacement. Prefer artifact_read then artifact_update using the artifact ID and version.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("path", ParamKind::String),
                    Param::req("old_string", ParamKind::String),
                    Param::req("new_string", ParamKind::String),
                    Param::opt("if_version", ParamKind::Integer),
                ],
            )),
        ),
        db(
            "fs.append",
            compatibility_only(write_tool(
                "desk_append",
                "Append to a Desk file",
                "Legacy path-based append. Prefer artifact_read then artifact_update for generated content. Reuse one idempotency_key when retrying this legacy operation.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("path", ParamKind::String),
                    Param::req("content", ParamKind::String),
                    Param::opt("idempotency_key", ParamKind::String),
                ],
            )),
        ),
        destructive(
            "fs.rm",
            compatibility_only(Some(ToolBinding {
                discoverable: true,
                name: "desk_rm",
                title: "Remove a Desk path",
                description: "Remove a Desk file or subtree. On a person's task this needs their approval first: call request_approval with this tool and the same arguments, then pass the returned approval_id.",
                scope: SCOPE_WORKSPACE_WRITE,
                read_only: false,
                destructive_hint: true,
                params: &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("path", ParamKind::String),
                    Param::opt("recursive", ParamKind::Boolean),
                ],
                constants: &[],
                shaping: Shaping::None,
            })),
        ),
        destructive(
            "fs.mv",
            compatibility_only(write_tool(
                "desk_mv",
                "Move a Desk path",
                "Move or rename a Desk file or subtree. On a person's task this needs their approval first: call request_approval with this tool and the same arguments, then pass the returned approval_id.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("from", ParamKind::String),
                    Param::req("to", ParamKind::String),
                ],
            )),
        ),
        db(
            "tags.list",
            read_tool(
                "tag_list",
                "List tags",
                "List personal and workspace tags/labels available for grouping Cheers entities.",
                &[Param::opt("workspace_id", ParamKind::String)],
            ),
        ),
        db(
            "tags.items",
            read_tool(
                "tag_items",
                "List items under a tag",
                "List all CheersUri links attached to a tag.",
                &[Param::req("tag_id", ParamKind::String)],
            ),
        ),
        db(
            "tags.by_target",
            read_tool(
                "tag_by_target",
                "List tags for an entity",
                "List all tags attached to a specific CheersUri (channel, message, artifact, bot, host, workspace).",
                &[Param::req("target_uri", ParamKind::String)],
            ),
        ),
        db(
            "tags.create",
            write_tool(
                "tag_create",
                "Create a tag",
                "Create a new personal or workspace tag/label.",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("name", ParamKind::String),
                    Param::opt("color", ParamKind::String),
                    Param::opt("description", ParamKind::String),
                    Param::opt("workspace_id", ParamKind::String),
                ],
            ),
        ),
        db(
            "tags.attach",
            write_tool(
                "tag_attach",
                "Attach a tag to an entity",
                "Attach a tag to any Cheers entity by its CheersUri (`cheers:...`).",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("tag_id", ParamKind::String),
                    Param::req("target_uri", ParamKind::String),
                ],
            ),
        ),
        db(
            "tags.detach",
            write_tool(
                "tag_detach",
                "Detach a tag from an entity",
                "Remove a tag from a Cheers entity by its CheersUri (`cheers:...`).",
                SCOPE_WORKSPACE_WRITE,
                &[
                    Param::req("tag_id", ParamKind::String),
                    Param::req("target_uri", ParamKind::String),
                ],
            ),
        ),
        db(
            "channel.task_claims.evaluate",
            write_tool(
                "respond_to_task_claim_evaluation",
                "Respond to a task evaluation",
                "Record this Bot's assigned task-claim decision.",
                SCOPE_TASK_CLAIMS_WRITE,
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::req("evaluation_id", ParamKind::String),
                    Param::req("decision", ParamKind::String),
                    Param::opt("confidence", ParamKind::Number),
                ],
            ),
        ),
        db(
            "channel.task_claims.list",
            read_tool(
                "list_task_claims",
                "List task claims",
                "List proactive task claims in a channel.",
                &[
                    Param::req("channel_id", ParamKind::String),
                    Param::opt("status", ParamKind::String),
                    Param::opt("limit", ParamKind::Integer),
                ],
            ),
        ),
        // Browser-WS only: no MCP tool is exposed for these.
        db("channel.voice.transcript", None),
        db("channel.voice.transcript.by-seq", None),
        db("channel.commands.read", None),
        db("channel.annotations.read", None),
        db("ui.contract.read", read_tool("read_ui_contract", "Read interactive UI contract", "Read the supported Cheers A2UI version, component catalog, example, and authoring/action guide before creating an interactive Desk resource.", &[])),
        // Browser-WS only.
        db("fs.patch", None),
    ];
    CATALOG
}

pub fn by_tool(name: &str) -> Option<&'static ResourceSpec> {
    catalog()
        .iter()
        .find(|spec| spec.tool_name() == Some(name).filter(|n| !n.is_empty()))
}

pub fn by_resource(name: &str) -> Option<&'static ResourceSpec> {
    catalog().iter().find(|spec| spec.resource == name)
}

/// Resources `resource::dispatch` must route. `workspace.read` is excluded —
/// it is intercepted upstream and never reaches the database dispatcher.
pub fn database_resources() -> impl Iterator<Item = &'static str> {
    catalog()
        .iter()
        .filter(|spec| spec.routing == Routing::Database)
        .map(|spec| spec.resource)
}

/// Resources gated behind owner/admin on the browser path.
pub fn destructive_resources() -> impl Iterator<Item = &'static str> {
    catalog()
        .iter()
        .filter(|spec| spec.destructive)
        .map(|spec| spec.resource)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn resource_names_are_unique() {
        let names: BTreeSet<_> = catalog().iter().map(|s| s.resource).collect();
        assert_eq!(names.len(), catalog().len(), "duplicate resource name");
    }

    #[test]
    fn tool_names_are_unique() {
        let tools: Vec<_> = catalog().iter().filter_map(|s| s.tool_name()).collect();
        let unique: BTreeSet<_> = tools.iter().copied().collect();
        assert_eq!(unique.len(), tools.len(), "duplicate tool name");
    }

    #[test]
    fn every_param_rename_is_deliberate() {
        // A rename is a protocol disagreement and should be rare. Freeze the
        // set so a new one is a conscious edit rather than a typo.
        let renames: Vec<_> = catalog()
            .iter()
            .filter_map(|s| s.tool)
            .flat_map(|t| t.params.iter())
            .filter(|p| p.tool != p.resource)
            .map(|p| (p.tool, p.resource))
            .collect();
        assert_eq!(renames, vec![("text", "content")]);
    }

    #[test]
    fn only_delete_and_move_are_destructive() {
        let names: Vec<_> = destructive_resources().collect();
        assert_eq!(
            names,
            vec![
                "channel.artifacts.delete",
                "channel.artifacts.rename",
                "fs.rm",
                "fs.mv"
            ]
        );
    }

    #[test]
    fn brokered_resources_are_not_database_routed() {
        let db: BTreeSet<_> = database_resources().collect();
        assert!(!db.contains("workspace.read"));
        assert!(!db.contains("approval.request"));
        assert!(db.contains("channel.info"));
    }
}
