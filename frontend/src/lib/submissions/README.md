# Browser pending submissions

Web sends use v2 through `api/messages.ts` and the shared `applicationSubmissions` outbox. The channel composer, forwarding dialog, desktop QuickPanel and resource actions use the same path. Existing reads, cancellation and account APIs retain their v1 contracts. There is no v1 send fallback.

## Ownership and persistence

The existing Protobuf schema owns HTTP structure. `types.ts` owns version 1 of the internal browser record. Gateway owns admission, permissions, routing and business state; the browser coordinates one unresolved intent per canonical server API root, account and channel.

`IndexedDBSubmissionStore` owns only `cheers.message-submissions`. The `pending` store uses a tuple key `[server, account, channel]` and an account index. The `erased-accounts` store contains deletion markers. Writes request strict durability and resolve only at transaction completion, not request success. Persist the UUIDv7, exact ProtoJSON and original text before POST. No token, cookie, credential, resolved resource content or Agent context cache is added to the record.

Records survive reload, tab closure and same-account sign-in. Sign-out does not erase an uncertain send; another server/account sees its own partition through the scoped adapter. This is application scoping, not an isolation boundary against other scripts on the same origin. Browser site-data deletion/eviction can remove IndexedDB; it is not an external backup and cannot recover an unknown UUID after that loss. No browser storage permission prompt or memory/localStorage fallback is introduced.

Corrupt records, unavailable storage, failed transactions and unsupported versions block the operation without erasing the evidence or sending a new request. Writes to an erased account are rejected within the same transaction that checks its durable marker. `eraseAccount` removes only that account's records and blocks late responses, including after reload. Confirmed account deletion invokes this hook for the captured account. Cleanup failure is reported separately from successful server deletion; a late response never signs out a different login.

## Cross-tab coordination

A Web Lock, named with a hash of the scope tuple, covers each send/recovery operation, including an uncertain POST followed by receipt lookup and an identical retry. Another tab receives a busy error; unrelated channels remain independent. Closing the owning tab releases the lock. A suspended tab may retain it: there is no expiring localStorage lease or timed takeover that could race a still-running POST. Queued acknowledgement accepts cancellation and checks the current identity before deleting anything.

The v2 coordinator requires IndexedDB, Web Locks and secure-context cryptography; unsupported environments stop before submitting. Existing v1 functionality is unchanged. BroadcastChannel is optional: it carries only the constant `changed`, telling subscribers to reread IndexedDB. It contains no scope, draft, request, receipt, token or authority to send. Focus/visibility also issue reread hints. Channel entry/reconnect and `ChannelRecovery` status observers reread and reconcile through the same scoped adapter. Broadcast/focus hints do not authorize a new send.

## Recovery and authentication

- Save and retry the original UUID/payload. A typed `SUBMISSION_UNKNOWN` lookup permits that same-ID POST; it never creates a new intent.
- Cache validated COMMITTED proof before fetching the permission-checked v1 message projection. Projection failure or missing/denied receipt lookup never permits a new POST for that commit.
- Preserve the original draft and return stable pending metadata to the caller. Acknowledgements are conditional on the original ID, so a duplicate/late acknowledgement cannot delete a later send.
- Persist typed definitive refusals. Reload cannot silently repeat one. Explicit reviewed retries keep the original ID; an explicit edited send can replace a definitively refused request. Proxy/malformed errors, permission failures and unknown outcomes cannot authorize replacement.
- Deleted/expired sends require explicit ID-bound dismissal. Conflicts stay blocked.
- Preserve consent disclosures for explicit review; this module never grants consent automatically.

`BrowserSubmissions` captures a fixed server/account and existing authentication/session/config generations. It reads the current token only while that identity is current and refuses stale work after account changes, re-login or server switching, including A → B → A. Same-account cookie refresh retains the identity. Requests use the captured mounted API root, disable redirects and caching, and check cancellation/identity before and after I/O. A rejected GET can retry once after refresh. A rejected POST is returned to the outbox, which checks its original receipt first.

## Verify

From the repository root:

```sh
pnpm --dir frontend exec vitest run src/lib/submissions/submissionOutbox.test.ts
pnpm --dir frontend run typecheck
pnpm --dir frontend run typecheck:e2e
pnpm --dir frontend run test:submissions:browser
```

The browser suite uses installed Playwright engines and a temporary loopback Vite server; it does not start shared infrastructure or contact a real Gateway. It exercises production IndexedDB/Web Locks/BroadcastChannel in separate tabs and intercepts HTTP for deterministic lost responses, cookie-refresh responses and message projections. Its HTML/TypeScript harness lives under `e2e/fixtures`, outside production build entry points. It defaults to Chromium; set `CHEERS_SUBMISSION_BROWSERS=chromium,firefox,webkit` to request all engines. Missing engines fail instead of skipping. CI requests all three on Linux.

Unit checks cover state transitions, refusal review, immutable retries, terminal outcomes, corrupt records, storage errors, cancellation, stale identities, erasure and UUIDv7. Real-browser checks cover reload, owning-tab closure, cross-tab exclusion, independent channels, projection failure, refresh without write replay, account/server/re-login fences, transaction abort after request success, missing capabilities, durable erasure, corrupted IndexedDB, content-free notifications and queued cancellation.

Chromium, WebKit and Firefox each passed 28 browser scenarios locally on macOS. Firefox ran with an isolated home directory for the test profile. WebKit does not establish Safari or Tauri WebView coverage. The UI fixture uses actual production controls, caller APIs, storage and coordination with intercepted HTTP. The separate [live browser fixture](../../../e2e/README.md) exercises the real Gateway and an authenticated scripted Agent, including committed-response loss, receipt recovery and same-ID replay. It does not invoke an external model or installed ACP provider.

## Recovery UI and callers

`ChannelRecovery` / `useSubmissionRecovery` own channel-scoped status. The controller reads on entry, recovers on reconnect, listens to local confirmations and treats cross-tab events only as invalidations. If another tab has removed an acknowledged record, it performs a lookup-only check of the known ID before clearing the same draft. Absence alone never proves delivery and never causes an automatic new-ID POST.

`SubmissionRecoveryPanel` keeps unresolved/refused/deleted/expired/conflicting states visible, inherits ControlSize, and offers Check, explicit sharing Review, reviewed Edit after a definitive refusal, and ID-bound terminal Dismiss. Editing a new send requires reviewing its current text, attachments and destination; Check always retains the original payload. A changed policy requires another review. Approval grants only displayed Bot/policy pairs and cannot act on a replaced notice.

The composer keeps text editable during a send. Confirmation reconciles text, mention continuation and suggestion bindings by edit token. A separate token identifies the one-message policy selection. Both tokens stay with the IndexedDB submission across retries and never enter the request. Older records without tokens cannot clear current input. Sent attachment IDs are reconciled independently. Later text and Context picks remain. Raw original text is stored separately from quotes/trimmed send content. Forward/resource confirmations cannot clear an unrelated composer draft. Context picks clear at login boundaries. The QuickPanel preserves later edits and forwarding retains destination recovery.

The dedicated browser suite also verifies production composer reload, in-flight edits, explicit/changed-policy consent, unchanged retry bytes, later Context, forwarding, resource Interaction, QuickPanel, cross-tab UI confirmation, account deletion and its cleanup/stale-login errors, plus 390/768/1280px status layouts. The fixture is a development/test entry, not a production route.

Entry recovery waits for an applied storage snapshot even if reconnect or focus supersedes its initial read. A deterministic regression test covers this race and cancellation when leaving the channel.
