# Host pairing and iOS validation

Baseline `bc08bd0b`. This review covers the [host contract](../../arch/CONNECTOR_HOSTS.md#tracking-a-pairing), Web and desktop onboarding, iOS Fleet and chat. Screenshots use synthetic codes with no corresponding gateway credential.

## Why the flow changed

The previous wizard watched Bot presence. A second computer could appear connected before using its code. The gateway now matches both live sockets to the active host, and clients watch the host issued for that setup. A code can be redeemed before the second socket arrives. During that gap, the device is connecting. A failed poll gives no new evidence of connectivity.

```text
choose bot and agent → pending → redeemed, connecting → online → open chat
                        │                  │              ↕
                        ├─ expired         └─ standby    offline
                        └─ cancelled
```

Redeeming a code switches the old active device to standby. Cancellation and redemption compete for the same database row. Cancellation after redemption returns 409 and preserves the device. Deploy the gateway before updating clients. No migration or connector upgrade is needed.

## Evidence

| Check | Result |
|---|---|
| Gateway | 566 library tests passed. The PostgreSQL and authenticated WebSocket test `pairing_tracks_the_new_host_and_cancel_cannot_revoke_a_live_host` passed on a new sqlx test database. It covers cancelling a code, device takeover, a late cancellation and the interval between socket connections. |
| Web | 1,253 Vitest tests passed. Type checking, production build and design-system checks passed. Nine Chromium page-structure scenarios passed with API fixtures, including temporary status failure, recovery and the selected Bot's DM request. |
| iOS | 68 CheersTests passed on iPhone 17 simulator, iOS 27.3. Tests include device selection, expiry, cancellation, connection loss, search targets, scroll decisions, consent presentation and preserving edited drafts. |
| QR interoperability | Imported both full simulator screenshots into the desktop dialog in Chromium. Each decoded to the exact original synthetic code, waited for confirmation, and supported paste after camera failure. URL payloads were rejected. |
| Tooling | Rust formatting and integration test compilation passed. Normal Clippy completed with 202 warnings on unchanged lines. Treating every warning as an error failed. The isolated gateway image was rebuilt without cache and the recreated service passed its health check. |

[Web wizard](web.png) · [Desktop QR import](desktop.png) · [iPhone light](ios.png) · [iPhone dark, largest accessibility size](ios-accessibility.png)

The initial accessibility preview split Share and Copy mid-word. The final panel stacks the actions at accessibility sizes and shows the QR immediately. The screenshot captures the first viewport. The simulator used a separate preview app with an isolated URL session. Hardware camera permission in signed Tauri, physical phone-to-Mac scanning, VoiceOver, long-list scrolling with a live keyboard, push deep links and production agent login remain unverified.

## Complexity

Physical lines include the new helper files. Peak complexity is the largest function score within each group. TypeScript uses the ESLint complexity rule. Swift uses Lizard 1.26.2 with cognitive and duplicate extensions. Compare within each row because the parsers treat expressions differently.

| Source group | Lines before → after | Peak cyclomatic before → after | Peak cognitive before → after |
|---|---:|---:|---:|
| Web wizard, instructions and pairing hook | 835 → 563 | 51 → 34 | unmeasured |
| Desktop manager, pairing dialog and QR helpers | 1,018 → 1,129 | 24 → 23 | unmeasured |
| iOS onboarding and connection model | 639 → 425 | 7 → 8 | 8 → 7 |
| iOS Fleet (AgentsView) | 625 → 557 | 16 → 17 | 22 → 13 |
| iOS ChatView and ComposerView | 2,446 → 2,431 | 29 → 24 | 25 → 25 |

The main Web wizard uses three local state hooks, down from 16. The iOS onboarding view uses five state declarations, down from 16. Both now delegate connection transitions to a dedicated model. The desktop group grew with local image decoding and camera lifecycle management. Swift duplicate rates stayed at zero in onboarding and Fleet, and changed from 1.62% to 1.61% in chat. The proposed complexity ceiling of 10 remains unmet outside iOS onboarding. The next candidates are the Web selection form, the desktop manager, Fleet detail rendering and the chat timeline row. There is no measured first-connection time or real-user success rate yet.

## Follow-up after `17e4372a`

Changing computers previously discarded the local Bot and agent selection. The wizard now carries both choices into remote setup. A retry in the desktop pairing dialog resumes installation, saving or launch from the last successful step because redemption consumes the code. Closing the dialog discards in-memory progress. A standby Mac offers host management even when its bridge is offline.

| Source group | Lines before → after | Peak cyclomatic before → after | Peak cognitive before → after |
|---|---:|---:|---:|
| Web wizard, instructions and pairing hook | 563 → 481 | 34 → 10 | unmeasured |
| Desktop group above plus LocalHostSetup and localHostConnection | 1,323 → 1,367 | 23 → 10 | unmeasured |
| iOS ChatView and ComposerView | 2,431 → 2,425 | 24 → 17 | 25 → 16 |

The desktop measurement includes the retry logic moved into localHostConnection. On iOS, the timeline row now takes a typed bubble model and exposes day separators as accessibility headings. Fleet and chat still exceed the proposed cyclomatic ceiling of 10.

All 1,258 Vitest tests, 11 Chromium scenarios and 70 simulator tests passed. Type checking, design-system checks and the Web production build passed. Chromium used simulated Tauri commands and gateway responses for the new handoff, cancellation and standby checks. Physical scanning and VoiceOver remain unverified.

## Repeat the critical checks

Use a local development PostgreSQL URL with permission for sqlx to create temporary databases. Supply isolated loopback origins for Playwright using `INTEGRATION_BASE_URL` and `E2E_GATEWAY_URL`. Run each group in its own directory.

```sh
(cd server && cargo test --lib && cargo test --features integration --test task_acceptance_ws pairing_tracks)
(cd frontend && pnpm test && pnpm typecheck && pnpm design-system:check && pnpm build)
(cd frontend && pnpm exec playwright test page-structure)
xcodebuild test -project apps/ios/Cheers.xcodeproj -scheme Cheers \
  -destination 'platform=iOS Simulator,name=iPhone 17' -only-testing:CheersTests
```
