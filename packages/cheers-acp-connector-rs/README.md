# cce-acp-connector Rust daemon

For a connector installed with Cheers' `install.sh`, allow a session folder from
the host's terminal with connector 0.1.62 or newer:

```bash
cce-acp-connector allow-root --binding-id '<host binding id>' --path '/absolute/project path'
```

The command finds the matching config in `CHEERS_CONFIG_DIR` (default:
`~/.cheers`), checks that the folder exists, updates only that account's
`allowed_roots`, and restarts its launchd/systemd service if installed. The
downloaded binary is normally at `~/.cheers/bin/cce-acp-connector` if it is not
on `PATH`. Other connector setups can still use the desktop app or edit their
local config directly.

Rust local daemon for the Cheers ACP connector.

This binary owns daemon lifecycle commands: `start`, `stop`, `restart`,
`status`, `list`, and `logs`. Its `run` command validates the local TOML security
config, starts the Rust BridgeRuntime, and connects Agent Bridge to a local ACP
agent through the configured adapter.

For desktop supervision or scripts, use `cce-acp-connector list --json` or
`cce-acp-connector --name helper status --json`. Both return a versioned report
(`schema_version: 1`, `instances: [...]`). The CLI validates process identity
before setting `running`; a reused PID does not count as a running daemon.
An unsuccessful command means status is unavailable, so callers must not treat
it as a list of stopped instances.

Bot defaults and persisted session overrides are reconciled after every ACP
session create/load and after an immediate session change. Gateway task snapshots
restore overrides made offline or before the first runtime session exists.
Monotonic revisions prevent an older queued task from restoring stale settings;
local host policy still clamps every session override.

Since 0.1.54, standard tasks require the Gateway's `task_acceptance` capability
and an explicit `acceptance_required` task flag. The Connector reserves the task,
requests an execution grant, and starts ACP only after a matching committed
`granted` response. The existing Gateway `bot_runs` record is the durable owner;
there is no second local task ledger. Duplicate frames cannot reuse one grant,
and a restarted Connector cannot take over the previous connection's execution.
Denied or timed-out grants never execute or finalize another owner's message.
Standard tasks also stop after an authentication failure rather than automatically
re-prompting. See [Task Delivery and Completion](../../docs/arch/TASK_DELIVERY.md)
for the receipt contract, recovery limits and coordinated rollout requirements.

Since 0.1.55, standard tasks also require `terminal_replay`. Done and Error carry
the granted execution identity and are saved to a durable result outbox before
network delivery. A result-only worker retries pending entries on startup and
while connected, using the same receipt ID and a fresh signature. Only a matching
committed ACK removes the entry. It never re-runs ACP work. The Gateway commits
its receipt with the message and answers exact retries without publishing another
reply or touching a newer turn's session. Results whose uncommitted placeholders
were already reclaimed remain rejected and retained locally; see the recovery
limits above.

Every session receives the canonical Gateway HTTP MCP URL from the authenticated
Bridge hello, and the Connector requires `mcpCapabilities.http=true`.

Since 0.1.39 the Connector mints the session's MCP access token itself. It is an
enrolled connector host, so it is the principal the Gateway's
`client_credentials` grant exists for: the host id is the `client_id` and
the host credential — already held to authenticate the Bridge — is the
`client_secret`. The minted token is injected as the `cheers` server's
`Authorization` header. The Agent therefore needs no OAuth client, no Client ID
Metadata Document, and no consent round-trip; it only has to speak HTTP MCP.

Tokens are short-lived and re-minted on demand, and the Gateway re-validates the
host — status, revocation, credential hash, bot enablement — on every MCP
request, so a revoked or rotated host stops working immediately. When the
Gateway advertises no host id the Connector falls back to the headerless
entry so an OAuth-capable Agent can still authenticate natively. There is no
stdio MCP or Connector OAuth-proxy fallback.

The Agent Bridge WebSocket protocol helpers formerly published as the
standalone `@haowei0520/bridge-client` package now live in this Rust crate under
`src/bridge.rs`.

Version 0.1.37 uses the official `agent-client-protocol` 2.0 runtime with stable
ACP wire v1 by default. For the one-release rollback window, set
`CHEERS_ACP_TRANSPORT=legacy`; `official` is the default. The deprecated
`CHEERS_ACP_RUNTIME` switch is read for 0.1.37 only and logs a warning.

## Config

> 📖 **Full field-by-field reference:**
> [docs/arch/CONNECTOR_TOML_CONFIG.md](../../docs/arch/CONNECTOR_TOML_CONFIG.md)
> ([中文](../../docs/arch/CONNECTOR_TOML_CONFIG.zh-CN.md)) — every key, type,
> default, and a Codex example. The block below is a quick annotated sample.

The local config is TOML because it is a human-audited security policy. It
defines what the remote Agent Bridge Backend may cause this machine to do.
Protocol frames and state files remain JSON.

