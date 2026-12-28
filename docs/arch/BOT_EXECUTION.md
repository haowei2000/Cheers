# Bot execution and data model

[中文](BOT_EXECUTION.zh-CN.md) · Target architecture

Migration 0145 adds session activity, closure and priority. Migration 0146 removes the stored binding role. REST, WebSocket and dispatch use the same ranked live bindings. Migration 0147 uses native PostgreSQL enums for session activity, runtime status, close reason and scope. Runtime status remains available for diagnostics and capability checks. Migration 0152 stores approvals, elicitations and authentication confirmations in interactions. Chat messages display the outcome.

## Ownership

- Web owns shared activity and labels in `frontend/src/features/bot-execution/`. Chat pages and generic controls stay with their features.
- The gateway groups execution rules and transactions under [domain/bot_execution](../../server/src/domain/bot_execution/). HTTP and WebSocket handlers handle identity, endpoint permissions, rate limits, responses and socket management. Login, voice and general channel logic stay in their respective modules. Append migrations under `server/migrations/`.
- Connector adapters translate ACP and MCP versions. Scope external IDs by source and execution. Channel ID alone cannot identify concurrent work.

| Module | Responsibility |
|---|---|
| [hosts.rs](../../server/src/domain/bot_execution/hosts.rs) | Device ownership, lifecycle, credential rotation, revocation, deletion and connection timestamps |
| [host_bindings.rs](../../server/src/domain/bot_execution/host_bindings.rs) | Host authentication, bot selection, binding changes and bridge readiness |
| [pairing.rs](../../server/src/domain/bot_execution/pairing.rs) | Pairing limits, issuance, observation, cancellation, cleanup, atomic redemption and connector setup |
| [mcp_check.rs](../../server/src/domain/bot_execution/mcp_check.rs) | MCP diagnostics from device, gateway and agent observations |
| [sessions.rs](../../server/src/domain/bot_execution/sessions.rs) | Session lifecycle and activity |
| [routing.rs](../../server/src/domain/bot_execution/routing.rs) | Session binding priority, default routing and shared REST and WebSocket queries |
| [turns.rs](../../server/src/domain/bot_execution/turns.rs) | Turn identity, first activity, approval ownership, MCP grants and read model |
| [types.rs](../../server/src/domain/bot_execution/types.rs) | Persisted session enums |

Redemption, rebinding and activation share the same per-bot transaction lock. Switching devices demotes only the other active binding for that bot. Device mutations check ownership under a row lock. Handlers disconnect affected bots after commit.

## Target columns and stored enums

