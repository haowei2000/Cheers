//! Connector config (TOML) generator for the 3-mode Host pairing flow.
//!
//! Renders a ready-to-run `cheers-daemon.<name>.toml` for the host-side
//! `cce-acp-connector` from a bot + a chosen agent type. The schema mirrors the
//! connector's own parser (see `packages/cheers-acp-connector-rs/src/config.rs`)
//! and the hand-written examples; this is the single place the gateway produces
//! that file so the manual / script / agent modes can never drift apart.
//!
//! Agent presets: builtins come from [`crate::domain::agent_catalog`]. Every other
//! id is resolved from the live ACP registry's **npx** distribution (see
//! [`crate::domain::acp_registry`]) so new registry agents need no gateway
//! release to get a usable config. Unknown / unreachable ids fall back to a
//! clearly-marked placeholder (`needs_edit`).
//!
//! The credential is NEVER inlined here. The config points at an
//! `host_credential_file`
//! sidecar (mode 3 manual + mode 2 script write the plaintext there with 0600),
//! keeping the secret out of the (potentially copied / committed) config body.

use crate::domain::acp_registry::{self, BinaryLaunch, PackageLaunch};
use crate::domain::agent_catalog::{self, BuiltinLaunch};

/// WS sub-paths the connector dials on the gateway's agent-bridge.
const CONTROL_PATH: &str = "/ws/agent-bridge/control";
const DATA_PATH: &str = "/ws/agent-bridge/data";

/// adapter.command when the real one is unknown. Absolute and nonexistent, so
/// install scripts refuse it instead of resolving a same-named program on PATH.
const PLACEHOLDER_COMMAND: &str = "/path/to/your-acp-agent";

/// Fallback public base when `CHEERS_CONNECTOR_PUBLIC_BASE` is unset. Points at
/// the gateway directly; for local kind this requires a `kubectl port-forward`
/// (or set the env to the frontend NodePort `ws://localhost:30080`, which nginx
/// proxies to the gateway). Surfaced honestly via [`Reachability`].
pub const DEFAULT_PUBLIC_BASE: &str = "ws://localhost:8000";

/// How the rendered config references the host credential.
pub enum TokenRef {
    HostFile(String),
    HostEnv(String),
}

/// A built-in or registry-derived agent profile: which ACP adapter binary to
/// spawn and the minimal env it needs. Unknown agent types fall back to a
/// clearly-marked placeholder the user must edit (`needs_edit`).
struct AgentPreset {
    /// adapter.command — the stdio ACP agent binary.
    command: String,
    /// adapter.args — argv passed to `command`. Non-empty when the agent's ACP
    /// mode is a subcommand of its main binary rather than a dedicated adapter.
    args: Vec<String>,
    /// policy.env.allow — only these are copied from the connector env into the
    /// child (env.inherit stays false, the safe default).
    env_allow: Vec<String>,
    /// adapter.permission_mode — host default the bot posture overrides; None omits it.
    permission_mode: Option<String>,
    /// policy.permission.allowed_modes — opaque ACP modeIds the platform may select
    /// at runtime (L0 set-mode envelope). Agent-SPECIFIC. Empty = any mode the
    /// agent advertises.
    allowed_modes: Vec<String>,
    /// policy.config.allowed_config_options — opaque ACP config option ids.
    allowed_config_options: Vec<String>,
}

impl AgentPreset {
    /// True when `command` is a placeholder the user must replace before it runs.
    fn needs_edit(&self) -> bool {
        self.command == PLACEHOLDER_COMMAND
    }
}

fn strings(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| (*s).to_string()).collect()
}

fn preset_from_builtin(launch: &BuiltinLaunch) -> AgentPreset {
    let mut env_allow = strings(&["HOME", "PATH"]);
    env_allow.extend(strings(launch.env_allow));
    AgentPreset {
        command: launch.command.into(),
        args: strings(launch.args),
        env_allow,
        permission_mode: launch.permission_mode.map(str::to_string),
        allowed_modes: strings(launch.allowed_modes),
        allowed_config_options: strings(launch.allowed_config_options),
    }
}

fn generic_preset() -> AgentPreset {
    AgentPreset {
        command: PLACEHOLDER_COMMAND.into(),
        args: vec![],
        env_allow: strings(&["HOME", "PATH"]),
        permission_mode: None,
        allowed_modes: vec![],
        allowed_config_options: vec![],
    }
}