`adapter` only describes how to start the local ACP runtime. Workspace and env
policy shape the local process launch. Local filesystem and terminal access
belong to that ACP agent process and are bounded by the OS user, cwd/env,
container, or sandbox. The connector does not proxy ACP client-side filesystem
or terminal methods. Channel resource authorization belongs to the Backend.

```toml
version = 1

[daemon]
state_path = "state.json"
log_dir = "logs"

# OPT-IN self-update (default off). When the gateway advertises a newer release,
# the connector downloads the ed25519-signed sha256 manifest through the
# gateway's release proxy, verifies it against the release key compiled into the
# binary, verifies each binary hash, waits until no prompt is in flight, swaps
# itself in place and re-execs. The
# previous binary is kept as <exe>.old and restored automatically if the new one
# fails to connect 3 boots in a row. Containers never self-update (image
# rebuilds own that), and CHEERS_ACP_NO_SELF_UPDATE=1 force-disables it.
# Forks that sign their own releases point public_key_file at their key.
# With auto = false the connector still nags: a newer advertised release is
# logged as a manual-update warning at startup and on connect, and shows up in
# `cce-acp-connector status` (with the download URL).
[update]
auto = false
# public_key_file = "release-signing-pubkey.pem"

[accounts.haowei_claude.bridge]
control_url = "wss://cheers.example.com/ws/agent-bridge/control"
data_url = "wss://cheers.example.com/ws/agent-bridge/data"
host_credential_env = "CHEERS_CLAUDE_HOST_CREDENTIAL"
heartbeat_interval_ms = 25000
ack_timeout_ms = 600000

[accounts.haowei_claude.bridge.reconnect]
base_ms = 500
max_ms = 30000

[accounts.haowei_claude.adapter]
type = "stdio"
command = "/opt/homebrew/bin/claude-agent-acp"
args = []

[accounts.haowei_claude.policy.sessions]
create = true
load = true
cancel = true
terminate = true
request_timeout_ms = 120000

[accounts.haowei_claude.policy.prompt]
allow = true
max_concurrent = 1
max_prompt_bytes = 200000
max_duration_ms = 900000
allow_attachments = true
allow_images = true
allow_local_file_refs = false

[accounts.haowei_claude.policy.workspace]
default_cwd = "~/.cheers/workspace"
allowed_roots = ["~/.cheers/workspace"]
backend_may_set_cwd = true

[accounts.haowei_claude.policy.env]
inherit = false
allow = ["HOME", "PATH"]

[accounts.haowei_claude.policy.config]
backend_may_set_model = false
backend_may_set_native_options = false
allowed_config_options = []

[accounts.haowei_claude.policy.permission]
forward_to_backend = true
wait_timeout_ms = 900000
on_timeout = "cancel"

[accounts.haowei_claude.policy.send]
allow = true
max_text_bytes = 200000
max_files = 10

[accounts.haowei_claude.policy.file_upload]
allow = false
max_bytes = 26214400
allowed_content_types = []

[accounts.haowei_claude.policy.trace]
allow = true
max_message_bytes = 32000

[accounts.haowei_claude.policy.session_update]
allow = true
include_metadata = true

[accounts.haowei_claude.policy.mcp]
backend_may_inject_extra_servers = false
allowed_servers = ["cheers"]

[accounts.haowei_claude.security.acp_capability]
delegation_id = "capability-id-from-backend"
private_key_env = "CHEERS_ACP_CAPABILITY_KEY"
algorithm = "ed25519"
kid = "local-main"
request_id_prefix = "local-main"
```

The connector advertises ACP `clientCapabilities.fs` and
`clientCapabilities.terminal` as `false`. If the local agent needs to read or
write files or run commands, grant those abilities to the agent process through
its runtime environment rather than through connector resource policy.

ACP v1 Elicitation is enabled for session-scoped `form` and `url` requests.
`elicitation/create` is relayed through the Bridge into a durable channel card;
the authenticated member's `accept`, `decline`, or `cancel` response is returned
to the agent. Form requests that appear to collect secrets are cancelled. URL
requests are never prefetched and require an explicit click before navigation.
Request-scoped elicitation is supported while a human-originated `session/new`,
`session/load`, or `authenticate` request is outstanding. The connector maps the
actual ACP JSON-RPC `requestId` to the originating Cheers user/channel/task only
for that request's lifetime; unmatched, expired, bot-originated, and startup
initialization requests fail closed.

Do not put `permissionMode = "ask"` in local config. ACP permission requests are
forwarded to the Backend as Agent Bridge `permission_request` frames, and the
Backend answers with `permission_resolution`. The local daemon only controls
whether forwarding is allowed and how long it waits.

```bash
cd packages/cheers-acp-connector-rs
cargo run --bin cce-acp-connector -- start --config /path/to/cheers-daemon.toml --name haowei-claude
cargo run --bin cce-acp-connector -- status --name haowei-claude
cargo run --bin cce-acp-connector -- logs --name haowei-claude --lines 120
cargo run --bin cce-acp-connector -- stop --name haowei-claude
```

Set `CHEERS_ACP_HOME=/path/to/state` or pass `--home /path/to/state` to
change the daemon metadata and log directory.
