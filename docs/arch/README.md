# Architecture Documentation

> **Language**: English | [中文](README.zh-CN.md)

[Documentation index](../INDEX.md) · [Decisions](decisions/README.md) · [Contracts](#contracts) · [References](#reference)

```mermaid
flowchart LR
    A["Product tasks and capabilities"] --> B["Domain rules and decisions"]
    B --> C["Module contracts and data definitions"]
    C --> D["Gateway, clients and integrations"]
    B --> E["Acceptance cases"]
    D --> F["Builds and verification evidence"]
    E --> F
```

<a name="layers"></a>

## Design layers and owners

L0–L11 index design responsibilities. The UI Pyramid uses its own numbering.

| Layer | Question | Owner and entry point |
|---|---|---|
| L0 principles, L1 product | Who uses each client and for what? | Product owns the [roadmap](../ROADMAP.md) and [capabilities](../product/CAPABILITIES.md) |
| L2 domain, L3 architecture | Which objects, rules and module boundaries apply? | Domain and architecture owners maintain the [glossary](../product/GLOSSARY.md), [execution model](BOT_EXECUTION.md) and [architecture](ARCHITECTURE_OVERVIEW.md) |
| L4 interaction, L7 clients | How do users navigate and act? | Design and client owners maintain the [design system](../../design-system/README.md), [mobile contract](../../design-system/mobile/INTERACTIONS.md) and [navigation](CLIENT_NAV_IA.md) |
| L5 data, L6 contracts | Who owns persistence, interfaces and state? | Producers own [migrations](../../server/migrations/) and the definitions in the [contract index](#contracts) |
| L8 cross-cutting concerns, L9 quality | What proves authorization, recovery and performance? | Security and QA own the [identity and access rules](BOT_EXECUTION.md#authorization-and-interaction) and [acceptance plan](../testing/README.md) |
| L10 delivery, L11 governance | How do we ship, decide and collaborate? | Engineering maintains [operations](../ops/README.md), [decisions](decisions/README.md), [agent instructions](../../AGENTS.md) and [traceability](../developer/TRACEABILITY.md#github-workflow) |

<a name="contracts"></a>

## Contract index


[V2 message submission](../../server/proto/cheers/chat/v2/README.md) owns the approved request, limits, typed errors, UUID windows and durable receipt lifecycle (D-064–D-068). iOS and Android consume v2 with platform-owned durable pending sends; Web send callers use the [shared browser coordinator and recovery UI](../../frontend/src/lib/submissions/README.md); native and Web transport structure share the generated v2 schema.

[Protobuf and ProtoJSON toolchain](../../packages/cheers-contracts/README.md) defines generation, locked dependencies, shared fixtures and the current migration boundary. [D-058–D-063](decisions/README.md#d-058) refine D-035. Existing APIs and frozen protocols retain their approved formats until explicitly migrated.

Start with the [approved intent](decisions/README.md), inspect the producer, then check consumers and [acceptance cases](../testing/README.md). Keep wire and storage shapes independent. Trace generated types, fixtures and snapshots back to their owners. Changes to approved permission baselines require human review.

| Boundary | Definition and implementation | Consumers and verification |
|---|---|---|
| Domain and state | [Ownership](BOT_EXECUTION.md), [routing](SESSION_MODEL.md), [execution modules](../../server/src/domain/bot_execution/) | Clients and Agents check actor, binding, Turn and Interaction transitions. |
| HTTP, types and errors | [Router](../../server/src/router.rs), [API](../../server/src/api/), [projections](../../server/src/infra/db/models.rs), [errors](../../server/src/errors.rs) | Clients check serialization, missing capabilities and older readers. |
| Storage and enums | [Sequential migrations](../../server/migrations/), [Rust types](../../server/src/domain/bot_execution/types.rs) | Gateway checks fresh and upgraded data, enum mapping and recovery. |
| Events and synchronization | [Frames](../../server/src/gateway/realtime/frame.rs), [sequence](../../server/src/domain/channel_seq.rs), [messages](../../server/src/api/messages.rs), [pagination](MESSAGE_PAGINATION.md) | Test gaps, duplicates, in-place changes and precise reads with legacy clients. |
| Dispatch and retries | [Message commit](../../server/src/domain/messages.rs), [delivery](TASK_DELIVERY.md), [resource idempotency](../../server/src/resource/idempotency.rs) | Compare accepted targets, actual execution and side effects under replay. |
| Identity and access | [Login sessions](../../server/src/domain/auth_sessions.rs), [execution authorization](../../server/src/domain/bot_execution/authorization.rs), [interaction state](../../server/src/domain/bot_execution/interactions.rs) | Test account changes, revocation, expired requests and simultaneous decisions. |
| Bridge and MCP | [Bridge types](../../packages/cheers-acp-connector-rs/bridge-protocol/), [approved scopes](MCP_HTTP_OAUTH_TOOL_SCOPE.md), [tool registry](../../packages/cheers-mcp-server/src/registry.rs) | Check supported versions and [D-056](decisions/README.md#d-056) for differences between approved and effective access. |
| Resource identity | [Cheers URI](../../packages/cheers-interactive-core/src/cheers_uri.rs), [service-qualified descriptors](../../packages/cheers-interactive-core/src/global_uri.rs), [resolver](../../server/src/api/resources.rs) | Use [shared test vectors](../../shared/cheers-uri-vectors.json). Check support and access separately. |
| Resources, SDK and prompts | [Operations](../../server/src/resource/), [Workbench SDK](../../packages/cheers-workbench-sdk/), [prompt path](../design/RESOURCE_CONTEXT.md) | Check permissions at read time and inspect the resulting prompt for each target. |
| Components and navigation | [Item contract](../../design-system/item-contract.json), [destinations](CLIENT_NAV_IA.md#destinations), [native rules](../../design-system/mobile/INTERACTIONS.md#mobile-rules) | Client owners check galleries, accessibility, Back and restoration. |
| Execution traces and performance | [TraceEvent](TRACE_EVENT_CONTRACT.md), [normalization](../../server/src/domain/trace.rs), [Connector limits](ACP_CONNECTOR_PERFORMANCE.md) | Compare REST and WS events. Measure interaction latency during concurrent output. |
| Configuration and versions | [Gateway](../../server/src/config.rs), [Connector](CONNECTOR_TOML_CONFIG.md), [version](../../VERSION), [release checks](../testing/README.md#compatibility) | Record the tested platform builds, capability floors, artifact digests and recovery evidence. |

<a name="reference"></a>

## Technical references

- **Gateway and clients**　[Code structure](GATEWAY_CODE_ARCH.md) · [Wire protocol](WIRE_PROTOCOL.md) · [Message format](MESSAGE_CONTENT_FORMAT.md) · [Client strategy](MOBILE_CLIENT_STRATEGY.md) · [Generated architecture page](index.html)
- **Agent integration**　[ACP integration](ACP_INTEGRATION.md) · [Connector architecture](CLIENT_DAEMON_ARCHITECTURE.md) · [Connections](ACP_CONNECTION_MODEL.md) · [Delegation](ACP_CAPABILITY_DELEGATION.md) · [Bridge compatibility](AGENT_BRIDGE_ACP_COMPATIBILITY.md)
- **Access and operations**　[Session settings](SESSION_MODEL.md) · [Bot event access](BOT_PERMISSION_MODEL.md) · [MCP isolation](MCP_AUTH_ISOLATION.md) · [Storage](FILE_STORAGE.md)
- **Workbench and resources**　[Plugins](PLUGIN_SYSTEM.md) · [Panels](PANEL_MODEL.md) · [Canvas](CANVAS.md) · [Interactive cards](INTELLIGENT_CARDS.md) · [Interactive resource guide](../help/INTERACTIVE_RESOURCES.md)

Some references also describe earlier versions. Check the target code and [user documentation](../help/README.md) for availability. The architecture page is generated by `make docs-pages`.

<a name="plans"></a>

## Plans, proposals and history

- **Earlier plans**　[Milestones](ROADMAP.md) · [Data flow](DATA_FLOW_AND_REFACTOR_PLAN.md) · [Gateway refactor](REFACTOR_PLAN.md) · [Frontend rebuild](FRONTEND_REBUILD_ARCHITECTURE.md) · [Mesh](DECENTRALIZED_MESH.md)
- **Proposals and analysis**　[Bridge v1 draft](AGENT_BRIDGE_PROTOCOL.md) · [Bot configuration draft](BOT_CONFIG_LAYERING.md) · [Security design](SECURITY.md) · [Security trade-offs](SECURITY_CONVENIENCE.md) · [E2EE](E2EE_NOTES.md) · [Research scenario](RESEARCH_SCENARIO.md)
- **Historical models**　[Earlier permissions](BOT_PERMISSION.md) · [MCP sidecar](MCP_AGENT_SECURITY.md) · [External Agent transition](BUILTIN_AGENT.md) · [Retired Bridge resource RPC](AGENT_BRIDGE_RESOURCE.md) · [Context history](context-and-environment.md) · [Mobile prototypes](MOBILE_APP_DESIGN.md)

[Back to documentation](../README.md)
