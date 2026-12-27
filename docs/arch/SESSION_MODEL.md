# Channel sessions and binding priority

A **session** is a resumable ACP context for one bot. It keeps its own provider key,
workspace and configuration in `agent_sessions`. A **binding** makes that context
available in a scope. A channel can have several bindings per bot, or none.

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
When adding values, update the migration, Rust and applicable Web enums, SQLx metadata and
round-trip tests together. The scope of a capability delegation is a separate vocabulary.

## Keying and resume

The first automatically provisioned session uses `cheers:channel:{channel_id}:bot:{bot_id}`.
Explicit creation uses `cheers:session:{session_id}`. Promotion preserves the key and
the provider history. Completing a turn leaves the binding in place.

## Routing

[Migration 0146](../../server/migrations/0146_session_routes.sql) removes the stored
binding role. The `agent_session_routes` view ranks open sessions with attached bindings
per bot and scope by ascending `priority`, binding `created_at`, then `binding_id`.
The first row has `is_primary=true`. REST and `channel.sessions.read` return this
order and a derived `role` for older clients. `state` reports activity. `status` retains
connector diagnostics. Unresolved permission or elicitation cards linked to a live
foreground placeholder project `requires_action` until resolution or turn completion.

- Automatic delivery uses the default even when it is busy. A previously unseen scope
  can lazily create a session. Removing its last route leaves the scope empty.
- A message with `session_id` targets that exact open, bound session. Bot mentions
  must match its owner. Recovery rechecks the saved destination before offering work.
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

`L0 connector ceiling (allowed_modes / allowed_config_options)` ▸ `bot default (owner, seeds new
sessions)` ▸ `session override (per-session)`.

- **Owner, bot-level** (`PUT /bots/:id/permissions/posture` · `/config-option`): owner-gated;
  applied by the connector on every `session/new`.
- **Delegated, session-level** (`POST /channels/:ch/bots/:bot/sessions/:sid/mode` ·
  `/config-option`): a channel member with an explicit INITIATE grant on `set_mode` /
  `set_config_option` may change *that session's* mode/config. Gated FAIL-CLOSED via
  `acp_policy`, with FATAL value pre-validation. `set_mode`/`set_config_option` are
  **owner-default but grantable** (`OWNER_DEFAULT_INITIATE`): the **bot owner / platform admin
  are allowed by default** (they own the bot-level default too), and **every other subject is
  deny-by-default**, widened only by an explicit allow rule. (The owner/admin short-circuit lives
  in the session-control endpoints — `ensure_bot_owner_or_admin` — so the in-channel control is
  visible/usable to the owner without self-granting.)
- **Mode value-clamp**: a session-targeted mode change travels the connector's dedicated
  `mode_set` frame (ACP `session/set_mode`), which validates the value against `allowed_modes`.
  It must NOT travel `config_option_set` (that checks only the config *id*, not the value).

## Session operations × permission (current state)

Which ACP/Cheers session operations are governed, and how. Principle: **action before
permission** — only operations that are actually exposed get a grant class; we don't add
decorative rows for unimplemented actions.

| Operation | Governed by | Endpoint | Status |
|---|---|---|---|
| **prompt** | `acp_policy` INITIATE `prompt` (matrix) | `POST …/messages` | ✅ |
| **cancel** | `acp_policy` INITIATE `cancel` (matrix) | `…/messages/:id/cancel` | ✅ |
| **set_mode** | INITIATE `set_mode` — owner-default, grantable; owner/admin bypass | `…/sessions/:id/mode` | ✅ |
| **set_config_option** | INITIATE `set_config_option` — owner-default, grantable; owner/admin bypass | `…/sessions/:id/config-option` | ✅ |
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
| `request_permission` | RESPOND (matrix) + owner/approvers | approval card | ✅ |
| agent→user `output/thought/tool_call/plan` | SEE (matrix) | live broadcast / trace read | ✅ |
| `current_mode/config_option/usage/available_commands _update` | SEE vocabulary (grantable); **enforcement = logged to `acp_event_log`/Activity**, not live per-subscriber filtered | Activity timeline | ⚠️ telemetry; control is `set_*` above |
| `session/new·load·resume·list·close·fork·delete` (raw ACP) | **Connector** (host firewall / plumbing) | — | host-managed, not per-subject |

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
