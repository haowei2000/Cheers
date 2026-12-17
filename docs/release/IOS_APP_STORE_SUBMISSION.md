# iOS App Store Submission Packet

This packet is the release owner’s source of truth for the official Cheers iOS
app. Complete the owner-only fields immediately before submission; do not put
review credentials, passwords, tokens, or private server addresses in Git.

## Public URLs

| App Store Connect field | Production value | Verification |
| --- | --- | --- |
| Privacy Policy URL | `https://www.tocheers.com/privacy.html` | Opens without sign-in, including on mobile |
| Support URL | `https://www.tocheers.com/support.html` | Opens without sign-in; `tocheers@icloud.com` is monitored |
| Privacy contact | `tocheers@icloud.com` | Mailbox is monitored |

The iOS login and Settings screens link to the first two URLs. Do not submit
until the deployed domain serves these exact paths over HTTPS and the mailbox is
live.

Also verify both `tocheers.com` and `www.tocheers.com` serve
`/.well-known/apple-app-site-association` without a redirect, with
`Content-Type: application/json`, and with
`8M272Q9TAD.app.cheers.ios` under `webcredentials.apps`.

## App Privacy questionnaire

Answer for the official hosted service and every SDK included in the submitted
archive. The current iOS target has no analytics or advertising SDKs. Sign in
with Apple uses Apple's system AuthenticationServices framework. Data below is collected by the Cheers service, linked to the user,
used for **App Functionality**, and **not used for Tracking**:

| Apple data type | Data | Why |
| --- | --- | --- |
| Contact Info | Email Address; Name | Account identity and support |
| User Content | Other User Content; Photos or Videos; Audio Data | Messages and files a user chooses to upload |
| Identifiers | User ID | Authentication, workspace authorization, account operations |
| Device ID | APNs device token and device name | Notification registration, only after permission is granted |
| Diagnostics | Other Diagnostic Data | Service reliability and security logs linked to the account when needed to investigate an incident |
| Other Data | Other Data Types | IP-derived rate-limit/security records and authenticated session records |

### iOS system permissions in the current source

| Permission | Current use | Release decision |
| --- | --- | --- |
| Notifications | Optional approvals, mentions, direct-message and invite alerts | Keep optional; request only after sign-in, never gate core use on it |
| Camera | The bundled LiveKit/WebRTC stack references camera APIs for user-initiated video sharing | Keep `NSCameraUsageDescription` even when the current UI does not request camera access; Apple validates linked SDK APIs and rejected build 1 with `ITMS-90683` when the key was absent |
| Photo Library | Profile avatars use the system `PhotosPicker`; files may also contain user-selected images | Keep the picker scoped; `PhotosPicker` does not require broad library access, so do not add `NSPhotoLibraryUsageDescription` unless the implementation changes |
| Microphone | Voice channels and composer dictation, only after the user starts either feature | Keep `NSMicrophoneUsageDescription`; denial must leave text chat usable |
| Speech Recognition | Local Apple Speech fallback for composer dictation when no server adapter is configured | Keep `NSSpeechRecognitionUsageDescription`; request only when dictation is started |
| Location, Contacts, Calendar, Bluetooth, Health, Tracking | Not used | Do not add the corresponding purpose strings or entitlements |

Network access is not an iOS consent dialog. The app communicates with the
configured Cheers server over HTTPS/WSS; the only HTTP exception is loopback
development. It does not have iOS-level permission to control the user’s phone,
camera, microphone, or files outside its own sandbox.

Before submission, release owner must reconfirm this list against the final
binary and production services. The current privacy manifest includes photos or
videos and audio data because users can upload images, join voice channels, and
dictate a draft. If a crash reporter, analytics SDK, advertising SDK, payment
SDK, or new provider is added, update both the App Privacy questionnaire and
`website/privacy.html` first.

### Export compliance

The current submitted client uses HTTPS/WSS, Apple Keychain, and linked
LiveKit/WebRTC standard transport/media cryptography. LiveKit E2EE is not
enabled and no proprietary protocol is configured. App Store Connect rejects
`ITSAppUsesNonExemptEncryption = YES` unless an `ITSEncryptionExportComplianceCode`
from approved App Encryption Documentation is also embedded in `Info.plist`, so
`Info.plist` declares `ITSAppUsesNonExemptEncryption = NO` for standard-encryption
exemption until any non-exempt encryption or French/CCATS filing is added.

