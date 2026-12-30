# iOS durable message submissions

Foundation-only Swift package owned by the iOS client. Transport structure comes from `packages/cheers-contracts`; this package owns local pending-send persistence and recovery, not business routing or Agent context management.

Each server/account/channel has one unresolved slot. Persist the generated ProtoJSON bytes, UUIDv7 and original draft before network I/O. Retry those exact bytes. Automatic recovery stays inside the active send operation; explicit recovery can bind the saved ID so later metadata cannot be consumed accidentally. Duplicate/late acknowledgements cannot erase a later send. Lookup `SUBMISSION_UNKNOWN` permits retrying the original ID; permission failures, transport failures and malformed responses cannot create a new send. Persist a validated COMMITTED receipt before fetching the message projection; a missing projection never erases commit proof or triggers another POST.

Definitive validation/consent refusals retain the draft and refusal across relaunch. Explicit reviewed retries preserve the request. An explicit edited send can replace a definitively refused request with a new UUID. Unknown outcomes and committed requests cannot use that path. Deletion/expiry are persisted; only an explicit dismissal permits a reviewed new send. Conflicts remain blocked for investigation.

Records contain message text, reference/attachment IDs, original draft and safe refusal data. They contain no bearer/refresh tokens. Files live in private Application Support, are excluded from backup, and use complete file protection on iOS. They remain account-scoped across authentication renewal/sign-out so an uncertain send is not forgotten; another account/server cannot access them through the coordinator. Confirmed account deletion removes that server/account partition and prevents in-flight requests from recreating it. A failed or corrupt store blocks sending rather than silently reverting to memory-only behavior.

`APIClient` maps the existing composer DTO to generated v2 types, performs authentication renewal through the existing callback, and fetches the committed `MessageDto` through the permission-checked v1 projection read. It never falls back to a v1 POST. Selected message references retain their Int64 sequence outside the legacy Double-based JSON presentation model and encode it exactly in `params_json`; optional v2 reference metadata and supplementary prompt text remain readable. `ChatModel` recovers on channel attachment and resubscription, reconciles by message ID, preserves text edited while waiting, and exposes Check/Retry or terminal Dismiss actions through shared controls. Consent retry uses the saved request, preserving its original session, reply, context and attachments. Recovery of unopened channels is deferred until channel entry.

```sh
swift run --package-path apps/ios/SubmissionCore SubmissionChecks
python3 apps/ios/SubmissionCore/tools/check_api.py
```

The first command exercises the actual persistence/coordinator with scripted transports. The second compiles the actual iOS networking/DTO sources and runs URLSession stubs for lost responses, v2 URL construction, projection fetching, consent, forwarding and context. It reads the existing Foundation TimeFormat declaration from Theme for this macOS harness; it does not replace production models. Full iOS app/test-bundle compilation and simulator execution remain in the iOS CI job and require Xcode. These portable checks do not prove UI layout, VoiceOver or physical-device behavior.

SwiftProtobuf is pinned to 1.33.3, matching the generated contracts. The app's pinned LiveKit 2.15.2 declares SwiftProtobuf >=1.31.0, so that range admits this version; simulator CI must validate the complete dependency graph.
