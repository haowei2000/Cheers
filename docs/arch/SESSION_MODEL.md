# Agent Sessions and channel routing

An **Agent Session** belongs to one Bot. It records a provider key, workspace,
configuration and original Host when known. A **Session Binding** makes the Session
available in a scope. A channel may have zero or more bindings for each Bot.
Changing the Bot's Host does not migrate the Session.

[Bot execution](BOT_EXECUTION.md) owns the lifecycle and authorization rules.
This page covers their routing and control surfaces. See the [glossary](../product/GLOSSARY.md#execution)
for the distinction between Session Bindings and Bot–Host associations.

## Session enums

[Migration 0147](../../server/migrations/0147_session_enums.sql) converts five columns to four
native PostgreSQL enums. [Rust types](../../server/src/domain/bot_execution/types.rs)
derive SQLx and Serde mappings. [Web types](../../frontend/src/features/bot-execution/sessionActivity.ts)
cover the fields exposed by the session list. JSON keeps the existing snake_case labels.

| Columns | PostgreSQL | Rust |
|---|---|---|
| `agent_sessions.state` | `activity_state` | `ActivityState` |
| `agent_sessions.status` | `runtime_session_status` | `RuntimeSessionStatus` |
| `agent_sessions.close_reason` | `session_close_reason` | `SessionCloseReason` |
| `agent_sessions.current_scope_type`, `agent_session_bindings.scope_type` | `session_scope_type` | `SessionScopeType` |

The compatibility field `role` uses `SessionRole` on both sides of the API.
Binding priority stays a nonnegative integer. A missing close reason means the session is open.
To add a value, append a new migration and update the producer types, SQLx metadata,
affected readers and [round-trip tests](../../server/tests/session_migrations.rs).
Use [D-035](decisions/README.md#d-035) for public DTOs and [D-039](decisions/README.md#d-039)
for version compatibility. The scope of a capability delegation is a separate vocabulary.

## Keying and resume

The first automatically provisioned session uses `cheers:channel:{channel_id}:bot:{bot_id}`.
Explicit creation uses `cheers:session:{session_id}`. Promotion preserves the key and
the provider history. Completing a turn leaves the binding in place.

## Routing

**Client target behavior.** The Composer selects a destination for future sends.
Changing it preserves the channel timeline, reading position and existing Turns.
[D-043](decisions/README.md#d-043) protects an explicit choice. In Auto, a reply
with an unambiguous original Session should send both `reply_to_msg_id` and that
`session_id`. See [mobile behavior](../../design-system/mobile/INTERACTIONS.md#mobile-rules)
and [cross-client acceptance](../testing/README.md#session-reply) for the required cases.

**Current Gateway behavior.** The [human message path](../../server/src/domain/messages.rs)
receives the submitted fields. It has no signal for how the Composer chose them.

| Request | Candidate Bots and destination |
|---|---|
| Explicit `session_id` | Resolve the open Session in this channel. Only its Bot is a candidate. Conflicting Bot mentions fail validation. Recheck the binding in the message transaction. |
| Omitted `session_id` | Prefer resolved Bot mentions, then the author of a directly replied-to, undeleted Bot message in this channel, then the channel default or the workspace default when unset. Resolve a primary Session for each eligible Bot. The reply ID alone cannot restore the original Session. |

Membership, write access, initiation policy and consent still apply. A human message
can persist without a Bot dispatch. For admitted work the [dispatch intent](../../server/src/gateway/dispatch_intents.rs)
records the trigger, Bot and Session. Recovery rechecks that destination.
[Task acceptance](../../server/src/gateway/task_acceptance.rs) records the actual
execution identity. A successful message POST alone does not establish execution.

### Binding priority

[Migration 0146](../../server/migrations/0146_session_routes.sql) removes the stored
binding role. The `agent_session_routes` view ranks open sessions with attached bindings
per bot and scope by ascending `priority`, binding `created_at`, then `binding_id`.
The first row has `is_primary=true`. REST and `channel.sessions.read` return this
order and a derived `role` for older clients. `state` reports activity. `status` retains
connector diagnostics. The [list projection](../../server/src/domain/bot_execution/routing.rs)
checks for a pending, unexpired Interaction tied to an active execution and a live
foreground placeholder when deriving `requires_action`.

- Automatic delivery uses the default even when it is busy. A previously unseen scope
  can lazily create a session. Removing its last route leaves the scope empty.
- New priorities start at 10 and increase by 10. PUT `…/sessions/:id/priority` accepts
  `{"priority":0}` through 2147483647. POST `…/sessions/:id/primary` moves a binding
  ahead of the first. If zero is taken, it renumbers in the new order in steps of ten.
- DELETE `…/sessions/:id/binding` detaches one channel. PUT on the same path restores
  its existing priority. Only a previous association with that bot and channel can
  be restored. Authorized creators can see `detached_session_ids` in session controls.
- DELETE `…/sessions/:id` closes the context and detaches all bindings atomically.
  A closed session cannot be rebound or reopened by a late acknowledgement.

See the [rollout and acceptance checklist](BOT_EXECUTION.md) before upgrading.

## Config layering (mode / config options)

The Connector's `allowed_modes` and `allowed_config_options` constrain Bot defaults
and Session overrides. [Session controls](../../server/src/api/session_control.rs)
persist a revision in `agent_sessions.metadata.session_config`. The [dispatcher](../../server/src/gateway/dispatcher.rs)
includes the saved configuration in the task. The [Connector](../../packages/cheers-acp-connector-rs/src/bridge_runtime/config.rs)
reconciles defaults and overrides on creation, load and live changes.
The [Connector tests](../../packages/cheers-acp-connector-rs/src/bridge_runtime/mod.rs)
cover restart and out-of-order task snapshots.

The Bot owner or platform admin sets [Bot defaults](../../server/src/api/bot_permission.rs)
through `PUT …/permissions/posture` and `PUT …/permissions/config-option`.
Within a channel, other members need the applicable INITIATE permission to
change a Session. The Gateway validates submitted values. Mode changes use
`mode_set` so the Connector can enforce `allowed_modes`. For `config_option_set`,
the Connector checks the option identifier against `allowed_config_options`.

## Session operations × permission (current state)

Use [Session controls](../../server/src/api/session_control.rs) for channel operations
and the [ACP event taxonomy](ACP_EVENT_TAXONOMY.md) for INITIATE, SEE and RESPOND.
For resource access during a Turn, use [Bot execution](BOT_EXECUTION.md).

| Operation | Governed by | Endpoint | Status |
|---|---|---|---|
| **prompt** | `acp_policy` INITIATE `prompt` (matrix) | `POST …/messages` | ✅ |
| **cancel** | `acp_policy` INITIATE `cancel` (matrix) | `…/messages/:id/cancel` | ✅ |
| **set_mode** | INITIATE `set_mode` | `POST …/sessions/:id/mode` | ✅ |
| **set_config_option** | INITIATE `set_config_option` | `POST …/sessions/:id/config-option` | ✅ |
| **additional workspace roots** | INITIATE `set_config_option` plus path validation against the Connector policy | `PUT …/sessions/:id/workspace` | ✅ |
| **create** (extra session) | INITIATE `session_create` — owner-default, grantable; owner/admin bypass | `POST …/sessions` | ✅ |
| **priority / promote** | INITIATE `session_set_primary` | `PUT …/sessions/:id/priority` or `POST …/sessions/:id/primary` | ✅ |
| **unbind** | INITIATE `session_close` | `DELETE …/sessions/:id/binding` | ✅ |
| **rebind** | INITIATE `session_create` and configured 2FA policy | `PUT …/sessions/:id/binding` | ✅ |
| **close / terminate** (≈ soft delete) | INITIATE `session_close` — owner-default, grantable; owner/admin bypass | `DELETE …/sessions/:id` | ✅ |
| **list** | **channel membership** (not a per-subject grant) | `GET …/sessions` | ⚠️ membership-gated, **not** in matrix |
| **resume** | — | — | ❌ not exposed (auto-resumes by `provider_session_key` on next message) |
| **attach** (an Agent session started outside Cheers, e.g. `codex://threads/<id>`) | bot owner / platform admin + channel member (+2FA policy) | `POST …/sessions/resolve` · `POST …/bots/:bot/sessions/attach` | ✅ connector `session/list` → `session/load`; never falls back to `session/new` — a failed attach closes the new session; an Agent session already held by a live Cheers session of the same bot is refused (409); the replayed conversation is captured up to the load fence and stored as a `session-history-<id>.md` channel file (`session_history` data frame, signed under the `send` capability for bots that require signatures) |
| **fork** | — | — | ❌ not exposed (ACP advanced; no connector support / UX yet) |
| **hard delete** (purge row + history) | — | — | ❌ not separate (`close` covers stop-using; no destructive purge) |
| ACP `request_permission` | Bot owner, applicable delegate or RESPOND permission. [MCP approvals](../../server/src/api/approval.rs) require their designated approver. | approval card | ✅ |
| Bot chat output | Channel membership and message visibility | channel timeline | ✅ |
| Tool and approval traces | SEE checks by event class | live broadcast / trace read | ✅ |
| Mode, configuration, usage and available command updates | Telemetry in `acp_event_logs`. Check [event policy](ACP_EVENT_TAXONOMY.md) for visibility. | Activity timeline | See the control operations above for changes |
| `session/new·load·resume·list·close·fork·delete` (raw ACP) | **Connector** (host firewall / plumbing) | — | host-managed, not per-subject |

## Historical compatibility notes

The June 2026 scope model and its configuration limitations are kept for migration
history. Use the routing and configuration sections above for current behavior.

<details>
<summary>Earlier scope change, rollout constraints and v1 limitations</summary>

**Deferred (decided 2026-06-30, not built):**
- **`list` → SEE grant** — possible if "who can see this channel's sessions" needs per-subject
  control; today membership-gated (a benign read), which is usually enough.
- **`resume` / `fork` / hard `delete`** — need a real UX + endpoint (and connector support for
  fork) before adding a grant class; not built to avoid decorative permission rows.

## ⚠️ Breaking changes vs. prior behavior

This refactor changes behavior/data in ways that are **not** backwards-compatible with
the pre-2026-06-30 model. Ordered by impact:

1. **Session scope: workspace → channel (behavioral break).** Previously one ACP session
   per `(workspace, bot)` — keyed `cheers:workspace:{ws}:bot:{bot}` — was **shared by all
   channels** of that workspace. Now it's per `(channel, bot)` (`cheers:channel:{ch}:bot`).
   Consequences:
   - **Cross-channel shared context is gone.** A bot no longer carries one conversation across
     every channel in a workspace; each channel has its own context.
   - **Existing workspace sessions are orphaned, not migrated.** They simply go idle; the first
     message in each channel after deploy creates a *fresh* channel session (new agent context).
   - Anything that assumed "one session per workspace per bot" (dashboards, external tooling,
     manual queries) must switch to the channel grain.

2. **`set_mode` / `set_config_option` are now grantable + deny-default (model/contract change).**
   They were *excluded from the INITIATE matrix* (owner-only by construction, not in the
   vocabulary). Now they're in `initiate_events()`, **deny-by-default but grantable**
   (`OWNER_DEFAULT_INITIATE`). Runtime effect with **no** rule is unchanged (still owner-only),
   so existing deployments don't silently widen — but the **contract changed**: they now appear
   in the Grants UI, `GET /event-access.initiate_events` now lists them, and new session-scoped
   endpoints exist. Any doc/test asserting "excluded from the matrix" is now wrong
   (`ACP_EVENT_TAXONOMY.md` updated).

3. **Binding uniqueness changed again in 0146.** The primary-only index from 0033
   was removed along with the role column. Keep one binding per session and scope.
   Stop all older gateway processes before upgrading.

4. **Connector bridge protocol additions — requires connector rebuild.** New inbound frame
   `mode_set` (session-targeted `session/set_mode`, value-clamped by `allowed_modes`) and a
   `configOptions` field on `config_update.settings`. An **un-rebuilt old connector** will
   `serde`-fold `mode_set` into its `Unknown` variant and **silently ignore it** — so delegated
   *mode* changes are no-ops until the host connector is rebuilt (`cargo build --release` +
   `launchctl kickstart -k`). Config-option changes ride the pre-existing `config_option_set`
   frame and work without a rebuild.

5. **Message API (additive, non-breaking).** `SendMessageRequest`/`CreateMessageParams` gained
   an optional `session_id` (default = the channel's primary session). `GET /permissions` gained
   `config_options`. These are additive — old clients keep working.

## Known v1 limitation

A delegated session override is persisted (`agent_sessions.metadata.session_config`) and pushed
to the **live** session, but the connector re-applies the **bot default** on a fresh `session/new`
(reconnect / agent restart). So a per-session override is durable only for the life of the live
session; on recreation it reverts to the owner default. Re-applying the stored override on resume
is a planned follow-up. (Authorization is unaffected — only the applied value can revert.)

</details>
