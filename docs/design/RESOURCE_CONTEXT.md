# Resource references in the Agent prompt

**Reviewed 2026-12-27.** [Context](../product/GLOSSARY.md#resources) is supplementary
prompt text for the Agent. It may include references selected through **Add to Context**.
The Agent manages history selection, its context window, compression and memory.
[D-026 through D-030](../arch/decisions/README.md#d-026) retain the existing message
and prompt path. Context has no independent service, store or lifecycle.

## Current reference path

| Step | Current behavior and source |
|---|---|
| Select | The [Web picker](../../frontend/src/features/chat/context/contextPick.ts) associates references with the draft. The [mobile rules](../../design-system/mobile/INTERACTIONS.md#mobile-rules) describe the target experience without requiring drag and drop. See [client coverage](../product/CAPABILITIES.md) for implementation status. |
| Submit | A [message request](../../server/src/api/messages.rs) can include `context_bundle`. The [normalizer](../../server/src/domain/context_bundle.rs) checks read verbs, stamps provenance and drops supplied item previews. A validated UI request can also carry `interaction` in the envelope. |
| Admit | The [message transaction](../../server/src/domain/messages.rs) retains the normalized bundle with the message. Each Bot receives a separate set of references filtered by channel access and deduplicated by verb and parameters. [Bot handoffs](../../server/src/domain/chains.rs) use the same path for target filtering. |
| Render | The [dispatcher](../../server/src/gateway/dispatcher.rs) carries the bundle in the task. The [Connector](../../packages/cheers-acp-connector-rs/src/bridge_runtime/prompt.rs) renders references as prompt text. The existing snapshot reader handles older messages. |
| Read | The receiving Bot requests the referenced data through the [resource layer](../../server/src/resource/mod.rs). The Gateway checks current permissions for that execution and target. A reference does not delegate the sender's access. |

## Resource identity and access

An Activity Stack and an Artifact are ordinary collaboration resources. Direct
channel navigation to Stacks does not change this. For example, the [locator
adapter](../../packages/cheers-mcp-server/src/locator.rs) maps `cheers:stack/<uuid>`
to `channel.stacks.get` and `cheers:artifact/<uuid>` to `channel.artifacts.read`.
The envelope can carry the read verb and parameters. A client need not invent a
new Context identifier or serialize every reference into the same URI form.

Use the [Cheers URI parser](../../packages/cheers-interactive-core/src/cheers_uri.rs)
for syntax. Check the [service-qualified descriptor parser](../../packages/cheers-interactive-core/src/global_uri.rs)
and [Gateway resolver](../../server/src/api/resources.rs) before assuming a kind can
be resolved through `resource.resolve`. Parsing alone establishes neither support
for a read operation nor access to another server. Check [execution policy](../arch/BOT_EXECUTION.md)
and the [MCP scope contract](../arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md) when changing a tool.

## Design history

The July proposal below preserves examples, the rollout sequence and earlier
alternatives. Its preview examples, permission assumptions and phase labels are
historical. Use the linked producers above for the accepted request shape and
current behavior.

<details>
<summary>July 2026 proposal, resource examples and rollout notes</summary>

## The one-sentence pitch

Any participant — a **human** in the composer or a **bot** handing off a subtask
— can attach **Cheers's own resources** (a plan, a board, a file, a message or
thread, a run of decisions) as structured context to an agent invocation. It is
the Cheers-native equivalent of Cursor's `@file` or a browser agent picking up
the page — except the pickable things are **collaboration resources**, which only
a platform that *owns* them can offer. Bridges can't: they have no resource layer.

## Why one primitive, not two features

"Bot-to-bot handoff" and "human attaches context" are the same act — *select
Cheers resources, deliver them as context to an agent*. Two axes describe every
case: **who** produces the context (human / bot) and **how** it's picked
(manual / automatic). Build the shared foundation once; every cell is a thin
shell on top.

|              | **Manual pick** (explicit selection) | **Automatic pick** (system infers) |
|--------------|--------------------------------------|------------------------------------|
| **Human**    | composer "add context" picker → plan / board / file / message / thread | *suggested context*: the reply target, a named file, the channel's active plan — surfaced as one-click chips |
| **Bot**      | a bot attaches a `context` bundle to a message it posts (`post_message`) — the *pageagent* case: pick some resources, hand them to another agent | **handoff**: on dispatch the gateway auto-assembles the initiator's plan + touched files + recent decisions |

The interactive human picker (F1, manual) and the bot handoff (F2, auto) were the
two v1 producers; **bot manual pick (F4)** fills the remaining bot cell, and
suggested context (F3) the remaining human cell — all on the same foundation.

## Two pick modes

The pick *mode* is orthogonal to producer and worth designing explicitly, because
it sets one hard rule.

### Manual pick — explicit, committed

The participant selects resources deliberately (a human clicks them in the
composer; a bot names them). Selection = intent; the refs go on the message as-is.

### Automatic pick — inferred, suggested

The system proposes relevant resources from context signals:

- **Human, suggested:** the message replies to something (→ attach that
  message/thread), names a file (→ attach `board.json`), or lands in a channel
  with an active plan (→ offer the plan). Like an editor auto-including the open
  file — but the human sees the chips and can drop any before sending.
- **Bot, handoff:** deterministic assembly from the initiator's turn state
  (plan + files touched + resolved decisions). No human is in the loop, so it
  can't "suggest" — it assembles, and the result is **rendered visibly** (a
  handoff card) and **audited**, so it's never silent.

### The hard rule: auto-pick is never silent

Automatically-picked context is **always visible and removable** before it acts
(human: chips you can delete pre-send; bot: a handoff card + an audit row). We
never smuggle context an agent then acts on without it being inspectable — same
honesty/governance spine as dispatch's audit and Fleet's consumer-scoped reads.
The only thing auto-pick removes is *friction*, never *visibility*.

## The foundation (build once)

### 1. The context bundle

An ordered list of **resource references**, each resolvable through the resource
protocol Cheers already speaks (`server/src/resource/mod.rs`). A ref is a
`(verb, params)` pair plus a human label. *(The `preview` fields in the example below
are historical — **P3 removed inline previews**; bundles now carry references only, see
§4. `preview` is retained solely to render old persisted messages.)*

```jsonc
"context_bundle": {
  "origin": "human" | "handoff",
  "from":   { "type": "user"|"bot", "id": "…", "trigger_msg_id": "…"? },
  "items": [
    { "verb": "channel.plan.read",  "params": {"channel_id":"…","session_id":"…"},
      "label": "Plan — 3/7 done", "preview": { /* small snapshot */ } },
    { "verb": "channel.files.read", "params": {"file_id":"…"},
      "label": "board.json",       "preview": null /* pull on demand */ },
    { "verb": "channel.messages.by-seq", "params": {"channel_id":"…","seq":42},
      "label": "decision: use RS256", "preview": {"text":"…"} },
    { "verb": "channel.activity.read", "params": {"channel_id":"…","since":"…"},
      "label": "recent decisions",  "preview": [ /* few rows */ ] }
  ]
}
```

Every `verb` above already exists in the resource registry
(`channel.plan.read`, `channel.files.read`, `channel.messages.by-seq`,
`channel.activity.read`, `channel.context`, `channel.sessions.read`, …). The
bundle is *just references to them* — no new read logic.

**Reference-only.** Every resource ships as a ref; the agent pulls full content
**on demand** via the same verb. This keeps the task frame small (the ACP frame has a
~16 MiB ceiling) and means the context can be richer than what fits inline. *(Early
versions allowed a small inline `preview` as a hint — **P3 removed inline content
entirely**; see §4 and the note under the example above.)*

### 2. Delivery

- **Persisted** on the message: a new `context_bundle` JSONB column on `messages`
  (or a side table `message_context` keyed by msg_id). Survives history reload;
  renders as context chips.
- **Threaded into the task frame**: a new `context_bundle` field on the bridge
  `Task` frame (`cheers_bridge_protocol`), alongside `trigger_message` /
  `attachments` / `pinned` (`dispatcher.rs::build_task_frame`). The connector
  hands it to the agent as structured context.

### 3. Resolution & governance (the important part)

The receiving agent resolves each ref **as itself** — a `Principal::bot(B)` —
through the existing resource dispatch. So:

- **The consumer's permissions govern the pull**, not the producer's. Bot B can
  only read a referenced resource if B is authorized for it
  (channel membership + `PLATFORM_RESOURCE_PERMISSION` for restricted ops). A
  ref B may not read simply denies on pull — the bundle can *point at* more than
  B may see without leaking it.
- This is the same governance spine as Fleet and dispatch: resources flow, but
  every read passes the matrix. A human picking up a restricted file for a bot
  that lacks access doesn't smuggle it in — B still gets denied.

Previews were the one early exception (they inlined a snapshot the producer could
see). **P3 removed them entirely: a bundle now carries references only — no inline
content of any kind.** The last user of the snapshot mechanism was the remote-workspace
pick, now a `workspace.read` reference (see below). `sanitize_human_bundle` drops any
client-supplied `preview`; the connector's snapshot renderer survives solely to read back
old persisted messages. (Historical v1 rule, kept for context: previews were only
generated for refs the *producer* could read, and kept small.)

### 4. Remote workspace files as consumer-governed references (P3, shipped)

The last resource that couldn't be a consumer-resolvable ref was a bot's **remote
workspace file** — it lives on one bot's private machine, not as a shared resource, so
it used to ride as an inline snapshot. P3 closes that gap: a remote-workspace pick is a
pure `workspace.read` reference the receiving bot resolves live under its own permission,
bringing workspace files onto the same governance spine as every other verb.

- **Pull path.** The consuming bot resolves the ref via the `read_workspace` MCP tool →
  resource `workspace.read` `{channel_id, bot_id, path, session_id?}`. The gateway
  routes the bot's HTTP MCP read through `resource_effects::broker_workspace_read`,
  which needs `AppState` for the workspace RPC beyond the database and locator used
  by `resource::dispatch`, and brokers a live read via the identity-free `workspace_call`.
- **Three authorization layers, all enforced at pull time** (`authorize_bot_workspace_read`):
  1. **channel membership** — reader *and* owner must be members of the channel the ref
     was shared in;
  2. **`workspace_read` grant** — the reader must hold it on the owner bot;
  3. **connector `allowed_roots`** — the owner's connector is the final filesystem boundary.
- **Offline owner → the read 400s** (a live read, not a stale snapshot). The agent sees
  the resolve error and can ask the owner directly via `post_message` — the ref's params
  name the owner, and the connector prompt spells this fallback out.

**Permission posture (decided 2026-07, option B — "membership gate"):** the `workspace_read`
grant defaults to **member-allow** with a **deny hook** (an owner can deny a specific reader
bot via a `(subject_kind='bot', event_class='workspace_read')` rule). An **owner-facing
management path** to author those rules is **deliberately deferred** — the `/event-access`
endpoint rejects bot subjects today, exactly as it does for the `dispatch` capability, and
both would be built together as one governance-UI follow-up. Until then the practical
boundary is *channel membership + the connector's `allowed_roots`*, which is safe-by-default
within the channel trust boundary. Dropping the grant layer was rejected (it would undo P3's
consumer-governed intent); tightening the default to deny is gated on that management path
existing.

## Producer A — human, manual pick

The pickable resources are **exactly what the Viewboard and Workbench already
show** — a human attaches the same things they're looking at. Categories map to
resource verbs:

- **Plan** (Viewboard) → `channel.plan.read`
- **Recent decisions / Activity** (Viewboard) → `channel.activity.read`
- **Sessions / Cost / Audit** (Viewboard) → `channel.sessions.read` / `channel.usage.read` / approval audit
- **File / board** (Workbench) → `channel.files*` (board.json, any workbench/channel file)
- **File passage** (Workbench) → `fs.read` with `start_line`/`end_line`: select text in
  the file viewer and attach *just that range* as a scoped ref (the agent pulls only
  those lines on demand), instead of the whole file.
- **Remote workspace file** (a bot's live private machine, browsed via `/workspace/file`)
  → a consumer-governed **reference** `workspace.read` with `{bot_id, path, session_id?}`
  (**P3**, see below). No content is captured at pick time; the receiving bot resolves the
  live file on demand with the `read_workspace` MCP tool, brokered under **its own**
  `workspace_read` permission. *(Superseded the old inline-`workspace.file`-snapshot pick;
  the connector keeps a snapshot renderer only for reading back old persisted messages.)*
- **Message / thread** → `channel.messages.by-seq` (pick a message; a thread = its range)

**Two entry points** (both feed the same context bundle):

1. **Composer "add context"** — an `@`-style picker (mirrors the mention popup)
   to browse and attach resources before sending.
2. **In-panel "attach"** — a "pick up → send to agent" affordance *inside* the
   Viewboard tabs and Workbench files. This is the pageagent/Cursor pattern:
   attach *what you're viewing* without leaving it. Often the more natural entry
   ("I'm looking at the plan — attach it").

Selected items become context chips on the composer; on send they persist to the
message and thread into any triggered bot's task frame. Rendered as a chips row
under the message ("📎 Plan · board.json · decision #42").

## Producer B — bot, automatic pick (handoff)

On a bot@bot dispatch that passes the [dispatch gate](BOT_DISPATCH.md), the
gateway auto-assembles a bundle for the target from the initiator's turn, reusing
the readers:

- `summary`: the initiator's reply text (the natural handoff message — already in
  `trigger_message`).
- **Plan**: `channel.plan.read` for the initiator's session.
- **Files touched**: refs to files the initiator wrote this turn (from its
  `tool_call` traces / `workspace_signal` paths).
- **Recent decisions**: `channel.activity.read` since the turn started
  (resolved approvals + notable tool calls — real events, not LLM self-report).

This is what turns "B sees only chat history and guesses" into "B receives the
shared working state." Pure open-questions the agent alone knows are a later
agent-emitted enhancement; the resource bundle already removes most of the guess.

## Producer C — human, automatic pick (suggested context)

On the same foundation: as a human composes an `@bot` message, the composer
*suggests* context chips from signals it already has — each a one-click add
(and, per the hard rule, visible + droppable, **never auto-committed**). Lowers
the friction of manual pick without changing the delivery/resolution path — a
promoted suggestion becomes an ordinary F1 pick.

- **Shipped signal — the reply target.** When the draft is a reply, the replied-to
  message is offered as a dashed "ghost" chip (`channel.messages.by-seq` on its
  seq). Click `+` to promote it to a pick; click `×` to dismiss (session-local, so
  it doesn't nag). Wiring: `contextPick.ts::useContextSuggestions` +
  `ContextPickBar` ghost chips + `ChannelView` passes its `replyTo`.
- **Follow-on signals** (same mechanism, plug into `useContextSuggestions`): a
  filename in the draft matched against channel files; the channel's active plan.

## Producer D — bot, manual pick (`post_message` context)

The symmetric mirror of Producer A: a bot **explicitly** attaches a bundle to a
message it posts, instead of the gateway inferring one. This is the *pageagent*
case — an agent/client picks up some Cheers resources and hands them to another
agent so the receiver reads the same state instead of guessing.

- **Surface**: the `post_message` MCP tool gains an optional `context` array; each
  item is a resource ref `{ verb, params?, label?, kind? }`. The tool wraps it as
  `{ items: [...] }` and rides the existing `channel.messages.create` params — the
  connector forwards params verbatim, so **no connector/protocol change**.
- **Untrusted input → validated on the gateway** (`domain::context_bundle::sanitize_bot_bundle`,
  applied in `resource::messages::handle_create`): only READ verbs survive, the item
  count is capped, and `origin` is **stamped `"bot"`** (a bot cannot spoof `"handoff"`
  / `"human"` provenance). Nothing survives → the column stays NULL.
- **Delivery**: persisted on `messages.context_bundle` → renders as chips (F0/F1
  renderer, no FE change) and, when the message @mentions another bot, the picked
  items are **merged ahead of** the F2 handoff's plan+decisions
  (`chains.rs::enqueue_children`), so the target's task frame carries both.
- **Governance unchanged**: reads stay consumer-governed — the receiving bot
  resolves each ref as itself, so a bundle can only *point at* things it may read.

## Phasing

| Phase | Scope | Verifiable outcome |
|---|---|---|
| **F0 — foundation** | bundle schema; `context_bundle` on message (persist) + on the Task frame; agent resolves refs via existing verbs; consumer-governed reads | a hand-crafted bundle on a message reaches a bot's task frame; bot pulls a ref it may read, is denied one it may not |
| **F1 — human, manual pick** | composer "add context" picker for plan/file/message/activity; context chips on messages | a human attaches a plan + a file to an `@bot` message; the bot receives and reads them |
| **F2 — bot, automatic pick (handoff)** | gateway auto-assembles the bundle during transactional child admission (reuses F0). **Gateway done**: `chains.rs::enqueue_children` persists the initiator's plan + recent-decisions refs for each target's task frame. Follow-ups: files-touched refs, and a human-facing handoff card on the placeholder message | A hands to B; B's task frame carries A's plan + recent decisions |
| **F3 — human, automatic pick (suggested)** | composer suggests ghost chips from draft signals; reply-target signal shipped (filename / active-plan signals plug into the same hook) | replying to a message offers a one-click "Message #N" chip; `+` promotes, `×` dismisses |
| **F4 — bot, manual pick** | `post_message` gains a `context` array; gateway validates (read verbs only), caps, stamps `origin="bot"`, persists; bot@bot merges picks ahead of the handoff | a bot posts `@other` with `context=[plan]`; the message shows a chip and the target's task frame carries the picked plan + the auto handoff |

Recommended order: **F0 → F1 → F2 → (F3 / F4)**. F1 first among producers —
visible, demo-able, legible as "Cheers's `@context` for collaboration resources";
F2 reuses the foundation with no UI; F4 mirrors F1 for the agent side (attach on
`post_message`); F3 layers suggestion onto F1's picker.

## Out of scope (for now)

- Agent-emitted "open questions" (a structured block the initiator writes) — a
  later F3 enhancement composing with this bundle.
- Subsuming today's file attachments into the bundle — they coexist in v1; a file
  is just one resource kind, so a later unification is natural but not required.
- Cross-channel / cross-workspace refs — v1 is channel-scoped (matches how the
  resource verbs are scoped and authorized today).

## Relationship to the existing workbench "pin"

Cheers already has a **pin** (`PinToggle` in the workbench file tree →
`.workbench.json` `pinned[]` → `dispatcher::load_pinned_context`): a file whose
full content is inlined into the `pinned` slot of **every** task frame in the
channel. The ACP connector sends the full pinned set on the first prompt of a
session and when its content changes, including an explicit clear when all pins
are removed. The connector records the applied digest with the ACP session ID
after a successful prompt, so `session/load` and connector restarts preserve
this decision. This remains "the semantic layer, a controlled push, not
auto-memory."

They do **not** conflict — different scope, different delivery slot — and pin in
fact *validates* this direction (same "controlled push" philosophy). Context
bundle is the **per-message, multi-kind, ref-based generalization** of what pin
does at channel scope:

| | **Pin** (exists) | **Context bundle** (new) |
|---|---|---|
| Scope | channel-standing, always on | one message / one invocation |
| Applies to | every bot, every request | one `@bot` message / one handoff |
| Content | one file's full text, inlined | refs (plan/file/msg/activity) + pull, consumer-governed |
| Slot | `pinned: Vec<String>` | `context_bundle` (new) |

Three rules keep them clean (not a v1 merge):

1. **No name collision.** The picker is "add context" (this message), never
   "pin" (standing channel context). Pinned files show in the picker as
   *already pinned*, so a user doesn't redundantly attach them.
2. **No double delivery.** A file that is both pinned and attached would reach the
   agent twice (inlined in `pinned` + via the bundle). The human picker disables
   already-pinned files; the F2 handoff auto-assembler **excludes pinned paths**.
3. **Future unification, not now.** Pin is conceptually a *channel-scoped standing
   bundle (files only, inlined)*. It could later be reframed as a standing
   `context_bundle` at channel scope to share one delivery path — a refactor,
   explicitly out of v1. v1 keeps the two slots and de-dups.

## Resolved decisions (2026-07)

1. **Storage** → a `context_bundle` **JSONB column on `messages`** (not a side
   table). Simplest, one migration, read/write with the message row; revisit only
   if bundles grow large or need per-item query.
2. **Restricted-resource previews** → **no preview, bare ref only** — and as of **P3,
   *no* previews at all**: bundles carry references only, every read (including remote
   workspace files, now `workspace.read`) resolves via an authorized consumer *pull*.
   Nothing sensitive — and in fact no content — rides in the frame. (The `preview` field
   and the connector snapshot renderer remain only to read back old persisted messages.)
3. **F1 resource kinds** → **plan + file/board + message/thread** (the minimum
   useful set). `activity` and `session` follow (activity is anyway the workhorse
   of the F2 handoff auto-bundle).

</details>