fn preset_from_package(launch: &PackageLaunch) -> AgentPreset {
    let mut env_allow = strings(&["HOME", "PATH"]);
    for k in &launch.env_keys {
        if !env_allow.iter().any(|e| e == k) {
            env_allow.push(k.clone());
        }
    }
    // npm unreachable, or a package with several unrelated commands: never guess
    // from the package name (`@minimax-ai/code` would launch VS Code's `code`).
    let command =
        acp_registry::adapter_command_for(launch).unwrap_or_else(|| PLACEHOLDER_COMMAND.into());
    AgentPreset {
        command,
        args: acp_registry::adapter_args_for(launch),
        env_allow,
        permission_mode: None,
        allowed_modes: vec![],
        allowed_config_options: strings(&["model"]),
    }
}

fn preset_from_binary(launch: &BinaryLaunch) -> AgentPreset {
    let Some(target) = acp_registry::representative_binary_target(launch) else {
        return generic_preset();
    };
    let mut env_allow = strings(&["HOME", "PATH"]);
    for k in &target.env_keys {
        if !env_allow.iter().any(|e| e == k) {
            env_allow.push(k.clone());
        }
    }
    if let Some(agent) = agent_catalog::lookup(&launch.id) {
        for k in agent.extra_env_allow {
            if !env_allow.iter().any(|e| e == k) {
                env_allow.push((*k).into());
            }
        }
    }
    AgentPreset {
        command: acp_registry::bin_name_from_cmd(&target.cmd),
        args: target.args.clone(),
        env_allow,
        permission_mode: None,
        allowed_modes: vec![],
        allowed_config_options: strings(&["model"]),
    }
}

fn preset_for(agent_type: &str) -> AgentPreset {
    if let Some(launch) = agent_catalog::lookup(agent_type).and_then(|a| a.launch.as_ref()) {
        return preset_from_builtin(launch);
    }
    let id = agent_catalog::registry_id(agent_type);
    if id == agent_catalog::GENERIC_ID {
        return generic_preset();
    }
    if let Some(launch) = acp_registry::package_launch_for(&id) {
        return preset_from_package(&launch);
    }
    if let Some(launch) = acp_registry::binary_launch_for(&id) {
        return preset_from_binary(&launch);
    }
    generic_preset()
}

/// Posture envelope for an agent type: `(preset default mode, L0 allowed_modes)`.
/// The owner posture API/UI uses this to validate a requested mode and populate
/// the dropdown — it mirrors the same per-agent `preset_for` source of truth that
/// renders the connector TOML, so platform and connector agree on selectable modes.
pub fn posture_preset(agent_type: &str) -> (Option<String>, Vec<String>) {
    // Only builtins carry a mode envelope; registry-derived presets never do, so
    // this stays a pure catalog read (callers are async handlers — no registry
    // or npm fetch here).
    match agent_catalog::lookup(agent_type).and_then(|a| a.launch.as_ref()) {
        Some(launch) => (
            launch.permission_mode.map(str::to_string),
            strings(launch.allowed_modes),
        ),
        None => (None, vec![]),
    }
}

/// Drop the `mode` config option for agents whose permission mode is a first-class
/// posture control (non-empty `allowed_modes`): mode is changed via `set_mode`, so
/// exposing it ALSO as a generic `set_config_option` (agents like Claude advertise a
/// `configOptions` entry with id/category `"mode"`) is a duplicate control. Agents
/// WITHOUT a preset keep it — an empty `allowed_modes` hides the posture control, so
/// the config option is then their only way to change mode.
pub fn dedup_mode_config_options(
    agent_type: &str,
    mut options: Vec<serde_json::Value>,
) -> Vec<serde_json::Value> {
    let (_, allowed) = posture_preset(agent_type);
    if allowed.is_empty() {
        return options;
    }
    options.retain(|o| {
        let field = |k: &str| o.get(k).and_then(serde_json::Value::as_str);
        field("id") != Some("mode") && field("category") != Some("mode")
    });
    options
}