Before submitting the build, complete the App Store Connect encryption
questionnaire and attach the resulting app encryption declaration to the beta
build. If Apple determines that the exact binary and territory set require no
documentation, record that evidence in the release ticket, change the key to
`NO`, and update both CI assertions in the same commit. Distribution in France
may require a French declaration for industry-standard cryptography not
provided solely by Apple's operating system. Re-open the determination when
LiveKit/WebRTC is upgraded, E2EE/Room encryption is enabled, another crypto SDK
is linked, or the distribution territories change.

The unsigned Release CI build and the signed-archive release job both verify
the conservative key. The signed job also verifies production APNs, Sign in
with Apple, the application identifier, associated-domains entitlements, and
the packaged privacy manifest before upload. A build declaring non-exempt
encryption cannot enter external beta review until its encryption declaration
is attached.

### User-generated and AI-generated content

The gateway rejects high-confidence severe-abuse text in the shared domain
write path, including human, scheduled/integration, direct bot, and finalized
streamed bot messages. The app also provides message/user reporting, user
blocking, an administrator report queue, and published support contact details.
The public service follows [the moderation runbook](../ops/CONTENT_MODERATION.md).
Do not open a public link until a primary and backup moderator have completed
the synthetic report/block/resolution drill and accepted a sustainable,
documented queue-review cadence. Public support copy must not promise a fixed
response time that the assigned team cannot meet.

### External AI and remote-operation release gate

Cheers can forward channel content to an external agent selected by a workspace
owner. Apple requires clear disclosure and explicit permission before personal
data is shared with a third-party AI. Before enabling an external agent in a
channel with personal data, obtain and record participant consent, identify the
agent/provider, link its terms, and state the data scope. This is a release
implemented as a versioned per-user/channel/bot consent. The gateway enforces it
at dispatch time and iOS lets the user review or revoke it in Settings.

The iOS client retains urgent lock-screen Approve / Deny actions. Both require
device authentication, the action label says it approves a remote action, and
the APNs alert warns users to approve only recognized requests. The gateway
still verifies the owner/designated-approver role and pending request before it
relays a decision. In-app approval shows the command/diff, warns of remote
impact, and requires a second confirmation. Keep the remote-operation policy at
`https://www.tocheers.com/remote-operations.html` publicly available and link
it from the release website.

## App Review Information

The iOS app offers first-party username/email and password authentication plus
Sign in with Apple on official gateways that advertise a complete Apple server
configuration. Self-hosted gateways without the official private key remain
password-only. Review must cover both paths and in-app account deletion.

In App Store Connect, provide a non-expiring review account and exact setup
instructions in **App Review Information**:

```text
Review account username/email: [create immediately before submission]
Review account password: [enter only in App Store Connect]
Server URL: https://www.tocheers.com/api/v1
Steps: Open the app, keep the prefilled server URL, sign in, open a channel,
send a message, and open Settings > Sign in with Apple / Delete account /
Privacy Policy / Help & Support. A separate Apple reviewer account may also use
the native Sign in with Apple button on the official server.
```

The review account must have ordinary-member permissions, access to a populated
test workspace/channel, and no MFA, IP allowlist, invite, or email-verification
step that blocks Apple reviewers. Do not include a production administrator
account or any real user data. Describe any test-only bot or privileged feature
in review notes with precise steps.

Create a second non-expiring ordinary-member account in the same synthetic
workspace for direct messages, voice, report, and block testing. Preload one
multi-member channel, a short synthetic history, one safe attachment, one
available test agent, and one pending approval. Verify both accounts immediately
before submission; neither may require MFA, an expiring invitation, passkey,
SMS/email code, IP allowlist, or manual approval.

### TestFlight test information

Use the following source copy in App Store Connect and update it when the build
scope changes:

**Beta App Description**

> Cheers is a collaboration app for people and AI agents. Users can create
> workspaces and channels, exchange messages and attachments, participate in
> voice conversations, and review AI-generated actions with explicit approval
> controls.

**What to Test**

> Please test account creation and sign-in, Sign in with Apple, workspace and
> channel management, direct messages, attachments, message reporting and user
> blocking, voice channels, dictation, push notifications, and account deletion.
> External AI agents are available only in the prepared review workspace.

