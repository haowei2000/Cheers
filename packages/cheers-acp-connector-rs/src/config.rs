//! TOML configuration parsing, normalization, and local-policy validation.
//!
//! This module is the security boundary between operator-owned configuration
//! and settings received from the remote gateway. Secrets are resolved from
//! approved environment variables rather than accepted inline.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use serde::Deserialize;
use serde_json::Value;
use tokio::fs;
use toml::Value as TomlValue;

const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct ConnectorConfig {
    pub accounts: BTreeMap<String, AccountConfig>,
    pub state_path: PathBuf,
    pub log_dir: Option<PathBuf>,
    pub update: UpdateSettings,
}

/// Opt-in self-update (`[update]`). `auto` is deliberately default-false:
/// updating means executing code fetched over the network, so the host owner
/// must turn it on explicitly. `public_key_pem` overrides the release-signing
/// key compiled into the binary — only needed by forks that publish their own
/// signed releases; the stock key verifies this repo's releases.
#[derive(Debug, Clone, Default)]
pub struct UpdateSettings {
    pub auto: bool,
    pub public_key_pem: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DaemonFileConfig {
    pub state_path: PathBuf,
    pub log_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct AccountConfig {
    /// Credential used only by the connector to authenticate Agent Bridge.
    /// Pairing supplies a host-bound `agbi_…` secret.
    pub bridge_credential: String,
    pub control_url: String,
    pub data_url: String,
    pub advanced: AdvancedConfig,
    pub agent: StdioAgentConfig,
    pub acp_capability: Option<AcpCapabilityConfig>,
    pub policy: LocalPolicy,
}

#[derive(Debug, Clone)]
pub struct AdvancedConfig {
    pub reconnect_base_ms: u64,
    pub reconnect_max_ms: u64,
    pub heartbeat_interval_ms: u64,
    pub send_ack_timeout_ms: u64,
}

impl Default for AdvancedConfig {
    fn default() -> Self {
        Self {
            reconnect_base_ms: default_reconnect_base_ms(),
            reconnect_max_ms: default_reconnect_max_ms(),
            heartbeat_interval_ms: default_heartbeat_interval_ms(),
            send_ack_timeout_ms: default_send_ack_timeout_ms(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StdioAgentConfig {
    pub command: String,
    pub args: Vec<String>,
    pub model: Option<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub inherit_env: bool,
    pub request_timeout_ms: u64,
    /// Upper bound for authenticate flows that wait on a human interaction.
    pub auth_timeout_ms: u64,
    pub prompt_timeout_ms: u64,
    pub agent_native_permission_mode: Option<String>,
    /// Backend-desired ACP config options (`{configId: value}`), applied per
    /// session via `session/set_config_option` at session start — mirrors how
    /// `agent_native_permission_mode` is applied via `set_mode`. Already clamped
    /// to `allowed_config_options` at the `config_update` boundary, so the adapter
    /// applies it verbatim (ACP-generic — opaque ids/values).
    pub config_options: Option<Value>,
    pub mcp_servers: Value,
    pub client_capabilities: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct AcpCapabilityConfig {
    pub delegation_id: String,
    pub private_key: String,
    pub kid: Option<String>,
    pub algorithm: String,
    pub request_id_prefix: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LocalPolicy {
    pub sessions: SessionsPolicy,
    pub prompt: PromptPolicy,
    pub workspace: WorkspacePolicy,
    pub env: EnvPolicy,
    pub config: RuntimeConfigPolicy,
    pub permission: PermissionPolicy,
    pub send: SendPolicy,
    pub file_upload: FileUploadPolicy,
    pub trace: TracePolicy,
    pub session_update: SessionUpdatePolicy,
    pub mcp: McpPolicy,
}

#[derive(Debug, Clone)]
pub struct SessionsPolicy {
    pub create: bool,
    pub load: bool,
    pub cancel: bool,
    pub terminate: bool,
    pub request_timeout_ms: u64,
}

#[derive(Debug, Clone)]
pub struct PromptPolicy {
    pub allow: bool,
    pub max_concurrent: usize,
    pub max_prompt_bytes: usize,
    pub max_duration_ms: u64,
    pub allow_attachments: bool,
    pub allow_images: bool,
    pub allow_audio: bool,
    pub allow_local_file_refs: bool,
}

#[derive(Debug, Clone)]
pub struct WorkspacePolicy {
    /// Explicit host opt-in. Commands run with the host account's OS permissions.
    pub remote_terminal: bool,
    /// Explicit host opt-in to open allow-listed files in registered applications.
    pub remote_open: bool,
    pub default_cwd: Option<PathBuf>,
    /// Run every channel the Backend pins no cwd for directly in `default_cwd`
    /// (the pre-isolation behaviour). Off by default: each such channel gets
    /// its own `<default_cwd>/.cheers/channels/<channel_id>`, so files one
    /// channel's turn writes are not where another channel's turn starts.
    pub shared_cwd: bool,
    pub backend_may_set_cwd: bool,
    pub allowed_roots: Vec<PathBuf>,
    /// Whether the connector serves the READ-ONLY git inspection ops
    /// (`git_status` / `git_diff` / `git_log`) on the workspace browser RPC.
    /// Default `Read`; `Off` refuses all git ops with `E_GIT_DISABLED`. These ops
    /// never mutate the repo regardless of this toggle.
    pub git_ops: GitOpsMode,
}

/// Read-only git inspection policy for the workspace browser RPC. Backwards
/// compatible: absent config ⇒ `Read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitOpsMode {
    /// Serve `git_status` / `git_diff` / `git_log` (read-only).
    #[default]
    Read,
    /// Refuse all git ops with `E_GIT_DISABLED`.
    Off,
}

#[derive(Debug, Clone)]
pub struct EnvPolicy {
    pub inherit: bool,
    pub allow: Vec<String>,
    pub set: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct RuntimeConfigPolicy {
    pub backend_may_set_model: bool,
    pub backend_may_set_native_options: bool,
    pub allowed_config_options: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PermissionPolicy {
    pub forward_to_backend: bool,
    pub wait_timeout_ms: u64,
    pub on_timeout: PermissionTimeoutAction,
    /// Auto-approve ACP tool-permission requests locally (select the "allow"
    /// option) without forwarding to the backend. Use when the gateway already
    /// enforces resource authz (channel membership + role), making the per-tool
    /// ACP prompt redundant. Default false.
    pub auto_allow: bool,
    /// Auto-approve Cheers native MCP tool requests locally (post_message,
    /// get_channel_info, read_workspace, etc.) without prompting the user. Default true.
    pub auto_allow_cheers_mcp: bool,
    // ── L0 set-mode envelope (ACP-generic; see BOT_CONFIG_GOVERNANCE.md) ──
    /// Whether the platform may change the session permission mode at runtime
    /// (L2 `session/set_mode`). Default true.
    pub backend_may_set_mode: bool,
    /// Opaque allow-list of ACP modeIds the platform may select via set_mode. The
    /// connector clamps a platform request by exact string match (it has NO notion
    /// of what any mode means — that's agent-specific). Empty = allow any mode the
    /// agent advertised in `session/new` → `availableModes`. The host (or the
    /// gateway's per-agent preset) decides which ids belong here.
    pub allowed_modes: Vec<String>,
}

impl PermissionPolicy {
    /// L0 clamp: whether the platform may switch the session to `mode`. Requires
    /// `backend_may_set_mode`; then `mode` must be in `allowed_modes` (empty = any).
    /// Pure string match — no agent-specific semantics. Consulted (alongside
    /// `backend_may_set_native_options`) when the backend pushes a posture mode via
    /// `config_update` → `agentNativePermissionMode`.
    pub fn may_set_mode(&self, mode: &str) -> bool {
        self.backend_may_set_mode
            && (self.allowed_modes.is_empty() || self.allowed_modes.iter().any(|m| m == mode))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionTimeoutAction {
    Cancel,
    Deny,
}

impl PermissionTimeoutAction {
    fn from_str(value: &str) -> anyhow::Result<Self> {
        match value {
            "cancel" => Ok(Self::Cancel),
            "deny" => Ok(Self::Deny),
            other => Err(anyhow!(
                "policy.permission.on_timeout must be \"cancel\" or \"deny\", got {other}"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SendPolicy {
    pub allow: bool,
    pub max_text_bytes: usize,
    pub max_files: usize,
}

#[derive(Debug, Clone)]
pub struct FileUploadPolicy {
    pub allow: bool,
    /// Upload images the agent puts in its own reply (ACP `image` content).
    /// On unless `allow = false` is written explicitly: the image is reply
    /// content the agent chose to emit, like its text. Images in the results of
    /// tools that read, fetch or run things are never sent — see
    /// `bridge_runtime::agent_files`.
    pub agent_output: bool,
    pub max_bytes: u64,
    pub allowed_content_types: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TracePolicy {
    pub allow: bool,
    pub max_message_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct SessionUpdatePolicy {
    pub allow: bool,
    pub include_metadata: bool,
}

/// How the Agent reaches the Cheers MCP endpoint
/// (docs/arch/MCP_AUTH_ISOLATION.md §3.4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpDelivery {
    /// `acp` for an Agent that advertises it; otherwise decide per Agent build
    /// from the Gateway's observations: `direct` for an Agent that picks up
    /// renewed tokens (tested on first use), `gateway` for one that keeps old
    /// ones (`crate::mcp_delivery`).
    #[default]
    Auto,
    /// The Agent calls the Gateway's `/mcp` itself, with the real bearer in
    /// `mcpServers[].headers`. Needs an Agent that re-reads headers on
    /// `session/load` to pick up a renewed token.
    Direct,
    /// The Agent calls the connector's loopback credential gateway with a
    /// per-channel local secret; the connector swaps in the real bearer.
    Gateway,
    /// The Agent sends MCP to the connector over the ACP connection
    /// (`mcp/message`), for an Agent advertising `mcpCapabilities.acp`. Falls
    /// back as `auto` would for one that does not.
    Acp,
}

#[derive(Debug, Clone)]
pub struct McpPolicy {
    pub delivery: McpDelivery,
    pub backend_may_inject_extra_servers: bool,
    pub allowed_servers: Vec<String>,
    pub servers: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    daemon: RawDaemon,
    #[serde(default)]
    update: RawUpdate,
    accounts: BTreeMap<String, RawAccount>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUpdate {
    #[serde(default)]
    auto: bool,
    #[serde(default)]
    public_key_file: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDaemon {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    home_dir: Option<String>,
    #[serde(default)]
    state_path: Option<String>,
    #[serde(default)]
    log_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAccount {
    bridge: RawBridge,
    adapter: RawAdapter,
    #[serde(default)]
    policy: RawPolicy,
    #[serde(default)]
    security: RawSecurity,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBridge {
    control_url: String,
    data_url: String,
    #[serde(default)]
    host_credential_env: Option<String>,
    #[serde(default)]
    host_credential_file: Option<String>,
    #[serde(default = "default_heartbeat_interval_ms")]
    heartbeat_interval_ms: u64,
    #[serde(default = "default_send_ack_timeout_ms")]
    ack_timeout_ms: u64,
    #[serde(default)]
    reconnect: RawReconnect,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReconnect {
    #[serde(default = "default_reconnect_base_ms")]
    base_ms: u64,
    #[serde(default = "default_reconnect_max_ms")]
    max_ms: u64,
}

impl Default for RawReconnect {
    fn default() -> Self {
        Self {
            base_ms: default_reconnect_base_ms(),
            max_ms: default_reconnect_max_ms(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAdapter {
    #[serde(rename = "type")]
    kind: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    /// Host default for the agent's ACP session mode, applied on session start
    /// via `session/set_mode` (e.g. "default" to make it ask for permissions).
    /// The bot's platform posture (`PUT /bots/:id/permissions/posture`) arrives
    /// as a `config_update` and overrides it — see docs/arch/ACP_APPROVAL_FLOW.md.
    #[serde(default)]
    permission_mode: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    #[serde(default)]
    sessions: RawSessionsPolicy,
    #[serde(default)]
    prompt: RawPromptPolicy,
    #[serde(default)]
    workspace: RawWorkspacePolicy,
    #[serde(default)]
    env: RawEnvPolicy,
    #[serde(default)]
    config: RawRuntimeConfigPolicy,
    #[serde(default)]
    permission: RawPermissionPolicy,
    #[serde(default)]
    send: RawSendPolicy,
    #[serde(default)]
    file_upload: RawFileUploadPolicy,
    #[serde(default)]
    trace: RawTracePolicy,
    #[serde(default)]
    session_update: RawSessionUpdatePolicy,
    #[serde(default)]
    mcp: RawMcpPolicy,
    #[serde(default)]
    /// Accepted for one-way config compatibility, but ignored. Native HTTP MCP
    /// removed the Connector's Agent-facing loopback server in 0.1.37.
    loopback: RawLoopbackPolicy,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSessionsPolicy {
    #[serde(default = "default_true")]
    create: bool,
    #[serde(default = "default_true")]
    load: bool,
    #[serde(default = "default_true")]
    cancel: bool,
    #[serde(default = "default_true")]
    terminate: bool,
    #[serde(default = "default_request_timeout_ms")]
    request_timeout_ms: u64,
}

impl Default for RawSessionsPolicy {
    fn default() -> Self {
        Self {
            create: true,
            load: true,
            cancel: true,
            terminate: true,
            request_timeout_ms: default_request_timeout_ms(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPromptPolicy {
    #[serde(default = "default_true")]
    allow: bool,
    #[serde(default = "default_max_concurrent")]
    max_concurrent: usize,
    #[serde(default = "default_max_prompt_bytes")]
    max_prompt_bytes: usize,
    #[serde(default = "default_prompt_timeout_ms")]
    max_duration_ms: u64,
    #[serde(default = "default_true")]
    allow_attachments: bool,
    #[serde(default = "default_true")]
    allow_images: bool,
    #[serde(default = "default_true")]
    allow_audio: bool,
    #[serde(default)]
    allow_local_file_refs: bool,
}

impl Default for RawPromptPolicy {
    /// Every field defers to the same function serde uses for it. A literal here
    /// is a second source of truth: serde only applies a field default when that
    /// field is missing from a table that IS present, so a config with no
    /// `[policy.prompt]` table at all comes through this impl instead — and the
    /// two would silently disagree.
    fn default() -> Self {
        Self {
            allow: default_true(),
            max_concurrent: default_max_concurrent(),
            max_prompt_bytes: default_max_prompt_bytes(),
            max_duration_ms: default_prompt_timeout_ms(),
            allow_attachments: default_true(),
            allow_images: default_true(),
            allow_audio: default_true(),
            allow_local_file_refs: false,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorkspacePolicy {
    #[serde(default)]
    remote_terminal: bool,
    #[serde(default)]
    remote_open: bool,
    #[serde(default)]
    default_cwd: Option<String>,
    #[serde(default)]
    shared_cwd: bool,
    #[serde(default)]
    backend_may_set_cwd: bool,
    #[serde(default)]
    allowed_roots: Vec<String>,
    /// `"read"` (default) | `"off"`. Serde default keeps existing configs working.
    #[serde(default = "default_git_ops")]
    git_ops: String,
}

fn default_git_ops() -> String {
    "read".to_string()
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnvPolicy {
    #[serde(default)]
    inherit: bool,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    set: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRuntimeConfigPolicy {
    #[serde(default)]
    backend_may_set_model: bool,
    #[serde(default)]
    backend_may_set_native_options: bool,
    #[serde(default)]
    allowed_config_options: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPermissionPolicy {
    #[serde(default = "default_true")]
    forward_to_backend: bool,
    #[serde(default = "default_permission_wait_timeout_ms")]
    wait_timeout_ms: u64,
    #[serde(default = "default_permission_on_timeout")]
    on_timeout: String,
    #[serde(default)]
    auto_allow: bool,
    #[serde(default = "default_true")]
    auto_allow_cheers_mcp: bool,
    #[serde(default = "default_true")]
    backend_may_set_mode: bool,
    #[serde(default)]
    allowed_modes: Vec<String>,
}

impl Default for RawPermissionPolicy {
    fn default() -> Self {
        Self {
            forward_to_backend: true,
            wait_timeout_ms: default_permission_wait_timeout_ms(),
            on_timeout: default_permission_on_timeout(),
            auto_allow: false,
            auto_allow_cheers_mcp: default_true(),
            backend_may_set_mode: true,
            allowed_modes: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSendPolicy {
    #[serde(default = "default_true")]
    allow: bool,
    #[serde(default = "default_max_send_text_bytes")]
    max_text_bytes: usize,
    #[serde(default = "default_max_send_files")]
    max_files: usize,
}

impl Default for RawSendPolicy {
    fn default() -> Self {
        Self {
            allow: true,
            max_text_bytes: default_max_send_text_bytes(),
            max_files: default_max_send_files(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFileUploadPolicy {
    #[serde(default)]
    allow: Option<bool>,
    #[serde(default = "default_file_upload_max_bytes")]
    max_bytes: u64,
    #[serde(default)]
    allowed_content_types: Vec<String>,
}

impl Default for RawFileUploadPolicy {
    fn default() -> Self {
        Self {
            allow: None,
            max_bytes: default_file_upload_max_bytes(),
            allowed_content_types: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTracePolicy {
    #[serde(default = "default_true")]
    allow: bool,
    #[serde(default = "default_trace_max_message_bytes")]
    max_message_bytes: usize,
}

impl Default for RawTracePolicy {
    fn default() -> Self {
        Self {
            allow: true,
            max_message_bytes: default_trace_max_message_bytes(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSessionUpdatePolicy {
    #[serde(default = "default_true")]
    allow: bool,
    #[serde(default = "default_true")]
    include_metadata: bool,
}

impl Default for RawSessionUpdatePolicy {
    fn default() -> Self {
        Self {
            allow: true,
            include_metadata: true,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMcpPolicy {
    /// Retired and ignored. Kept parseable so an existing TOML does not fail
    /// before the connector can report the native-HTTP migration requirement.
    #[serde(default)]
    #[serde(rename = "inject_cheers")]
    _inject_cheers: bool,
    #[serde(default)]
    delivery: McpDelivery,
    #[serde(default)]
    backend_may_inject_extra_servers: bool,
    #[serde(default)]
    allowed_servers: Vec<String>,
    #[serde(default)]
    servers: Vec<TomlValue>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLoopbackPolicy {
    #[serde(default, rename = "request_timeout_ms")]
    _request_timeout_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSecurity {
    #[serde(default)]
    acp_capability: Option<RawAcpCapability>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAcpCapability {
    delegation_id: String,
    #[serde(default)]
    private_key: Option<String>,
    #[serde(default)]
    private_key_env: Option<String>,
    #[serde(default)]
    private_key_file: Option<String>,
    #[serde(default = "default_acp_capability_algorithm")]
    algorithm: String,
    #[serde(default)]
    kid: Option<String>,
    #[serde(default)]
    request_id_prefix: Option<String>,
}

pub async fn load_config(config_path: &Path) -> anyhow::Result<ConnectorConfig> {
    let (raw, base_dir) = read_raw_config(config_path).await?;
    if raw.accounts.is_empty() {
        return Err(anyhow!("config.accounts must include at least one account"));
    }
    let daemon_config = normalize_daemon_file_config(raw.daemon, &base_dir)?;
    let update = normalize_update(raw.update, &base_dir).await?;
    let mut accounts = BTreeMap::new();
    for (id, raw_account) in raw.accounts {
        accounts.insert(
            id.clone(),
            normalize_account(&id, raw_account, &base_dir).await?,
        );
    }

    Ok(ConnectorConfig {
        accounts,
        state_path: daemon_config.state_path,
        log_dir: daemon_config.log_dir,
        update,
    })
}

async fn normalize_update(raw: RawUpdate, base_dir: &Path) -> anyhow::Result<UpdateSettings> {
    let public_key_pem = match raw.public_key_file.as_deref() {
        Some(value) => {
            let path = resolve_path(value, base_dir)?;
            Some(fs::read_to_string(&path).await.with_context(|| {
                format!("failed to read update.public_key_file {}", path.display())
            })?)
        }
        None => None,
    };
    Ok(UpdateSettings {
        auto: raw.auto,
        public_key_pem,
    })
}

pub async fn load_daemon_file_config(config_path: &Path) -> anyhow::Result<DaemonFileConfig> {
    let (raw, base_dir) = read_raw_config(config_path).await?;
    normalize_daemon_file_config(raw.daemon, &base_dir)
}

async fn read_raw_config(config_path: &Path) -> anyhow::Result<(RawConfig, PathBuf)> {
    let abs = std::fs::canonicalize(config_path)
        .with_context(|| format!("config file does not exist: {}", config_path.display()))?;
    let base_dir = abs
        .parent()
        .ok_or_else(|| anyhow!("config path has no parent: {}", abs.display()))?;
    let text = fs::read_to_string(&abs).await?;
    let raw: RawConfig = toml::from_str(&text)
        .with_context(|| format!("failed to parse TOML config {}", abs.display()))?;
    if raw.version.unwrap_or(CONFIG_VERSION) != CONFIG_VERSION {
        return Err(anyhow!(
            "unsupported config version {}; expected {}",
            raw.version.unwrap_or_default(),
            CONFIG_VERSION
        ));
    }
    Ok((raw, base_dir.to_path_buf()))
}

fn normalize_daemon_file_config(
    raw: RawDaemon,
    base_dir: &Path,
) -> anyhow::Result<DaemonFileConfig> {
    let state_path = match raw.state_path.as_deref() {
        Some(value) => resolve_path(value, base_dir)?,
        None => base_dir.join("state.json"),
    };
    let log_dir = raw
        .log_dir
        .as_deref()
        .map(|value| resolve_path(value, base_dir))
        .transpose()?;
    Ok(DaemonFileConfig {
        state_path,
        log_dir,
    })
}

async fn normalize_account(
    id: &str,
    raw: RawAccount,
    base_dir: &Path,
) -> anyhow::Result<AccountConfig> {
    if raw.adapter.kind != "stdio" {
        return Err(anyhow!(
            "accounts.{id}.adapter.type must be \"stdio\" for the ACP adapter"
        ));
    }
    let bridge_credential = read_bridge_credential(id, &raw.bridge, base_dir).await?;
    let policy = normalize_policy(id, raw.policy, base_dir)?;
    let env = materialize_env_policy(&policy.env)?;
    let (command, args) =
        normalize_adapter_launcher(&raw.adapter.command, raw.adapter.args, policy.env.inherit)?;
    let acp_capability = normalize_acp_capability(id, raw.security.acp_capability, base_dir)?;

    Ok(AccountConfig {
        bridge_credential,
        control_url: raw.bridge.control_url,
        data_url: raw.bridge.data_url,
        advanced: AdvancedConfig {
            reconnect_base_ms: raw.bridge.reconnect.base_ms,
            reconnect_max_ms: raw.bridge.reconnect.max_ms,
            heartbeat_interval_ms: raw.bridge.heartbeat_interval_ms,
            send_ack_timeout_ms: raw.bridge.ack_timeout_ms,
        },
        agent: StdioAgentConfig {
            command,
            args,
            model: None,
            cwd: policy.workspace.default_cwd.clone(),
            env,
            inherit_env: policy.env.inherit,
            request_timeout_ms: policy.sessions.request_timeout_ms,
            auth_timeout_ms: policy
                .sessions
                .request_timeout_ms
                .max(policy.permission.wait_timeout_ms),
            prompt_timeout_ms: policy.prompt.max_duration_ms,
            agent_native_permission_mode: raw.adapter.permission_mode,
            config_options: None,
            mcp_servers: policy.mcp.servers.clone(),
            client_capabilities: Some(client_capabilities()),
        },
        acp_capability,
        policy,
    })
}

fn normalize_policy(id: &str, raw: RawPolicy, base_dir: &Path) -> anyhow::Result<LocalPolicy> {
    let workspace_roots = resolve_existing_dirs(
        &raw.workspace.allowed_roots,
        base_dir,
        &format!("accounts.{id}.policy.workspace.allowed_roots"),
    )?;
    let default_cwd = match raw.workspace.default_cwd.as_deref() {
        Some(value) => {
            let path = resolve_existing_dir(
                value,
                base_dir,
                &format!("accounts.{id}.policy.workspace.default_cwd"),
            )?;
            if !workspace_roots.is_empty() && !path_is_allowed(&path, &workspace_roots) {
                return Err(anyhow!(
                    "accounts.{id}.policy.workspace.default_cwd must be under allowed_roots"
                ));
            }
            Some(path)
        }
        None => None,
    };
    let git_ops = match raw.workspace.git_ops.as_str() {
        "" | "read" => GitOpsMode::Read,
        "off" => GitOpsMode::Off,
        other => {
            return Err(anyhow!(
                "accounts.{id}.policy.workspace.git_ops must be \"read\" or \"off\", got {other:?}"
            ))
        }
    };
    let mcp_servers = toml_values_to_json_array(raw.mcp.servers)?;

    Ok(LocalPolicy {
        sessions: SessionsPolicy {
            create: raw.sessions.create,
            load: raw.sessions.load,
            cancel: raw.sessions.cancel,
            terminate: raw.sessions.terminate,
            request_timeout_ms: raw.sessions.request_timeout_ms,
        },
        prompt: PromptPolicy {
            allow: raw.prompt.allow,
            max_concurrent: raw.prompt.max_concurrent.max(1),
            max_prompt_bytes: raw.prompt.max_prompt_bytes.max(1),
            max_duration_ms: raw.prompt.max_duration_ms.max(1),
            allow_attachments: raw.prompt.allow_attachments,
            allow_images: raw.prompt.allow_images,
            allow_audio: raw.prompt.allow_audio,
            allow_local_file_refs: raw.prompt.allow_local_file_refs,
        },
        workspace: WorkspacePolicy {
            remote_terminal: raw.workspace.remote_terminal,
            remote_open: raw.workspace.remote_open,
            default_cwd,
            shared_cwd: raw.workspace.shared_cwd,
            backend_may_set_cwd: raw.workspace.backend_may_set_cwd,
            allowed_roots: workspace_roots,
            git_ops,
        },
        env: EnvPolicy {
            inherit: raw.env.inherit,
            allow: raw.env.allow,
            set: raw.env.set,
        },
        config: RuntimeConfigPolicy {
            backend_may_set_model: raw.config.backend_may_set_model,
            backend_may_set_native_options: raw.config.backend_may_set_native_options,
            allowed_config_options: raw.config.allowed_config_options,
        },
        permission: PermissionPolicy {
            forward_to_backend: raw.permission.forward_to_backend,
            wait_timeout_ms: raw.permission.wait_timeout_ms.max(1),
            on_timeout: PermissionTimeoutAction::from_str(&raw.permission.on_timeout)?,
            auto_allow: raw.permission.auto_allow,
            auto_allow_cheers_mcp: raw.permission.auto_allow_cheers_mcp,
            backend_may_set_mode: raw.permission.backend_may_set_mode,
            allowed_modes: raw.permission.allowed_modes,
        },
        send: SendPolicy {
            allow: raw.send.allow,
            max_text_bytes: raw.send.max_text_bytes.max(1),
            max_files: raw.send.max_files,
        },
        file_upload: FileUploadPolicy {
            allow: raw.file_upload.allow == Some(true),
            agent_output: raw.file_upload.allow != Some(false),
            max_bytes: raw.file_upload.max_bytes.max(1),
            allowed_content_types: raw.file_upload.allowed_content_types,
        },
        trace: TracePolicy {
            allow: raw.trace.allow,
            max_message_bytes: raw.trace.max_message_bytes.max(1),
        },
        session_update: SessionUpdatePolicy {
            allow: raw.session_update.allow,
            include_metadata: raw.session_update.include_metadata,
        },
        mcp: McpPolicy {
            delivery: raw.mcp.delivery,
            backend_may_inject_extra_servers: raw.mcp.backend_may_inject_extra_servers,
            allowed_servers: raw.mcp.allowed_servers,
            servers: mcp_servers,
        },
    })
}

async fn read_bridge_credential(
    id: &str,
    bridge: &RawBridge,
    base_dir: &Path,
) -> anyhow::Result<String> {
    let sources = [
        bridge.host_credential_env.is_some(),
        bridge.host_credential_file.is_some(),
    ]
    .into_iter()
    .filter(|present| *present)
    .count();
    if sources != 1 {
        return Err(anyhow!(
            "accounts.{id}.bridge must set exactly one of host_credential_env or host_credential_file"
        ));
    }
    if let Some(env_name) = &bridge.host_credential_env {
        let credential = env::var(env_name).with_context(|| {
            format!("accounts.{id}.bridge.host_credential_env {env_name} is not set")
        })?;
        return non_empty_secret(
            credential,
            &format!("accounts.{id}.bridge.host_credential_env"),
        );
    }
    if let Some(path) = &bridge.host_credential_file {
        let path = resolve_path(path, base_dir)
            .with_context(|| format!("accounts.{id}.bridge.host_credential_file is invalid"))?;
        let credential = fs::read_to_string(&path)
            .await
            .with_context(|| format!("failed to read host credential file {}", path.display()))?;
        return non_empty_secret(credential.trim().to_string(), "host credential file");
    }
    unreachable!("one host credential source must have matched")
}

fn non_empty_secret(value: String, field: &str) -> anyhow::Result<String> {
    if value.trim().is_empty() {
        Err(anyhow!("{field} resolved to an empty value"))
    } else {
        Ok(value)
    }
}

fn normalize_acp_capability(
    id: &str,
    raw: Option<RawAcpCapability>,
    base_dir: &Path,
) -> anyhow::Result<Option<AcpCapabilityConfig>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let private_key = match (raw.private_key, raw.private_key_env, raw.private_key_file) {
        (Some(value), None, None) => expand_env_value(&value, false)?,
        (None, Some(env_name), None) => env::var(&env_name).with_context(|| {
            format!("accounts.{id}.security.acp_capability.private_key_env {env_name} is not set")
        })?,
        (None, None, Some(path)) => {
            format!("file:{}", resolve_path(&path, base_dir)?.display())
        }
        _ => {
            return Err(anyhow!(
                "accounts.{id}.security.acp_capability must set exactly one private_key source"
            ))
        }
    };
    Ok(Some(AcpCapabilityConfig {
        delegation_id: raw.delegation_id,
        private_key,
        kid: raw.kid,
        algorithm: raw.algorithm,
        request_id_prefix: raw.request_id_prefix,
    }))
}

fn materialize_env_policy(policy: &EnvPolicy) -> anyhow::Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for name in &policy.allow {
        if !valid_env_name(name) {
            return Err(anyhow!("policy.env.allow contains invalid env name {name}"));
        }
        let value = env::var(name).or_else(|error| {
            #[cfg(windows)]
            if name == "HOME" {
                return env::var("USERPROFILE");
            }
            Err(error)
        });
        if let Ok(value) = value {
            out.insert(name.clone(), value);
        }
    }
    for (name, value) in &policy.set {
        if !valid_env_name(name) {
            return Err(anyhow!("policy.env.set contains invalid env name {name}"));
        }
        out.insert(name.clone(), expand_env_value(value, false)?);
    }
    Ok(out)
}

fn valid_env_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Resolve an adapter command for the connector's process policy. When possible
/// we make a bare command absolute even if the child inherits its environment:
/// launchd/systemd often provide a much smaller PATH than the interactive shell
/// that generated the config.
fn normalize_command_for_env_policy(command: &str, inherit_env: bool) -> anyhow::Result<String> {
    let command = command.trim();
    if command.is_empty() {
        return Err(anyhow!("adapter.command must not be empty"));
    }
    if Path::new(command).is_absolute()
        || command.contains(std::path::MAIN_SEPARATOR)
        || command.contains('/')
    {
        return Ok(command.to_string());
    }
    if let Some(path) = find_command_in_path(command) {
        return Ok(path.display().to_string());
    }
    if inherit_env {
        return Ok(command.to_string());
    }
    Err(anyhow!(
        "adapter.command {command} is not absolute and was not found in PATH; set policy.env.inherit=true or use an absolute command path"
    ))
}

/// Convert npm ACP shims with `#!/usr/bin/env node` into an explicit Node
/// process. The connector may deliberately clear the child environment, and
/// macOS launchd/systemd do not reliably inherit an interactive PATH; leaving
/// the shim as `adapter.command` would otherwise fail with `env: node: No such
/// file or directory` even when Node is installed.
///
/// This normalization is in-memory: it protects every `start`/`run` path,
/// including hand-written configs. The installer also persists the same shape
/// so a managed service is self-explanatory when inspected later.
fn normalize_adapter_launcher(
    command: &str,
    mut args: Vec<String>,
    inherit_env: bool,
) -> anyhow::Result<(String, Vec<String>)> {
    let command = normalize_command_for_env_policy(command, inherit_env)?;
    let path = Path::new(&command);
    #[cfg(windows)]
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd"))
    {
        let script = npm_shim_entry(path)?;
        let node = find_command_in_path("node")
            .ok_or_else(|| anyhow!("Node.js is required to run the npm ACP adapter {command}"))?;
        args.insert(0, script.display().to_string());
        return Ok((node.display().to_string(), args));
    }
    let is_node_shim = path.is_file()
        && std::fs::read_to_string(path)
            .ok()
            .and_then(|content| content.lines().next().map(str::to_owned))
            .is_some_and(|line| line.trim() == "#!/usr/bin/env node");
    if !is_node_shim {
        return Ok((command, args));
    }

    let node = find_command_in_path("node").ok_or_else(|| {
        anyhow!(
            "adapter.command {} is a Node.js ACP shim, but node was not found in PATH; install Node.js or set adapter.command to an absolute Node path and put the shim path first in adapter.args",
            path.display()
        )
    })?;
    let script = path.display().to_string();
    if args.first() != Some(&script) {
        args.insert(0, script);
    }
    Ok((node.display().to_string(), args))
}

fn find_command_in_path(command: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        let candidate = dir.join(command);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        for extension in ["exe", "cmd"] {
            let candidate = dir.join(format!("{command}.{extension}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(windows)]
fn npm_shim_entry(shim: &Path) -> anyhow::Result<PathBuf> {
    let name = shim
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| anyhow!("invalid npm adapter shim name"))?;
    let root = shim
        .parent()
        .ok_or_else(|| anyhow!("npm adapter has no parent directory"))?
        .join("node_modules");
    let packages = std::fs::read_dir(&root)
        .with_context(|| format!("cannot inspect npm packages in {}", root.display()))?;
    for package in packages.flatten() {
        let paths = if package.file_name().to_string_lossy().starts_with('@') {
            std::fs::read_dir(package.path())
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.path())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        } else {
            vec![package.path()]
        };
        for package_path in paths {
            let Ok(raw) = std::fs::read_to_string(package_path.join("package.json")) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let bin = match manifest.get("bin") {
                Some(serde_json::Value::Object(entries)) => entries
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .and_then(|(_, value)| value.as_str()),
                Some(serde_json::Value::String(value))
                    if manifest
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|value| value.rsplit('/').next())
                        .is_some_and(|value| value.eq_ignore_ascii_case(name)) =>
                {
                    Some(value.as_str())
                }
                _ => None,
            };
            let Some(bin) = bin else { continue };
            let package_root = package_path.canonicalize()?;
            let script = package_path.join(bin).canonicalize()?;
            if !script.starts_with(&package_root) || !script.is_file() {
                return Err(anyhow!(
                    "npm adapter entry is outside its package: {}",
                    script.display()
                ));
            }
            return Ok(script);
        }
    }
    Err(anyhow!("could not resolve npm adapter {name}; install its package globally or configure an absolute Node.js script"))
}

fn client_capabilities() -> Value {
    // Single source of truth lives in the ACP protocol layer so the configured
    // value and the adapter's in-code fallback can never diverge.
    crate::acp_semantics::default_client_capabilities()
}

fn toml_values_to_json_array(values: Vec<TomlValue>) -> anyhow::Result<Value> {
    let mut out = Vec::with_capacity(values.len());
    for value in values {
        out.push(serde_json::to_value(value).context("failed to convert TOML MCP server entry")?);
    }
    Ok(Value::Array(out))
}

fn resolve_existing_dirs(
    values: &[String],
    base_dir: &Path,
    field: &str,
) -> anyhow::Result<Vec<PathBuf>> {
    values
        .iter()
        .map(|value| resolve_existing_dir(value, base_dir, field))
        .collect()
}

fn resolve_existing_dir(value: &str, base_dir: &Path, field: &str) -> anyhow::Result<PathBuf> {
    let path = resolve_path(value, base_dir).with_context(|| format!("{field} is invalid"))?;
    let metadata = std::fs::metadata(&path)
        .with_context(|| format!("{field} does not exist: {}", path.display()))?;
    if !metadata.is_dir() {
        return Err(anyhow!("{field} is not a directory: {}", path.display()));
    }
    path.canonicalize()
        .with_context(|| format!("failed to canonicalize {}", path.display()))
}

fn path_is_allowed(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

fn resolve_path(value: &str, base_dir: &Path) -> anyhow::Result<PathBuf> {
    let mut expanded = expand_env_value(value.trim(), true)?;
    if expanded == "~" {
        expanded = home_dir()?;
    } else if let Some(rest) = expanded.strip_prefix("~/") {
        expanded = format!("{}/{}", home_dir()?, rest);
    }
    let path = PathBuf::from(expanded);
    Ok(if path.is_absolute() {
        path
    } else {
        base_dir.join(path)
    })
}

fn expand_env_value(value: &str, strict: bool) -> anyhow::Result<String> {
    if let Some(name) = value.strip_prefix('$') {
        if valid_env_name(name) {
            return lookup_env(name, strict);
        }
    }

    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let name = &after[..end];
        out.push_str(&lookup_env(name, strict)?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn lookup_env(name: &str, strict: bool) -> anyhow::Result<String> {
    if name == "PWD" {
        if let Ok(cwd) = env::current_dir() {
            return Ok(cwd.display().to_string());
        }
    }
    match env::var(name) {
        Ok(value) => Ok(value),
        Err(_) if strict => Err(anyhow!("environment variable {name} is not set")),
        Err(_) => Ok(String::new()),
    }
}

fn home_dir() -> anyhow::Result<String> {
    #[cfg(windows)]
    return env::var("USERPROFILE").map_err(|_| anyhow!("USERPROFILE is not set"));
    #[cfg(not(windows))]
    return env::var("HOME").map_err(|_| anyhow!("HOME is not set"));
}

fn default_true() -> bool {
    true
}

/// Turns this daemon may run at once, across every channel the bot works in.
///
/// One bot serves many channels through a single agent process, so 1 would make
/// a second channel wait for the first to finish — the exact head-of-line block
/// the runtime's lock discipline is built to avoid. The value bounds the agent
/// process and the provider's rate limits; per-channel ordering is a separate
/// guarantee, held by the per-session lock.
fn default_max_concurrent() -> usize {
    4
}

fn default_max_prompt_bytes() -> usize {
    200_000
}

fn default_request_timeout_ms() -> u64 {
    120_000
}

fn default_prompt_timeout_ms() -> u64 {
    900_000
}

fn default_reconnect_base_ms() -> u64 {
    500
}

fn default_reconnect_max_ms() -> u64 {
    30_000
}

fn default_heartbeat_interval_ms() -> u64 {
    25_000
}

fn default_send_ack_timeout_ms() -> u64 {
    10 * 60_000
}

fn default_permission_wait_timeout_ms() -> u64 {
    15 * 60_000
}

fn default_permission_on_timeout() -> String {
    "cancel".to_string()
}

fn default_max_send_text_bytes() -> usize {
    200_000
}

fn default_max_send_files() -> usize {
    10
}

fn default_file_upload_max_bytes() -> u64 {
    25 * 1024 * 1024
}

fn default_trace_max_message_bytes() -> usize {
    32_000
}

fn default_acp_capability_algorithm() -> String {
    "ed25519".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `delivery` 缺省为 auto；未知值在加载时报错，不能悄悄回落。
    #[test]
    fn mcp_delivery_defaults_to_auto_and_rejects_unknown_modes() {
        let empty: RawMcpPolicy = toml::from_str("").unwrap();
        assert_eq!(empty.delivery, McpDelivery::Auto);
        assert_eq!(RawMcpPolicy::default().delivery, McpDelivery::Auto);
        let gateway: RawMcpPolicy = toml::from_str("delivery = \"gateway\"").unwrap();
        assert_eq!(gateway.delivery, McpDelivery::Gateway);
        assert!(toml::from_str::<RawMcpPolicy>("delivery = \"proxy\"").is_err());
        assert!(toml::from_str::<RawMcpPolicy>("credential_gateway = true").is_err());
    }

    /// 配置里整个 `[policy.prompt]` 表缺席时，走的是 `Default` impl 而不是 serde
    /// 的字段默认——两者曾经不一致，把并发上限悄悄钉死在 1。
    #[test]
    fn prompt_policy_defaults_agree_between_serde_and_default_impl() {
        let from_default = RawPromptPolicy::default();
        let from_empty_table: RawPromptPolicy = toml::from_str("").unwrap();
        assert_eq!(
            from_default.max_concurrent, from_empty_table.max_concurrent,
            "缺表与缺字段必须得到同一个并发上限"
        );
        assert_eq!(from_default.max_concurrent, default_max_concurrent());
        assert_eq!(from_default.allow, from_empty_table.allow);
        assert_eq!(
            from_default.max_prompt_bytes,
            from_empty_table.max_prompt_bytes
        );
        assert_eq!(
            from_default.max_duration_ms,
            from_empty_table.max_duration_ms
        );
        assert_eq!(
            from_default.allow_attachments,
            from_empty_table.allow_attachments
        );
        assert_eq!(from_default.allow_images, from_empty_table.allow_images);
        assert_eq!(from_default.allow_audio, from_empty_table.allow_audio);
        assert_eq!(
            from_default.allow_local_file_refs,
            from_empty_table.allow_local_file_refs
        );
    }

    #[tokio::test]
    async fn loads_toml_config_with_local_policy() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        std::env::set_var("CHEERS_TEST_TOKEN", "token-1");
        std::env::set_var("CHEERS_TEST_SECRET", "secret-1");
        let config_path = dir.path().join("cheers-daemon.toml");
        std::fs::write(
            &config_path,
            format!(
                r#"
version = 1

[daemon]
state_path = "state.json"
log_dir = "logs"

[accounts.local.bridge]
control_url = "wss://example.test/control"
data_url = "wss://example.test/data"
host_credential_env = "CHEERS_TEST_TOKEN"
heartbeat_interval_ms = 10000
ack_timeout_ms = 120000

[accounts.local.bridge.reconnect]
base_ms = 250
max_ms = 5000

[accounts.local.adapter]
type = "stdio"
command = "{}"
args = ["--flag"]

[accounts.local.policy.workspace]
default_cwd = "{}"
allowed_roots = ["{}"]
backend_may_set_cwd = true

[accounts.local.policy.sessions]
request_timeout_ms = 333000

[accounts.local.policy.prompt]
max_duration_ms = 444000
max_prompt_bytes = 12345

[accounts.local.policy.env]
inherit = false
allow = ["CHEERS_TEST_SECRET"]

[accounts.local.policy.config]
backend_may_set_model = false
backend_may_set_native_options = false
allowed_config_options = ["mode"]

[accounts.local.policy.permission]
forward_to_backend = true
wait_timeout_ms = 555000
on_timeout = "cancel"

[accounts.local.policy.send]
allow = true
max_text_bytes = 7777
max_files = 2

[accounts.local.policy.file_upload]
allow = false
max_bytes = 4096
allowed_content_types = ["text/plain"]

[accounts.local.policy.trace]
allow = true
max_message_bytes = 888

[accounts.local.policy.session_update]
allow = true
include_metadata = false

[accounts.local.policy.loopback]
request_timeout_ms = 666000

[accounts.local.policy.mcp]
delivery = "gateway"
"#,
                std::env::current_exe().unwrap().display(),
                workspace.display(),
                workspace.display()
            ),
        )
        .unwrap();

        let config = load_config(&config_path).await.unwrap();
        let expected_state_path = config_path
            .canonicalize()
            .unwrap()
            .parent()
            .unwrap()
            .join("state.json");
        assert_eq!(config.state_path, expected_state_path);
        assert_eq!(
            config.log_dir.as_ref().unwrap(),
            &config_path
                .canonicalize()
                .unwrap()
                .parent()
                .unwrap()
                .join("logs")
        );
        let account = config.accounts.get("local").unwrap();
        assert_eq!(account.bridge_credential, "token-1");
        assert_eq!(account.advanced.reconnect_base_ms, 250);
        assert_eq!(account.agent.args, vec!["--flag"]);
        assert_eq!(account.agent.request_timeout_ms, 333000);
        assert_eq!(account.agent.auth_timeout_ms, 555000);
        assert_eq!(account.agent.prompt_timeout_ms, 444000);
        assert_eq!(account.policy.prompt.max_prompt_bytes, 12345);
        assert!(!account.agent.inherit_env);
        assert_eq!(
            account.agent.env.get("CHEERS_TEST_SECRET"),
            Some(&"secret-1".to_string())
        );
        assert_eq!(
            account.agent.client_capabilities.as_ref().unwrap()["fs"]["readTextFile"],
            false
        );
        assert_eq!(
            account.agent.client_capabilities.as_ref().unwrap()["fs"]["writeTextFile"],
            false
        );
        assert_eq!(
            account.agent.client_capabilities.as_ref().unwrap()["terminal"],
            false
        );
        // Dedup invariant: config must advertise EXACTLY the ACP protocol
        // layer's single source of truth, never a divergent literal.
        assert_eq!(
            account.agent.client_capabilities.as_ref().unwrap(),
            &crate::acp_semantics::default_client_capabilities()
        );
        assert_eq!(account.policy.permission.wait_timeout_ms, 555000);
        assert!(matches!(
            account.policy.permission.on_timeout,
            PermissionTimeoutAction::Cancel
        ));
        assert_eq!(account.policy.send.max_text_bytes, 7777);
        assert_eq!(account.policy.file_upload.max_bytes, 4096);
        assert_eq!(
            account.policy.file_upload.allowed_content_types,
            vec!["text/plain".to_string()]
        );
        assert_eq!(account.policy.trace.max_message_bytes, 888);
        assert!(!account.policy.session_update.include_metadata);
        assert_eq!(account.policy.mcp.delivery, McpDelivery::Gateway);
    }

    #[tokio::test]
    async fn requires_host_credential_and_rejects_legacy_bot_token() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("cheers-daemon.toml");
        std::fs::write(
            &config_path,
            r#"
version = 1

[accounts.local.bridge]
control_url = "wss://example.test/control"
data_url = "wss://example.test/data"

[accounts.local.adapter]
type = "stdio"
command = "/bin/echo"
"#,
        )
        .unwrap();

        let err = load_config(&config_path).await.unwrap_err().to_string();
        assert!(err.contains("host_credential_env") || err.contains("host_credential_file"));

        std::fs::write(
            &config_path,
            r#"
version = 1
[accounts.local.bridge]
control_url = "wss://example.test/control"
data_url = "wss://example.test/data"
bot_token_env = "LEGACY_BOT_TOKEN"
[accounts.local.adapter]
type = "stdio"
command = "/bin/echo"
"#,
        )
        .unwrap();
        let err = format!("{:#}", load_config(&config_path).await.unwrap_err());
        assert!(err.contains("bot_token_env") || err.contains("unknown field"));
    }

    #[test]
    fn normalizes_node_shebang_adapter_to_explicit_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("codex-acp");
        std::fs::write(&shim, "#!/usr/bin/env node\nconsole.log('ACP')\n").unwrap();
        let expected_node = find_command_in_path("node").expect("test host has node");

        let (command, args) = normalize_adapter_launcher(
            shim.to_str().unwrap(),
            vec!["--verbose".to_string()],
            false,
        )
        .unwrap();

        assert_eq!(command, expected_node.display().to_string());
        assert_eq!(args[0], shim.display().to_string());
        assert_eq!(args[1], "--verbose");
    }
}