/// Overlay the ACP native model-state API onto the advertised config options:
/// when the snapshot (`connector_control.options.options`) carries `models`
/// (SessionModelState: `availableModels` / `currentModelId`) but no config
/// option with id/category "model", synthesize a select option so the owner UI
/// gets a model dropdown for agents (e.g. older codex-acp) that expose models
/// only via `session/set_model`. The synthesized id is "model" — the same id
/// the connector's L0 `allowed_config_options` whitelists, and its set path
/// falls back to `session/set_model` when `session/set_config_option` fails.
pub fn overlay_model_state(
    snapshot: &serde_json::Value,
    mut options: Vec<serde_json::Value>,
) -> Vec<serde_json::Value> {
    use serde_json::{json, Value};
    let has_model = options.iter().any(|o| {
        let field = |k: &str| o.get(k).and_then(Value::as_str);
        field("id") == Some("model") || field("category") == Some("model")
    });
    if has_model {
        return options;
    }
    let Some(models) = snapshot.get("models") else {
        return options;
    };
    let values: Vec<Value> = models
        .get("availableModels")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|m| {
                    let id = m.get("modelId").and_then(Value::as_str)?;
                    Some(json!({
                        "value": id,
                        "name": m.get("name").and_then(Value::as_str).unwrap_or(id),
                    }))
                })
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        return options;
    }
    // The flattened top-level currentModelId (session snapshot / current_model_update)
    // wins over the possibly-stale one nested in the models state.
    let current = snapshot
        .get("currentModelId")
        .or_else(|| models.get("currentModelId"))
        .cloned()
        .unwrap_or(Value::Null);
    options.push(json!({
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": current,
        "options": values,
    }));
    options
}

/// Project a raw ACP session snapshot into the flat select vocabulary exposed by
/// the owner and session-control APIs. ACP select options may be grouped; group
/// names qualify flattened labels, while leaf `value`s remain the actual values
/// accepted by session/set_config_option. Keep the persisted snapshot raw.
/// `None` preserves the manual-override path when no vocabulary was advertised.
pub fn advertised_config_options(
    agent_type: &str,
    snapshot: &serde_json::Value,
) -> Option<Vec<serde_json::Value>> {
    use serde_json::Value;
    let base = snapshot.get("configOptions").and_then(Value::as_array);
    let mut options = overlay_model_state(snapshot, base.cloned().unwrap_or_default());
    if options.is_empty() && base.is_none() {
        return None;
    }
    options = dedup_mode_config_options(agent_type, options);
    for option in &mut options {
        let Some(values) = option.get_mut("options").and_then(Value::as_array_mut) else {
            continue;
        };
        let mut leaves = Vec::new();
        for value in values.iter() {
            if value.get("value").and_then(Value::as_str).is_some() {
                leaves.push(value.clone());
            } else if value.get("group").and_then(Value::as_str).is_some() {
                if let Some(group) = value.get("options").and_then(Value::as_array) {
                    for leaf in group
                        .iter()
                        .filter(|leaf| leaf.get("value").and_then(Value::as_str).is_some())
                    {
                        let mut projected = leaf.clone();
                        if let (Some(group_name), Some(name)) = (
                            value.get("name").and_then(Value::as_str),
                            leaf.get("name").and_then(Value::as_str),
                        ) {
                            if !group_name.is_empty() {
                                projected["name"] = Value::String(format!("{group_name} · {name}"));
                            }
                        }
                        leaves.push(projected);
                    }
                }
            }
        }
        *values = leaves;
    }
    Some(options)
}

/// Inputs for [`render_toml`]. `account_id` is the TOML table key under
/// `[accounts.<id>...]` and the daemon `--name`; it is sanitized for you.
pub struct RenderParams {
    /// Bot display/login name; sanitized into a TOML bare key.
    pub account_id: String,
    /// Catalog id, ACP registry id, or generic (drives adapter.command).
    pub agent_type: String,
    /// Public WS base, e.g. `ws://localhost:30080` or `wss://host`. No trailing
    /// path — the control/data sub-paths are appended here.
    pub public_base: String,
    /// How the config should reference the bot token.
    pub token_ref: TokenRef,
}

/// Sanitize an arbitrary bot name into a TOML bare key (`[A-Za-z0-9_-]`),
/// lowercased, non-empty. TOML table keys and the daemon `--name` both accept
/// this set; everything else collapses to `_`.
pub fn sanitize_account_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '_' || c == '-').to_string();
    if trimmed.is_empty() {
        "bot".to_string()
    } else {
        trimmed
    }
}

/// Join a public base with the control WS sub-path (trailing slash tolerant).
pub fn control_url(public_base: &str) -> String {
    format!("{}{CONTROL_PATH}", public_base.trim_end_matches('/'))
}

