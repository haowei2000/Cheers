# Message submission acceptance

[中文](SUBMISSION_ACCEPTANCE.zh-CN.md) · [Cross-client criteria](README.md) · [Contract](../../server/proto/cheers/chat/v2/README.md)

This is the execution map for [#949](https://github.com/haowei2000/Cheers/issues/949), [#950](https://github.com/haowei2000/Cheers/issues/950) and [#951](https://github.com/haowei2000/Cheers/issues/951). A test's existence is not a passing result. Record the exact commit and successful CI job before changing an acceptance checkbox. Full D-043.5 routing, physical devices and real providers require separate evidence.

## Automated boundaries

| Boundary | Executable source | What it establishes |
|---|---|---|
| Four-language wire contract | [Contract tooling](../../packages/cheers-contracts/README.md#validate), [contract CI](../../.github/workflows/contracts.yml) | Pinned generation, checked-in output, compatibility samples and Rust/TypeScript/Swift/Kotlin ProtoJSON decoding. It does not prove UI or Agent behavior. |
| Gateway transaction and retry | [Submission tests](../../server/tests/unit/message_submissions.rs), [HTTP tests](../../server/tests/message_submissions_http.rs) | Validation, receipt lifecycle, immutable identity, concurrency and authorization against PostgreSQL. |
| Real connector crash/replay | [Connector harness](../../server/tests/support/connector_recovery.rs), [test entry points](../../server/tests/task_acceptance_ws.rs) | The actual Rust connector and Gateway exchange tasks and terminal acknowledgements. A deterministic local ACP process counts prompts. Concurrent v2 retries keep one message, receipt, Turn, execution and logical recipient notification; changed Session/permissions conflict; revoked access is denied. No real model is called. |
| Browser recovery | [Browser instructions](../../frontend/e2e/README.md), [real Gateway fixture](../../server/tests/browser_e2e.rs) | IndexedDB, cross-tab ownership, caller/UI recovery and one real Gateway Turn with an authenticated local protocol peer. Intercepted-HTTP tests and real-Gateway tests are distinct. |
| Native persistence/adapter | [iOS commands](../../apps/ios/SubmissionCore/README.md), [Android coordinator](../../apps/android/app/src/main/java/com/cheers/android/data/submissions/README.md) | Durable original intent, original bytes and receipt reconciliation through the production adapters. Portable Swift/JVM tests do not establish native UI behavior. |
| Native controlled HTTP UI | [Compose tests](../../apps/android/app/src/androidTest/java/com/cheers/android/SubmissionRecoveryUiTest.kt), [XCTest cases](../../apps/ios/UITests/AuthenticationAccessibilityUITests.swift) | Production chat screens preserve a later draft, recover a persisted intent and require consent before an identical retry. iOS terminates/relaunches the app; Android recreates its ViewModel, container and disk outbox. |
| Native UI → real Gateway | [Host fixture](../../server/tests/native_submissions_e2e.rs), [client launcher](../../tools/run-native-submission-client.py) | A temporary ordinary user sends through the production native screen. A loopback proxy forwards the POST to the real Gateway, discards its committed response and blocks lookup until the test releases it. Native recovery reads the actual receipt and message. A local authenticated Agent replies; PostgreSQL checks one receipt, Turn and execution, and the proxy checks one POST. |

The native host fixture creates and drops its own database, starts a source-built Gateway and owns its child process group. Its temporary credentials belong only to that fixture. It neither reads an existing login nor calls a real provider. The proxy never fabricates a successful receipt. A separate unit test checks forwarding and the lookup gate.

## Reproduction

Use an isolated PostgreSQL connection in `DATABASE_URL`; never point acceptance tests at a deployed database. Reuse shared workstation infrastructure with separate databases. The CI databases/services are ephemeral runner resources.

```sh
cargo build --locked --manifest-path packages/cheers-acp-connector-rs/Cargo.toml --bin cce-acp-connector
CHEERS_CONNECTOR_SMOKE_BINARY="$PWD/packages/cheers-acp-connector-rs/target/debug/cce-acp-connector" \
  cargo test --locked --manifest-path server/Cargo.toml --features integration \
  --test task_acceptance_ws v2_submission_replay_preserves_one_connector_execution -- --ignored --nocapture
cargo test --locked --manifest-path server/Cargo.toml --features integration \
  --test native_submissions_e2e fault_proxy_forwards_once_and_never_fabricates_receipt_proof
```

[Android CI](../../.github/workflows/contracts.yml) boots an API 35 emulator before running `CHEERS_NATIVE_CLIENT=android cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e -- --ignored --nocapture`. Gradle, JDK 17 and the Android SDK must be available. The host fixture supplies synthetic instrumentation arguments; do not invoke the real-Gateway UI case without it.

[iOS CI](../../.github/workflows/ci.yml) first builds the app/test bundles, then runs the ordinary iPhone/iPad suite, excluding only `SubmissionGatewayUITests`. That class runs separately through the host fixture with `CHEERS_NATIVE_CLIENT=ios`, `CHEERS_IPHONE_ID` and the existing build products under `RUNNER_TEMP/cheers-ios-debug`. The launcher adds the temporary identity to a private copy of the Xcode test plan. Native screenshots and test reports are retained as CI artifacts. A local machine without Xcode cannot execute these cases.

## Verification on 2026-12-30

PR #948 merged into develop as [`ec363092`](https://github.com/haowei2000/Cheers/commit/ec363092d4ad136255746a74b7d66d5c1d7d4671). The tested pre-merge candidate `a3bfefa8` passed [CI](https://github.com/haowei2000/Cheers/actions/runs/52678670588) and [Contracts](https://github.com/haowei2000/Cheers/actions/runs/52678670614). Its validated iOS summaries are 71 unit, six phone, six tablet and one real-Gateway case, all with zero failures/skips. #950 is closed as a finite contract delivery task; D-035 remains standing.

| Criterion | Verified boundary | Remaining evidence |
|---|---|---|
| #949 / D-043.5 | Both real-Connector boundaries pass with the default local Agent and an explicitly authorized GLM Coding Plan adapter. [GLM evidence](evidence/provider-glm-20261230.json): two calls, one ACP prompt/Turn/execution per case, frozen B after promotion to A. | See the per-client checks below. Continuous UI connections across real crashes remain unverified. |
| #951 / delayed receipt | Physical iPhone and iPad simulator UI preserve later text and later selected Context; only the original Context is reconciled. [Expanded evidence](evidence/native-expanded-20261230.json). | File-upload preservation and Android file or Context selection remain unverified. |
| #951 / persisted recovery | Physical iPhone terminates/relaunches and recovers the original send without another POST. Android baseline recreates its ViewModel/container/outbox. | See the Android phone rerun below for force-stop coverage. |
| #951 / consent | Physical iPhone and iPad UI cover cancellation, successful original-byte retry, policy changes after a grant, and policy changes that make the grant itself return 409. Two native model/API tests cover account/server changes during a held receipt or refusal. | Android changed-policy UI passed. Full Settings/login navigation remains unverified. |
| #951 / real Gateway | The iOS candidate passes its real-Gateway case. At merged `ec363092`, [Android Contracts](https://github.com/haowei2000/Cheers/actions/runs/52685104363) passes four Compose cases on API 35, including real-Gateway recovery, with zero failures/errors/skips and [four screenshots plus XML](https://github.com/haowei2000/Cheers/actions/runs/52685104363/artifacts/18213219140). | These use an authenticated local scripted Agent, not a real external provider. |
| #951 / physical iPhone | Independent acceptance app on iPhone 17 / iOS 27.2.1: final 74 unit + six recovery UI cases pass (80/80, zero failures/skips), including the production identity/consent fixes. | See the physical Gateway results below. |
| #952 / feedback | Exact product restore reduces producer 265s to 32s. [Hosted checkpoint reuse](evidence/ci-952/checkpoint-reuse-52678670588.json) reuses four valid suites and inherited compilation; worker execution 2026s to 35s, with retry queue 305s recorded separately. | Repeated representative cold/warm samples and fresh-feedback targets remain unmet/unverified. This old-source retry is not current-head acceptance. |

### D-043.5 client acceptance (2026-12-30)

[Per-client evidence](evidence/session-targets-20261230.json) records synthetic IDs, payload digests and results. Chromium, WebKit and the iPhone and iPad simulators passed two cases each. MEIZU 20 passed three. With 60 rows, check order, reading position, draft and explicit target, then verify that returning to Auto omits the Session ID. Android also covers failed refresh and confirmed removal. Firefox could not launch locally. Desktop shell checks remain separate.

Collect fresh d043-auto.json from Playwright output, iPhone XCTest attachments or the Android debug app's files directory. Set CHEERS_D043_AUTO_REQUEST to one absolute path per invocation in the existing isolated Connector test environment. Each byte stream runs in two independent databases. A second authenticated HTTP client promotes A. Both crash boundaries retain B with one execution. Four captures passed 8/8. UI and live dispatch were verified in stages. The UI did not remain connected across the crash. No external model was used.

```bash
cargo test --locked --manifest-path server/Cargo.toml --features integration --test task_acceptance_ws keeps_auto_target_after_primary_promotion -- --ignored --nocapture --test-threads=1
```

[Local Connector execution evidence](evidence/submission-verification-20261230.json) records the source hashes, environment and two passing cases (18.30s, zero failures/skips). Both used uniquely named `cheers_verify_submission_acceptance_*` databases on the existing shared PostgreSQL, with zero owned databases left afterward; no other services or data were modified. Focused compilation and Clippy with `-D warnings` pass. The local ACP fixture uses no external model or existing provider credentials. Keep #949, #951 and #952 open for their remaining criteria.

At `b8f17a34`, unit (71), phone (6) and real-Gateway (1) suites pass after restoring compatible products, but tablet passes five of six. Its recording shows synthetic Cmd+A leaving the caret before `Original`; Delete does not clear it and the later value becomes `Later instructionOriginal`. The original empty-field and exact-later-draft assertions correctly fail. The follow-up uses UIKit's visible selection menu before deletion, retaining those assertions and the 300-second case allowance. Device compilation with Xcode 27.3 passes; runtime verification of this interaction change is still required. This is separate from the earlier animation timeout and is not a cache-validation failure.


### Physical fixture cancellation follow-up · 2026-12-30

[Recorded evidence](evidence/ios-physical-20261230.json) preserves the failed/interrupted first run. The fixture stored cancelled `URLProtocol` addresses for the process lifetime. New instances can reuse those addresses: 998 of 1,000 fresh instances inherited cancellation in a local reproduction. Cancellation now belongs to each instance. The added regression exercises 1,000 actual fixture instances and verifies both fresh response delivery and suppression after cancellation. A Foundation-only execution of the same method records 1,996 failed assertions before the fix and zero after it; this is separate from XCTest runtime acceptance. Xcode compiles and signs the app/tests successfully. Assertions and time limits for the three original UI cases remain unchanged. The physical XCTest rerun passes all four selected cases (one cancellation regression plus three recovery UI cases), with zero failures/skips and three retained screenshots. The UI cases execute in 42.703 seconds, excluding initial lock-screen wait and diagnostic overhead. Hosted iPhone/iPad checks, physical real-Gateway networking and real Provider acceptance remain pending.

The same fixture also placed diagnostic controls above its `NavigationStack`, lowering the chat title and search/overflow group. The navigation container now owns the full screen and the diagnostic controls sit inside its content. A subsequent physical run again passes all four cases, including added assertions that the native navigation bar is above the fixture controls and its search/overflow buttons are hittable. Three fresh screenshots confirm the dark/default-size layout. Three pre-existing invalid-frame runtime warnings are retained in the evidence; their origin and other appearance/text-size combinations remain unverified.


### Android phone rerun · #951

MEIZU 20 (Android 16, API 36) passed all 15 Compose tests together in 69.02 seconds including the real Gateway host assertions (1/1). All 39 JVM tests passed separately. The first combined attempt lost USB authorization. This rerun supersedes the earlier phone results below.

- Send A, edit B or select another Session, then deliver A’s receipt. The later input survives. Switching accounts or servers in the session store during a held receipt or refusal protects the new draft. Full Settings/login navigation and file or Context selection remain untested.
- A grant conflict previously left stale policy text on screen. After the fix, the updated policy survives cancel and reopen. An unconfirmed grant cannot trigger a resend. Approval of the current version retries the original bytes.
- After a lost Gateway response, Check send recovers the receipt and the scripted Agent reply appears. The host counted one POST, message, receipt and completed Turn. The tests compared IDs internally. Generated IDs were not archived for this run.
- After a USB interruption, the post-fix force-stop rerun passed in 13.14 seconds (device 1/1 and host 1/1). A new PID restored the same submission ID, request bytes and draft. The Gateway saw one POST and one completed Turn.

Use a dedicated phone with debug and androidTest APKs installed. Tests replace the login. Configure an isolated test database and set CHEERS_NATIVE_CLIENT=android plus CHEERS_ANDROID_USB_TEST=suite or restart. Restart force-stops the test app only after matching the checkpoint and PID. This does not simulate low-memory eviction.

```sh
cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e native_ui_recovers_a_real_committed_submission -- --ignored --nocapture --test-threads=1
```

## Expanded native, Provider and retry verification · 2026-12-30

[Native evidence](evidence/native-expanded-20261230.json), [real GLM evidence](evidence/provider-glm-20261230.json) and [hosted checkpoint reuse](evidence/ci-952/checkpoint-reuse-52678670588.json) supersede earlier missing-key, no-real-provider and unverified-checkpoint notes for their exact bounded cases.

Verification reproduced two production defects before fixing them: a 409 while granting consent left stale terms on screen; a normal send could apply an old account/server receipt or refusal after the identity changed. The consent path now recovers the original saved request to obtain the latest refusal and requires a fresh review. Send/recovery/grant paths check the initiating server/account before applying results. Local API/model regressions cover both response kinds across both identity changes; these do not replace the complete Settings/login UI flow. No compatibility placeholder or relaxed timeout/assertion is used.

Final physical iPhone execution passes 74 unit + six recovery UI cases (80/80); final iPad simulator execution passes 74 unit + nine UI cases (83/83). The final iPad build also passes real isolated Gateway/local-Agent acceptance, verifying one POST, receipt and completed Turn/execution. Existing Chromium/WebKit controlled-HTTP suites pass 50/50. Xcode is 27.3 (27C47), physical iOS 27.2.1 and simulator iOS 27.3 (24C64); hosted Xcode 26.3 validation remains separate. Invalid-frame runtime warnings remain recorded.

The explicitly authorized GLM Coding Plan run uses the actual Rust Connector and both D-043.5 crash boundaries. Each synthetic Bot is disclosed as an external processor and its test user grants policy 1 before submission. Exactly two Provider calls succeed, one per case, using 187 total tokens; no additional call occurs during recovery. Only a synthetic code-review task and test marker leave the machine. The temporary credential is removed; no secret is added to the repository or CI. These two calls do not qualify general model quality, load or other Providers.

Default CI retains the deterministic ACP fixture. To reproduce an explicitly authorized external acceptance run, select only the two `keeps_auto_target_after_primary_promotion` tests and set `CHEERS_CONNECTOR_RECOVERY_AGENT_SCRIPT` to a reviewed local ACP script and `CHEERS_CONNECTOR_RECOVERY_PROVIDER_NAME` to its disclosure name. The script must implement the existing initialize/new/prompt contract and journal each prompt at `sys.argv[1]`; enforce its own explicit credential, synthetic-input and request budget. Missing script/name fails closed; no automatic external fallback exists.

CI now requires at least 76 unit, eleven phone UI, eleven tablet UI and two Gateway cases. Earlier 71/6/6/1 results remain historical proof of their original revisions. The successful checkpoint experiment reuses only the original run/SHA/product identity and never relabels retained results as newly executed tests. #949/#951/#952 remain open for the matrix's remaining criteria.

### Physical Gateway acceptance (2026-12-30)

These results supersede earlier pending device notes. Both devices used an isolated Gateway and scripted Agent. After dropping the committed response, host assertions verified one POST, one receipt, one completed Turn, matching execution ID and a finalized reply.

- iPhone 17 (iOS 27.2.1) passed both route and recovery XCTests and the host test. Simulator unit tests passed 76/76 after fixing IPv6 authority brackets. For DEBUG acceptance only, set CHEERS_NATIVE_TLS_BIND to a private interface address for a temporary capability path and pinned certificate. The wrong pin was rejected. Simulator CI retains loopback HTTP. This device run predates the login correction below.
- MEIZU 20 (Android 16) passed three controlled UI cases. The fixture now requests the native login type explicitly because default web login omitted the refresh token. A separate real Gateway run using temporary adb reverse and installed instrumentation passed UI 1/1 and host 1/1 (13.43 s). Combined runs encountered UI errors and the last attempt lost ADB connectivity. Process death remains unverified. The temporary USB driver is local only.


## Historical baseline and remaining acceptance

These are per-build historical observations. Linked issues and CI own the latest results.

- At `f91caea1`, [schema/generation/compatibility and Swift CI](https://github.com/haowei2000/Cheers/actions/runs/52253142712) passed after rerun.
- At `d6c6e3cd`, [browser E2E and both desktop checks](https://github.com/haowei2000/Cheers/actions/runs/52263576871) passed. All three real-connector recovery cases also passed in that run; the combined Gateway job failed because a separate image-upload case ran outside the storage-configured step. That case has since been assigned to the storage step.
- At `d6c6e3cd`, [Android emulator CI](https://github.com/haowei2000/Cheers/actions/runs/52263576778) passed delayed-receipt preservation. Two empty-composer assertions included the placeholder text; the report showed `EditableText = ''`. The assertions now check editable content explicitly. This correction still requires a successful emulator run.
- At `d6c6e3cd`, iOS portable API checks failed during lost-response recovery on the Intel runner. The same check passed locally on ARM. Simulator tests had not run; added diagnostics must identify the cause before marking iOS acceptance complete.
- At `d340a65f`, the native real-Gateway host fixture, fault-proxy unit test and Android instrumentation APK compiled locally; the proxy unit test, strict harness Clippy, Swift parse/project checks and CI dependency-map checks passed. The new simulator/emulator integration remains pending CI.

Physical iPhone/Android tests and real-provider acceptance were explicitly deferred by the maintainer. Keep #949/#951 open for their unverified criteria. Do not equate scripted ACP, a scripted protocol peer, a simulator or compilation with real-provider or physical-device evidence. #950 also requires the reviewed PR to merge; a passing schema job alone does not close it.

The [#952 CI split](../developer/CI.md) now defines independent unit, iPhone, iPad and real-Gateway jobs using shared compiled products, with `iOS Build` retained as their strict aggregate. Hosted-run validation and measured retry savings remain pending. The delayed-receipt hang stays open under #952; the historical outcomes below are unchanged.

At `99c4a055`, [split CI](https://github.com/haowei2000/Cheers/actions/runs/52480638622) passed unit, iPhone UI and all six iPad UI cases using transferred test products. Native Gateway acceptance failed: the Agent's 120-second frame deadline expired during cold XCTest bootstrap, then the 480-second host deadline killed the runner during app launch. The raw incomplete xcresult was retained; screenshot export could not read its missing Info.plist. A fixture readiness handshake now separates bounded XCTest startup from the unchanged Agent/test execution limits; Android start order is unchanged. This fix and explicit executed-count summaries require new hosted evidence. No native Gateway pass or timing improvement is claimed. [CI measurements and review points](../developer/CI.md).

At `4b3be32b`, [iOS CI](https://github.com/haowei2000/Cheers/actions/runs/52439962960/job/162220438076) passed all 71 unit tests and all six iPhone UI cases. iPad consent and relaunch recovery passed, but delayed-receipt recovery exceeded the 120-second per-test allowance while releasing the response; accessibility automation also reported app-termination trouble. The real-Gateway stage was skipped. CI now boots each simulator before testing, shuts down the previous device between suites and allows 300 seconds per test within a 90-minute job. Behavioral assertions are unchanged; iPad and native Gateway acceptance require a successful rerun.

At `ded59805`, the [iPhone rerun](https://github.com/haowei2000/Cheers/actions/runs/52452951104/job/162263377291) passed compilation, all 71 unit tests, consent and relaunch recovery, but hung after entering the later draft. The app log reports an unresponsive main thread; XCTest's exported spindump contains only `No samples`. Increasing the timeout did not resolve this failure. CI now retains direct simulator-app process samples alongside the XCTest evidence to identify the blocked code; the failing behavior remains unverified.

At `d340a65f`, [Android emulator CI](https://github.com/haowei2000/Cheers/actions/runs/52266297423/job/161632059921) passed all four UI cases and the real-Gateway one-POST/receipt/completed-Turn/execution assertions. Initial screenshots were stored in app-specific external files and disappeared when Gradle uninstalled the app. Capture now uses [Gradle additional test output](https://developer.android.com/topic/performance/benchmarking/benchmarking-in-ci#collect-the-results); screenshot archival requires another run. The valid-looking receipt decoding failure reproduced on Intel iOS CI, so simulator execution remains pending.

`a1b03e47` and `7db62ee5` passed all four Android emulator UI cases in consecutive runs; the former retains the [report and four screenshots](https://github.com/haowei2000/Cheers/actions/runs/52431034387/artifacts/18107561069). At `7db62ee5`, the iOS simulator build, 71 unit tests, three existing accessibility UI cases and submission relaunch recovery passed. Consent retry and delayed-receipt cases exposed fixture/input-replacement defects; corrections require a full rerun. iPad, native iOS → real Gateway, physical devices and real providers are not marked passed. The standalone Swift check force-loads its archive to retain Timestamp runtime JSON conformances; production decoding is unchanged.

At `c8115bfc`, the iPhone and iPad test steps passed, but native Gateway acceptance was delayed by Homebrew compiling PostgreSQL dependencies from source. The supplied live log records 12 minutes for `libunistring` alone, followed by ICU compilation. [Native database provisioning](../../tools/native-test-postgres.py) now downloads the pinned Zonky PostgreSQL 16.16.0 macOS binary archive from Maven Central, verifies SHA-256, and initializes only a temporary loopback cluster on hosted macOS CI. Setup has a five-minute limit; no package-manager/source-build fallback exists. Local checks verified archive extraction and executable versions without starting another workstation database. Hosted startup and native Gateway acceptance remain pending.
