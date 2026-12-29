# Cross-client acceptance

English · [中文](README.zh-CN.md) · [Decision register](../arch/decisions/README.md#d-045) · [GitHub workflow](../developer/TRACEABILITY.md#github-workflow)

**Acceptance plan. Results are recorded per build.** The Chinese edition records the reviewed criteria. QA maintains scenarios with the domain and client owners. Use the [PR template](../../.github/pull_request_template.md#decisions-and-evidence) to report the exact commit, client build, Gateway and Connector versions, environment, case IDs, observed outcome and skipped steps. Use redacted test data.

<a name="session-reply"></a>

## First shared case · D-043

Start with a writable Bot in a channel, active bindings to A and B, and B as primary. Use a completed, undeleted Bot message from A. Repeat with the message obtained from history and from realtime. Compare [mobile behavior](../../design-system/mobile/INTERACTIONS.md#mobile-rules) with [Gateway routing](../../server/src/domain/messages.rs).

| Case | Action | Observable result |
|---|---|---|
| <a name="d-043-1"></a>D-043.1 | In Auto, reply to A's message. | Send the source `reply_to_msg_id` and A's `session_id`. Inspect the committed target, dispatched Turn and execution identity. B stays primary. |
| <a name="d-043-2"></a>D-043.2 | Manually target A and reply to a message from B. | The reply points to B's message and the target remains A. Never replace a manual selection implicitly. |
| <a name="d-043-3"></a>D-043.3 | Reply to a parent with multiple Bot children, missing history or ambiguous metadata. | Do not infer continuity from the last loaded child. Keep Auto explicit or let the user choose. |
| <a name="d-043-4"></a>D-043.4 | Detach or close A elsewhere, then send. Repeat with a transient fetch failure. | Preserve the draft. Confirmed invalidation needs reselection or deliberate Auto. A failed fetch alone cannot change the target. No fallback dispatch. |
| <a name="d-043-5"></a>D-043.5 | Admit a fresh ordinary Auto send to B. Before acceptance by the Connector, promote A and recover. Repeat with a disconnect after acceptance. | Route the original work only to B. Retransmission must not start a second execution. Selecting a target leaves the timeline and reading anchor intact. |

For a writable target, match the returned message ID to `bot_runs.trigger_msg_id` and the target `bot_id`. Compare the [committed Session and Turn](../../server/src/gateway/dispatch_intents.rs) with the actual Connector offer. Check `execution_id` after [task acceptance](../../server/src/gateway/task_acceptance.rs). The human message alone cannot prove routing.

Execute independently on Web, iOS and Android against the same cases. For desktop, identify the embedded Web build and record any shell-specific checks separately. Then change the binding from a second client and verify the actual dispatch. A successful POST alone is insufficient. A read-only Bot may allow the human message to persist without dispatch. Existing [dispatch recovery tests](../../server/tests/dispatch_intents.rs) cover part of the server behavior.

<a name="compatibility"></a>

## Compatibility and failure cases

| Decision | Exercise | Required result |
|---|---|---|
| [D-036](../arch/decisions/README.md#d-036) | Miss 51 and 201 finalized messages. Deliver duplicates and out-of-order live updates while catching up. Resolve an old card in place. | Continue paging or explicitly reconstruct the supported window. No silent gap or duplicate. Refresh mutable cards. |
| [D-037](../arch/decisions/README.md#d-037), [D-055](../arch/decisions/README.md#d-055) | Leave during streaming. Complete the response offscreen. After a precise read on another client, call the legacy `/read` endpoint. Today the [server sets the timestamp](../../server/src/api/channels.rs). | Refetch the authoritative position and unread count. Neither changes due to the old request. The unseen completion remains unread. Check fallback and upgrade guidance. Verify explicit mark-all separately, with another account and channel as controls. |
| [D-038](../arch/decisions/README.md#d-038) | Lose a response. Retry concurrently. Change the Session or Turn permissions under the same key. Revoke access. | One logical message for the accepted send. One dispatch intent and no duplicate execution per target, no repeated logical notification per recipient. Allow transport retries. Reject changed inputs. Recheck authorization before returning a result. Avoid blind retries on unsupported operations. |
| [D-039](../arch/decisions/README.md#d-039) | Pair current and minimum supported consumers with each supported producer. Omit a capability. | Preserve supported flows. Disable or redirect actions that need the missing guarantee. |
| [D-041](../arch/decisions/README.md#d-041), [D-042](../arch/decisions/README.md#d-042) | Open an external target and return. Kill and reopen the app. Switch accounts. Restart once with manual A and once with inherited A, then reply to B. Delay a previous receipt. | Preserve scope, query and list position. Keep manual A and let Auto inherit B. Recheck draft references, preserve new text and prevent data crossing accounts. |
| [D-044](../arch/decisions/README.md#d-044) | Test a unique one-time choice, ambiguous choices, login confirmation, wrong server or account, expiry, revocation, competing decisions and failed delivery. | Only an authorized, current, uniquely one-time grant permits quick approval. Mismatched identities must neither act nor show an unrelated card. Other cases open the right review or show unavailability. One terminal decision, separate delivery and execution results. |
| [D-056](../arch/decisions/README.md#d-056) | Compare the approved [MCP scope contract](../arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md) with the [registry](../../packages/cheers-mcp-server/src/registry.rs). Exercise an existing access token, a refresh under the same grant and a separate new consent. | Require human approval for the revised mapping. Neither an existing task-claim grant alone nor its refresh may authorize Stack writes. Test new consent against the approved contract revision. Recheck Bot and channel policy. |

<a name="evidence"></a>

## Evidence and completion

The [Protobuf contract package](../../packages/cheers-contracts/README.md#validate) runs the same serialization fixtures in Rust, TypeScript, Swift and Kotlin and verifies generated-source reproducibility. Gateway request compatibility tests preserve the current decoder and policy checks. These tests do not establish D-043 client routing, dispatch recovery or device parity. Record those results separately.

[PR evidence section](../../.github/pull_request_template.md#decisions-and-evidence) · [Issue and release links](../developer/TRACEABILITY.md#branches-and-evidence)

1. **Domain.** Verify transactions, concurrency, failures and migrations. See [Postgres integration](../../.github/workflows/ci.yml), [Session upgrades](../../server/tests/session_migrations.rs) and [Turn delivery](../../server/tests/task_acceptance_ws.rs). Record any ignored recovery cases.
2. **Consumers.** Exercise the same observable cases on each affected platform. Start with component previews, then routes and real transport. Include large text, screen readers and system Back where applicable.
3. **Coverage.** Check [path selection](../../.github/ci-paths.json) against the actual changed files. At `e091c6d2`, the [Android JVM subset](../../apps/android/protocol-tests/build.gradle.kts) does not cover Compose or the full chat send path. The contract workflow now builds the Android APK, runs all app JVM tests and retains the standalone protocol suite; generated four-language fixtures also run there. When added, a fixture-only change must exercise its consumers.
4. **Delivery.** Before declaring completion, link the decision, contract, affected versions, evidence and any remaining gaps. For release work, retain the verified digest, previous artifact and migration recovery plan. Follow [Bot Execution rollout](../arch/BOT_EXECUTION.md) for high-risk upgrades. A binary rollback alone cannot restore migrated data.

For documentation-only changes, check local links, anchors, translated decisions and historical notices. Record what was actually checked. Keep sensitive details in the [private reporting process](../governance/SECURITY.md).

## Message submission v2

[CI job structure, retry procedure and pending performance evidence](../developer/CI.md) track #952 separately from native recovery acceptance.

[Submission execution map and recorded gaps](SUBMISSION_ACCEPTANCE.md)

[Contract and commands](../../server/proto/cheers/chat/v2/README.md) link the generated four-language fixtures, Gateway validation, isolated PostgreSQL lifecycle tests and real HTTP concurrency/recovery checks. [iOS pending-send persistence and portable adapter/recovery checks](../../apps/ios/SubmissionCore/README.md) are implemented. [Android durable submission and real HTTP adapter tests](../../apps/android/app/src/main/java/com/cheers/android/data/submissions/README.md) and APK compilation are implemented. Full emulator/simulator, physical-device and real Gateway/Agent recovery validation remain required; [Browser persistence and cross-tab recovery](../../frontend/src/lib/submissions/README.md) have unit and real Chromium/WebKit coverage with intercepted HTTP. Web v2 callers and recovery UI have 25 scenarios per Chromium/WebKit engine, including drafts, consent, forwarding, resource actions and QuickPanel. The [live browser fixture](../../frontend/e2e/README.md) additionally checks real Gateway delivery to an authenticated scripted Agent, lost-response reload recovery and same-ID replay with one Turn. CI requests all three browser engines on Linux; the initial Linux run passed all 25 Firefox scenarios. Local macOS Firefox failed at profile startup. Safari/Tauri, macOS Firefox and external-model acceptance remain pending.
