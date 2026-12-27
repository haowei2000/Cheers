# Model-authored interactive resources

File names select views. `read_ui_contract.view_suffixes` exposes the shared table in
`shared/view-suffixes.json`: use `.canvas.yaml`, `.chart.json`, `.table.yaml`,
`.kanban.json`, `.codemap.yaml`, or `.a2ui.json` (JSON/YAML variants are supported).
Generic JSON/YAML opens as source. Keep view settings in the file; Workbench bindings
and the view picker are retired. Existing files are not renamed automatically; the
Artifacts library offers rename suggestions. Extensions declare `match.suffix`, such
as `.gantt.yaml`; built-in suffixes are reserved and duplicate extension claims are disabled.
Create with `artifact_create`, edit with `artifact_update`/`artifact_patch`, and share
`artifact.uri`. `artifact_put` is planned for F4 and is not available yet.


> Implemented for the React Web/Tauri Workbench. [中文](INTERACTIVE_RESOURCES.zh-CN.md)

An interactive UI is an ordinary channel file, opened using an ordinary resource
locator. Workbench renders it through `builtin:a2ui`; it has no separate storage,
loader, or navigation surface. Existing file access and revision checks apply.

## Author a resource

1. Call `read_ui_contract` on the injected Cheers MCP server. It returns the
   supported version, catalog, guide and example without requiring a Cheers
   checkout. `example` prepares a draft; `request_example` sends a structured
   request and, for authenticated Bots, already names that Bot as its target.
   Human discovery uses an example UUID; replace it with the intended Bot id.
   MCP `resources/read` also serves `cheers://help/interactive-ui`,
   `/catalog`, and `/example`. The canonical local catalog is
   `design-system/a2ui-catalog-v2.json` (legacy v1 documents using
   `design-system/a2ui-catalog.json` remain readable).
2. Use `artifact_create`, or `artifact_update`/`artifact_patch` for existing
   artifacts, to persist a document such as `forms/report.a2ui.json`.
3. Return the resulting `artifact.uri` (`cheers:artifact/<id>`) in the reply. Call
   `set_resource_cards` with the current reply's `msg_id` and existing v1
   `resource_ref` cards before finishing: partial replies stage `pending_cards`,
   and stream completion promotes them atomically into `cards`. Opening that card reaches Workbench and
   shows a minimal inline preview for Desk files. Small forms can be used directly
   in the reply; Expand reveals more controls and the header opens Workbench.
   Workbench automatically selects the matching renderer. Preview and Raw share one file
   session; the UI controls keep local form drafts rather than changing the file.

The persisted wrapper is a Cheers convention:

```json
{
  "a2ui": "1.0",
  "messages": [
    {
      "version": "1.0",
      "createSurface": {
        "surfaceId": "summary",
        "catalogId": "urn:cheers:a2ui:catalog:v2",
        "components": [
          { "id": "root", "component": "Text", "text": "Report is ready." }
        ]
      }
    }
  ]
}
```

Each message follows the pinned A2UI 1.0 envelope (`v0.9.1` / `urn:cheers:a2ui:catalog:v1`
persisted documents remain supported for backward compatibility). This is a bounded custom catalog,
not support for the entire Basic Catalog or all A2UI features. It accepts
`createSurface` (with optional inline `components` and `dataModel`), `updateComponents`,
`updateDataModel`, and `deleteSurface` in order, with at most eight active surfaces. Every active surface needs `root`.
Component updates may reference later definitions within the transcript; final
missing children or cycles are rejected. Only this catalog id is supported.

## Components and actions

`Column` / `Row` hold explicit child ids. `Text` renders escaped plain text.
`TextField` and `CheckBox` have persistent labels and write to absolute JSON
Pointer paths in local draft data. `TextField` supports optional `placeholder`
and declarative `@checks` (`required`, `minLength`, `maxLength`, `pattern`).
Components accept optional `@accessibility` (`label`, `description`).
`Button` uses a descriptive adjacent label
with registered Cheers Open/Request controls. Strings can be literal or
`{"@path":"/report/topic"}` bindings. Relative paths, collection templates,
function calls, bidirectional RPC messages, custom scripts, arbitrary styles, media URLs, and custom themes
are not in this catalog. Unknown properties fail validation.

Buttons support four explicit event names:

- `cheers.open`: context `{ "uri": "cheers:desk/reports/source.md" }`, or a URI
  data binding. Opens an existing locator through the host navigation boundary.
- `cheers.compose`: context with `actionId` and a `payload` object whose values
  are JSON scalars or data bindings. Prepares `[Action <id>] …` in the existing
  chat composer. The viewer reviews and sends it; clicking does not start an
  agent turn, send a message, or execute a desktop command.

