# MCP Authorization and Channel Isolation

Status: **M1–M5 shipped (platform 0.1.57, connector 0.1.58); M6 built, waiting for Agents to advertise `mcpCapabilities.acp`**
Scope: the HTTP MCP endpoint (`POST /mcp`), its OAuth surface, and the
connector path that hands MCP credentials to ACP Agents.
Related: [MCP_HTTP_OAUTH_TOOL_SCOPE](./MCP_HTTP_OAUTH_TOOL_SCOPE.md) ·
[MCP_DIRECT_OAUTH_SPIKE](./MCP_DIRECT_OAUTH_SPIKE.md) ·
[ACP_ELICITATION](./ACP_ELICITATION.md) ·
[MCP_AGENT_SECURITY](./MCP_AGENT_SECURITY.md) (⚠️ its §1 stdio-sidecar topology is superseded by this document)

## 1. Principles

1. **Stateless MCP, per-request authorization.** Each HTTP request presents a bearer token. A session preserves history. An accepted execution identifies the grant.
2. **Turn ceiling.** The gateway captures the requested profile, bot policy and channel roles at admission. Live policy can restrict the snapshot. A role promotion cannot expand it.
3. **Per-operation checks.** Check the target resource even when a sibling operation shares its OAuth scope. Require a matching one-time approval for an `ask` decision.
4. **Separate boundaries.** The host filesystem, local processes, other MCP servers and agent memory have their own isolation requirements.

## 2. Architecture

```text
User sends message with optional turn_profile
  → gateway commits message, turn, initiator and permission ceiling
  → connector accepts task and supplies execution_id
  → POST /oauth/token with host credential, binding, channel, execution and requested scopes
  ← short-lived JWT with sub=bot, obo=user, chan=channel, task=execution and narrowed scope
  → agent receives a per-execution MCP server via session/new or session/load

Every POST /mcp
  → verify JWT, host credential, active binding and enabled bot
  → load ExecutionContext and match the original initiator
  → check channel and tool scope, resolve the resource and check live rights
  → consume any required approval for this execution and exact arguments
  → dispatch the authorized operation
```

Code anchors:

| Concern | Location |
|---|---|
| MCP endpoint, auth, channel narrowing | `server/src/api/mcp.rs` (`mcp_http`, `authenticate_mcp`, `enforce_channel_scope`) |
| Execution identity and limits | `server/src/domain/bot_execution/execution_context.rs` and `authorization.rs` |
| Tool ↔ scope registry | `packages/cheers-mcp-server/src/registry.rs` |
| MCP delivery mode | `policy.mcp.delivery` (`packages/cheers-acp-connector-rs/src/config.rs`), `credential_gateway.rs` |
| Token minting and cache | `packages/cheers-acp-connector-rs/src/mcp_token.rs` |
| Per-turn credential injection | `bridge_runtime/mod.rs` `ensure_acp_session`, `bridge_runtime/prompt.rs` |
| ACP session key | `server/src/domain/sessions.rs` (`cheers:channel:{channel}:bot:{bot}`) |
| Elicitation relay | `bridge_runtime/elicitation.rs` |

## 3. Credential delivery

### Selecting a bot on a shared host

A host credential identifies the device. Each bot on that device has a
distinct `binding_id`. Pairing returns the ID and includes it in both bridge
URLs as `?binding_id=…`. Clients authenticating in the first WebSocket frame
can also send `binding_id` alongside the token. If both selectors are present,
they must agree. Both hello frames identify the same host, binding and bot.
The connector uses the selected binding in its OAuth `client_credentials`
request. Older clients may omit the selector only on a host with a single
active binding.

Browser consent selects a binding and a channel. The authorization code,
refresh-token family and access token retain that binding. A revoked or
disabled binding cannot switch to a different bot on the host. The gateway
tracks credential delivery and renewal for each binding independently.

### 3.1 Why the connector mints the token

The MCP specification's machine-to-machine path is the OAuth
`client_credentials` grant (SEP-1046). The spec assumes the MCP client is the
OAuth client. In ACP the two roles are split:

