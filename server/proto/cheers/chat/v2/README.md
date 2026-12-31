# Message submission v2

English is authoritative · [中文](README.zh-CN.md) · [Generated consumers](../../../../../packages/cheers-contracts/README.md)

[submissions.proto](submissions.proto) owns transport structure. The [HTTP adapter](../../../../src/api/v2_messages.rs) validates requests; the [message domain](../../../../src/domain/messages.rs) owns authorization and dispatch; [submission storage](../../../../src/domain/message_submissions.rs) owns receipts. SQL storage is defined by [migration 0153](../../../../migrations/0153_message_submissions.sql). Existing v1 routes retain their decoder and response format. iOS and Android use generated v2 types and platform-owned durable pending-send coordinators. Web has a [tested generated-type adapter](../../../../../frontend/src/api/messageSubmissionContract.ts), plus a [durable browser outbox and cross-tab coordinator](../../../../../frontend/src/lib/submissions/README.md). Web send callers now use the shared v2 coordinator with recovery UI and explicit consent; v1 reads remain unchanged.

## Request and receipt

Authenticated `POST /api/v2/channels/{channel_id}/messages` consumes `application/json` using ProtoJSON. Supply a client-created UUIDv7 `submission_id` and exactly one `text` or `forward` body. Optional UUID fields must contain valid UUID strings when present; explicit null is rejected. An absent `context_prompt` differs from a present empty string. ProtoJSON omits empty repeated fields and serializes int64 values as strings.

```json
{
  "submission_id": "019b6512-0000-7000-8000-000000000001",
  "text": {"content": "Review the plan"},
  "context_prompt": "Focus on mobile behavior",
  "context_refs": [{"uri": "cheers:plan", "label": "Current plan"}]
}
```

Generate the submission ID when preparing a send, persist it with the pending request, and keep both unchanged on retries. The illustrative ID above must be replaced with a current UUIDv7. `context_prompt` is supplementary prompt text; this does not introduce an Agent context-management subsystem. References resolve through existing Cheers URI/read operations. Invalid, inaccessible or oversized references reject the whole request. Their presence does not grant resource access. Duplicate references removed by existing target finalization also cause rejection rather than silent loss.

`forward` carries `source_channel_id`, optional `source_workspace_id`, and distinct `message_ids`. Gateway builds the authorized snapshot. `interaction` maps to the existing validated UI action contract. Reusing an accepted interaction invocation with another submission ID is a conflict during the existing invocation-key retention window. Use the original submission ID for recovery.

`turn_profile` and `turn_permissions.entries` use existing Turn policy names and effects; a custom policy requires its permission object. `extensions` declares namespace, string schema version and `payload_json`. No v2 extension handler is registered: unsupported namespaces reject the request. Embedded `params_json`, `input_json` and `payload_json` are JSON strings, avoiding protobuf.Value's double representation. Gateway validates embedded JSON and maps it explicitly to existing resource/action models.

A successful first commit returns **201**; replay returns **200** with the saved receipt. Receipt fields are `submission_id`, `message_id`, `submission_status: "COMMITTED"`, optional `accepted_targets` (Bot/Session/Turn IDs), and `accepted_at`. Empty target lists are omitted by ProtoJSON. COMMITTED confirms durable admission, not that an Agent started or completed. Targets are selected once and stored with dispatch intents. Replays do not resolve new targets or repeat notification scheduling.

## Limits and rejection

| Input | Limit |
|---|---|
| Entire request | 256 KiB UTF-8 bytes |
| Text content | 64 KiB, nonblank |
| Context prompt | 16 KiB |
| Context references | 16 |
| Reference label | 200 Unicode scalar values |
| Read params JSON | 8,000 UTF-8 bytes, object |
| Forwarded message IDs | 1–100, distinct |
| Extensions | 8; 16 KiB each; 64 KiB combined payload JSON |
| Embedded JSON nesting | 32 container levels |
| Interaction input | Existing action validation; JSON object, 20,000 bytes |

Errors use the generated envelope:

```json
{"error":{"code":"INVALID_ARGUMENT","message":"The request contains an invalid field.","violations":[{"field":"text.content","reason":"EMPTY_CONTENT"}]}}
```

Size violations use 413. Other invalid input uses 400; unsupported content type uses 415. Unknown fields reject under strict ProtoJSON. Authentication and current channel access apply to reads and replay. Generic errors do not reveal internal SQL, credentials or inaccessible resources. `AI_CONSENT_REQUIRED` preserves the existing review data in typed `ai_disclosures`; it does not grant consent. Middleware wraps authentication, extraction and timeout failures in the same envelope. Response request IDs remain available for diagnosis.

## Idempotency and recovery

The key is authenticated account + message-submission operation + UUID. Channel and request fingerprint must match. Canonical ProtoJSON determines the fingerprint, excluding `submission_id`; raw JSON strings remain exact input, including whitespace. Reusing a key for another channel or different input returns 409 `IDEMPOTENCY_CONFLICT`.

Only the following domain refusals on a message POST establish that admission
stopped before commit. The client can offer an explicit edit with a fresh ID,
or retry unchanged input under the saved ID. Match both status and error code.