- `cheers.request`: context `{ "actionId": "report.prepare", "botId": "<stable
  bot UUID>", "payload": { "topic": { "@path": "/report/topic" } } }`.
  Sends an explicit user request through the existing human message endpoint,
  then the existing Bot task/ACP `session/prompt` pipeline. The host adds
  `sourceUri`, `sourceVersion`, surface/component ids and a UUID `invocationId`.
  The gateway reauthorizes channel write and the declared Bot, verifies the source
  revision, declared action/target and exact payload keys/literals. Bot replies
  update the same file with `if_version`; existing resource signals reload it.
- `cheers.openNative`: context `{ "uri": "cheers:ws/<bot UUID>/src/file.rs",
  "opener": "zed" }`. Cheers for Mac uses the existing registered-root and
  installed-editor checks (`finder`, `vscode`, `zed`). Authorized local workspace
  files open as originals; Desk/remote files open as downloaded copies. The result
  distinguishes both. External edits to a copy do not write back. Web disables
  this action and retains the resource preview.

Forms from HTML/React artifacts and extension views now normalize through the
same Workbench interaction dispatcher. The file panel and Collection host no
longer maintain separate form-to-draft implementations. Renderer inputs are
untrusted; the dispatcher validates locator/action/payload limits independently.

Input drafts belong to the current view. A source document update or switching
away/remounting resets them to the new source data. There is no implicit form
writeback or claim of cross-device draft synchronization. Unsupported or malformed
documents retain Raw access; explicitly selecting this renderer explains the
error. Missing host capabilities disable controls and preserve readable content.

## Preview and boundaries

Run `pnpm dev` in `frontend/` and open `/dev/a2ui.html` on its reported URL. The
fixture shows source editing, bound text/checkbox inputs, prepared drafts, URI
navigation feedback, and invalid-input errors. It does not connect to a gateway.

## Inline presentation

Desk cards in replies use the same A2UI renderer and interaction dispatcher as
Workbench. Text/code files show an escaped source preview; HTML/React scripts are
not executed inline. Workspace, attachment and projection locators retain their
existing open entry, without pretending to have a Desk preview adapter.

The optional Cheers storage-wrapper metadata selects a subtree:

```json
"views": {
  "minimal": { "surfaceId": "report", "root": "summary" },
  "medium": { "surfaceId": "report", "root": "root" }
}
```

These are Cheers presentation hints, not A2UI protocol messages. Both parsers
verify that each view references a component in an active surface. Minimal views
allow one surface, 16 component visits, three inputs and two actions. Small files
without view metadata use the full root; larger forms ask for inline expansion
instead of silently omitting input fields. Expanded content scrolls within the
reply; Workbench remains the complete/source-editing view. Form drafts survive
expand/collapse on the same surface, and reset on a new source revision.

The channel shares one authenticated FsClient and server-snapshot store across
reply cards and Workbench. Concurrent reads coalesce; resource signals refresh
visible previews, and completed editor saves publish into that same snapshot.
Unsaved Raw buffers and local form drafts are separate view state. Offscreen
history cards defer loading. Loading, source/permission errors, retry, refresh and
observed revision remain visible. A preview never bypasses server authorization.

## Bot connection and request contract

The ACP connector's standing output contract and per-turn guidance point agents
at `read_ui_contract`, include the current reply id, and explain staged cards.
The ACP agent must advertise HTTP MCP support; its channel-scoped Cheers MCP
server uses the existing authorized tools. No new ACP RPC or transport is added.
Structured events ride `context_bundle.interaction`, which the connector renders
inside an XML-escaped, untrusted `<interaction>` block. Input grants no authority.

The gateway validates typed A2UI JSON/YAML on writes, patches, edits, appends and
renames, and revalidates the persisted source at submission. Request acceptance
is a durable ordinary human-message receipt. A repeated invocation id with the
same request replays that receipt within the existing 24-hour idempotency retention,
without another message/dispatch, including
when the file subsequently changes or the Bot goes offline. Current caller write
permission is still required. Different input with the same id is rejected.
The UI retains retry ids for the same form/source revision while mounted, disables
controls while submitting, and reports errors without claiming work completed.
After remount/reload a new explicit submission gets a new id; this is not a
persistent offline queue or an exactly-once external-device execution guarantee.

