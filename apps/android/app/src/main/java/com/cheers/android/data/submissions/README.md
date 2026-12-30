# Android message submissions

Generated v2 Protobuf types own transport structure. `SubmissionOutbox` owns the private local record; `MessageSubmissions` maps the existing Android request model, sends ProtoJSON and loads the committed v1 message projection. Gateway remains authoritative for validation, permissions, routing and business state.

Each server/account/channel has one unresolved slot. Persist the UUIDv7, exact request bytes and original draft before POST. Automatic uncertain-result recovery stays inside the same active operation. Query the receipt before any same-ID retry; `SUBMISSION_UNKNOWN` permits retrying those exact bytes, never a new UUID. Cached COMMITTED proof cannot be discarded or resubmitted when projection fetching fails. Reviewed recovery is bound to the displayed submission ID. Stable pending metadata accompanies recovery, and a duplicate/late acknowledgement cannot erase a later send.

Definitive validation/consent refusals remain saved across relaunch. Explicit reviewed retries preserve the payload; an explicit edited send can replace a definitively refused request. Unknown and committed sends cannot be replaced. Deletion/expiry require explicit dismissal; conflicts remain blocked. There is no v1 POST fallback.

Files live under Android's private `noBackupFilesDir/message-submissions`, with atomic replacement, file synchronization and owner-only record permissions. They contain user text, IDs and safe refusal details, never credentials. Server/account partitions survive sign-out and process recreation so the same account can recover after a new login. Active HTTP calls remain bound to their original login epoch. Another login cannot retarget an old screen. Account-erasure support prevents late responses from recreating an erased partition; Android does not yet expose account deletion UI. Storage corruption or failure blocks sending rather than falling back to memory.

`ChatViewModel` restores on channel entry/reconnect, preserves the composer until confirmation and retains edits made while waiting. `ChatScreen` exposes persistent Check send / terminal Dismiss actions and native consent review. Approval grants only the advertised Bot/policy pairs before retrying the original saved request. Recovery of unopened channels waits until channel entry.

The composer supplies reply, Session, uploaded file, mention and context IDs.
Forwarding remains adapter-only. A separate draft record tracks the current edit.
The pending record captures the original composer before submission. Confirmation
reconciles by edit identity, retaining a later selection even if its value matches.
Records predating ownership tags cannot prove ownership of a newer draft, so
recovery preserves that input. Raw reference JSON preserves integer sequences, including `Long.MAX_VALUE`.

From the repository root, with JDK 17, Android SDK 35 and Gradle 8.11.1:

```sh
gradle --no-daemon -p apps/android :app:assembleDebug :app:testDebugUnitTest
gradle --no-daemon -p apps/android/protocol-tests test
```

App JVM tests exercise actual disk persistence, coroutines, Retrofit, OkHttp, DataStore and isolated MockWebServer exchanges. The contract library is an included JVM build using checked-in generated sources and its pinned/locked runtime. Its fixtures run separately in the contract workflow. APK/JVM checks do not prove process death recovery, backup exclusion, TalkBack, keyboard layout, device Keystore or a live Gateway/Agent round trip on a device; those remain emulator/physical-device acceptance work.