| HTTP | Error code | Action |
|---|---|---|
| 409 | `BOT_UNAVAILABLE` | Remove the offline or unready mention, or retry later. |
| 404 | `REPLY_UNAVAILABLE` | Remove the unavailable reply target. |
| 403 | `REFERENCE_UNAVAILABLE` | Remove a reference unavailable to the sender or target. |

Generic access, missing-resource and conflict errors, malformed envelopes and
lookup failures never grant permission to replace a pending request.
Receipt lookup takes the same account and submission lock as POST before
checking visibility, reading the receipt and deciding expiry from database time.

An unseen UUID is admitted only within 24 hours before database time and 5 minutes after it, inclusive. Excess future skew returns 400 `CLIENT_CLOCK_AHEAD` as a field violation; an expired unseen ID returns 410 `SUBMISSION_EXPIRED`. Stored receipts are checked before age validation or target re-resolution. A database advisory transaction lock serializes the key. A process admission semaphore reserves connection-pool headroom for validation; startup uses half the pool capacity. Message, dispatch intents, receipt and notification job commit or roll back together.

`GET /api/v2/channels/{channel_id}/submissions/{submission_id}` returns a visible receipt with 200. No record within the admission window returns 404 `SUBMISSION_UNKNOWN`; that is **not proof that an in-flight request failed**. Retry the original request with its original ID. An absent expired ID returns 410. Never silently replace an ID while the outcome remains uncertain.

Keep the receipt while its message exists. First logical or physical deletion atomically removes the stored receipt content and message link, retaining account, submission, channel, fingerprint and timestamps as a tombstone. Deleted submissions return 410 `SUBMISSION_DELETED`. Repeated deletion does not restart retention. Hourly cleanup removes tombstones after 90 days; UUID age prevents subsequent admission of that old key. Account deletion cascades its records. Current channel access remains necessary to recover any result.

## Delivery and verification

A background job containing IDs only schedules notification attempts after commit. Its unique key prevents replay scheduling. Workers recheck mentioned users' access, await existing best-effort push transports, and use fenced leases and bounded attempts. Crashes can repeat an externally delivered nudge; this is not an exactly-once push guarantee. Existing push collapse behavior and message IDs support deduplication. No notification content is stored in the job. The existing dispatch worker owns Agent delivery and recovery.

The shared [fixture corpus](../../../../../packages/cheers-contracts/fixtures/protojson.json) runs through all four generated codecs. Gateway tests cover request validation, fingerprinting, UUID windows, concurrent retries with a small pool, rollback, logical/physical deletion, retention, revoked access, real HTTP errors, independent concurrent sends, notification scheduling and v1 coexistence. Run:

```sh
cargo test --locked --manifest-path server/Cargo.toml --lib v2_
cargo test --locked --manifest-path server/Cargo.toml --lib unseen_id_windows_are_exact
# Requires DATABASE_URL with permission to create isolated scratch databases:
cargo test --locked --manifest-path server/Cargo.toml --features integration --lib v2_receipt_lifecycle_in_postgres
cargo test --locked --manifest-path server/Cargo.toml --features integration --test message_submissions_http
```

Tests create `cheers_feat_session_*` databases and use the existing shared PostgreSQL. Do not start another infrastructure stack. iOS pending-send persistence and portable adapter/recovery checks are implemented under `apps/ios/SubmissionCore`. Simulator, physical-device and real-client/Agent recovery verification remain required. Android uses the same submission semantics with JVM persistence/HTTP tests and APK compilation; see its [implementation notes](../../../../../apps/android/app/src/main/java/com/cheers/android/data/submissions/README.md). Web callers now use v2 with browser persistence and recovery UI; see the Web-specific evidence below. Native live client/Agent acceptance remains separate.

`GET /api/v1/channels/{channel_id}/messages/{message_id}` returns the existing permission-checked message DTO for receipt reconciliation. It excludes deleted, secret and partial messages, reuses existing hydration, and adds no new message representation.

## Web adoption

The generated-type adapter, IndexedDB store, Web Locks coordination and scoped HTTP/projection adapter serve the channel composer, forwarding, desktop QuickPanel and resource actions through `api/messages.ts`. Channel entry/reconnect recovers pending sends; the UI preserves later text/Context edits and requires explicit consent review. Confirmed account deletion erases the captured account partition. There is no v1 POST fallback.

See the [browser implementation and verification notes](../../../../../frontend/src/lib/submissions/README.md). Unit and real Chromium/WebKit tests cover persistence, tab races, caller integration, consent changes, identity boundaries and responsive recovery UI using intercepted HTTP (25 browser scenarios per engine). The [live browser fixture](../../../../../frontend/e2e/README.md) checks real Gateway delivery to an authenticated scripted Agent, committed-response loss, reload recovery and identical replay with one Turn. CI requests Chromium/Firefox/WebKit on Linux; the initial Linux run passed all 25 Firefox scenarios. Local macOS Firefox cannot open its profile. Safari/Tauri WebView, macOS Firefox and external-model acceptance remain pending.
