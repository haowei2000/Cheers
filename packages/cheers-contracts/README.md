# Cheers Protobuf contracts

English · [中文](README.zh-CN.md) · [Contract index](../../docs/arch/README.md#contracts)

This package implements the agreed Protobuf and ProtoJSON toolchain. Public definitions stay with their owning module, starting at [v1 message submission](../../server/proto/cheers/chat/v1/messages.proto) and [v2 submissions](../../server/proto/cheers/chat/v2/README.md). Test-only types live under `proto/cheers/testing/v1`.

## Migration boundary

The v1 generated message describes the existing submission payload and does not replace its live decoder. The new `/api/v2/channels/{channel_id}/messages` boundary uses generated v2 types and ProtoJSON, with durable receipts and a separate lookup route. See the [v2 owner contract](../../server/proto/cheers/chat/v2/README.md) for limits and recovery semantics. The current Gateway handler still validates UUIDs, content, policy, permissions and routing. Its unit tests parse the shared fixtures and compare generated requests with the existing decoder.

Strict ProtoJSON rejects unknown request fields while the current Serde decoder accepts them. Explicit empty UUID strings are structurally valid Protobuf strings but rejected by the current endpoint. These differences are recorded in each fixture's `legacy_accept` value. Changing live parsing requires the agreed endpoint migration and version review.

The existing permission object uses `Struct` to preserve an absent policy versus an explicitly empty policy. Permission names and effects, including unsupported values, are validated by Gateway. Dynamic context and structured content preserve their current JSON representations through `Value`. These types do not provide authorization or resource access.

## Toolchain

| Consumer | Generator and codec |
|---|---|
| Rust | `prost-build` and `prost`, with `prost-reflect` for ProtoJSON |
| TypeScript | Protobuf-ES and its `fromJson` / `toJson` APIs |
| Swift | Apple SwiftProtobuf generator and JSON APIs |
| Kotlin / Java | Official compiler outputs and full Java runtime, with a descriptor-based string/boolean type guard before `JsonFormat` |

The initially proposed `pbjson` 0.9 failed the shared UTC-normalization fixture. Inspection also found its generated enum serializer rejecting unknown numeric variants. The reflection codec passes the same fixtures as the other three consumers. Kotlin's JsonFormat coerces numeric input into a string field, so the shared boundary guard rejects that coercion using generated descriptors. Neither adjustment changes the legacy endpoint.

Exact generator versions are in `tooling.json`, `package-lock.json`, `Cargo.lock` and `Package.resolved`. Gradle locks runtime dependencies and verifies artifacts against checked-in checksums. Compiler archive checksums are pinned for Linux x86_64 and macOS arm64/x86_64. Other generation hosts are not yet supported.

## Reproduce sources

Use Node 22, Rust with Cargo, Python 3 and a working Swift toolchain. Generation needs Swift on the host. Normal consumer builds use committed generated sources. The package exports `@cheers/contracts/chat/v2` for Web consumers, with the same pinned Protobuf-ES runtime; browser bundling does not run generators.

From the repository root, run these commands.

```sh
npm ci --ignore-scripts --prefix packages/cheers-contracts
python3 packages/cheers-contracts/tools/contracts.py prepare-protoc
python3 packages/cheers-contracts/tools/contracts.py prepare-swift
python3 packages/cheers-contracts/tools/contracts.py generate
python3 packages/cheers-contracts/tools/contracts.py check
```

`generate` replaces the package's generated directory only after all generators succeed. Do not edit that directory manually. `check` regenerates into a temporary directory and compares complete file sets and content hashes, including additions and deletions. The JSON-formatted `buf.gen.yaml` is valid YAML and keeps its output paths readable by the generation driver without an additional YAML dependency.

The `.proto` files define transport structure. SQL migrations define storage. Native state and business models retain explicit adapters. Preserve existing `json_name` spellings, including camelCase Bridge exceptions. Do not switch a legacy numeric JSON field to ProtoJSON's string int64 representation without a reviewed migration.

## Validate

```sh
python3 packages/cheers-contracts/tools/contracts.py test rust
python3 packages/cheers-contracts/tools/contracts.py test typescript
python3 packages/cheers-contracts/tools/contracts.py test swift
python3 packages/cheers-contracts/tools/contracts.py test kotlin
python3 packages/cheers-contracts/tools/test_contracts.py
cargo test --locked --manifest-path server/Cargo.toml --lib protojson_contract_tests
```

Kotlin tests require JDK 17 and Gradle 8.11.1 on PATH. The Swift fixture executable uses Foundation and the generated Swift runtime, allowing it to run without an XCTest SDK. The fixtures test canonical JSON values, not JSON property order.

The shared corpus covers missing/null/empty inputs, Session and reply IDs, policy presence, context, legacy field names, timestamps, int64 boundaries, enum values and rejected inputs. The test-only sample does not add fields to production responses.

## Compatibility and CI

`buf.yaml` enables STANDARD lint and FILE compatibility, including JSON compatibility. `compatibility/initial-v1.binpb` retains the initial v1 descriptor baseline; `initial-v2.binpb` adds the first v2 request/receipt/error schema. Keep it when adding new supported baselines. Do not regenerate baselines to silence a breaking change.

```sh
python3 packages/cheers-contracts/tools/contracts.py breaking packages/cheers-contracts/compatibility/initial-v1.binpb
python3 packages/cheers-contracts/tools/contracts.py breaking packages/cheers-contracts/compatibility/initial-v2.binpb
python3 packages/cheers-contracts/tools/contracts.py breaking '.git#ref=<reviewed-ref>'
```

The contract workflow checks reproducibility, the retained baseline, the PR base where available, all four codecs and Android compilation/unit tests. The main CI path map selects Gateway, Web and iOS on schema, generator or fixture changes. Android independently runs on those inputs and Android source changes. The first adoption cannot compare with a pre-existing `.proto` baseline and explicitly reports that condition.

Gateway business checks remain in the existing integration workflow. [D-043.1–5](../../docs/testing/README.md#session-reply) still require actual clients, dispatch and recovery evidence. Serialization fixtures and parser tests do not establish mobile parity. iOS and Android now integrate v2 through platform-owned durable outboxes; Android consumes this package as an included JVM build. Response readers permit additive fields while request readers remain strict. Android APK size evaluation, physical-device behavior and live migration remain outstanding.

## Further coverage

| Boundary | Current status |
|---|---|
| Message-send request | v1 compatibility fixtures; v2 generated request, receipt and error types; shared four-language fixtures and Gateway behavior tests |
| Responses, errors and realtime events | Inventory and migrate per owner, retaining current formats until reviewed |
| Bridge | Existing frozen fixtures remain the approved compatibility baseline |
| MCP and resource tools | Preserve existing scope contract and resolve D-056 before changing permission semantics |
| Shared component data | Migrate serializable properties and actions as component contracts are specified |

The agreed destination covers all interfaces. This package establishes the generation foundation and the v1/v2 message submission contracts. It does not claim that every existing interface has migrated.
