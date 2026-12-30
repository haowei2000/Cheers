# Android and iOS production flows

Baseline a3bfefa8 (feat/session). Paths below start in apps/ios/Sources/Views
and apps/android/app/src/main/java/com/cheers/android/ui. The SwiftUI shell
and sheets define entry points. Exclude galleries, placeholders and recovery
fixtures. Follow [shared rules](../../design-system/mobile/INTERACTIONS.md)
when implementations differ. All visual comparisons and behaviors below
are **unverified on this branch** unless explicitly recorded in Evidence.

| Case | Production iOS behavior and hierarchy | Android starting point and implementation target | Gap to check |
|---|---|---|---|
| M01 | LoginView → AppShellView → Chats, RegisterView, ForgotPasswordView | login/LoginScreen, CheersApp session gate | Recovery, registration and step-up |
| M02 | AppShellView five independent tabs with Activity count | CheersApp list → chat or settings | Activity, Fleet, Friends, stacks and badge |
| M03 | ChatsHomeView, DrawerView scope above recent mixed rows, search preview | conversations/ConversationsScreen chips and separate lists | All, scoped DMs, search, ordering |
| M04 | NewWorkspaceSheet, ConversationListView creation forms retain errors | conversations/ConversationsViewModel reads | Workspace, channel and DM creation |
| M05–07 | ChatView title cycling, list actions, external route replacement | CheersApp Back, ChatScreen title | Scope restoration, switch, mute, leave and manual read |
| M08 | ChatView toolbar search and tools, MembersSheet, ChannelSettingsSheet | chat/ChatScreen top bar and ArtifactLibrary | Search, members, settings, task claims and remote workspace |
| M08 | ViewBoards, WorkbenchSheet, Artifact detail and reference actions | chat/ArtifactController paged source and SAF save | Boards and context handoff |
| M09 | ComposerView growing editor, mention, dictation, attachments | chat/ChatScreen text and send | Upload, speech, mentions, keyboard dismissal |
| M08–10 | ChatView ResourceContextSheet quick reads and message sequence | chat/ChatViewModel to v2 adapter only | Touch selection, removal, durable ownership |
| M09, M13, D-043.1–5 | ChatView Auto and per-Bot Session, model settings and management | chat/ChatViewModel text only | Target picker, manual vs inherited, invalidation and management |
| M09, M14 | MessageBubble reply, forward, DiscussionChannelView topic hierarchy | chat/ChatScreen grouped bubbles, typing and deleted states | Reply, forward, topic, Session attribution |
| M10, D-042, #951 | ChatModel captures send, review before grant, preserve subsequent input | ChatViewModel and data/submissions disk outbox | Edit ownership, policy changes, process restart, identity switch |
| M11, M16 | ActivityView, ApprovalSheetView, PushApprovalLoader, approval and elicitation cards | CheersApp lacks approval routes | Permission-checked review, delivery failure and notification routing |
| M12, M15, #949 | AppShellView resume and ChatView history | ChatViewModel WS catch-up and list resume | Missing-channel handling, visible final reads and retained anchor |
| M02 | AgentsView, BotDetailView, BotAccessView and onboarding | CheersApp lacks Fleet | Host and Bot administration |
| M02 | FriendsView relationships and DM entry | conversations DM list only | Invitations and contact operations |
| M02 | SettingsView, TwoFactorSettingsView, PasskeySettingsView | settings/SettingsScreen profile and logout | Account security and device sessions |
| M08 | ScheduledMessagesView scheduled items | chat/ChatScreen lacks scheduling | Schedule and manage |

D-070 records the earlier text-only scope. Validate each new input through
production UI separately. D-043 prohibits guessing from child messages.
D-055 requires visible final reads even where clients mark on entry.
M17 is deferred. For each page compare matching data, light/dark, large type,
long text, loading, empty, offline/error, retry, IME and system Back.

## Evidence

#949 has prior Gateway deduplication evidence. D-043.5 external execution
remains open. #951 has prior controlled cancellation and scripted Gateway
evidence. Neither establishes this revision, physical devices or providers.

## Implementation and remaining work

The table above records the initial audit. The following statuses distinguish
production entry points from automated coverage. Paths below are relative to
the Android UI package unless indicated otherwise.