The release owner must also fill Feedback Email, reviewer contact name/email/
international phone, both review credentials, and exact Review Notes in App
Store Connect. These owner-only values must not be committed to Git.

Suggested Review Notes (replace the account placeholders in App Store Connect):

```text
The production server is selected by default; no custom server configuration is
required. Use the supplied reviewer account to access all core features. A
second account is provided for direct messaging, voice calls, reporting, and
blocking tests. Camera, microphone, and speech recognition permissions are
requested only after the reviewer explicitly starts the corresponding feature.
Account deletion is available under Settings > Account > Delete Account.
Messages can be reported and their senders blocked from the message context
menu. External AI agents are enabled only in the prepared review workspace.
```

### Release metadata and archive identity

- App ID / bundle ID: `app.cheers.ios`.
- The current public-beta release line uses `MARKETING_VERSION = 1.0.2`; increment
  `CURRENT_PROJECT_VERSION` for every App Store Connect upload.
- `Info.plist` must reference `$(MARKETING_VERSION)` and
  `$(CURRENT_PROJECT_VERSION)` rather than carrying an independent version.
- Validate the signed archive's application identifier, production APNs
  entitlement, Sign in with Apple entitlement, and associated domains before
  upload. The unsigned CI build cannot prove distribution signing.
- The target intentionally supports iPhone and iPad. CI runs the accessibility
  UI bundle on both device families; the release owner must still smoke-test the
  signed candidate on a physical iPhone and iPad in portrait and landscape.

## External TestFlight rollout

1. Create an internal group and complete the signed-build smoke test.
2. Add the build to an external group and submit the first build for TestFlight
   App Review. Do not create the Public Link before approval.
3. Start the Public Link at 100 testers, filtered to the iOS versions and device
   families exercised by the release candidate. Raise the limit only after the
   moderation queue, crash rate, attachment storage, LiveKit traffic, and agent
   spend have been reviewed.
4. Record the build's 90-day expiry and schedule a replacement decision 14 days
   before expiry. TestFlight must not be used as a permanent substitute for App
   Store distribution.
5. Disable the Public Link immediately if moderation coverage, reviewer access,
   production authentication, or the core service becomes unavailable.

## Security release gate

Block submission until all items below are evidenced for production:

- HTTPS and WSS are enforced at the public gateway; iOS now rejects non-local
  `http://` server URLs so credentials cannot be sent over a clear-text remote
  connection.
- `CORS_ALLOWED_ORIGINS` is set to the exact production frontend origin, not a
  development fallback.
- Production secrets are unique and held in a secret manager: administrator
  password, PostgreSQL password, JWT RS256 keys, `SECRET_STORE_KEY`, S3 keys,
  APNs `.p8` credentials, and email-provider credentials. No development
  credentials or private key is present in the image, repository, logs, or
  review notes.
- The legacy `JWT_SECRET_KEY`/HS256 migration path is disabled after all active
  tokens have been migrated or expired.
- For internet-facing bot connectors, ACP capability delegation is required and
  connectors use a minimal environment allowlist and bounded workspace roots.
- A release candidate has passed the gateway test suite and a real-device smoke
  test: login, logout, session expiry, websocket reconnect, a file upload and
  download, push opt-in/out, Apple sign-in/link/revoke, and direct account deletion.
- `tocheers@icloud.com` has an owner and a tested response process. Account
  deletion requests must be verified and tracked.

## Findings from the 2026-07-21 pre-release audit

The current codebase has meaningful controls: RS256 bearer-token authentication,
rate-limited login and registration, channel/file authorization checks,
gateway-proxied object storage, file response hardening, Keychain token storage,
and explicit CORS/WebSocket-origin controls. The two past M1 vulnerabilities
recorded in `docs/archive/SECURITY_REVIEW_M1.md` are fixed, but that review is historical
and must not be treated as a production sign-off.

The release-blocking risks are operational configuration and agent execution
boundaries, not an excuse for a compatibility shim: a weak or leaked production
secret, permissive CORS, absent TLS, retained HS256 secret, or an overly broad
connector environment would undermine the existing code safeguards. The gates
above are therefore required evidence before GA.
