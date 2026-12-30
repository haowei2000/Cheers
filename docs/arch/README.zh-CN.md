# 架构文档

> **语言**：中文 | [English](README.md)

[文档索引](../INDEX.zh-CN.md) · [决策清单](decisions/README.md) · [契约索引](#contracts) · [专题资料](#reference)

```mermaid
flowchart LR
    A["产品任务与终端能力"] --> B["领域规则与决策"]
    B --> C["模块契约与数据定义"]
    C --> D["Gateway、终端与集成实现"]
    B --> E["验收用例"]
    D --> F["版本与验证证据"]
    E --> F
```

<a name="layers"></a>

## 设计层级与入口

L0～L11 用来定位资料。移动端 UI 金字塔有独立的层级编号。

| 层级 | 主要问题 | 维护责任与入口 |
|---|---|---|
| L0 愿景、L1 产品 | 服务谁，各终端承担哪些任务 | 产品负责人维护[路线图](../ROADMAP.zh-CN.md)和[能力矩阵](../product/CAPABILITIES.zh-CN.md) |
| L2 领域、L3 架构 | 对象、业务规则和模块边界 | 领域与架构负责人维护[术语](../product/GLOSSARY.md)、[执行模型](BOT_EXECUTION.zh-CN.md)、[总体架构](ARCHITECTURE_OVERVIEW.md) |
| L4 交互、L7 终端 | 组件、导航、页面状态与平台差异 | 设计与各端维护[设计系统](../../design-system/README.md)、[移动交互](../../design-system/mobile/INTERACTIONS.zh-CN.md)、[导航](CLIENT_NAV_IA.zh-CN.md) |
| L5 数据、L6 契约 | 存储结构、接口和状态归属 | 生产方维护[数据库迁移](../../server/migrations/)与[契约索引](#contracts)中的定义 |
| L8 横向能力、L9 质量 | 权限、恢复、性能与证据 | 安全和质量负责人维护[执行权限](BOT_EXECUTION.zh-CN.md#权限与审批)与[跨端验收](../testing/README.zh-CN.md) |
| L10 发布、L11 治理 | 发布、决策与人机协作 | 工程负责人维护[运维](../ops/README.zh-CN.md)、[决策清单](decisions/README.md)、[Agent 指令](../../AGENTS.zh-CN.md)与[追溯流程](../developer/TRACEABILITY.md#zh) |

<a name="contracts"></a>

## 契约索引


[消息提交 v2](../../server/proto/cheers/chat/v2/README.zh-CN.md)维护请求、限制、类型化错误、UUID 时效与持久回执生命周期（D-064～D-068），iOS 与 Android 已接入各自的持久发送恢复，Web 发送入口已使用[浏览器持久化与恢复 UI](../../frontend/src/lib/submissions/README.md)，与原生端共享 v2 生成契约。

[Protobuf 与 ProtoJSON 工具链](../../packages/cheers-contracts/README.zh-CN.md)说明源码生成、依赖锁定、共享样例和当前迁移边界。[D-058～D-063](decisions/README.md#d-058)细化 D-035。已有 API 和冻结协议在明确迁移前保留原格式。

**变更路径**　从[决策](decisions/README.md)查意图，到生产方核对定义，再检查所有消费端及[验收用例](../testing/README.zh-CN.md)。API 与持久化结构分开演进。派生类型、样例和快照要能追溯到生产方，权限基线变更需人工评审。

| 边界 | 所属模块和定义 | 消费方与验证 |
|---|---|---|
| 业务与状态 | [对象归属](BOT_EXECUTION.zh-CN.md)、[路由](SESSION_MODEL.md)、[执行领域](../../server/src/domain/bot_execution/) | 客户端与 Agent 核验身份、关联、Turn 和 Interaction 的状态变化。 |
| HTTP、类型与错误 | [路由表](../../server/src/router.rs)、[接口](../../server/src/api/)、[投影](../../server/src/infra/db/models.rs)、[错误](../../server/src/errors.rs) | 各端检查序列化、能力缺失和旧版读取。 |
| 持久化与枚举 | [顺序迁移](../../server/migrations/)、[Rust 类型](../../server/src/domain/bot_execution/types.rs) | Gateway 验证空库、存量升级、枚举映射与恢复。 |
| 事件与同步 | [帧](../../server/src/gateway/realtime/frame.rs)、[序号](../../server/src/domain/channel_seq.rs)、[消息](../../server/src/api/messages.rs)、[分页](MESSAGE_PAGINATION.md) | 各端验证缺页、重复、原位更新和新旧端混用时的已读位置。 |
| 派发与重试 | [消息提交](../../server/src/domain/messages.rs)、[投递](TASK_DELIVERY.md)、[资源幂等](../../server/src/resource/idempotency.rs) | Gateway 与 Connector 对照受理目标、真实执行和重试副作用。 |
| 身份与授权 | [登录会话](../../server/src/domain/auth_sessions.rs)、[执行授权](../../server/src/domain/bot_execution/authorization.rs)、[交互状态](../../server/src/domain/bot_execution/interactions.rs) | 各端核验账号切换、撤权、过期和并发决定。 |
| Bridge 与 MCP | [Bridge 类型](../../packages/cheers-acp-connector-rs/bridge-protocol/)、[冻结范围](MCP_HTTP_OAUTH_TOOL_SCOPE.md)、[工具注册表](../../packages/cheers-mcp-server/src/registry.rs) | 按支持版本和 [D-056](decisions/README.md#d-056) 对照批准范围与实现。 |
| 资源标识 | [Cheers URI](../../packages/cheers-interactive-core/src/cheers_uri.rs)、[服务限定的描述符](../../packages/cheers-interactive-core/src/global_uri.rs)、[解析入口](../../server/src/api/resources.rs) | 客户端和扩展复用[测试向量](../../shared/cheers-uri-vectors.json)，分别核对类型支持和访问权限。 |
| 资源、SDK 与 Prompt | [操作](../../server/src/resource/)、[Workbench SDK](../../packages/cheers-workbench-sdk/)、[引用与 Prompt](../design/RESOURCE_CONTEXT.md) | 扩展和 Agent 核验读取时的权限及各目标收到的 Prompt。 |
| 组件与导航 | [Item 契约](../../design-system/item-contract.json)、[入口](CLIENT_NAV_IA.zh-CN.md#destinations)、[原生规则](../../design-system/mobile/INTERACTIONS.zh-CN.md#mobile-rules) | 终端负责人验证 Gallery、无障碍、返回与恢复。 |
| 执行记录与性能 | [TraceEvent](TRACE_EVENT_CONTRACT.md)、[规范化](../../server/src/domain/trace.rs)、[Connector 限制](ACP_CONNECTOR_PERFORMANCE.md) | 核对 REST 和 WS 事件，测量并发输出时的交互延迟。 |
| 配置与版本 | [Gateway](../../server/src/config.rs)、[Connector](CONNECTOR_TOML_CONFIG.zh-CN.md)、[版本](../../VERSION)、[兼容验收](../testing/README.zh-CN.md#compatibility) | 记录被测版本组合、最低能力、产物摘要和恢复证据。 |

<a name="reference"></a>

## 专题资料

- **网关与终端**　[代码结构](GATEWAY_CODE_ARCH.md) · [通信协议](WIRE_PROTOCOL.md) · [消息格式](MESSAGE_CONTENT_FORMAT.md) · [移动策略](MOBILE_CLIENT_STRATEGY.zh-CN.md) · [架构状态页](index.html)
- **Agent 接入**　[ACP 接入](ACP_INTEGRATION.md) · [Connector 架构](CLIENT_DAEMON_ARCHITECTURE.zh-CN.md) · [连接](ACP_CONNECTION_MODEL.md) · [能力委托](ACP_CAPABILITY_DELEGATION.md) · [Bridge 兼容](AGENT_BRIDGE_ACP_COMPATIBILITY.md)
- **访问与运维**　[会话配置](SESSION_MODEL.md) · [Bot 事件权限](BOT_PERMISSION_MODEL.md) · [MCP 隔离](MCP_AUTH_ISOLATION.md) · [文件存储](FILE_STORAGE.md)
- **工作台与资源**　[插件](PLUGIN_SYSTEM.md) · [面板](PANEL_MODEL.md) · [画布](CANVAS.md) · [交互卡片](INTELLIGENT_CARDS.zh-CN.md) · [交互资源指南](../help/INTERACTIVE_RESOURCES.zh-CN.md)

各专题同时保留了部分演进记录。查实际行为先核对对应版本的代码和[使用文档](../help/README.zh-CN.md)。架构状态页由 `make docs-pages` 生成。

<a name="plans"></a>

## 计划、提案与历史资料

- **早期工程计划**　[工程里程碑](ROADMAP.md) · [数据流](DATA_FLOW_AND_REFACTOR_PLAN.md) · [网关重构](REFACTOR_PLAN.md) · [前端重做](FRONTEND_REBUILD_ARCHITECTURE.zh-CN.md) · [网格](DECENTRALIZED_MESH.zh-CN.md)
- **提案与分析**　[Bridge v1 草案](AGENT_BRIDGE_PROTOCOL.md) · [Bot 配置草案](BOT_CONFIG_LAYERING.md) · [安全设计](SECURITY.md) · [安全取舍](SECURITY_CONVENIENCE.md) · [端到端加密](E2EE_NOTES.md) · [科研场景](RESEARCH_SCENARIO.md)
- **历史模型**　[早期权限](BOT_PERMISSION.md) · [MCP 早期拓扑](MCP_AGENT_SECURITY.md) · [外部 Agent 转型](BUILTIN_AGENT.md) · [已退役的 Bridge 资源 RPC](AGENT_BRIDGE_RESOURCE.md) · [Context 演进](context-and-environment.md) · [移动原型](MOBILE_APP_DESIGN.zh-CN.md)

[返回文档入口](../README.zh-CN.md)
