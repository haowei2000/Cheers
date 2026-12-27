# Cheers mobile interaction contract

English · [中文](INTERACTIONS.zh-CN.md)

**Approved mobile behavior · 2026-12-27.** The Chinese edition records the reviewed intent. M01–M12 describe the inspected iOS baseline. The [shared rules](#mobile-rules) take priority where behavior differs. M01–M16 are in scope. M17 is deferred. Record device results by build using the [acceptance plan](../../docs/testing/README.md#evidence). Web and PWA have their own navigation. See the [capability matrix](../../docs/product/CAPABILITIES.md), [design language](../DESIGN_LANGUAGE.zh-CN.md) and [item contract](../item-contract.json). Only offer working actions.

The UI Pyramid uses five reusable layers plus Pages and Application. Its numbers are independent of the [architecture index](../../docs/arch/README.md#layers). Mobile components share names, responsibilities, property meanings and interaction semantics. Parents set theme, size and density. Check gallery states and accessibility before composing a page.

## State ownership

| Scope | State and responsibility |
|---|---|
| Application, L7 | Server, signed-in identity, active destination and pending external target. Route login, notifications and foreground recovery. |
| Pages, L6 | Workspace scope, conversation list, search term, visible chat route and last visit. Bind permissions and business models. |
| Channel model | Isolate messages, reply target, discussion topic, attachments, context, agent session and sends by channel. Reconcile receipts and realtime events. |
| Templates, L5 | Arrange header, content and composer slots around the keyboard, safe areas and text scaling. |
| Patterns, L4 | Present menus, confirmations, editors and panels. Emit intents for the owning page to execute. |
| Components and foundations, L1–L3 | Manage local input, focus and press feedback. Inherit theme and density. Expose accessible actions and critical status. |

Workspace scope filters the list. The chat route identifies the visible conversation. The last visit can survive a return to the list. An agent session is an optional message destination independent of the login session.

## Observed iOS baseline

| ID | Event | Observable outcome |
|---|---|---|
| <a name="m01"></a>M01 | Launch without an external target | Show login without a session. Signed-in users start at the Chats list. Restoring the last visit does not push a detail route. |
| <a name="m02"></a>M02 | Select a destination | Chats, Activity, Fleet, Friends and Settings own individual stacks. Activity counts pending invites plus approvals. Only Chats presents the workspace selector. |
| <a name="m03"></a>M03 | Filter or search | All, Personal including DMs, or a team by workspace ID. Mix channels and DMs by recent activity. Search display names and previews. Dismissing search clears the query. |
| <a name="m04"></a>M04 | Create a workspace or conversation | Select a successfully created workspace. Channel creation uses the selected workspace, then Personal, then the first team. Insert a created channel or DM, dismiss creation and open chat. Keep the form on failure. |
| <a name="m05"></a>M05 | Open from list, Friends, Fleet or notification | Resolve the channel, select Chats, replace its path with a single detail and hide main navigation. Keep scope intact. iOS currently clears local unread on entry. Apply the [read-position tests](../../docs/testing/README.md#compatibility) for acceptance. |
| <a name="m06"></a>M06 | Swipe the chat title | Cycle within workspace scope independently of temporary list search. Do nothing for one result or an out-of-scope channel. Back after A → B returns directly to the list. |
| <a name="m07"></a>M07 | Act on a row | Toggle mute. Clear unread after a successful manual read request. Confirm leaving a non-DM. Cancel retains the row. Success removes it and clears a matching route. |
| <a name="m08"></a>M08 | Open chat tools | Header search and options cover members, Artifacts, ViewBoard, remote workspace, task claims and channel settings outside DMs. Composer options cover upload, Artifacts, context, session and model settings. Dismiss to the same conversation. See the [channel entry and reference checks](#channel-tools). |
| <a name="m09"></a>M09 | Submit | Block blank and concurrent sends. Dismiss the keyboard and capture the submission. Explicit replies take priority over a discussion root. A new topic excludes the old root. Include the selected session and relevant attachments, mentions and context. Verify the destination with [D-043.1–5](../../docs/testing/README.md#session-reply). |
| <a name="m10"></a>M10 | Receive a result | Clear text only if it still matches the submitted text. Preserve subsequent additions. Keep input and show an error on failure. When external AI sharing requires consent, wait for the existing panel to close. Cancel skips resending. Grant successfully before retrying. |
| <a name="m11"></a>M11 | Receive an approval notification | Attempt to open the channel before loading approval by channel and request IDs. Check pending items then recent messages. Show a dismissible explanation for an unavailable request. This approval is independent of M10 consent. |
| <a name="m12"></a>M12 | Resume or reconnect | Refresh session and lists. On foreground refresh, exit a missing channel after a successful list response. A failed request alone cannot establish loss of access. Reload previews and unread counts on reconnect. |

<a name="mobile-rules"></a>

## Shared mobile rules

| Boundary | Required outcome |
|---|---|
| [D-041](../../docs/arch/decisions/README.md#d-041) · external navigation | Preserve the original workspace scope, query and list position on return. Restore focus to the row if present, otherwise to the scope selector. Respect Android system Back. Offer tappable and accessible alternatives to gestures. |
| [D-042](../../docs/arch/decisions/README.md#d-042) · drafts | Persist locally across process restarts per server, account and channel. Restore text, reply ID, mentions, resource references, supplementary prompt text and selected Session ID. Restore or reconstruct whether the target was manually selected or inherited so the next reply respects its origin. Recheck access and targets. Exclude all credentials and grants. A late receipt for A must preserve subsequent text B. |
| [D-043](../../docs/arch/decisions/README.md#d-043) · replies | Protect manual selection. In Auto, inherit an unambiguous original Session. Keep the reply relationship separate. Ask for a new selection on confirmed target loss. |
| [D-044](../../docs/arch/decisions/README.md#d-044) · notifications | Verify server, identity, channel, request kind, validity and current permission. Quick approval requires a unique one-time option verified by the Gateway. Otherwise wait for the correct destination and open the appropriate in-app review. Route login confirmations separately. Never present an unrelated card. |
| [D-036](../../docs/arch/decisions/README.md#d-036), [D-037](../../docs/arch/decisions/README.md#d-037), [D-055](../../docs/arch/decisions/README.md#d-055) · recovery | Recover the supported window and refresh mutable records. Opening a channel or receiving bytes is insufficient to mark it read. Advance on visible final messages or an explicit mark-all action. Once precise reads are active, legacy requests cannot change the precise position or unread count. Provide a limited mode and an upgrade path. |
| [D-027](../../docs/arch/decisions/README.md#d-027)–[D-030](../../docs/arch/decisions/README.md#d-030) · Add to Context | Select text or references by touch. Use existing Cheers URIs where supported. The Agent receives supplementary prompt text and manages its own memory. |

## Cross-platform acceptance scenarios

Exercise components in the Gallery, then use real navigation with controlled fixtures. Pair the observed baseline with the shared rules when evaluating each case.

- **M01–M03** Cold start with a previous visit. Verify the list, filter to Personal, find a DM by preview and cancel search.
- **M04–M07** Fail creation, retry into A, switch to B and return. Cancel leaving and verify the row remains.
- **M05–M06** Under team scope, open a DM from Friends. Verify hidden tabs, no unrelated title-swipe destination and unchanged scope on return.
- **M08** [Open Stacks and add a reference by touch](#channel-tools). Verify the draft and reading position on return.
- **M09–M10** Choose a Session and reply in a discussion. Edit during a delayed receipt. Verify reply target, Session and new text. Cover failure, consent cancellation and retry after granting.
- **M11–M12** Launch from valid and expired approvals. Compare list failure with a successful response missing the channel.

## Bot execution ownership (confirmed)

These are shared mobile targets. Native implementations can combine modules while preserving ownership boundaries.

1. Fleet manages bots and hosts as peers. Distinguish bot enablement, host connectivity and bridge readiness.
2. A session belongs to a bot. Bindings associate it with channels and other scopes. Chats selects the send target. Fleet shows the resource and original host.
3. The composer owns the channel selection. The gateway derives the primary per bot and scope. Neither selection rewrites the other.
4. Fleet manages host bindings. The channel session manager manages session bindings. Detaching affects one association. Closing removes all associations.
5. Chats identifies turns by turn_id and verifies actual execution by execution_id. One message may trigger multiple turns. Never infer execution identity from the channel.
6. Interactions outlive their presentation in message cards. Chats and Activity share decision state. ACP delivery is distinct from execution completion.
7. Chats, Fleet and Activity share execution data scoped by server, account and permissions. The gateway is authoritative. Pages derive summaries and badges.
8. iOS and Android share domain contracts, state semantics and interaction flows using native controls.

Sources: [execution model](../../docs/arch/BOT_EXECUTION.md) · [binding and routing](../../docs/arch/SESSION_MODEL.md)

## Channel timeline

All sessions in a channel share one timeline subject to message visibility permissions. Switching sessions changes only the composer target for subsequent sends. The channel owns the timeline and reading position. Changing targets does not filter, reorder or jump through messages. Existing turns and interactions retain their original associations.

- <a name="m13"></a>**M13** Interleave messages from sessions A and B with ordinary member messages. While reading older messages, switch from Auto to A and then B. Verify unchanged order and reading position, and confirm the next explicit send carries B's session_id. Later output from A remains visible in the same channel.

Manual session filtering remains a separate proposal pending review.

### Composer and session tools

Show Auto or Bot / Session in the composer. Open a picker grouped by bot with separate selection, primary and activity indicators. Preserve the draft when selecting a session. Gate creation, reprioritization, promotion, detach, restore and close by permission. Changing the primary preserves explicit selection.

| Scenario | Gateway behavior | Mobile response |
|---|---|---|
| Auto without an inherited Session, omit `session_id` | Prefer resolved bot mentions, then the replied-to bot in this channel, then the channel default or workspace default if unset. Check membership, permissions and consent. Resolve a default route per target. | Allow multiple bots. Allow ordinary messages without candidates. Distinguish no bot from no available route for a bot. |
| Explicit session | Only its owner is a candidate. No mention required. Reject other bots after group expansion. | Offer switching to Auto or editing mentions on known conflicts. Preserve input and never resend automatically. |
| Reply | reply_to_msg_id alone does not guarantee original session continuity. iOS may prefill a bot and session. | In Auto, send both `reply_to_msg_id` and the unambiguous original `session_id`, including a non-primary one. Preserve manual choices. Never infer the target from the last loaded Bot child. See [D-043 cases](../../docs/testing/README.md#session-reply). |
| Detached, closed or expired target | Revalidate channel and target. Busy or temporarily offline does not reorder defaults. | Preserve the draft and request reselection or Auto for confirmed invalidation. Offer retry on network failure. Never silently reroute. |

On both platforms, select a non-primary session in A, switch to B and delay the A response. B must exclude A results. Return to A and detach the selected target externally. Verify no rerouting without selection. Mention two bots in Auto and verify distinct turns and interactions.

Sources: [routing](../../server/src/domain/messages.rs) · [iOS reply and send](../../apps/ios/Sources/State/ChatModel.swift) · [iOS picker](../../apps/ios/Sources/Views/ChatView.swift)

## Message presentation and progressive disclosure (confirmed)

Cheers is a shared workspace for people and agents. Readers should know who is doing what, whether they need to act and what was delivered.

1. **Lead with content.** Use the same message layout for people and agents. Emphasize authors, text, files and outcomes. Hide timestamps and BOT labels by default.
2. **Automate routine mechanics.** Handle default routing, bindings and sync in the background. Keep explicit targets visible in the composer. Show session names when concurrent output from one bot would otherwise be ambiguous.
3. **Keep progress subtle and accurate.** Describe work only when supported by events. Otherwise show a general working indicator. Never invent steps or percentages. Collapse progress once the response conveys the outcome.
4. **Make decisions and exceptions explicit.** Identify the requester, operation, affected resources and grant scope before approval. Explain the impact and available next steps for conflicts, failures and expiry. Distinguish decisions, delivery and execution.
5. **Disclose technical details on demand.** Collapse tool calls and traces by default. Offer a summary before permission-gated device, execution ID and diagnostic details. Never expose credentials or sensitive inputs.
6. **Preserve reading and interaction context.** Follow output at the bottom when selection, copying or inspection is inactive. Otherwise preserve the reading anchor and offer a jump to latest. Update each message in place by identity. Deltas do not count as separate messages.

### Cross-platform checks

- <a name="m14"></a>**M14** Interleave two sessions of one bot with a human message. Distinguish the sessions, preserve order regardless of completion order and count each message once.
- <a name="m15"></a>**M15** Receive messages while reading history, selecting text or inspecting expanded details. Preserve the anchor, selection and disclosure state. Resume following after jumping to latest.
- <a name="m16"></a>**M16** Approve in Activity and simulate ACP delivery failure. Both the chat card and Activity show approval and failed delivery. Neither reports execution success or automatically replays the decision.

## Stacks in a channel

<a name="channel-tools"></a>

**M08 · Channel tools.** A Stack is a resource like an Artifact under [D-026](../../docs/arch/decisions/README.md#d-026). Global Activity keeps personal tasks across channels. The [inspected iOS version](../../apps/ios/Sources/Views/ViewBoards.swift) still places Stacks inside ViewBoard.

1. [D-014](../../docs/arch/decisions/README.md#d-014) · Leave a draft and scroll into history. Open Stacks directly from the channel without going through ViewBoard. Return to the same draft and reading position.
2. [D-015](../../docs/arch/decisions/README.md#d-015) · On a supported resource, tap Add to Context. Confirm the selected reference appears in the draft. Remove it and verify that the source is unchanged. This flow must work without dragging.

### Deferred editing proposal

[D-016](../../docs/arch/decisions/README.md#d-016) defers M17. The editing mechanics below are proposals and do not gate M08.

- On phones, navigate from a list to stack detail, filter by canvas and open the graph on demand. Preserve channel drafts and reading position.
- Offer Add to stack from messages and artifacts. Link items by tapping a source and destination within the same channel and canvas. Removing a reference preserves its source.
- Make dragging optional. Distinguish moving canvas nodes, reordering items and creating links. Keep automatic phone layouts local to protect desktop coordinates. Shared item ordering needs a defined write operation.
- <a name="m17"></a>**M17 · Deferred.** Within a canvas, link two items using taps and locate the source message. Verify that browsing the graph leaves shared coordinates untouched. Review shared ordering separately before enabling it.

Sources: [Gateway](../../server/src/domain/activity_stacks.rs) · [Web canvas](../../frontend/src/features/chat/workbench/panels/ActivityStackTopology.tsx)

## Source map

- M01–M02、M11–M12 — [CheersApp](../../apps/ios/Sources/CheersApp.swift), [AppShellView](../../apps/ios/Sources/Views/AppShellView.swift), [PushApprovalLoader](../../apps/ios/Sources/Views/PushApprovalLoader.swift), [ActivityModel](../../apps/ios/Sources/State/ActivityModel.swift).
- M03–M07 — [ShellModel](../../apps/ios/Sources/State/ShellModel.swift), [DrawerView](../../apps/ios/Sources/Views/DrawerView.swift), [ConversationListModel](../../apps/ios/Sources/State/ConversationListModel.swift), [PlaceholderScreens](../../apps/ios/Sources/Views/PlaceholderScreens.swift), [NewWorkspaceSheet](../../apps/ios/Sources/Views/NewWorkspaceSheet.swift), [FriendsView](../../apps/ios/Sources/Views/FriendsView.swift), [AgentsView](../../apps/ios/Sources/Views/AgentsView.swift).
- M06、M08–M10 — [ChatView](../../apps/ios/Sources/Views/ChatView.swift), [ComposerView](../../apps/ios/Sources/Views/ComposerView.swift), [ChatModel](../../apps/ios/Sources/State/ChatModel.swift).
- Android — [CheersApp](../../apps/android/app/src/main/java/com/cheers/android/ui/CheersApp.kt), [ChatViewModel](../../apps/android/app/src/main/java/com/cheers/android/ui/chat/ChatViewModel.kt).

Android currently routes to conversations, chat and settings. Add the remaining destinations as their flows become available. Its send behavior differs from M10.