| Cases | Android changes and visual checks | Evidence and remaining work |
|---|---|---|
| M01 | Login continues to use the native password flow. Debug has a distinct application ID. | Controlled login through the installed APK. Registration, recovery, OAuth and step-up remain open. |
| M02 | CheersApp, MobilePages and MobileViewModel add a five-item bottom bar, Activity inbox, Fleet lists, Friends and device sessions under Settings. | Shell exercised. Verify badge freshness, independent stacks, host/Bot management, invitation, blocking, DM and device revocation on live accounts. Fleet administration and account security are partial. |
| M03–07 | ConversationsScreen, ConversationActions and ConversationsViewModel combine previews, search and scopes. Add workspace, channel and DM creation, mute, leave and read. | UI passed for filters, preview and returning from chat with search retained. Verify mutations, title cycling, route replacement and missing-channel fallback. |
| M08 | ChannelTools adds toolbar search and members. ArtifactLibrary hands a selected resource to the composer. | Search and members preserve the draft in UI tests. Verify artifact selection and paging on live data. Boards, task claims, remote workspace and channel settings remain incomplete. |
| M09–10 | ChatScreen, ComposerActions and ComposerTools add options, mentions, reply, file selection/upload, context by verb or sequence and removable selections above the editor. | Controlled UI covers reply and mentions in the request, Plan selection and a later Cost selection. Verify Android document picker, real storage, upload errors, long labels and sequence input. Text is still required. Dictation remains open. |
| M09, M13, D-043 | Manual Session and Auto, Bot-specific choices, Session management and model controls in ComposerTools. ChatViewModel checks a selected Session before sending. | UI verifies the selected ID on the wire and the retained target. Verify management, closed Sessions and model mutations on Gateway. No inferred inheritance from child messages. The current Android history projection lacks an authoritative source Session. |
| M09, M14 | ChatScreen and theme/Theme use neutral grouped bubbles, header actions and a bottom-aligned short timeline. | Compare below. Android retains system Back and Material controls. Sender fallback and reconnect status differ in the fixture. Discussion hierarchy, forwarding and full attribution remain open. |
| M10, #951 | ChatViewModel and data/submissions bind drafts to server, user and channel. Each edit and selected reference has an owner. Reconcile from the saved submission even after an identical retry. | See recovery tests below. Legacy records without ownership preserve ambiguous input. Verify abrupt termination during a disk write and separate server changes on hardware. |
| M11, M16 | Activity shows invitations and approval options with confirmation and response state. | Live permission denial, delivery failure, inline cards, elicitation and notification routing remain unverified or incomplete. |
| M12, M15 | ChatScreen reports visible final messages while resumed. History and recovery use the existing channel model. | The v1 read endpoint marks current time. Exact sequence and durable scroll restoration across process death remain open. Verify background notifications separately. |
| M08 scheduled | No scheduled-message manager added. | Implement scheduling and management against the existing API. |

The iOS recovery UI is a test host. The extra controls, counters and release
button are excluded from Android production code. These captures show equivalent
synthetic messages at similar portrait aspect ratios. They do not certify every
production surface. Keyboard visibility and platform chrome differ.

| State | iOS simulator | Android emulator |
|---|---|---|
| Lost response, real Gateway and scripted Agent | <img src="evidence/ios-gateway.png" width="200"> | <img src="evidence/native-gateway-recovery.png" width="200"> |
| Later draft | <img src="evidence/ios-delayed.png" width="200"> | <img src="evidence/submission-delayed-receipt.png" width="200"> |
| Consent retry | <img src="evidence/ios-consent.png" width="200"> | <img src="evidence/submission-consent-retry.png" width="200"> |
| iOS relaunch and Android fresh ViewModel | <img src="evidence/ios-relaunch.png" width="200"> | <img src="evidence/submission-fresh-screen-recovery.png" width="200"> |
| Android-only checks | [Chats](evidence/chats-all.png) | [Session and context](evidence/submission-session-context.png) |

Full light/dark, large type, accessibility, IME, long content, empty, offline
and retry sweeps across these pages remain pending.

## Verification on December 30, 2026

