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
| #949 / D-043.5 | Two additional real-Connector cases pass locally on macOS 27.0.1 arm64: disconnect before acceptance, or after acceptance before terminal acknowledgement; promote Primary A and recover the Auto send admitted to B. The frozen receipt/task/Turn keep B and only one local ACP prompt/execution occurs. The existing CI `connector_crash_` selector includes both cases. | Hosted confirmation of these additions, per-client selection/timeline/reading-anchor results and real-provider acceptance. |
| #951 / delayed receipt | Phone/tablet XCTest and Android Compose retain later text while the original receipt is held. | Physical devices; later selected non-text input is outside this text-only proof. |
| #951 / persisted recovery | iOS terminates/relaunches; Android recreates its ViewModel/container/outbox. Each recovers the saved intent without another POST in its tested fixture. | Android process-death evidence is distinct from ViewModel recreation; physical lifecycle validation remains. |
| #951 / consent | Each controlled native suite checks cancellation without grant/resend and successful consent before an identical retry. | Changed-policy/refusal UI review and complete identity-switch/late-response UI coverage remain. Portable isolation checks do not replace them. |
| #951 / real Gateway | The iOS candidate passes its real-Gateway case. At merged `ec363092`, [Android Contracts](https://github.com/haowei2000/Cheers/actions/runs/52685104363) passes four Compose cases on API 35, including real-Gateway recovery, with zero failures/errors/skips and [four screenshots plus XML](https://github.com/haowei2000/Cheers/actions/runs/52685104363/artifacts/18213219140). | These use an authenticated local scripted Agent, not a real external provider. |
| #951 / physical iPhone | USB detection confirms an iPhone is connected to the workstation. | Full Xcode is absent (`devicectl` unavailable); no physical XCTest or app installation is claimed. Device/development signing setup is required. |
| #952 / feedback | [Measured same-image samples and checkpoint/result latency](../developer/CI.md#post-merge-verification-on-2026-12-30) distinguish restored downloads, fresh compilation and late named checks. | Cold-run repetitions, an exact product-cache hit and unmet feedback targets remain open. |

[Local Connector execution evidence](evidence/submission-verification-20261230.json) records the source hashes, environment and two passing cases (18.30s, zero failures/skips). Both used uniquely named `cheers_verify_submission_acceptance_*` databases on the existing shared PostgreSQL, with zero owned databases left afterward; no other services or data were modified. Focused compilation and Clippy with `-D warnings` pass. The local ACP fixture uses no external model or existing provider credentials. Keep #949, #951 and #952 open for their remaining criteria.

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