The implemented loop is **MCP discovery → Desk write → current reply card →
Workbench A2UI → typed user request → existing ACP prompt → versioned Desk update**.
Native handoff uses the same dispatcher and existing Mac executor. See
[resource identity](#resource-identity) for supported service-qualified links.
The early examples of remote jobs, live A2UI streaming and additional renderers
have their own implementation requirements.
Channel-relative `cheers:desk/…` is still scoped to the current channel. Message
cards expose bounded Desk previews and navigate to the complete Workbench view.

Reference: [A2UI 1.0](https://a2ui.org/).

## TSX request approval

A sandbox bridge request proposes an action; it does not send a message. Cheers
shows the action, target Bot and input outside the iframe. Only a trusted click
on the host Request control sends it. Cancel discards the proposal. Source changes
invalidate approval. Failures remain visible and retry retains the invocation id;
success confirms acceptance, not task completion. Standard form submissions and
compose actions prepare a draft through the shared dispatcher.

The iframe permits scripts and form events without same-origin access. Its CSP
continues to deny outbound form submissions and network access. The runtime is an
installed local pnpm dependency with React peer dependencies, shared by development
and Docker builds.

<a name="resource-identity"></a>

## Global resource identity and private drafts

[Supported types](../../packages/cheers-interactive-core/src/global_uri.rs) · [Gateway resolver and access checks](../../server/src/api/resources.rs) · [References in prompts](../design/RESOURCE_CONTEXT.md)

`desk_write` and `desk_read` return the canonical `uri`. Prefer that exact value
when attaching cards or sharing across channels:
`cheers:resource/<service UUID>/desk/<resource UUID>`. Installation identity is
stored in the gateway database; preserve it on restore, and regenerate it when
creating an independent installation from a database clone. A URI is an identity,
not a credential. Resolution always checks the target channel's permissions.
Foreign installations are identified but require switching servers; federation
and automatic server discovery are not implemented.

`?v=N` selects a retained Desk revision. Workbench opens it read-only. Revisions
start when the migration is applied: existing files contribute their current
version, not earlier historical contents. A deleted file's retained revisions
remain readable only while the original channel exists and permits access.
Path aliases (`cheers:desk/...`) remain relative to their original channel.
Global descriptors also support `inbox`, `msg`, `plan`, `sessions`, `cost`, and
`activity`; the last four use the channel UUID as their resource ID. REST
`POST /api/v1/resources/resolve` and the MCP locator resolver share one resolver.
The channel-bound agent bridge rejects targets outside its bound channel.

A2UI input bindings and TSX private view state are synchronized by user, resource,
view and schema. They do not modify the resource file. The draft API uses
`if_revision` compare-and-swap; concurrent edits and source changes require an
explicit choice. Offline edits remain on the device and never execute on reconnect.
TSX standard fields need an `id`, `name`, or `data-cheers-state-key`. Password,
file and hidden inputs are excluded; `data-cheers-persist="false"` opts out.
For other state use `await CheersBridge.getState()`, `setState(jsonObject)` and
`subscribeState(listener)`. Store JSON up to 60 KB; do not persist secrets.
React Web and Tauri share this renderer and state API. Native SwiftUI/Compose
renderers do not yet implement these draft/terminal surfaces.

## Remote device actions and terminal

The workspace browser's terminal action starts a real PTY on the Bot's active
connector device. Empty command starts an interactive shell; a command starts a
shell command in the selected registered directory. Owners or administrators
need recent authentication to start, type, resize or cancel. The connector must
explicitly enable `[accounts.<id>.policy.workspace] remote_terminal = true` or
`remote_open = true`; both default to false and are editable in desktop settings.
Only registered roots can be selected. A terminal runs with the device account's
OS permissions; the root constrains its starting directory, not subsequent shell
commands. Commands are not filesystem-sandboxed.

A2UI `cheers.execute` and TSX `CheersBridge.execute(actionId, payload)` use the
same dispatcher. Declare `name: "cheers.execute"`, the stable Bot ID, and
`payload: {action:"terminal.start",path:"",command:null}` in the source action.
The payload allows only `action`, `path`, `root`, `command`, `opener`; `null`
declares variable input. `file.open` supports registered `finder`, `vscode`, and
`zed` openers. The host displays the actual device, directory and command before
submission. TSX initialization/effects can only propose an action; a trusted
host click is required. The gateway rechecks source version, exact declaration,
component identity, current user, active host and invocation ID.

Execution uses the existing authenticated workspace RPC over the connector data
bridge. It is not a new ACP terminal method or a second task transport. Receipts
are user-owned and durable, and recent executions can be reopened from the
terminal entry. Closing the view does not cancel the terminal. Input is serialized;
uncertain delivery is not replayed. The gateway monitors completion and retains
up to 256 KB of host output. There are at most eight running terminals per host;
sessions expire after 15 minutes. Connector/gateway loss can produce `unknown`;
that status never means safe to rerun. There is no automatic execution recovery
or exactly-once guarantee for external side effects.