/// Join a public base with the data WS sub-path.
pub fn data_url(public_base: &str) -> String {
    format!("{}{DATA_PATH}", public_base.trim_end_matches('/'))
}

/// Minimal TOML basic-string escaping for the few values we interpolate.
fn toml_str(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Render a complete, loadable connector config. The output mirrors the
/// connector's parser exactly; a missing `~/.cheers/workspace` (referenced by
/// the workspace policy) must be created before start — the install script and
/// manual docs both do this.
///
/// Blocking: registry-derived presets may fetch the ACP and npm registries, so
/// async callers must run this on a blocking thread.
pub fn render_toml(params: &RenderParams) -> String {
    render_bound_toml(params, None)
}

/// Use existing URL fields so older connectors can still load the file.
pub fn render_bound_toml(params: &RenderParams, binding_id: Option<&str>) -> String {
    let id = sanitize_account_id(&params.account_id);
    let preset = preset_for(&params.agent_type);
    let suffix = binding_id
        .map(|id| format!("?binding_id={id}"))
        .unwrap_or_default();
    let control = control_url(&params.public_base) + &suffix;
    let data = data_url(&params.public_base) + &suffix;

    let token_line = match &params.token_ref {
        TokenRef::HostFile(path) => {
            format!("host_credential_file = {}", toml_str(path))
        }
        TokenRef::HostEnv(name) => {
            format!("host_credential_env  = {}", toml_str(name))
        }
    };

    let env_allow = preset
        .env_allow
        .iter()
        .map(|v| toml_str(v))
        .collect::<Vec<_>>()
        .join(", ");

    let args = preset
        .args
        .iter()
        .map(|v| toml_str(v))
        .collect::<Vec<_>>()
        .join(", ");

    let permission_mode_line = match &preset.permission_mode {
        Some(mode) => format!("\npermission_mode = {}", toml_str(mode)),
        None => String::new(),
    };

    let allowed_modes = preset
        .allowed_modes
        .iter()
        .map(|v| toml_str(v))
        .collect::<Vec<_>>()
        .join(", ");
    let allowed_config_options = preset
        .allowed_config_options
        .iter()
        .map(|v| toml_str(v))
        .collect::<Vec<_>>()
        .join(", ");

    let edit_banner = if preset.needs_edit() {
        "#\n# ⚠ adapter.command below is a PLACEHOLDER — replace it with your ACP\n#   agent binary (absolute path or a command on PATH) before starting.\n"
    } else {
        ""
    };

    format!(
        r#"# Cheers ACP connector config for bot "{id}" (agent: {agent_type}).
# Generated by the Cheers onboarding flow.
{edit_banner}#
# Before first start:
#   mkdir -p ~/.cheers/workspace ~/.cheers/secrets
#   # write the one-time bot token to the sidecar referenced below (chmod 600)
#   # then: cce-acp-connector start --config <this file> --name {id}

version = 1

[daemon]
name       = {id_str}
state_path = {state_path}
log_dir    = {log_dir}

# Optional: let the connector update itself when this server publishes a newer
# release (ed25519-signed manifest, sha256-verified binaries, auto-rollback).
# Kept commented out — executing downloaded code is the host owner's call, and
# connectors older than 0.1.27 reject configs containing this section.
# [update]
# auto = true

[accounts.{id}.bridge]
control_url           = {control}
data_url              = {data}
{token_line}
heartbeat_interval_ms = 25000
ack_timeout_ms        = 600000

[accounts.{id}.bridge.reconnect]
base_ms = 500
max_ms  = 30000

[accounts.{id}.adapter]
type    = "stdio"
command = {command}
args    = [{args}]{permission_mode_line}

[accounts.{id}.policy.sessions]
create             = true
load               = true
cancel             = true
terminate          = true
request_timeout_ms = 120000

[accounts.{id}.policy.prompt]
allow                 = true
max_concurrent        = 1
max_prompt_bytes      = 200000
max_duration_ms       = 900000
allow_attachments     = true
allow_images          = true
allow_local_file_refs = false

[accounts.{id}.policy.workspace]
default_cwd         = "~/.cheers/workspace"
allowed_roots       = ["~/.cheers/workspace"]
remote_terminal     = false
remote_open         = false
backend_may_set_cwd = true

[accounts.{id}.policy.env]
inherit = false
allow   = [{env_allow}]
# Headless API-key auth: put ANTHROPIC_API_KEY / OPENAI_API_KEY in the *connector
# process* env (systemd EnvironmentFile / launchd EnvironmentVariables — install.sh
# does this when those vars are exported at install time). Shell-only export does
# not reach the keep-alive unit. Do not paste secrets into this TOML.

[accounts.{id}.policy.config]
backend_may_set_model = false
backend_may_set_native_options = false
allowed_config_options = [{allowed_config_options}]

[accounts.{id}.policy.permission]
forward_to_backend = true
wait_timeout_ms    = 900000
on_timeout         = "cancel"
# auto_allow = false routes each ACP tool-permission prompt to the channel so a
# human (owner / delegate) decides. Set true to approve locally and skip cards.
auto_allow         = false
# auto_allow_cheers_mcp = true auto-approves Cheers native MCP tools (post_message,
# get_channel_info, etc.) so standard bot channel actions run without redundant prompts.
auto_allow_cheers_mcp = true
# ── L0 set-mode envelope (host-sovereign; see BOT_CONFIG_GOVERNANCE.md) ──
# backend_may_set_mode: may the platform change the session permission mode at
#   runtime (L2 session/set_mode). allowed_modes: opaque ACP modeIds the platform
#   may select (empty = any mode the agent advertises in session/new). The connector
#   matches these by exact string — it has no notion of what a mode means.
backend_may_set_mode = true
allowed_modes        = [{allowed_modes}]

[accounts.{id}.policy.send]
allow          = true
max_text_bytes = 200000
max_files      = 10

[accounts.{id}.policy.mcp]
backend_may_inject_extra_servers = false
allowed_servers                  = ["cheers"]

"#,
        id = id,
        id_str = toml_str(&id),
        agent_type = params.agent_type,
        edit_banner = edit_banner,
        state_path = toml_str(&format!("state-{id}.json")),
        log_dir = toml_str(&format!("logs-{id}")),
        control = toml_str(&control),
        data = toml_str(&data),
        token_line = token_line,
        command = toml_str(&preset.command),
        args = args,
        permission_mode_line = permission_mode_line,
        env_allow = env_allow,
        allowed_modes = allowed_modes,
        allowed_config_options = allowed_config_options,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertised_projection_flattens_group_leaves_without_mutating_raw_snapshot() {
        let snapshot = serde_json::json!({"configOptions":[{
            "id":"model","name":"Model","type":"select","currentValue":"leaf-one",
            "options":[
                {"group":"family","name":"Family","options":[
                    {"value":"leaf-one","name":"One","_meta":{"vendor":"preserved"}},
                    {"value":"leaf-two","name":"Two"}
                ]},
                {"value":"flat","name":"Flat"}
            ]
        }], "models":{"availableModels":[{"modelId":"legacy"}]}});
        let original = snapshot.clone();
        let projected = advertised_config_options("codex", &snapshot).unwrap();
        assert_eq!(
            projected.len(),
            1,
            "the advertised model must not be duplicated"
        );
        assert_eq!(
            projected[0]["options"],
            serde_json::json!([
                {"value":"leaf-one","name":"Family · One","_meta":{"vendor":"preserved"}},
                {"value":"leaf-two","name":"Family · Two"},{"value":"flat","name":"Flat"}
            ])
        );
        assert_eq!(snapshot, original);
    }

    #[test]
    fn advertised_projection_distinguishes_missing_and_explicit_empty_vocabulary() {
        assert!(advertised_config_options("generic", &serde_json::json!({})).is_none());
        assert_eq!(
            advertised_config_options("generic", &serde_json::json!({"configOptions":[]})),
            Some(Vec::new())
        );
        let projected = advertised_config_options("claude", &serde_json::json!({"configOptions":[
            {"id":"mode","category":"mode","options":[{"value":"default","name":"Default"}]},
            {"id":"model","options":[{"group":"family","name":"Family","options":[{"value":"selected","name":"Selected"}]}]}
        ]})).unwrap();
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0]["id"], "model");
        assert_eq!(projected[0]["options"][0]["value"], "selected");
    }

    #[test]
    fn sanitizes_account_ids() {
        assert_eq!(sanitize_account_id("Codex Bot!"), "codex_bot");
        assert_eq!(sanitize_account_id("  --weird--  "), "weird");
        assert_eq!(sanitize_account_id("中文"), "bot");
        assert_eq!(sanitize_account_id(""), "bot");
        assert_eq!(sanitize_account_id("my-agent_1"), "my-agent_1");
    }

    #[test]
    fn dedup_mode_strips_mode_option_only_for_preset_agents() {
        let opts = || {
            vec![
                serde_json::json!({ "id": "mode", "category": "mode", "name": "Mode" }),
                serde_json::json!({ "id": "model", "category": "model", "name": "Model" }),
                serde_json::json!({ "id": "effort", "category": "thought_level", "name": "Effort" }),
            ]
        };
        // Claude has a posture preset (non-empty allowed_modes) → drop the duplicate mode option.
        let claude = dedup_mode_config_options("claude", opts());
        assert_eq!(claude.len(), 2);
        assert!(claude.iter().all(|o| o["id"] != "mode"));
        // A preset-less agent (empty allowed_modes) keeps it — the config option is its only mode knob.
        let generic = dedup_mode_config_options("generic", opts());
        assert_eq!(generic.len(), 3);
        assert!(generic.iter().any(|o| o["id"] == "mode"));
    }

    #[test]
    fn overlay_model_state_synthesizes_model_option() {
        // codex-style snapshot: models via the native model-state API, no
        // configOptions → a "model" select option is synthesized.
        let snapshot = serde_json::json!({
            "models": {
                "currentModelId": "gpt-5-codex",
                "availableModels": [
                    {"modelId": "gpt-5-codex", "name": "GPT-5 Codex"},
                    {"modelId": "gpt-5"},
                ],
            },
        });
        let out = overlay_model_state(&snapshot, Vec::new());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], "model");
        assert_eq!(out[0]["currentValue"], "gpt-5-codex");
        assert_eq!(out[0]["options"][0]["value"], "gpt-5-codex");
        // A missing name falls back to the model id.
        assert_eq!(out[0]["options"][1]["name"], "gpt-5");

        // Flattened top-level currentModelId (from a current_model_update)
        // wins over the nested one.
        let updated = serde_json::json!({
            "currentModelId": "gpt-5",
            "models": snapshot["models"].clone(),
        });
        let out = overlay_model_state(&updated, Vec::new());
        assert_eq!(out[0]["currentValue"], "gpt-5");

        // An advertised "model" configOption (claude-style) is left alone —
        // no duplicate synthesized option.
        let advertised = vec![serde_json::json!({"id": "model", "options": []})];
        let out = overlay_model_state(&snapshot, advertised);
        assert_eq!(out.len(), 1);
        assert!(out[0].get("currentValue").is_none());

        // No models state and no options → stays empty.
        assert!(overlay_model_state(&serde_json::json!({}), Vec::new()).is_empty());
    }

    #[test]
    fn urls_tolerate_trailing_slash() {
        assert_eq!(
            control_url("ws://localhost:30080/"),
            "ws://localhost:30080/ws/agent-bridge/control"
        );
        assert_eq!(data_url("wss://host"), "wss://host/ws/agent-bridge/data");
    }

    #[test]
    fn both_streams_select_the_paired_binding() {
        let toml = render_bound_toml(
            &RenderParams {
                account_id: "Codex".into(),
                agent_type: "codex".into(),
                public_base: "wss://host".into(),
                token_ref: TokenRef::HostFile("secrets/codex.token".into()),
            },
            Some("binding-42"),
        );
        for stream in ["control", "data"] {
            assert!(toml.contains(&format!(
                "wss://host/ws/agent-bridge/{stream}?binding_id=binding-42"
            )));
        }
    }

    #[test]
    fn renders_codex_with_file_token() {
        let toml = render_toml(&RenderParams {
            account_id: "Codex".into(),
            agent_type: "codex".into(),
            public_base: "ws://localhost:30080".into(),
            token_ref: TokenRef::HostFile("secrets/codex.token".into()),
        });
        assert!(toml.contains("[accounts.codex.bridge]"));
        assert!(toml.contains("host_credential_file = \"secrets/codex.token\""));
        assert!(toml.contains("command = \"codex-acp\""));
        assert!(toml.contains("\"OPENAI_API_KEY\""));
        assert!(toml.contains("\"CODEX_API_KEY\""));
        assert!(toml.contains("[accounts.codex.policy.config]"));
        assert!(toml.contains(r#"allowed_config_options = ["model", "reasoning_effort", "approval_policy", "sandbox"]"#));
        // codex has no permission_mode override.
        assert!(!toml.contains("permission_mode"));
        assert!(toml.contains("ws://localhost:30080/ws/agent-bridge/control"));
        assert!(!toml.contains("inject_cheers"));
        assert!(!toml.contains("policy.loopback"));
        // The token plaintext must never be inlined.
        assert!(!toml.contains("agb_"));
    }

    /// OpenCode exposes ACP as `opencode acp`, not a standalone `opencode-acp`
    /// binary. Rendering the latter produced a config no host could resolve —
    /// and because the gateway mints (and thereby revokes) the bot token before
    /// the client writes anything, that stranded the bot on a token nobody had.
    #[test]
    fn renders_opencode_as_a_subcommand_of_its_own_binary() {
        let toml = render_toml(&RenderParams {
            account_id: "OpenCode".into(),
            agent_type: "opencode".into(),
            public_base: "wss://example.test".into(),
            token_ref: TokenRef::HostFile("secrets/opencode.token".into()),
        });
        assert!(toml.contains(r#"command = "opencode""#));
        assert!(toml.contains(r#"args    = ["acp"]"#));
        assert!(!toml.contains("opencode-acp"));
        // A real resolvable command is not a placeholder needing a hand edit.
        assert!(!toml.contains("PLACEHOLDER"));
    }

    /// Agents whose adapter is a dedicated binary take no argv.
    #[test]
    fn renders_empty_args_for_dedicated_adapters() {
        for agent_type in ["claude", "codex", "generic"] {
            let toml = render_toml(&RenderParams {
                account_id: "bot".into(),
                agent_type: agent_type.into(),
                public_base: "wss://example.test".into(),
                token_ref: TokenRef::HostFile("secrets/bot.token".into()),
            });
            assert!(
                toml.contains("args    = []"),
                "{agent_type} should take no args"
            );
        }
    }

    #[test]
    fn renders_claude_with_env_token_and_permission_mode() {
        let toml = render_toml(&RenderParams {
            account_id: "claude".into(),
            agent_type: "claude".into(),
            public_base: "wss://cheers.example.com".into(),
            token_ref: TokenRef::HostEnv("CHEERS_CLAUDE_HOST_CREDENTIAL".into()),
        });
        assert!(toml.contains("host_credential_env  = \"CHEERS_CLAUDE_HOST_CREDENTIAL\""));
        // "default" = prompts per tool (not "plan", which means no execution).
        assert!(toml.contains("permission_mode = \"default\""));
        // L0 set-mode envelope: claude's safe modes, no "bypassPermissions".
        assert!(toml.contains(
            r#"allowed_modes        = ["default", "plan", "acceptEdits", "dontAsk", "auto"]"#
        ));
        assert!(toml.contains(
            r#"allowed_config_options = ["model", "reasoning_effort", "thinking_mode"]"#
        ));
        assert!(!toml.contains("bypassPermissions"));
        assert!(toml.contains("\"ANTHROPIC_API_KEY\""));
        assert!(toml.contains("command = \"claude-agent-acp\""));
    }

    #[test]
    fn generic_agent_is_marked_for_edit() {
        let toml = render_toml(&RenderParams {
            account_id: "mybot".into(),
            agent_type: "something-else".into(),
            public_base: DEFAULT_PUBLIC_BASE.into(),
            token_ref: TokenRef::HostFile("secrets/mybot.token".into()),
        });
        assert!(toml.contains("PLACEHOLDER"));
        assert!(toml.contains(PLACEHOLDER_COMMAND));
    }

    #[test]
    fn renders_registry_npx_agent_with_args() {
        let _lock = crate::domain::acp_registry::test_registry_lock();
        crate::domain::acp_registry::seed_cache_for_test(
            r#"{
              "agents": [{
                "id": "gemini",
                "name": "Gemini CLI",
                "version": "0.52.0",
                "distribution": {
                  "npx": {
                    "package": "@google/gemini-cli@0.52.0",
                    "args": ["--acp"]
                  }
                }
              }]
            }"#,
        );
        crate::domain::acp_registry::seed_npm_manifest_for_test(
            "@google/gemini-cli@0.52.0",
            r#"{"bin":{"gemini":"bundle/gemini.js"}}"#,
        );
        let toml = render_toml(&RenderParams {
            account_id: "gem".into(),
            agent_type: "gemini".into(),
            public_base: "ws://localhost:30080".into(),
            token_ref: TokenRef::HostFile("secrets/gem.token".into()),
        });
        assert!(toml.contains("command = \"gemini\""));
        assert!(toml.contains(r#"args    = ["--acp"]"#));
        assert!(!toml.contains("PLACEHOLDER"));
    }

    #[test]
    fn flags_npx_agent_whose_npm_command_is_unclear() {
        let _lock = crate::domain::acp_registry::test_registry_lock();
        crate::domain::acp_registry::seed_cache_for_test(
            r#"{
              "agents": [{
                "id": "multi",
                "name": "Multi",
                "version": "1.0.0",
                "distribution": { "npx": { "package": "@acme/multi-tool@1.0.0" } }
              }]
            }"#,
        );
        crate::domain::acp_registry::seed_npm_manifest_for_test(
            "@acme/multi-tool@1.0.0",
            r#"{"bin":{"multi":"cli.js","multi-acp":"acp.js"}}"#,
        );
        let toml = render_toml(&RenderParams {
            account_id: "multi".into(),
            agent_type: "multi".into(),
            public_base: "ws://localhost:30080".into(),
            token_ref: TokenRef::HostFile("secrets/multi.token".into()),
        });
        assert!(toml.contains(&format!("command = \"{PLACEHOLDER_COMMAND}\"")));
        assert!(!toml.contains("command = \"multi-tool\""));
        assert!(toml.contains("PLACEHOLDER"));
    }

    #[test]
    fn unreachable_npm_never_guesses_command_from_package_name() {
        let _lock = crate::domain::acp_registry::test_registry_lock();
        crate::domain::acp_registry::seed_cache_for_test(
            r#"{
              "agents": [{
                "id": "minimax",
                "name": "MiniMax",
                "version": "1.0.0",
                "distribution": {
                  "npx": { "package": "@minimax-ai/code@1.0.0", "args": ["--acp"] }
                }
              }]
            }"#,
        );
        let toml = render_toml(&RenderParams {
            account_id: "mini".into(),
            agent_type: "minimax".into(),
            public_base: "ws://localhost:30080".into(),
            token_ref: TokenRef::HostFile("secrets/mini.token".into()),
        });
        assert!(toml.contains(&format!("command = \"{PLACEHOLDER_COMMAND}\"")));
        assert!(!toml.contains("command = \"code\""));
        assert!(toml.contains(r#"args    = ["--acp"]"#));
        assert!(toml.contains("PLACEHOLDER"));
    }

    #[test]
    fn renders_registry_uvx_agent_via_uvx_launcher() {
        let _lock = crate::domain::acp_registry::test_registry_lock();
        crate::domain::acp_registry::seed_cache_for_test(
            r#"{
              "agents": [{
                "id": "fast-agent",
                "name": "fast-agent",
                "version": "0.9.22",
                "distribution": {
                  "uvx": {
                    "package": "fast-agent-acp==0.9.22",
                    "args": ["-x"]
                  }
                }
              }]
            }"#,
        );
        let toml = render_toml(&RenderParams {
            account_id: "fast".into(),
            agent_type: "fast-agent".into(),
            public_base: "ws://localhost:30080".into(),
            token_ref: TokenRef::HostFile("secrets/fast.token".into()),
        });
        assert!(toml.contains("command = \"uvx\""));
        assert!(toml.contains(r#"args    = ["fast-agent-acp==0.9.22", "-x"]"#));
        assert!(!toml.contains("PLACEHOLDER"));
    }

    #[test]
    fn renders_registry_binary_cursor() {
        let _lock = crate::domain::acp_registry::test_registry_lock();
        crate::domain::acp_registry::seed_cache_for_test(
            r#"{
              "agents": [{
                "id": "cursor",
                "name": "Cursor",
                "version": "1.0.0",
                "distribution": {
                  "binary": {
                    "darwin-aarch64": {
                      "archive": "https://example.com/cursor.tgz",
                      "cmd": "./dist-package/cursor-agent",
                      "args": ["acp"]
                    }
                  }
                }
              }]
            }"#,
        );
        let toml = render_toml(&RenderParams {
            account_id: "cur".into(),
            agent_type: "cursor".into(),
            public_base: "ws://localhost:30080".into(),
            token_ref: TokenRef::HostFile("secrets/cur.token".into()),
        });
        assert!(toml.contains("command = \"cursor-agent\""));
        assert!(toml.contains(r#"args    = ["acp"]"#));
        assert!(toml.contains("\"CURSOR_API_KEY\""));
        assert!(!toml.contains("PLACEHOLDER"));
    }
}