- the **Agent** speaks MCP but is a third-party binary we cannot change;
- the **connector** is the enrolled OAuth client (host id = `client_id`, host
  credential = `client_secret`) and is the only party that knows which channel
  and task each turn belongs to.

So the connector mints and the Agent spends. The long-lived secret never leaves
the connector, and each token is narrowed to one channel, which an Agent doing
its own OAuth could not achieve.

### 3.2 When the token is injected

ACP offers exactly one channel for MCP configuration: `mcpServers` on
`session/new` and `session/load`. `session/prompt` has no such field.

- The connector calls `session/load` with freshly minted `mcpServers`
  immediately before every `session/prompt`, so each turn carries a current
  token or a route to its execution credential.
- The token must **never** be placed in prompt content: that puts it in the LLM
  context, where any prompt injection in the channel can exfiltrate it.
- `session/prompt` `_meta` is not a standard credential carrier; Agents ignore
  it.
- **Verified 2026-10-29 (§3.4.4): not every Agent re-reads headers.** Codex
  (codex-acp 2.3.0) keeps the first header for a live session, so after the
  connector rotates the token Codex keeps sending the old one and starts
  failing once it expires. Header injection is therefore not a correct
  long-running design; the credential gateway (§3.4.2) handles renewal within each turn. Cross-turn access still requires the Agent to accept the new server configuration.

### 3.3 Rejected alternatives

| Alternative | Why rejected |
|---|---|
| Agent runs MCP OAuth itself | Spike result: unreachable for most Agents (needs a public CIMD and a consent round-trip); also yields one bot-wide token, not one per channel |
| URL-mode elicitation to authorize access to Cheers | The MCP spec forbids it ("MUST NOT rely on URL mode elicitation to authorize users for themselves"); the loopback `redirect_uri` on the host is unreachable from the user's browser; Agent support is sparse |
| Token in prompt content | Leaks into LLM context |
| SDK `agent-client-protocol-polyfill` as the universal path | It re-exports over loopback HTTP but speaks only MCP 2026-07-28 with no fallback; Codex and OpenCode use older MCP revisions, so it covers only Claude today |
| A Cheers-specific ACP extension for credential callbacks | Unnecessary once MCP-over-ACP lands; per-execution `serverId` already scopes authority without new wire fields |

Residual risk of header injection: the bearer is visible to the Agent process
(not the LLM context), and Agents that ignore refreshed headers break after
expiry. §3.4 removes both.

### 3.4 Client-held credentials

General principle, not specific to Cheers: **the Agent decides what to call;
the ACP client decides whether, and with which credential.** Credentials
for tool execution live with the client; the Agent is an untrusted executor.

Delivery strength, strongest first:

| Level | Mechanism | Agent sees a credential? |
|---|---|---|
| L0 execute at client | Tool calls return to the client over ACP; the client attaches its credential and forwards, or executes locally | Never |
| L1 sign at client | Client signs each request (e.g. DPoP) | One signed request at a time |
| L2 lend short-lived | Agent asks the client for a short-lived token | Yes, briefly |
| L3 static injection | `mcpServers[].headers` (`direct` mode) | Yes, for the token lifetime |

Upload tickets (`artifact_upload_prepare`) are L2 in every mode, including
`acp` and `gateway`: the Agent's shell must present one to send a file. A
ticket is not an MCP token. It lasts 15 minutes, can only store one file whose
size and SHA-256 were fixed in advance, and stops with its task. It cannot read
anything or publish: `artifact_upload_finish` is a normal tool call, repeats
every check, and must come from the same bot acting for the same person.

Three delivery modes exist, and the connector picks one per Agent process
(§3.5). Setting: `policy.mcp.delivery` (`direct` | `gateway`, later `auto`).

#### 3.4.1 Modes and selection

| Mode | Path | The Agent holds | Requires |
|---|---|---|---|
| `acp` | `mcp/message` over ACP → connector → `/mcp` (§3.4.3) | nothing | `mcpCapabilities.acp`, and an MCP revision our provider implements |
| `direct` | Agent → Gateway `/mcp`, bearer in `mcpServers[].headers` | the real token (one channel, host-revocable) | `mcpCapabilities.http`, and an Agent that re-reads headers on `session/load` |
| `gateway` | Agent → `127.0.0.1` → `/mcp` (§3.4.2) | a local secret useless off-host | `mcpCapabilities.http` |