Selected columns only. Preserve existing business fields and timestamps. Internal IDs use VARCHAR(36), timestamps use TIMESTAMPTZ and ? marks nullable fields. Use native PostgreSQL, Rust and TypeScript enums for closed sets. JSON uses snake_case labels. See the [implemented session fields](SESSION_MODEL.md#session-enums). Other entities follow in their respective phases. Keep provider, agent_type, stop_reason, event_type, operation_kind, resource and external IDs open to extensions.

| Table | Columns |
|---|---|
| bots | bot_id PK, created_by, username, display_name, description, avatar_url, scope, is_disabled, permissions JSONB, status_text, status_emoji, status_updated_at |
| host_pairing_codes | code_id PK, code_hash UNIQUE, created_by, bot_id, agent_type, device_name?, reserved_host_id?, reserved_binding_id?, host_id?, expires_at, redeemed_at?, revoked |
| hosts | host_id PK, owner_user_id, device_name, credential_hash?, credential_prefix?, credential_rotated_at, is_disabled, connector_version, capabilities JSONB, allowed_roots JSONB, connected_at?, disconnected_at?, last_seen_at?, revoked_at? |
| bot_host_bindings | binding_id PK, bot_id, host_id, agent_type, status, root_scope JSONB?, revoked_at?, UNIQUE(bot_id, host_id) |
| agent_sessions | session_id PK, bot_id, host_id?, provider, provider_account_id, provider_agent_id, provider_session_key UNIQUE, provider_session_id?, status, state, state_updated_at?, metadata JSONB, last_used_at, closed_at?, close_reason? |
| agent_session_bindings | binding_id PK, bot_id, session_id, scope_type, scope_id, priority INTEGER, created_at, updated_at, detached_at?, UNIQUE(session_id, scope_type, scope_id) |
| bot_runs | bot_run_id PK, task_id, execution_id? UNIQUE, chain_id?, session_id?, bot_id, host_id?, channel_id, trigger_msg_id, placeholder_msg_id UNIQUE, initiator_user_id?, origin, profile turn_profile, permissions JSONB, status, turn_state (generated), stop_reason?, error_message?, accepted_at?, started_at?, terminal_committed_at? |
| messages | msg_id PK, channel_id, channel_seq?, sender_id, sender_type, session_id?, turn_id?, task_id?, msg_type, content, content_data JSONB, is_partial, is_deleted |
| interactions | interaction_id PK, source, kind, state, external_request_id?, bot_id, channel_id, session_id?, turn_id?, execution_id?, tool_call_id?, msg_id, approver_user_id?, operation_kind?, resource?, args_hash?, request JSONB, response JSONB?, decision?, resolved_by?, resolved_at?, expires_at?, consumed_at?, data_connection_id?, delivery_state?, created_at, updated_at |
| channel_memberships | channel_id, member_id, member_type, role, joined_at, added_by? |
| bot_event_access | bot_id, channel_id, subject_kind, subject_id, event_class, capability, decision, updated_by, updated_at |
| approval_delegations | bot_id, channel_id, user_id, operation_kind, granted_by, revoked_at? |
| audit_approvals | id PK, interaction_id?, request_id?, bot_id?, channel_id, event_type, actor_id?, detail JSONB, created_at |

```text
BotScope              private | friend | everyone
PermissionEffect      deny | ask | allow
BotHostBindingStatus  active | standby | disabled
ActivityState         unknown | idle | running | requires_action
RuntimeSessionStatus  active | busy | idle | paused | terminated | revoked | expired | error
SessionCloseReason    closed | revoked | expired
SessionScopeType      channel | task | workspace | user | global
RunStatus             placeholder_created | pending | prepared | accepted | completed | failed | cancelled
TurnProfile           default | read_only | edit | custom
TurnOrigin            user | bot | scheduled | autonomous | system
InteractionSource     acp | mcp | cheers
InteractionKind       permission | approval | elicitation | confirmation
InteractionState      pending | resolved | cancelled | expired
ApprovalDecision      allow | reject
DeliveryState         pending | delivered | failed
MemberType            user | bot
ChannelRole           owner | admin | member | readonly
EventSubjectKind      role | user
EventCapability       initiate | see | respond
EventAccessDecision   allow | deny
BotPermission         channel.read | channel.write | messages.write | files.read | files.write
                      files.delete | workspace.read | membership.write | profile.write
```

## Derived states and projections

```text
ConnectionState      unknown | offline | online
HostLifecycle        active | disabled | revoked
PairingState         pending | redeemed | expired | revoked
SessionLifecycle     open | closed
SessionBindingState  bound | detached
TurnState            queued | accepted | running | completed | failed | cancelled
ToolCallState        pending | in_progress | completed | failed
EventSource          cheers | gateway | connector | acp | mcp
```

## Lifecycle and constraints

1. Evaluate pairing in order of redemption, revocation, expiry and pending. Consume a code and create the host and binding atomically. Revocation overrides disablement. A shared host can serve many bots. Each bot has at most one active, unrevoked binding. root_scope can only narrow allowed_roots. Distinguish device connectivity from bridge readiness. Only is_disabled controls bot enablement. Profile text never affects routing.
2. Sessions retain workspace, configuration and host affinity. Close sets closed_at and close_reason and detaches bindings in one transaction. Late ACKs cannot reopen closed sessions. Host switches require explicit context migration. Idle sessions stay bound.
3. For each bot and scope, select the first attached open session by nonnegative priority, created_at and binding_id ascending. Start with gaps of 10. Derive is_primary. Check bot, scope and liveness for explicit targets. Busy or disconnected sessions retain their rank. Close or detach permits fallback.
4. A turn uses bot_runs. turn_id references bot_run_id and execution_id identifies the actual execution. Preserve leases, acceptance, retries and terminal idempotency. One trigger can start many turns. messages.turn_id identifies the producing turn. Distinguish ACP v1 completion from v2 acceptance. Background events may follow foreground idle.
5. Project tool calls from message_traces and protocol events. Retain acp_event_logs, agent_bridge_events, bot_connection_events, task_chains and imported_session_histories. Correlate source, session, turn, tool call, interaction, sequence and time. Exclude credentials and sensitive inputs from logs.

## Authorization and interaction

Map registry operations to bots.permissions, for example `{"files.read":"allow","files.write":"ask","files.delete":"deny"}`. Deny unclassified sensitive actions. Validate token, host, binding, scope, channel and execution. Intersect bot settings, bot membership, delegating user rights and resource rules across entry points. Deny outranks ask, which outranks allow. Keep the original human identity through delegation. Authorize automation separately. bot_event_access controls initiation, visibility and response.

### AUTH-01 behavior

Owners and administrators configure **Agent Access → Tool permissions**. The [registry](../../packages/cheers-mcp-server/src/registry.rs) maps each resource to one of the nine groups above. The [authorization module](../../server/src/domain/bot_execution/authorization.rs) checks live rights on every call. Ordinary replies still use Turn delivery.

- `GET /api/v1/bots/{bot_id}/mcp-policy` returns the `permissions` overrides, `defaults` and `approvable` keys. PUT on the same path merges one setting atomically, such as `{"permission":"files.write","effect":"ask"}`. The old `narrow_to_sender` parameter is rejected.
- Classified operations default to allow except deletion and moves, which default to ask. Only `messages.write`, `files.write` and `files.delete` offer ask. Deleting or moving requires an admin or owner role and always needs approval on a person's task. Tightening file writes expires pending upload tickets.
- User and bot-chain executions require the original user. A channel-only token cannot substitute for a delegated execution in that channel. Clients unable to refresh per execution should use gateway or acp delivery. Scheduled, autonomous and system tasks may run as the bot. Ask fails closed without a requester.
- For Bridge images, the task ID in the Connector’s `client_file_id` must resolve to one active execution for the authenticated bot, host and channel. The gateway checks the delegating user again and rejects expired or ambiguous tasks.
- Only the requester can approve. The card expires ten minutes after creation. Posting and using it each require the target tool scope and live rights. A policy or membership refusal leaves it unused. After validation it is consumed atomically. A later resource failure requires a new approval.

### AUTH-02 and AUTH-03 behavior

[ExecutionContext](../../server/src/domain/bot_execution/execution_context.rs) resolves a live execution. [Authorization](../../server/src/domain/bot_execution/authorization.rs) decides access. A session preserves conversation history. Each turn has its own ceiling, independent of changes to the primary session or model.

Choose **Tools** in the composer for the next message. Successful delivery resets the selection and failed sends retain it. Clients can also send `turn_profile` to `POST /api/v1/channels/{channel_id}/messages`. Only `custom` takes and requires `turn_permissions`. For example, `{"content":"Check the references","turn_profile":"custom","turn_permissions":{"channel.read":"allow","files.read":"allow","messages.write":"ask"}}`.

| Profile | Maximum access requested for this turn |
|---|---|
| `default` | Inherit bot policy and both channel roles at admission |
| `read_only` | Read channels, files and shared workspaces. Ordinary turn replies still work |
| `edit` | Read, post messages and write files. Moves and deletes require approval. Channel administration, membership and bot status changes are denied |
| `custom` | Explicit groups only. Omitted groups are denied. An empty object disables all Cheers tools |

1. The message and each target bot's snapshot commit together. The turn endpoint returns `profile` and `permissions`. Terminal handoffs and MCP message children inherit the exact parent execution's user and ceiling, then apply the child bot's limits.
2. Mint and renewal intersect requested scopes with eligible registry operations. An empty intersection returns `invalid_scope`. Every MCP request checks the host credential, binding, bot, channel, execution and initiating user. Completed executions return 403. Channel credentials cannot stand in for an active turn there.
3. `tools/list` filters the catalog. A scope shared by several resources still requires a check of the exact target, including nested approval requests. Live revocations apply immediately. Promotions cannot exceed the snapshot. An approval authorizes one matching invocation.
4. Direct, Gateway and ACP delivery use per-execution credentials. Previous routes never follow a later execution. Agents that ignore changed server configuration lose MCP access. These controls cover Cheers resources. Local shell access, the host filesystem and other MCP servers have their own permissions.

For a legacy proactive post without an execution, a single matching pre-ledger chain preserves cancellation and cascade limits. Multiple candidate chains suppress child dispatch. Neither case supplies a delegated identity or turn permissions.

### INT-01 interactions

Atomically transition pending to resolved, cancelled or expired. Rejection also resolves a request. ACP permissions allow owners, eligible delegates or authorized responders. Preserve the original option ID and track delivery separately. Bind mandatory MCP approvals to the designated user, bot, channel, execution, resource and argument digest. Recheck permissions and expiry before atomic single use. Messages display the result. Append audit records. Only blocking requests imply requires_action.

The [interaction module](../../server/src/domain/bot_execution/interactions.rs) opens the request in the same transaction as the card. Decisions use the database clock and the live execution. A trigger projects changes to messages and audit_approvals. Editing chat JSON cannot change the options, decision or consumption.

For a turn-bound card, insertion locks the matching accepted execution until commit. If the turn has ended, the transaction rolls back the card and channel sequence allocation. Completion and reclamation cancel pending interactions and publish the stored cards after commit. A late response that wins the expiry race publishes the expired card before returning HTTP 409. Permission traces and cards share the same live visibility check.

- For ACP, delivered means the original data connection's control queue accepted the response. Agent execution remains unconfirmed. A replaced connection or enqueue failure produces failed. The sweeper marks unconfirmed deliveries older than one minute as failed without replay. Submitted form values are forwarded only and omitted from responses stored in interactions, messages and approval audit entries.
- MCP has no ACP delivery step. Its delivery_state is null. A grant expires ten minutes after creation. Consumption rechecks the current authorization and binds the exact execution, user and argument digest.

## Rollout and acceptance

1. Web maps busy to running and active to unknown. Preserve paused and error diagnostics with unknown activity. Coordinate REST, WS and Connector changes when upgrading the gateway.
2. Backfill session fields, translating terminated, revoked and expired into closure reasons. Rank old primaries first. Historical detached_at can mean idle. Test close versus ACK, fallback, cross-bot denial and explicit routing.
3. Correlate turns, messages and traces. Verify concurrent token isolation in one channel. Change pairing and test duplicate redemption, revocation, shared hosts and old credentials.
4. Migrate interactions and permissions. Test competing decisions, timeouts, offline delivery, argument changes, replay, tightened rights and missing delegation. Reconcile before dropping old columns. Test fresh installs and upgrades at each step.

See [sessions](SESSION_MODEL.md), [delivery](TASK_DELIVERY.md), [MCP authorization](MCP_AUTH_ISOLATION.md) and [ACP approval](ACP_APPROVAL_FLOW.md).

### Deploying and verifying 0144 → 0152

1. Drain old gateway writers, back up the database and save the [read-only preflight](../../scripts/session-0145-preflight.sql) results. Review detached timestamps and scopes with zero or multiple primaries per bot. The old unique index includes provider fields. Confirm ambiguous routes before proceeding.
2. Deploy the gateway embedding 0147, 0146 and [0145](../../server/migrations/0145_session_lifecycle_and_binding_priority.sql). Old writers omit priority and cannot run alongside this version. Rolling back to 0144 requires restoring a backup and reconciling new writes before restarting the old binary.
3. Preserve all formerly addressable open bindings. Estimate closure from updated_at and leave historical state_updated_at null. Assign priorities in steps of ten by open first, former primary first, most recently used, then ascending creation time and ID. Reconcile closure reasons and routing against the preflight.
4. [0146](../../server/migrations/0146_session_routes.sql) drops role and its index. Check each bot and scope in agent_session_routes. Drain 0145 writers as well. A rollback to 0145 also needs a backup restore and write reconciliation.
5. For a 0146 installation, run the [enum preflight](../../scripts/session-0147-preflight.sql) before rollout. Resolve unexpected scopes or conflicting DM and channel bindings. Drain older gateways, back up the database and allow time for exclusive locks and table rewrites. [0147](../../server/migrations/0147_session_enums.sql) maps dm to channel and recreates the route view. Compare sessions, bindings and defaults after migration. Rollback requires restoring the backup and reconciling new writes.
6. [0148](../../server/migrations/0148_host_lifecycle.sql) removes hosts.status, adds is_disabled and disconnected_at and converts bot_host_bindings.status to a PostgreSQL enum. Drain previous gateway versions and back up first. Rollback requires restoring the backup and reconciling later writes. The migration moves legacy pending device IDs, binding IDs and names onto codes, removes uncredentialed pending devices and revokes codes without valid reservations.
7. Drain writers and back up before [0149](../../server/migrations/0149_turn_lifecycle.sql). Run the [read-only preflight](../../scripts/turn-0149-preflight.sql) on 0148. Unknown dispatch states and duplicate execution IDs block migration. Reconcile grants and receipts before continuing. Never silently reassign IDs. Allow for table rewrites and index creation. Restore a backup and reconcile later writes for rollback.
8. Before [0150](../../server/migrations/0150_bot_resource_permissions.sql), drain old gateways, back up and inventory bots with delegation disabled. Migration drops the opt-out and starts all bots on registry defaults. Upgrade the gateway and Web together. Check automation that relied on the exception. Restore the backup and reconcile later writes for rollback.
9. Drain old writers and back up before [0151](../../server/migrations/0151_turn_profiles.sql). Historical turns use bot policy at upgrade time. Historical membership roles cannot be reconstructed. Upgrade connectors to 0.1.66 alongside the gateway. Earlier local proxies may reuse credentials across turns.
10. Drain old gateway writers, back up and settle outstanding requests before [0152](../../server/migrations/0152_interactions.sql). Historical decisions stay visible. Pending cards lack a verifiable original connection and are cancelled. Existing grants cannot be consumed. Request a new approval to continue.

### Read-only inventory on 0149 through 0151

After draining writers, run the [preflight](../../scripts/bot-execution-0152-preflight.sql) from the repository root with a read-only connection to the target database. Counts are per bot and can overlap. Soft-deleted cards are included to match migration 0152.

```sh
psql "$DATABASE_URL" -X -v ON_ERROR_STOP=1 -f scripts/bot-execution-0152-preflight.sql
```

| Finding | Review before rollout |
|---|---|
| `delegation_opt_out` | Available only on 0149. Check automation relying on this exception before 0150 drops the switch. |
| `active_turns`, `missing_initiator` | Review accepted runs without terminal receipts. The latter counts user or bot runs missing the original delegating user. Never substitute the bot owner. |
| `pending_cards`, `unspent_mcp_approvals` | Settle outstanding requests where possible. The latter counts unused MCP approvals granted on requests created in the last ten minutes. The upgrade cancels pending cards and requires fresh grants. |
| `skipped_cards`, `unlinked_request_ids` | The migration skips non-object JSON. Cards with absent, invalid-length or duplicate request IDs retain their history without an external ID. |
| `no_findings`, `unsupported_schema` | The first means no records matched these checks. For the second, verify the migration version and success flags before interpreting the report. |

### Host and pairing API

The [domain rules](../../server/src/domain/bot_execution/hosts.rs) separate device management, connectivity, binding and pairing. Web types live in [hosts.ts](../../frontend/src/api/hosts.ts).

- `POST /bots/{bot_id}/hosts` issues a single-use code and reserves host_id and binding_id for installation commands. Successful `POST /hosts/redeem` creates both records and demotes the previous active binding to standby in one transaction.
- `GET /bots/{bot_id}/hosts?pairing_id=…` returns pairing_state separately from paired devices. Cancel via `DELETE /bots/{bot_id}/hosts/{host_id}/pairing` using the reserved ID. Redemption takes precedence when it commits first and cancellation returns 409.
- `POST /bots/{bot_id}/hosts/{host_id}/disable` disables only that bot binding. Use activate to restore it. `PATCH /me/hosts/{host_id}` toggles is_disabled across bindings and preserves the credential. Revocation clears the credential hash and revokes all bindings. Pair again to restore access.
- In bot views, status identifies the binding role and lifecycle covers device management. Any authenticated socket makes connection_state online. Without a socket, last_seen_at distinguishes offline from unknown. The online flag requires both streams for this bot on the same eligible device and an active binding.

### Turn identity and lifecycle

Bot owners and administrators can read one turn with `GET /api/v1/bots/{bot_id}/turns/{turn_id}`. See [BotTurn](../../frontend/src/api/bots.ts). New admissions generate separate IDs for the turn (bot_runs.bot_run_id) and its retryable dispatch task. The connector supplies a globally unique execution_id at acceptance. The authenticated connection supplies host_id. Historical records without reliable evidence keep null links.

| Internal dispatch status | Public TurnState |
|---|---|
| placeholder_created, pending, prepared | queued |
| accepted before execution activity | accepted |
| accepted after a valid delta, execution trace, interaction or MCP tool invocation | running |
| completed, failed, cancelled | corresponding terminal state |

Cancellation before execution yields cancelled. Orphan reclamation yields failed. A done or error frame commits the message and receipt together. A terminal result can follow acceptance directly if no intermediate activity was observed. A late prompt_finished can fill stop_reason without replacing a receipt. Queue notices, minting a token and listing tools leave started_at unset.

Output messages and approval cards carry turn_id and session_id. Legacy Bridge frames use the placeholder as their anchor. The gateway checks supplied identifiers against the grant. Traces preserve the agent run_id and group tool events within one execution. Connector 0.1.66 isolates local credentials and MCP server IDs by execution. All three transports bind ordinary tasks to their execution.

### Acceptance checklist by phase

Session, host, turn, resource authorization, interaction and Connector recovery checks are complete. Keep file storage. SQL-01 only applies if SQLite is adopted. Check a row only with a revision, commands or manual steps and observed results. Leave unverified rows open.

- [x] **WEB-01 · Web** Picker and panel agree for all four states and legacy mappings. Switching channels clears prior rows.
  - Working tree based on c1cbbe29. Chromium passed with real components and simulated data covering nine inputs, pending channel load and a late prior response. No live gateway. `cd frontend && INTEGRATION_BASE_URL=http://127.0.0.1:5187 E2E_GATEWAY_URL=http://127.0.0.1:18187 pnpm exec playwright test session-activity.e2e.ts`
- [x] **DB-01 · Gateway** Fresh install and upgrade from a 0144 fixture both boot twice without checksum errors. Reconcile counts, defaults and closure reasons per bot and scope. Preserve idle mappings and flag ambiguous rows.
  - Worktree based on c1cbbe29. SQLx reached 145/145 on fresh install and upgrade from 0144. Repeat startup passed. Two bots, three scope types and eight legacy statuses retained 9 sessions, 7 live and 4 closed bindings. Local tests used dedicated pools. The standard SQLx command below is for isolated CI. `cd server && cargo test --features integration --test session_migrations --test session_attach --test session_lock_order`
  - 0147 passed session_migrations on an empty database and a 0144 fixture. Repeat execution, invalid labels and DM normalization were covered. All 20 labels across four enums round-tripped through PostgreSQL, SQLx and JSON.
  - Invalid scopes and DM/channel collisions each rolled back with the old view intact. The worktree gateway reached 147/147 with matching before/after session, binding and route snapshots. A TOTP test account created sessions, verified state, status, role and numeric priority over REST and WS, then detached and restored a binding in Chromium.
- [x] **SES-01 · Gateway** Create session and binding atomically. Inject binding failure and verify no orphan. Finishing the last turn only idles the session. Detach affects one binding. Close records reason and detaches atomically. Late ACK cannot reopen it.
  - On the c1cbbe29 worktree, session_attach and session_lock_order passed. The channel FK failure left zero sessions. Detaching one scope preserved the other. A late ACK was rejected after close.
- [x] **SES-02 · Gateway** Use priorities 10, 10, 20 in one bot and scope to verify stable ties and fallback. Busy, unknown and disconnect preserve routing. Explicit targets override default. Reject cross-bot or cross-channel close, reorder and send without mutation.
  - Selected session_lock_order, flows and dispatch_intents tests passed. Disconnect blocked admission and preserved rank. Captured gateway offers after real message transactions matched both automatic and explicit target IDs. No external agent was connected.
- [x] **SES-03 · Gateway** REST, channel.sessions.read, Web and actual dispatch agree on the default. Concurrent reorder and close leave at most one eligible default and none when no candidate remains.
  - 13 focused backend tests passed on worktree-specific pools including both migration paths and approval projection. The uncached gateway image was recreated and healthy with 146/146 migrations. After TOTP enrollment, create three sessions and check ties, zero priority and promotion. Chromium components using live HTTP and WS data verified the default, detach and restore. Concurrent close and reorder yielded one default and removing the final candidate returned an empty list. Both simulated Playwright tests passed.
- [x] **HOST-01 · Host** Expired, revoked and unused codes create no device. Concurrent redemption succeeds once. Disabling one binding leaves other bots on the shared host unaffected. Revoking the host invalidates old credentials.
  - Worktree based on cc44f994. Six focused host_migrations, flows and task_acceptance_ws tests passed on isolated pools. A real gateway and simulated Bridge verified concurrent redemption, both streams on a shared device and OAuth isolation. An injected binding ID collision left the code usable and the original bridge online, with no new host. The uncached gateway rebuild passed health checks with 148/148 migrations. Chromium passed six pairing and Fleet tests with simulated APIs.
  - After the domain refactor, four [task_acceptance_ws](../../server/tests/task_acceptance_ws.rs) cases passed on worktree-specific pools. They covered redemption races and rollback, shared devices, MCP connection details and binding changes. Rebinding preserved the ID. After rotation the old credential was rejected and the new one opened both streams.
- [x] **TURN-01 · Turn** Interleave messages, calls and approvals for two sessions in one channel. Verify identity and token isolation per execution_id. Acceptance never ends a turn. Duplicate terminal frames commit once.
  - Worktree based on 944e4f7f. Dedicated pools passed 13 [gateway and simulated Bridge tests](../../server/tests/task_acceptance_ws.rs), 10 dispatch and recovery cases, and two upgrade and enum cases. Coverage includes reused tool IDs, conflicting claims, cross-execution approval, host switching, receipt replay and independent token expiry. All 21 traceEvent and agentRunSummary tests passed.
  - Connector 0.1.65 passed 292 tests with `cargo test --locked --offline`, including same-channel isolation in both the credential gateway and MCP over ACP. The separate real codex-acp initialization test passed against a simulated MCP upstream without sending a model prompt.
  - The worktree gateway passed the 0149 preflight, backup, uncached build and forced recreation. All 149 migrations succeeded and /health returned ok. The isolated 0.1.65 release binary passed desktop_onboarding_smoke twice.
- [x] **AUTH-01 · Authorization** Remove bot, user, scope and resource rights independently. Each denial leaves no side effects. Missing delegation cannot elevate rights. Tightening access after approval blocks execution.
  - On the worktree based on 92f5f467, isolated pools passed 9 task_acceptance_ws, 3 agent_uploads, 11 flows and 2 session_migrations tests. Cases covered fresh startup, the 0149 opt-out upgrade, invalid enum values, revocation after approval, missing delegation, insufficient scopes, replay, Bridge images and ticket expiry. Denials preserved the file and approval and created no extra messages.
  - All 37 MCP registry and catalog tests, 29 bot and Fleet component tests and 3 mocked Chromium Fleet route tests passed. Checked 390, 768 and 1280 px. Type checks and build passed. The changed files passed the component audit. At this stage the scanner flagged SessionsPanel.tsx.
  - SQLx offline metadata checks passed alongside 571 gateway unit tests and one isolated history import test. The uncached, force-recreated test gateway applied all 150 migrations to an empty database and returned `ok` from `/health`. The original development database was left untouched. Its legacy opt-out count remains unverified.
- [x] **AUTH-02 · Execution context and authorization** Minting, dispatch, approvals, Bridge images and upload tickets share execution and resource checks. Ended grants, mismatched identities and revoked rights fail closed.
  - The worktree based on 92f5f467 passed SQLx verification, 572 gateway unit tests and one isolated history import test. Dedicated databases passed 12 task_acceptance_ws, 11 flows, 3 agent_uploads and 3 session_migrations cases. These covered concurrent sessions, delegation, demotions, approval replay, ticket expiry, fresh startup and upgrades.
- [x] **AUTH-03 · Turn profiles and isolation** Consecutive read-only, edit and custom prompts in one session verified scope narrowing, tool discovery, HTTP 403 for ended tokens, inherited child limits and frozen ceilings. An uncached build and forced recreation upgraded the isolated test gateway to 151/151 with a healthy response.
  - Connector 0.1.66 passed 293 regular tests and an isolated release binary startup check. Local codex-acp completed initialization and tool discovery with a simulated upstream. Cross-turn tests used simulated agents without sending model prompts.
  - Web passed 8 focused unit tests, 4 composer and 1 bot permission Chromium fixture tests, both type checks and production build. At this stage the scanner flagged SessionsPanel.tsx.
- [x] **INT-01 · Interaction** Concurrent responses and expiry yield one terminal decision. Rejection, expiry, changed arguments and replay cannot authorize execution. Show failed delivery separately. Never apply old decisions to new requests.
  - On the worktree based on 253e7c19, focused task_acceptance_ws, bot_visibility_policy, dispatch_intents and session_migrations tests used dedicated databases. Coverage includes competing responses, reconnects, form privacy, denied and expired grants, message edits, cross-turn replay, fresh startup and the 0151 upgrade. SQLx verification passed. An uncached build and forced recreation upgraded the isolated test gateway to 152/152 with a healthy response.
  - Web passed 18 focused unit tests, 3 Chromium card tests with mocked HTTP responses, both type checks and production build. At this stage the scanner flagged SessionsPanel.tsx.
  - Panel follow-up fixed all seven findings. InlineEditActions supports saving or cancelling priority changes. Unbound sessions use OperationsItem in their own ItemSection. The Web design scan, 20 focused unit tests, five Chromium tests, both type checks and production build passed.
  - Follow-up on 64f0d7e6 verified the sequence-allocation race, cancellation on completion and recovery, rollback without publication, and late responses for permission, elicitation and authentication cards. [WebSocket tests](../../server/tests/task_acceptance_ws.rs) compare live and stored outcomes. [Recovery tests](../../server/tests/abandoned_execution_recovery.rs) inject statement and commit failures.
- [x] **REC-01 · Connector** Kill and restart after acceptance, durable terminal write and lost ACK. Verify no duplicate execution, same-ID result replay, one commit and no replay across accounts or hosts.
  - On the worktree based on 253e7c19, both [process tests](../../server/tests/support/connector_recovery.rs) passed with dedicated PostgreSQL databases, the real gateway, Connector 0.1.66 and a synthetic ACP agent. The loopback harness held selected frames and killed only the test connector. The Connector suite passed 293 tests and skipped one requiring an external agent.
  - Killed during the first prompt, then offered the same task after restart. The gateway replied owned and the journal contained one prompt. After aging the placeholder and restarting the gateway, reclamation preserved the execution ID without recording a successful result.
  - Killed after persistence. Switching accounts and switching hosts each produced no replay over six seconds. Restored the original binding, committed the result, dropped the ACK and killed the connector again. Identical replay preserved the database receipt and produced one result message. The matching ACK cleared the outbox.
- [ ] **SQL-01 · SQLite** Only for SQLite adoption. Repeat import without duplicates. Verify committed mappings and pending results survive disk exhaustion, crash, writer contention and rollback.

## Connector recovery and SQLite

Keep file storage for now. [state.rs](../../packages/cheers-acp-connector-rs/src/state.rs) atomically replaces the account and provider key mapping file. Idle mappings expire after 30 days. [terminal_outbox.rs](../../packages/cheers-acp-connector-rs/src/terminal_outbox.rs) persists immutable terminal frames scoped by endpoints, account, bot and host. PostgreSQL bot_runs owns execution.

Durability starts when the terminal write completes. An agent operation may have taken effect before a crash interrupted that write. Its result can be lost. The gateway preserves ownership for reclamation and never automatically repeats that operation.

Run from the repository root on Unix CI with Python 3 and an isolated SQLx test database. These two tests require a separately built binary and are skipped by default.

```sh
cargo build --locked --manifest-path packages/cheers-acp-connector-rs/Cargo.toml
export CHEERS_CONNECTOR_SMOKE_BINARY="$PWD/packages/cheers-acp-connector-rs/target/debug/cce-acp-connector"
cd server
cargo test --locked --features integration --test task_acceptance_ws connector_crash_ -- --ignored --test-threads=1
```

| Evidence after restart | Recovery action |
|---|---|
| Session ID only | Start unknown, verify host and open gateway session, then try native resume. Surface context loss on failure. |
| Accepted without a terminal result | Reconcile execution_id with the gateway. Never repeat prompts or tools from a local running flag. Use existing reclamation when uncertain. |
| Durable result, missing ACK | Replay the same client_msg_id, commit idempotently and remove only on a matching committed ACK. |
| Pending permission | Trust gateway state. Cancel or expire abandoned waits. Never apply an old decision to a new request. |

Adopt a local SQLite recovery module if concurrent writers, atomic cross-record updates or measured backlog scans warrant it. Candidate tables are session_mappings(scope, provider_session_key, acp_session_id, updated_at, prompt_context) and terminal_outbox(scope, client_msg_id, execution_id, frame, created_at). Use the first two columns as each primary key and preserve the isolation dimensions above. Add execution_checkpoints(scope, execution_id, phase, updated_at) only for reconciliation. Exclude access tokens and reusable grants.

Test idempotent file import, rollback, power loss, disk exhaustion, writer contention, host isolation and missing ACKs. Retain old files until import verification and allow only one writable backend after cutover. SQLite cannot restore in-memory waiters or prove external command effects.