macOS arm64, JDK 17.0.17, Gradle 8.11.1, API 35 ARM emulator
(1080 × 2400), Xcode 27.3 and iOS 27.3 simulator. Run from the repository root.
Set ANDROID_SERIAL to the dedicated emulator. Native Gateway runs require
DATABASE_URL for a disposable worktree database with database creation rights.
The test creates a child database and a synthetic member. Set RUNNER_TEMP and
CHEERS_IPHONE_ID to the dedicated build directory and simulator for iOS.
Run one installation at a time.

```sh
gradle --offline -p apps/android :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug
gradle --offline -p apps/android/protocol-tests test
python3 tools/android-draft-restart.py
cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e fault_proxy_forwards_once_and_never_fabricates_receipt_proof
CHEERS_NATIVE_CLIENT=android cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e -- --ignored --nocapture
xcodebuild -project apps/ios/Cheers.xcodeproj -scheme Cheers -disableAutomaticPackageResolution -destination "id=$CHEERS_IPHONE_ID" -derivedDataPath "$RUNNER_TEMP/cheers-ios-debug" -parallel-testing-enabled NO -only-testing:CheersUITests/SubmissionRecoveryUITests ARCHS=arm64 CODE_SIGNING_ALLOWED=NO test
xcodebuild -project apps/ios/Cheers.xcodeproj -scheme Cheers -disableAutomaticPackageResolution -destination 'generic/platform=iOS Simulator' -derivedDataPath "$RUNNER_TEMP/cheers-ios-debug" ARCHS=arm64 CODE_SIGNING_ALLOWED=NO build-for-testing
CHEERS_NATIVE_CLIENT=ios cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e -- --ignored --nocapture
```

| Check | Result |
|---|---|
| Debug APK, instrumentation APK, JVM, protocol and lint | Built. 46 app and 11 protocol tests passed. Lint reported 0 errors and 45 warnings. See app/build/reports and protocol-tests/build/reports. |
| Android connectedDebugAndroidTest via native fixture | 13 passed, 0 skipped. Includes a new ViewModel and disk outbox, separate Activity recreation, login change, policy change, 409 refresh, cancellation, byte-equivalent retry and identical retyped draft. See app/build/outputs/androidTest-results/connected/debug. |
| Installed debug process death, controlled HTTP | Background PID 7337 killed under debug UID, restarted as 7716, then force-stopped and relaunched as 7857. One POST, original receipt lookup, later draft and Plan retained. Submission 01a2c71e-b52b-7e24-a8ee-c486eaa52993. This is separate from the live Gateway fixture. |
| iOS recovery | 3 XCTest cases passed after scoping cancellation to each fixture request. No production iOS changes. |
| Physical MEIZU 20, Android 16 | Earlier build installed, six of eight passed. Shell and Gateway cases reported no Compose hierarchy. Latest USB installation returned INSTALL_FAILED_USER_RESTRICTED before tests. Repeat with device approval and foreground access. |
| Gateway | Fault proxy test passed. Both native clients recovered after a dropped response with one POST, receipt, message, completed Turn and scripted Agent result per run. Storage unavailable in this fixture. |

| Platform | Submission | Message | Turn | Execution |
|---|---|---|---|---|
| Android | 01a2c751-1311-7f01-ac1c-94b465ed9542 | 1e5eaf20-34c9-45b6-b287-f96704cad3a2 | 5cabbc53-98cd-4cdf-ac70-3f026947fe0f | a6fe962a-ffe9-474b-ac8e-259b6ae5a7ba |
| iOS | 01a2c718-a687-7f1d-be02-e9e534bc1a61 | 46d1f4b0-3d2c-41ac-bb4f-ae0be923ace4 | 4ecac7d8-8b58-4167-83db-9025a7fbb68c | 931c565e-5da8-480f-a387-57bd2ca3766d |

The follow-up review reran Android JVM, lint and all 13 emulator cases
against the rebuilt Gateway. The HTTP suite exercised domain refusals, delayed
receipt visibility behind the admission lock and notification backlog draining.
The iOS simulator, process kill and protocol results above come from the earlier
run. The follow-up used Swift SubmissionChecks and the API adapter checks.

**#949 remains partial.** These traces cover committed response loss. Concurrent
duplicate submissions and recipient notification counts still need independent
verification on this revision. **#951 remains partial.** Controlled Android
ownership and consent checks passed. Real storage, hardware, complete Session
and reading-position recovery and D-043.5 external execution remain open.
No paid Provider was invoked. That run requires explicit authorization and budget.