`auto` order: **`acp` → `direct` → `gateway`**, restricted by the
deployment's `MCP_ALLOWED_DELIVERY_MODES` (a deployment that will not let
Agents hold a real token sets `gateway`, later `acp,gateway`). Neither `acp` nor `http` → Cheers MCP is not
offered, and the host profile says why.

The decision uses two reports, never a guess:

- **Agent report** (ACP `initialize`, declared): `mcpCapabilities`, `agentInfo`
  name and version. Decides which modes are possible.
- **MCP report** (traffic `/mcp` sees, observed): protocol revision,
  `clientInfo`, and which token generation the Agent presents. Decides whether
  `direct` works.

No field in either protocol says "re-reads headers", and the MCP revision does
not predict it, so `direct` is confirmed by observation (§3.5). The ACP
`protocolVersion` (1 for every Agent tested) says nothing about the Agent's MCP
revision; ACP and MCP negotiate independently. `direct` and `gateway` do not
need the revision either, because `/mcp` serves every era; it only gates
`acp`.

#### 3.4.2 Credential gateway (current universal path, M1)

A loopback HTTP endpoint inside the connector:

```text
Agent ──HTTP, any MCP revision──► 127.0.0.1:<port>/mcp   (connector)
        Authorization: Bearer <local per-execution secret>
                                   │ secret digest → immutable route → channel and execution
                                   │ swap in the real Cheers token (rotated freely)
                                   ▼
                              POST https://<gateway>/mcp
```

- **Pass-through, not an MCP implementation.** Body and MCP headers
  (`MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`, `Accept`,
  `Content-Type`) are forwarded unchanged; only `Authorization` is replaced.
  2025-06-18, 2025-11-25 and 2026-07-28 clients all work, because `/mcp` serves
  every era statelessly. JSON and SSE responses stream back unchanged.
- **One secret per execution.** The connector can renew a token for the
  same execution without changing the secret. When the prompt finishes the
  connector removes the route and secret. Delayed requests retain their
  original execution or fail. An Agent that ignores replacement MCP server
  configurations on load may lose tool access on subsequent prompts.
- **The local secret stays on the host.** It contains 32 random bytes, travels
  in a header and resolves by its SHA-256
  digest so the lookup never compares the secret itself. The listener binds
  loopback only, rejects a non-loopback `Host` (DNS rebinding) or `Origin`,
  caps the body at the gateway's limit, and answers `GET`/`DELETE` with 405
  itself.
- **Upstream 401** invalidates the cached token for that channel and execution (only if it
  is still the rejected one, so concurrent 401s cannot evict a fresh re-mint),
  re-mints once and retries; a second 401 is returned to the Agent.
- **Observation point**: every MCP request passes through, so the gateway can
  record the revisions and behaviours each Agent actually uses (§3.5, M2).
