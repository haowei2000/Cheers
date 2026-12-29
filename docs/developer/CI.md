# CI feedback and native acceptance

English · [中文](CI.zh-CN.md) · [D-045](../arch/decisions/README.md#d-045) · [Acceptance evidence](../testing/SUBMISSION_ACCEPTANCE.md)

[#952](https://github.com/haowei2000/Cheers/issues/952) separates feedback from native acceptance without changing the protected check names or making acceptance optional. This implementation needs hosted-run validation before the issue can close.

| Result | Work and dependencies |
|---|---|
| Detect Changes | Test and audit CI controls; select affected lanes from `.github/ci-paths.json`. |
| iOS Portable Recovery Checks | Project sanity, portable Swift submission checks and API checks; starts after selection. |
| iOS Simulator Compile | Build the app, unit bundle and UI bundle once. Upload `Build/Products` in a tar archive. |
| iOS Unit Tests | Download the compiled products; run `CheersTests` on iPhone. |
| iOS iPhone UI Acceptance | Download the products; run all non-Gateway UI cases on iPhone. |
| iOS iPad UI Acceptance | Download the products; run the same UI cases on iPad. |
| iOS Real Gateway Acceptance | Download the products; compile the Rust fixture; run native recovery with isolated PostgreSQL and a local scripted Agent. |
| iOS Release Compatibility | Independently build unsigned device Release and validate metadata/privacy on develop/main pushes and PRs targeting main, as before. |
| iOS Build | Existing protected status. Requires selection and all selected checks to succeed, including Release where required. Failure, cancellation or an unexpected skip fails this status. An unaffected lane is explicitly reported as unaffected, with no acceptance claim. |

The four test consumers depend only on Simulator Compile. Matrix fail-fast is disabled: a delayed-receipt UI failure does not cancel unit, tablet or Gateway results. Portable checks and Release failures also remain independent of native acceptance. Existing Gateway, browser, frontend, desktop and connector check names remain unchanged. No branch protection changes are needed.

## Selection and shared contracts

All iOS jobs use the existing `ios` lane. It covers `apps/ios`, iOS actions and diagnostic runners, the project checker, design-system inputs, shared contracts/protobuf configuration, and the real Gateway's source, migrations, tests, Cargo configuration, transitive local crates and embedded fixtures. Gateway-only changes therefore also select iOS acceptance. This conservative rule increases macOS work relative to the old incomplete selection; narrow it only with evidence that native coverage remains complete.

`scripts/ci_tool.py audit` discovers local Rust dependencies and embedded inputs from the Gateway manifest and checks iOS selection. It also checks both Protobuf Contracts trigger streams for Android's real-Gateway dependencies. Android changes stay in Protobuf Contracts. Shared schema/fixture changes still select Gateway, Web, iOS and the Rust/TypeScript/Swift/Kotlin contract suites plus Android. The contract workflow retains generation reproducibility, both retained compatibility baselines and comparison against the previous revision.

The schema/Swift job uses `macos-15-intel`, matching the iOS runner family. In the first split validation run, its ARM predecessor remained queued after all Linux contract/Android suites had passed; this is one queue observation, not an established median. Check names and compatibility commands are unchanged.

The standalone Swift ProtoJSON suite and SubmissionCore recovery checks are different contracts; neither replaces the other. The iOS app compile validates its generated Swift consumer too. These overlaps are intentional. This change does not consolidate Protobuf Contracts into CI or remove consumer checks.

## Products, caches and retries

Compilation uploads only `Build/Products`, including the `.xctestrun`, app and test bundles. Tar preserves executable permissions and symlinks; consumers restore it under `cheers-ios-debug/Build` and use `-xctestrun … test-without-building`. No package resolution or app recompilation occurs in those consumers. The native fixture already consumes that same products directory. Every consumer selects the producer's exact Xcode application and compares the Xcode version/build before testing; a missing or changed toolchain fails rather than silently rebuilding.

The artifact name includes the source SHA and producer attempt. Consumers use the producer's output, so a failed-job retry can download products from the earlier successful attempt. Products and suite evidence are retained for seven days. Use GitHub **Re-run failed jobs** (or `gh run rerun RUN_ID --failed --repo haowei2000/Cheers`) to rerun failed consumers and the dependent aggregate while keeping successful compilation and sibling suites. Re-running the entire workflow intentionally rebuilds. After artifact expiration or a runner image/toolchain change, start a complete new run. Validate this retry behavior on hosted CI before claiming time savings.

SwiftPM caches contain repositories and binary downloads only, keyed by Xcode build and package locks. Restoring a partial key can reuse downloads, but does not restore a resolved workspace graph. The split uses restore-only setup and a single explicit save after Simulator Compile succeeds. Release compatibility never writes the same download cache. The v3 write namespace isolates this ownership policy from legacy v2 writers/reservations; existing compatible v2 downloads remain a restore fallback. The first split run missed v2 and then failed to reserve its key, so its successful compilation does not establish a published warm cache. Verify subsequent save/restore logs before labeling warm samples. DerivedData, compiled app products and Rust compilation are not shared across incompatible toolchains. Each compile summary records the exact SwiftPM cache-hit flag; Rust cache restore details remain in the cache step log. Do not equate a SwiftPM download cache hit with a warm app compilation. The native Gateway job uses [rust-cache’s `cache-on-failure`](https://github.com/Swatinem/rust-cache#usage) so a later simulator failure can retain compiled Rust dependencies. Workspace crates still rebuild as needed; this is not a promise of zero Rust compilation on retry.

Each suite uploads a separate `ios-submission-ui-results-SUITE-ATTEMPT` artifact, including xcresult bundles, exported attachments, package locks and available process samples. Each consumer shuts down its selected simulator after testing, including failure paths, before collecting result bundles. Evidence collection runs after failure; export failure does not prevent the subsequent upload. Test failures retain their exit codes. Each test job exports the top-level xcresult test summary and requires zero failures/skips and at least the existing baseline (71 unit, six iPhone UI, six iPad UI or one real-Gateway UI case). Empty, missing or reduced results fail; the summary is uploaded even on failure. Screenshot export also explicitly runs after earlier failures inside the composite action. The stack collector waits for XCTest unresponsiveness warnings, samples each affected process once at 10 ms intervals, and allows 30 seconds for collection/symbolication. Earlier periodic captures all hit a 10-second limit without writing a report; healthy startup is now left unprofiled. This diagnostic change does not establish the cause of the launch hang. The 300-second per-test allowance is unchanged and is not the performance fix. Real-Gateway Rust compilation has its own step for measurement.

## Cold XCTest startup boundary

The first split run exposed an assumption previously hidden by the serial job's warmed simulator: the scripted Agent's 120-second frame deadline expired before XCTest began its case. The host's 480-second child-process deadline then killed XCTest about a minute into app launch, leaving only an unfinished result bundle. This is separate from the delayed-receipt hang.

The iOS test now posts a fixture-only readiness request before launching the app. The host waits for that signal, starts the authenticated Agent, confirms the channel default, and releases the test. Cold XCTest bootstrap has an explicit 480-second bound; the original 480-second execution bound begins after readiness. The Agent's 120-second frame/360-second overall limits, XCTest's 300-second per-test allowance, behavioral assertions and 45-minute CI job limit are unchanged. Startup plus execution can therefore use two distinct eight-minute windows inside that job limit. This changes deadline ownership and remains a review point; it does not establish a startup performance improvement. Android retains its original start order and deadline.

The proxy unit test checks that readiness blocks until fixture release, retains an early signal and never forwards or fabricates submission/receipt proof. Native execution still requires real PostgreSQL, Gateway, UI and Agent assertions after readiness; a missing signal or early client exit fails.

## Follow-up validation and remaining launch hang

The initial readiness patch at `fd6d8271` introduced a duplicate Swift local name (`readiness`); syntax parsing did not catch the semantic error. `4a966e64` renames the request, and the [next full run](https://github.com/haowei2000/Cheers/actions/runs/52496829377/attempts/1) compiled and passed unit, iPad and real-Gateway acceptance. Phone UI passed five of six cases, but `testGitTraceDetailFixture` stayed on a blank launch screen and failed its accessibility snapshot with `kAXErrorServerNotFound`. Direct stack captures all timed out before producing reports. The app launch hang's blocking call remains unknown.

A [targeted retry](https://github.com/haowei2000/Cheers/actions/runs/52496829377/attempts/2) of the same compiled products passed all six phone UI cases and the protected aggregate. Only phone UI and its dependent aggregate executed again; the successful compiler, unit, tablet, Gateway and other jobs retained their original execution timestamps. GitHub assigned new job IDs to those inherited results, so job-ID equality is not a valid reuse check. The original product artifact `18135161726` was used again. The retry took 14m23s and avoided repeating the measured 10m13s simulator compilation step (11m6s producer job), along with other successful stages. These are avoided-work observations, not additive end-to-end savings across parallel jobs. [Full per-attempt evidence](../testing/evidence/ci-952/retry-4a966e64.json).

An identical-binary retry passing establishes intermittency, not a root-cause fix. The launch hang stays open under #952. The collector now runs only after XCTest unresponsiveness warnings, rather than profiling healthy startup; a local smoke check produced a real stack report. Hosted validation of the revised collector remains required. No test assertion, case minimum or execution timeout was relaxed.

## Measurement and pending evidence

The [baseline run](https://github.com/haowei2000/Cheers/actions/runs/52452951104) at `ded59805d12b2cbcc4a3f9b5ef26233b27acf97f` is one observation, not a median: portable checks 4m21s, simulator compilation 11m59s, phone boot 3m21s, phone unit/UI 20m53s. The [job](https://github.com/haowei2000/Cheers/actions/runs/52452951104/job/162263377291) failed after roughly 41 minutes; iPad and native Gateway acceptance were skipped. Queue and artifact overhead are not established by that issue's baseline table.

The [recorded API baseline](../testing/evidence/ci-952/baseline.json) adds 4 seconds of job creation-to-start delay, 45m13s total job execution and 1m54s of artifact export/upload. Total execution includes diagnostics and cleanup after the roughly 41-minute test failure. The job log confirms Xcode 26.3 (17C529) and misses on both SwiftPM cache keys. This is one cold-download sample, not a cold/warm median.

Export per-job/step timestamps for the baseline and each new run:

```bash
gh api --paginate --slurp 'repos/haowei2000/Cheers/actions/runs/RUN_ID/jobs?filter=all' > jobs.json
python3 scripts/ci_job_metrics.py jobs.json > timings.json
```

The report includes job URL, attempt, conclusion, queue time when timestamps are available, execution time, compilation, portable checks, simulator boot, tests, artifact transfer/export and other setup. Unknown timestamps remain null; skipped tests contribute no execution time and retain their job conclusion. Job creation-to-start time is API-observed scheduling delay; it may include dependency wait and must not be presented as pure runner-capacity delay. Partial reruns can give inherited results new job IDs while retaining their original execution timestamps. With `filter=all`, the reporter marks these as `reused_from_attempt` and excludes their duplicate durations; skipped or reversed timestamps remain unmeasured. Keep raw JSON and cache logs alongside the report. Record artifact bytes from the packaging/upload logs and compare upload plus downloads against avoided compilation. Across concurrent jobs, use the longest dependency path for elapsed feedback; sum job time only when comparing runner cost.

Initial targets for review, excluding scheduling delay: portable feedback within 6 minutes; simulator compile plus unit feedback within 20 minutes; each UI consumer within 15 minutes after products are ready (30 minutes total including compilation/transfer); aggregate product upload plus one consumer's download/restore within 2 minutes. Gateway acceptance is measured separately because its Rust build was not reached in the baseline. Its initial target is 30 minutes after products are ready with a restored Rust cache; establish a cold target from actual measurements. These are hypotheses, not achieved performance or relaxed gates. More concurrent macOS jobs can increase queue time and runner cost.

The [first split run](https://github.com/haowei2000/Cheers/actions/runs/52480638622) at `99c4a055` is recorded in [machine-readable evidence](../testing/evidence/ci-952/first-split.json). It used the same Xcode build and cold SwiftPM downloads as the baseline. Compilation took 12m28s, portable checks 4m (4m21s job), the unit job 9m27s, phone UI 20m18s and tablet UI 20m1s. Phone scheduling delay was 5m6s. Both UI jobs passed; all six tablet cases are confirmed in the log. The native job failed after 40m54s, including 19m56s Rust compilation, 5m21s simulator boot and the startup/deadline failure above. `iOS Build` correctly failed. Artifact packaging/transfer and diagnostics cost 21 seconds in the producer and 57–79 seconds per successful consumer; the product archive was 388,213,916 bytes. The legacy v2 cache reservation failed, so a warm cache is unverified.

The initial unit/UI feedback targets were not met by this cold run. No end-to-end time saving is established: the baseline skipped iPad/Gateway, whereas this run executed the independent stages and exposed the native startup boundary. The readiness, cleanup, coverage-summary, cache-ownership and Intel schema follow-ups need a new hosted run. Repeat-run statistics and retry savings remain pending.

- [ ] Attach exact before/after run and job links for at least three cold-download and three restored-download runs on comparable runner images/Xcode, labeling SwiftPM and Rust cache state separately. App compilation remains cold in both groups.
- [ ] Record queue, compilation, boot, test, artifact overhead and end-to-end time; compare medians and ranges with the targets. Do not include skipped acceptance as successful timing evidence.
- [ ] Rerun a failed acceptance job; link both attempts, verify the original compiled artifact and producer execution timestamps were reused, and measure avoided work and net savings after transfers. Confirm bundle relocation on hosted runners.
- [ ] Confirm protected `iOS Build` fails for acceptance failure and succeeds only with required iPhone/iPad/Gateway evidence.
- [ ] Resolve the delayed-receipt main-thread hang or retain it explicitly under [#952](https://github.com/haowei2000/Cheers/issues/952) with process samples and failing job links. Sampling added in `c8115bfc` remains enabled for local UI suites; no UI behavior/assertion change is included here.

Review the strict aggregate, suite selection, artifact relocation/toolchain checks, retention/retry behavior and expanded native dependency selection. [#951](https://github.com/haowei2000/Cheers/issues/951) still owns native recovery acceptance; workflow restructuring does not complete its criteria. No protected check or acceptance policy change is proposed.