- Selected with `policy.mcp.delivery = "gateway"` (PR #806); `auto` picks it
  when `direct` is ruled out (§3.5). If the listener cannot start, the
  connector falls back to `direct` for that run.

#### 3.4.3 Native MCP-over-ACP (M6, connector side built)

The ACP [MCP-over-ACP RFD](https://agentclientprotocol.com/rfds/mcp-over-acp)
(Active since 2026-10) is the standard L0 binding:

- The Agent advertises `agentCapabilities.mcpCapabilities.acp`; the client
  declares `{ "type": "acp", "name": "cheers", "serverId": … }` in
  `session/new`.
- Calls arrive at the client as `mcp/message` (`serverId`, `requestId`, inner
  MCP `method`/`params`), request-scoped and session-less like MCP 2026-07-28.
- SDK 3.6 provides the types and `SessionBuilder::with_mcp_server` for
  `session/new`; v1 `session/load` has no per-session attachment helper, so the
  connector declares `{type:"acp", serverId}` on load itself.

**As built (M6).** The connector's adapter speaks raw JSON-RPC, so it needs
neither the SDK's builder nor #805:

- `mcp_over_acp::server_entry` declares `{type: "acp", name: "cheers-<route>",
  serverId: "cheers:<route>"}` on both `session/new` and `session/load`.
  Since 0.1.66 the route identifies a channel, provider session, task and execution. Only
  registered routes are accepted. Each has its own execution and MCP revision.
- `mcp/message` goes adapter → runtime (`RuntimeEvent::McpMessage`) →
  `AcpMcpServer::handle`, which POSTs the inner message to `/mcp` with that
  channel's token. The token is task-bound and re-minted once on a 401. The
  connector mirrors per-call `_meta` into `MCP-Protocol-Version` and adds
  `Mcp-Method` plus `Mcp-Name` when required. Legacy calls use the revision
  negotiated by `initialize`. JSON and SSE replies become the inner `result`
  or `error`. A malformed envelope
  (unknown `serverId`, no `method`/`requestId`) is an outer `-32602`.
- `auto` picks `acp` when the Agent advertises `mcpCapabilities.acp` and the
  Gateway allows it; `policy.mcp.delivery = "acp"` forces it and falls back as
  `auto` would. The server still refuses an `acp`-only
  `MCP_ALLOWED_DELIVERY_MODES`, because every other Agent would be left
  without Cheers MCP.
- Not yet: the "MCP revision our provider lacks" check below. No Agent
  advertises `acp` today (codex-acp 2.2.2: `acp: false`; claude-agent-acp
  0.94.0: http and sse only), so it is untested against a real Agent.

Cheers design on top of it:

- **One `serverId` per execution.** The connector never rewrites an existing
  route to point to a later prompt. Local cleanup removes the route and its
  protocol negotiation. The gateway independently rejects expired executions.
- The connector forwards to `POST /mcp` with a token it never hands out. That
  allows a TTL of minutes instead of 24h, DPoP later, and approvals (§6) at the
  connector.
- The RFD schema is still unstable ("must be released … before publication"),
  and no tested Agent advertises `acp: true` yet; this path switches on per
  Agent through negotiation (§3.5) when one does.

Upstream engagement:
[discussion #2584](https://github.com/orgs/agentclientprotocol/discussions/2584)
asks to confirm per-execution `serverId` as the intended way to scope authority,
and offers a non-normative "credential-holding providers" Security note, Rust
SDK help and adapter support for `mcpCapabilities.acp`.

#### 3.4.4 Agent interop matrix (2026-10-29)

Probed locally without any model call: `initialize`, `session/new` with an HTTP
MCP server, then `session/load` with a changed `Authorization` header.

| Agent | `mcpCapabilities` | MCP client revision | Re-reads headers on `session/load` |
|---|---|---|---|
| Claude (claude-agent-acp 0.99.0, Claude Code 2.1.312) | `http`, `sse` | tries 2026-07-28 (`server/discover`), falls back to 2025-11-25 | yes |
| Codex (codex-acp 2.3.0, codex-mcp-client 0.164.0) | `http`, `acp: false` | 2025-06-18 only | **no** |
| OpenCode 1.19.4 | `http`, `sse` | 2025-11-25 only | yes |
| Gemini CLI 0.65.0 | `http`, `sse` | not reached: `session/new` refused by the provider ("no longer supported for Gemini Code Assist for individuals") | — |

### 3.5 Host profile and mode negotiation

Facts about a host's connector and Agent are recorded so the mechanism can be
chosen, explained and upgraded. **They choose a compatibility mode; they never
grant authority** — `agentInfo` and MCP `clientInfo` are self-reported.

| Kind | Examples | Written by | Stored in |
|---|---|---|---|
| Declared (handshake, overwritten each connect) | connector version; Agent name/version (`runtime`); `mcp_{acp,http,sse}`, `load_session` (`agent_capabilities`); delivery `{modes, mode, reason}` (`mcp_delivery`) | connector `ready` frame | `connector_hosts.capabilities` (existing) |
| Observed | MCP revision and client (since 0099); re-reads headers on load, with the Agent build it applies to | `/mcp` | `connector_hosts.mcp_protocol_version`, `mcp_client_*`; `mcp_header_refresh`, `mcp_header_refresh_agent`, `mcp_header_refresh_at` (0118) |

- The profile is per **host**, not per bot: it describes one machine's connector
  and Agent, and a re-paired host starts fresh. A bot reads its active host's
  profile. ("Installation" is reserved for provider installs; see migration
  0088.)
- `McpDeliveryMode` and `McpDeliveryReport` live in `bridge-protocol` so
  server and connector share one definition. The rest of the declared profile
  already travels in `ready` (`runtime`, `agent_capabilities`), so no separate
  profile struct is added.
- **Policy is separate from facts**: allowed delivery modes are deployment
  policy (`MCP_ALLOWED_DELIVERY_MODES`, Helm `gateway.mcpAllowedDeliveryModes`),
  sent in the hello as `server_capabilities.mcp_allowed_modes`. It always wins
  over the connector's local `policy.mcp.delivery`. A per-bot setting can be
  layered on later; the security switch belongs to whoever runs the Gateway.

**Decision, on every Agent process start:**

```text
possible = hello mcp_allowed_modes ∩ modes the Agent report allows
           ∩ modes this connector serves (gateway only if its port bound)
cached verdict for agentInfo name@version (connector state file):
  header_refresh == false → drop direct
  MCP revision our acp provider lacks → drop acp (M6)
pick the first of acp → direct → gateway
unknown Agent version → start direct; the generation test below decides
```

**Generation test (confirms `direct` without a probe session).** JWTs already
carry `iat`, so a newer token is a newer generation; no new claim is needed.

1. In `direct` mode with no cached fact, the connector renews the channel's
   token at that channel's second prompt and delivers it with the usual
   `session/load`.
2. `/mcp` keeps the newest `iat` minted per `(host, chan)`. A request from a
   host reporting `direct` that presents an older `iat` more than 30 s after a
   newer one was minted means the Agent kept the old header.
   One presenting the newer `iat` re-read it.
3. The server records the verdict on the host (`mcp_header_refresh`, 0118) and
   sends `mcp_delivery_observed {channel_id, agent, header_refresh}` over the
   Bridge, once per Agent process. For a stale Agent nothing has failed yet:
   the old token is still valid.
4. The connector caches the verdict per `name@version`. A stale verdict under
   `auto` schedules the restart below; a confirmed one keeps `direct` on every
   later start of that build without testing again.

**Switching modes means restarting the Agent.** Agents such as Codex ignore a
changed `mcpServers` on `session/load`, so a mode cannot change inside a live
process. After a downgrade signal the connector waits until no turn is
running, restarts the Agent, and restores sessions with `session/load`; the
`ready` frame then reports the new mode and reason. **Upgrades** come from the
same re-evaluation: a new Agent version has no cached facts and is tested
again, and an Agent that starts advertising `acp` moves to `acp`.

**Token lifetime per mode.** `direct` cannot renew within a turn, so its TTL
must be at least the longest turn (`policy.prompt.max_duration_ms`);
`gateway` and `acp` renew inside the connector and can use minutes.
- Record only versions, capabilities and modes — no paths, environment or
  credentials.

## 4. Channel isolation (cross-channel leakage)

One bot often serves many channels at once. Each boundary below must hold
independently.

| Boundary | Status |
|---|---|
| MCP tools and resources | ✅ every channel-bearing call is compared with the token's `chan`; `resources/read` is checked too; `enforce` is the default |
| Agent conversation memory | ✅ ACP session per (channel, bot) |
| Host filesystem | ❌ `default_cwd` / `allowed_roots` are per host, not per channel; an Agent can write a file in channel A and read it in channel B without touching MCP |
| Bot-global state | ❌ `set_status` is channel-less and visible in every channel, so it can carry channel A content into channel B |
| `open_direct_message` | ⚠️ channel-less, but posting into the new DM is refused by narrowing; low risk |
| Deployment mode | ⚠️ `MCP_CHANNEL_SCOPE=off\|warn` disables narrowing entirely |

## 5. Delegated identity (acting for the sender)

Goal: a token that means "bot acting for user U in channel C during task T".

**Task binding (AUTH-02 and AUTH-03)**

The connector submits `cheers_execution` and `cheers_channel` with its
host credentials. Every ordinary prompt uses its execution in all three
delivery modes, including Direct before header refresh is known. A control
session load without an execution receives no Cheers server. Proactive claim
evaluations retain their separate channel flow. The gateway accepts task tokens
only for the recorded accepting host, bot, channel and live execution. A
terminal result ends that authority immediately and later requests return 403.

The [turn profile contract](BOT_EXECUTION.md#auth-02-and-auth-03-behavior)
defines the four presets. A token contains the requested scopes that still
have an eligible target. A write-only custom turn can initialize and list
eligible tools without gaining read access. The modern task catalog has zero
cache TTL. Older protocol revisions use the same permission checks. Tools
remain subject to current resource rules and approvals on each call.

**Delegated narrowing (AUTH-01)**

1. The gateway snapshots initiator_user_id at admission from the sender,
   claim requester or exact parent execution. Token issuance reads the stored value.
2. The JWT keeps `sub = bot` and adds `obo = U` (with `chan = C`, `task = T`).
   A malformed `obo` rejects the token: dropping it would widen it.
3. `Principal` gains `on_behalf_of`. The shared channel checks
   (`authorize_channel_read` / `_write`, behind every resource handler) use the
   lower of the bot's and U's role and refuse when U is not a member. A
   prompt-injected Agent working for an admin still has no more than the bot's
   own rights, and the bot cannot reach what U cannot.
4. Issuance and every request verify the execution and its original user.
   User and bot-chain turns without a valid initiator are refused. A channel-only
   credential cannot operate in a channel with an active execution.
5. [Migration 0150](../../server/migrations/0150_bot_resource_permissions.sql)
   removes the opt-out. The owner or administrator uses
   `GET /api/v1/bots/{bot_id}/mcp-policy` and PUT on the same route to
   [set individual resource limits](BOT_EXECUTION.md#auth-01-behavior).
   Scheduled, autonomous and system turns without a person use the bot's own
   rights. Operations that require a human decision fail closed in this case.

## 6. Runtime approval and actionable errors

Agents do not obtain new authority mid-run, so the server must both refuse
clearly and offer a legitimate next step.

**Actionable errors.** Tool refusals use `isError: true` so clients can
show the model the reason. A missing approval returns the following fields.

```json
{
  "isError": true,
  "content": [{ "type": "text", "text": "[APPROVAL_REQUIRED] Call request_approval with tool desk_write and these exact arguments as arguments_json, then retry with the returned approval_id." }],
  "structuredContent": { "code": "APPROVAL_REQUIRED" }
}
```

The example below requests permission to write a file. The retry passes the
approved arguments unchanged together with the returned `approval_id`.

```json
{
  "channel_id": "bfb68a88-9ddf-400a-a377-b37d83588f8a",
  "tool": "desk_write",
  "arguments_json": "{\"channel_id\":\"bfb68a88-9ddf-400a-a377-b37d83588f8a\",\"path\":\"desk/report.md\",\"content\":\"Report\"}"
}
```

| code | Guidance to the model | retryable |
|---|---|---|
| `OUT_OF_CHANNEL` | This task can access only its own channel; ask the user to mention you there | no |
| `CHANNEL_SCOPE_REQUIRED` | The connector sent a channel-less token; the bot owner must upgrade it | no |
| `STATUS_OWNER_DM_ONLY` | `set_status` runs only from the owner↔bot DM; ask the owner there | no |
| `NOT_MEMBER` | Not a member of that channel; ask a member to invite you | no |
| `PERMISSION_DENIED` / `FORBIDDEN` | Your channel role is insufficient; ask a channel admin | no |
| `APPROVAL_REQUIRED` | Request approval when missing. A denied or expired grant cannot be reused. | only after approval |
| `SCOPE_REQUIRED` | The connector's token lacks a scope the Gateway gained after it started; the bot owner restarts the connector | no |
| `NOT_FOUND` | Stay opaque; never disclose whether a resource exists elsewhere | no |

Rules: the text is advisory and grants nothing (the server re-checks every
call); never echo other channels' names or ids; never interpolate user-supplied
text; mark non-recoverable errors `retryable: false` to prevent loops.

**Scope errors.** Authorization-code clients keep the spec's HTTP 403 +
`WWW-Authenticate: insufficient_scope` step-up challenge. Connector-minted
`client_credentials` tokens cannot step up, so for them the refusal becomes an
actionable tool error instead: a `tools/call` returns `isError` with
`structuredContent {code: "SCOPE_REQUIRED", retryable: false, requiredScopes}`
and a `Next:` line. Such tokens carry a `gty: "client_credentials"` claim; a
token without it keeps the 403 challenge. This is a deliberate deviation from a
SHOULD, signed off 2026-10-30 (M4c).

**`request_approval` (AUTH-01)** covers `files.write`, `files.delete` and
`messages.write` when configured to ask. Deletion or movement on a person's
task always requires approval, including the legacy Desk operations.
Both principals must hold admin or owner rights for deletion and movement.
[ACP permissions](./ACP_APPROVAL_FLOW.md) use their own responder policy.

1. The gated call without a valid `approval_id` is refused with
   `APPROVAL_REQUIRED` and told to call `request_approval`.
2. `request_approval {channel_id, tool, arguments_json, reason?}` requires
   `cheers:workspace:write` and the target tool’s own scope. It posts a
   `permission` card of kind `mcp_approval`. Its `interactions` record binds the
   task, person, resource and a SHA-256 of the exact arguments (`approval_id`
   excluded). It waits up to 10 minutes and returns `approved`, `denied` or
   `expired`; expiry finalizes the card so a late click cannot approve.
3. Only the bound person can answer it through the existing resolve endpoint:
   not the bot owner, not a delegate. Nothing is sent to the connector.
4. Both the request and retry must pass the target scope, current bot policy,
   execution and live role checks. A refusal at these gates leaves the approval
   unused. The atomic consume checks the interaction, live execution, user, resource, argument digest and a ten-minute lifetime
   measured from creation. A consumed grant remains spent if the resource call fails.

## 7. Status

| Item | Status |
|---|---|
| 2026-07-28 stateless protocol, legacy eras served statelessly, mirrored headers | ✅ (spec fixes in PR #799) |
| Host-bound tokens, host re-validated per request | ✅ |
| Channel-narrowed tokens, `enforce` default | ✅ |
| Concurrent sessions and successive prompts | Separate immutable execution routes and local credentials since 0.1.66 |
| Fresh token before every prompt via `session/load` (`direct`) | ⚠️ ignored by Codex (§3.4.4); `auto` moves such Agents to `gateway` (M2) |
| Credential gateway pass-through, `policy.mcp.delivery` | ✅ M1, #806 |
| Host profile, `auto` negotiation, generation test | ✅ M2, #811, #812 |
| Native MCP-over-ACP | 🟡 M6, #823: connector serves `mcp/message`; no Agent advertises `acp: true` yet |
| Domain errors as `isError` tool results with `Next:` guidance and `{code, retryable}` | ✅ M4a, #813 |
| Per-channel host working directory | ✅ M3, #810 |
| Channel-safe `set_status` (owner↔bot DM only) | ✅ M3, #809; own code `STATUS_OWNER_DM_ONLY` (#820) |
| `off` / `warn` removed; scope always enforced | ✅ M3, #809 |
| Token lifetime per mode (10 min for `gateway`, 24h for `direct`) | ✅ M4b, #814 |
| Scope refusals as tool errors for `client_credentials` tokens | ✅ M4c, #818 |
| Task-bound tokens (`cheers_execution` → `task` claim, per-request running check) | ✅ M5a, #815 |
| Mandatory delegation and per-resource bot limits | ✅ AUTH-01 |
| Single-use approval for restricted calls | ✅ AUTH-01 and INT-01 |
| Fleet shows each host's delivery mode and reason | ❌ M2 follow-up |
| DPoP upstream | ❌ optional, M5 follow-up |

Shipped in platform 0.1.57 and connector 0.1.58. Verified end to end on the
local stack with `codex-acp` 2.2.2: `direct` → `header_refresh = false` verdict
→ automatic restart into `gateway` → MCP through the gateway → approval card
for `desk_rm` → one approved retry, card consumed.

## 8. Roadmap

Each step is one PR. Order: M1 > M3 > M2 > M4 > M5 > M6; M3 and M4.1 can run
alongside M1.

| Milestone | Work | Touches |
|---|---|---|
| **M1 credential gateway** | Loopback pass-through (§3.4.2) with per-execution secrets, Host/Origin/body limits, 401 re-mint, SSE streaming, `NO_PROXY` for loopback; selected by `policy.mcp.delivery = "gateway"` (default stays `direct`); unit tests plus the Agent matrix end-to-end, including Codex across a token rotation; connector release | connector |
| **M2 host profile and negotiation** | M2a: `McpDeliveryMode` and `McpDeliveryReport` in `bridge-protocol`; `ready` reports the mode; migration 0118 adds `mcp_header_refresh{,_agent,_at}`; `/mcp` tracks the newest `iat` per `(host, chan)`, records the verdict and sends `mcp_delivery_observed` (PR #811). M2b: `MCP_ALLOWED_DELIVERY_MODES` via hello; `delivery = "auto"` as default; verdict cache by Agent build; generation test; restart-when-idle to switch (PR #812). Later: Fleet shows mode and reason | connector, server, migration, frontend |
| **M3 isolation** | Per-channel cwd under `default_cwd` (opt-out `shared_cwd`), #810; `set_status` only from the owner↔bot DM and `MCP_CHANNEL_SCOPE` off/warn removed, #809 | connector, server, mcp-server |
| **M4 guidance and tightening** | M4a (#813): `Next:` guidance and `{code, retryable}` on refused tool calls; `OUT_OF_CHANNEL` / `CHANNEL_SCOPE_REQUIRED` codes. M4b (#814): `MCP_GATEWAY_ACCESS_TOKEN_TTL_SECS` (600 s) for `gateway`/`acp` hosts, 24h for `direct`. M4c (#818): tool-error scope refusals for `client_credentials` tokens (§9.4). M4d (#820): `STATUS_OWNER_DM_ONLY` | server |
| **M5 task, delegation, approval** | M5a (#815): `cheers_execution` → `task` claim with per-request running-task check, bound for all ordinary prompts since 0.1.66. M5b/c (#816, #819): `sub=bot, obo=U` and role intersection; `request_approval` with one-time `approval_id`; optional DPoP upstream | server, connector, frontend, migration |
| **M6 native MCP-over-ACP** | Enable `unstable_mcp_over_acp` after #805; provider with one `serverId` per execution, declared on `session/load` too; switch per Agent via M2 negotiation; help `claude-agent-acp` advertise `mcpCapabilities.acp` | connector, upstream |

Upstream, in parallel: share the §3.4.4 matrix on discussion #2584 after M1's
end-to-end run; send the Security-note PR if the RFD champion agrees.

## 9. Open decisions

1. Delegation always narrows. AUTH-01 retired the owner opt-out introduced in #816.
2. ~~Bot-to-bot chains~~ Decided: narrow to the chain's originating human; the
   chain engine's existing depth limit bounds the chain (#816).
3. ~~Revoke on end~~ Decided: yes, by the per-request running-task check (#815).
4. ~~Scope refusals as tool errors~~ Decided 2026-10-30: yes for
   `client_credentials` tokens, as a documented deviation (M4c).

Decided 2026-10-29: native MCP-over-ACP is the future path. Revised the same
day: header injection is kept as `direct` mode rather than deleted; `auto`
prefers `acp` → `direct` → `gateway`, decided from the Agent's ACP report and
the MCP traffic `/mcp` observes (generation test), with
`MCP_ALLOWED_DELIVERY_MODES` as the security switch. The Codex header-refresh bug is handled by `auto` moving it
to `gateway`.
