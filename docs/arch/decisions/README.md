# Architecture decisions · 架构决策清单

**Accepted design · 已确认设计** · 2026-12-27 · [Architecture index](../README.md) · [中文索引](../README.zh-CN.md)

Use a stable link such as [D-043](#d-043) in an issue, PR or test. The Chinese column records the approved meaning. The English column is its public translation. The first review grouped several choices, especially D-002–D-016. Their individual entries are an editorial breakdown of those groups. Acceptance records intent. Check the [test plan](../../testing/README.md) and the target build for delivery evidence.

中文栏为已确认语义的整理原文，英文栏为对照。早期按组确认，尤其是 D-002～D-016，组内条目按主题拆分，便于引用。条目记录设计结论，交付情况另查[验收依据](../../testing/README.zh-CN.md)和目标版本。下文 D-057 限定首轮工作范围。

[Product & UI / 产品与组件](#d-001) · [Execution / 执行](#d-009) · [Clients / 终端](#d-017) · [Resources / 资源](#d-026) · [Deployment / 部署](#d-031)

[Contracts / 契约](#d-035) · [Interaction / 交互](#d-040) · [Delivery / 交付](#d-045) · [Docs / 文档](#d-050) · [Final review / 总体评审](#d-055)

## Product and native UI · 产品与组件

[Capabilities / 能力矩阵](../../product/CAPABILITIES.md) · [Design system / 设计系统](../../../design-system/README.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-001"></a>[D-001](#d-001) | People collaborate with external agents in a shared workspace. Make responsibility, required actions and results visible. | 人和外部 Agent 在同一空间协作。用户能看出由谁处理、何时需要介入和交付结果。 |
| <a name="d-002"></a>[D-002](#d-002) | Keep iOS native with Swift and SwiftUI for system integration. | iOS 长期使用 Swift 和 SwiftUI，直接接入系统能力。 |
| <a name="d-003"></a>[D-003](#d-003) | Resume native Android feature work in Kotlin and Jetpack Compose. The July 2026 freeze is superseded. | 恢复 Android 原生功能开发，采用 Kotlin 和 Jetpack Compose，取代 2026 年 7 月的冻结决定。 |
| <a name="d-004"></a>[D-004](#d-004) | Maintain independent client implementations and use the same Rust Gateway for business decisions. | 各端独立实现，共用 Rust Gateway 作业务裁决。 |
| <a name="d-005"></a>[D-005](#d-005) | Use iOS as the starting point for mobile flows. Align native task outcomes and let Web choose its layout. | 以 iOS 为移动交互基线，双端任务流程与结果对齐，Web 可以独立组织页面。 |
| <a name="d-006"></a>[D-006](#d-006) | Give corresponding mobile components the same names, responsibilities, property meanings and interaction semantics. | 双端对应组件统一名称、职责、属性含义和交互语义，避免调用方分别猜测。 |
| <a name="d-007"></a>[D-007](#d-007) | Parents set theme, size and density. Children inherit them and declare semantic exceptions explicitly. | 父容器定义主题、尺寸和密度，子组件默认继承，有语义依据的例外显式声明。 |
| <a name="d-008"></a>[D-008](#d-008) | Exercise Foundations, Primitives, Components, Patterns and Templates in a gallery before composing Pages and Application. | 先在 Gallery 验证基础、原语、组件、模式、模板五层，再组合页面和应用。 |

## Execution and navigation · 执行与导航

[Bot Execution](../BOT_EXECUTION.md) · [Mobile interactions / 移动交互](../../../design-system/mobile/INTERACTIONS.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-009"></a>[D-009](#d-009) | Distinguish Bot identity, Host device, Agent Session, Binding, Turn and Interaction so a channel can support concurrent work. | 区分 Bot、Host、Session、Binding、Turn、Interaction 六个执行对象，支持同频道并发工作。 |
| <a name="d-010"></a>[D-010](#d-010) | A Session belongs to a Bot. Bindings connect it to scopes. Manage Hosts and Bots in Fleet and channel associations in the channel. | Session 归 Bot，经 Binding 关联作用域。Fleet 管 Bot 和 Host，频道管理自身的会话关联。 |
| <a name="d-011"></a>[D-011](#d-011) | The composer selects a target for future sends. The Gateway derives the primary per Bot and scope independently. | 输入区决定后续发送目标，Gateway 独立计算每个 Bot 在作用域内的默认会话。两者互不改写。 |
| <a name="d-012"></a>[D-012](#d-012) | Keep one permission-filtered timeline per channel. Target changes preserve history, reading position and existing Turns. | 每个频道一条按权限可见的时间线。切换目标不重排、过滤或跳转，不改变既有 Turn。 |
| <a name="d-013"></a>[D-013](#d-013) | Show outcomes and required actions first. Reveal execution details on demand and distinguish decision, delivery and completion. | 优先呈现成果和待办，按需展开技术细节。区分用户决定、决定投递与实际执行结果。 |
| <a name="d-014"></a>[D-014](#d-014) | Allow [direct channel access to Stacks](../../../design-system/mobile/INTERACTIONS.md#channel-tools). Global Activity remains the personal queue. | [频道可直接进入 Stacks](../../../design-system/mobile/INTERACTIONS.zh-CN.md#channel-tools)。全局 Activity 继续承载个人待办。 |
| <a name="d-015"></a>[D-015](#d-015) | Reuse Add to Context for selecting references from resources. Mobile must work without dragging. | 资源引用复用 Add to Context，移动端无需拖拽也能完成选择。 |
| <a name="d-016"></a>[D-016](#d-016) | Defer the [detailed Stack editing prototype](../../../design-system/mobile/INTERACTIONS.md#m17). Its graph gestures and ordering are still proposals. | 暂缓 [Stack 具体编辑原型](../../../design-system/mobile/INTERACTIONS.zh-CN.md#m17)。关系图手势和共享排序仍待评审。 |

## Client responsibilities · 终端定位

[Product matrix / 产品矩阵](../../product/CAPABILITIES.md) · [Navigation / 导航](../CLIENT_NAV_IA.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-017"></a>[D-017](#d-017) | Support independent core collaboration on phones and richer work on large screens. | 手机能独立完成核心协作，复杂操作交给大屏体验。 |
| <a name="d-018"></a>[D-018](#d-018) | Cover Web, PWA, Tauri on macOS and Windows, iOS and Android. Treat Connector, external Agents and extension SDKs as integration boundaries. | 覆盖 Web、PWA、macOS 和 Windows 桌面端、iOS、Android。Connector、外部 Agent 和扩展 SDK 属于集成边界。 |
| <a name="d-019"></a>[D-019](#d-019) | Share business states, permissions and outcomes across clients. Keep navigation surfaces adaptable. | 各端对业务状态、权限和操作结果作相同解释，导航外观按平台适配。 |
| <a name="d-020"></a>[D-020](#d-020) | Allow cached reading and local drafting offline. Require connectivity for business writes by default. | 离线支持已缓存内容和本地草稿，业务写入默认在线完成，避免不确定的后台重放。 |
| <a name="d-021"></a>[D-021](#d-021) | Serve small and midsize teams on hosted and self-hosted deployments using the same domain rules. | 面向中小团队，托管和自部署遵循同一套领域规则。 |
| <a name="d-022"></a>[D-022](#d-022) | Support basic workspace, membership and role management on mobile. Route advanced administration to Web. | 移动端支持工作区、成员和基础角色管理，高级管理进入 Web。 |
| <a name="d-023"></a>[D-023](#d-023) | Allow mobile Bot creation and remote Host pairing. Execution stays with the external Agent. | 手机可创建 Bot、远程配对 Host，执行留给外部 Agent。 |
| <a name="d-024"></a>[D-024](#d-024) | Aggregate approvals, invitations, claims, forms, actionable failures and history in Activity. Each domain owns its writes. | Activity 聚合审批、邀请、认领、表单、可处理的失败和历史。写入回到所属领域。 |
| <a name="d-025"></a>[D-025](#d-025) | Support lightweight Markdown, forms and Kanban tasks on phones. Offer Web or desktop for advanced editing. | 手机支持轻量 Markdown、表单和看板操作，复杂编辑可转到 Web 或桌面。 |

## Resources and prompts · 资源与提示词

[Glossary / 术语](../../product/GLOSSARY.md) · [Resource references / 资源引用](../../design/RESOURCE_CONTEXT.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-026"></a>[D-026](#d-026) | Treat Stack as a resource entity like Artifact. Direct navigation does not give it a separate execution model. | Stack 和 Artifact 同属普通资源实体。入口位置不改变资源、权限和执行模型。 |
| <a name="d-027"></a>[D-027](#d-027) | Context adds text to the prompt, including references selected by the user. | Context 是交给 Agent 的补充 Prompt 文本，可包含用户选择的资源引用。 |
| <a name="d-028"></a>[D-028](#d-028) | Use the existing Cheers URI for resource identity. Check support and access when resolving a reference. | 沿用 Cheers URI 标识资源，解析时核对支持范围和权限。持有 URI 不授予访问权。 |
| <a name="d-029"></a>[D-029](#d-029) | Agents manage their history, context windows, compression and memory. | 历史选取、上下文窗口、压缩和记忆由 Agent 自主管理。 |
| <a name="d-030"></a>[D-030](#d-030) | Keep the existing reference envelope and prompt path. Add no independent Context store, service or lifecycle. | 沿用现有引用传输和 Prompt 拼接流程，不另建 Context 存储、服务或生命周期。 |

## Deployment and modules · 部署与模块

[Architecture / 架构](../ARCHITECTURE_OVERVIEW.md) · [Contract index / 契约索引](../README.md#contracts)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-031"></a>[D-031](#d-031) | Keep a modular Rust monolith and the current responsibility-based repository layout to limit coordination overhead. | 采用 Rust 模块化单体，保留现有职责目录，减少跨服务协调。 |
| <a name="d-032"></a>[D-032](#d-032) | Expose common business APIs and aggregate reads such as Fleet and Activity in the Gateway. Keep writes in their domains. | 统一 Gateway 业务 API，支持 Fleet、Activity 等聚合查询，领域负责写入。暂不拆移动 BFF。 |
| <a name="d-033"></a>[D-033](#d-033) | Accept brief maintenance interruptions on one Gateway instance. Prioritize durable writes and verified recovery. | 现阶段单实例运行，允许短暂维护中断，优先保证写入持久性和可验证恢复。 |
| <a name="d-034"></a>[D-034](#d-034) | Keep workers logically separate in the same process. Split deployment only for measured load or isolation needs. | 后台任务先在进程内按职责隔离，出现真实负载或隔离需求后再拆部署。 |

## Public contracts · 公共契约

[Definition owners / 权威定义](../README.md#contracts) · [Verification / 验收](../../testing/README.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-035"></a>[D-035](#d-035) | Agree on public contracts before implementation. Derive schemas and consumer types from stable Rust DTOs where useful. Test behavior separately. [D-058](#d-058) replaces Rust-DTO authority for migrated transport structures. | 先约定公共契约，再实现。稳定 Rust DTO 可按需派生 Schema 和消费端类型，行为另用共享场景验证。已迁移传输结构改按 [D-058](#d-058) 以 Protobuf 为权威。 |
| <a name="d-036"></a>[D-036](#d-036) | Use bounded reconnect catch-up. Recover gaps or reload a known window and recheck mutable records even when their sequence stays unchanged. | 重连采用有限窗口补齐，缺页时继续拉取或重建可靠窗口。原位更新的可变对象另行复核。 |
| <a name="d-037"></a>[D-037](#d-037) | Advance read state on visible finalized messages or a deliberate mark-all action. Keep the sync position independent. | 已完成消息实际可见时推进已读，保留主动全部已读操作，同步位置独立。 |
| <a name="d-038"></a>[D-038](#d-038) | Define retry and idempotency per operation. Bind keys to identity, operation and input. Prevent duplicate writes and side effects. | 按操作定义重试与幂等。绑定身份、操作和输入，避免重复写入与副作用。 |
| <a name="d-039"></a>[D-039](#d-039) | Negotiate capabilities, keep compatible readers and state minimum supported versions. Degrade unavailable operations safely. | 通过能力协商、向后兼容和最低支持版本允许独立发布，缺失能力时安全降级。 |

## Client behavior · 终端行为

[Mobile rules / 移动端规则](../../../design-system/mobile/INTERACTIONS.md#mobile-rules) · [Session reply / 回复验收](../../testing/README.md#session-reply)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-040"></a>[D-040](#d-040) | Mobile browsers and PWA follow the React Web product with narrow-screen adaptations. | 手机浏览器与 PWA 归属 React Web，按窄屏适配。 |
| <a name="d-041"></a>[D-041](#d-041) | External entry preserves the original workspace scope, search and list position on return. | 从通知、好友等外部入口返回时，保留原工作区范围、搜索条件和列表位置。 |
| <a name="d-042"></a>[D-042](#d-042) | Persist drafts locally per server, account and channel. Revalidate restored references and exclude credentials and authorizations. | 草稿按服务器、账号、频道在本机持久化。恢复时复核引用，排除凭据与授权。 |
| <a name="d-043"></a>[D-043](#d-043) | In Auto, inherit an unambiguous original Session on reply. Preserve manual choices. Never guess from the last reply or silently reroute. [Routing](../SESSION_MODEL.md#routing) · [Cases](../../testing/README.md#session-reply) | 自动模式回复时沿用能明确识别的原 Session，保护手选。禁止按最后一条子回复猜测或静默改投。[移动规则](../../../design-system/mobile/INTERACTIONS.zh-CN.md#mobile-rules) · [验收](../../testing/README.zh-CN.md#session-reply) |
| <a name="d-044"></a>[D-044](#d-044) | Offer quick approval only for a unique, verified one-time grant. Otherwise open the appropriate in-app review. | 只有明确且唯一的一次性授权、身份和权限均可核验时才快捷批准。其余进入对应应用内流程。 |

## Delivery and review · 交付与评审

[Verification / 验收](../../testing/README.md) · [Agent instructions / Agent 指令](../../../AGENTS.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-045"></a>[D-045](#d-045) | Select CI by impact. Use the same acceptance criteria for a behavior across all affected consumers. | 按影响选择 CI，所有受影响的消费者遵循同一行为验收标准。 |
| <a name="d-046"></a>[D-046](#d-046) | Run shared scenarios in each client independently. Exercise critical outcomes across real clients and the Gateway. | 各端独立运行共享场景，关键结果通过真实客户端与 Gateway 联合验收。 |
| <a name="d-047"></a>[D-047](#d-047) | Promote the verified artifact and record version, source commit and digest. A rebuild needs fresh verification. | 发布已验证的同一产物，关联版本、源码提交和摘要。重新构建需要重新验证。 |
| <a name="d-048"></a>[D-048](#d-048) | Automate compatible migrations. Require a reviewed maintenance window, preflight, backup and recovery plan for high-risk changes. | 兼容迁移可自动执行。高风险变更需要人工评审、维护窗口、预检、备份和恢复方案。 |
| <a name="d-049"></a>[D-049](#d-049) | Agents may implement compatible work within scope and cross-review. Humans decide changes to business meaning, authorization or breaking contracts. | Agent 可在既定范围内自主实现兼容变更并交叉审核。业务含义、授权和破坏性变更由人决策。 |

## Documentation · 文档治理

[Layer index / 分层索引](../README.md#layers) · [GitHub traceability / GitHub 追溯](../../developer/TRACEABILITY.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-050"></a>[D-050](#d-050) | Index L0–L11 by design responsibility and retain the existing directories. | L0～L11 用作逻辑索引，保留按职责组织的目录。 |
| <a name="d-051"></a>[D-051](#d-051) | Keep definitions with their owners. Centralize discovery, generated artifacts and approved baselines only when useful. | 定义贴近所属模块，集中提供索引，按需集中派生产物和批准基线。 |
| <a name="d-052"></a>[D-052](#d-052) | Keep a compact register with permanent IDs. Add an ADR for consequential trade-offs and explicitly link replacements. | 维护固定编号的轻量清单。影响重大的取舍另写 ADR，替代决定显式互链。 |
| <a name="d-053"></a>[D-053](#d-053) | Use English public entry points and bilingual key references. Name one authoritative original. Internal notes may use one language. | 公共入口用英文，关键资料双语并标明权威原文，内部记录可用单一主语言。 |
| <a name="d-054"></a>[D-054](#d-054) | Keep root agent instructions focused. Load task-specific sources on demand, reuse IDs and validate critical contracts and links. | 精简根 Agent 指令，按任务加载相关定义，复用编号，验证关键契约和链接。 |

## Final review · 总体评审

[Compatibility cases / 兼容验收](../../testing/README.md#compatibility) · [Frozen MCP contract / 已冻结 MCP 契约](../MCP_HTTP_OAUTH_TOOL_SCOPE.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-055"></a>[D-055](#d-055) | Once precise reading is active for an account and channel, legacy timestamp writes cannot overwrite that position. Limit legacy clients to supported behavior and offer an upgrade path. | 账号和频道启用精确阅读位置后，旧时间戳接口不得覆盖该位置。旧客户端按能力降级并提示升级。 |
| <a name="d-056"></a>[D-056](#d-056) | Assign collaboration resource writes an explicit permission boundary. Keep existing task-claim grants within their approved scope and require fresh authorization where needed. | 普通协作资源写入归入语义明确的权限范围。审查旧授权，必要时重新授权，避免扩大既有任务认领权限。 |
| <a name="d-057"></a>[D-057](#d-057) | Approve the overall design and the initial documentation work only. Code, CI and database changes have separate implementation scope. | 确认总体设计，首轮只落地最小文档。业务代码、CI 和数据库属于后续实施范围。 |

## Protobuf follow-up · Protobuf 专题

Confirmed in the follow-up discussion on 2026-12-28. These entries refine the structural source described by D-035. Implementation starts with the [toolchain and request contract](../../../packages/cheers-contracts/README.md). Live protocol migration remains subject to compatibility review.

2026-12-28 专题确认以下方向，细化 D-035 的结构权威来源。当前落实[工具链和首个请求契约](../../../packages/cheers-contracts/README.zh-CN.md)，线上协议迁移仍需兼容评审。

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-058"></a>[D-058](#d-058) | Use Protobuf as the authoritative shared transport structure. Keep definitions with owners and maintain a central index. | 共享传输结构以 Protobuf 为权威定义，文件贴近责任模块，集中维护索引。 |
| <a name="d-059"></a>[D-059](#d-059) | Use ProtoJSON initially on existing REST and WebSocket connections. | 初期通过既有 REST 和 WebSocket 连接使用 ProtoJSON。 |
| <a name="d-060"></a>[D-060](#d-060) | Plan coverage across all interfaces and protocols, starting with critical flows. Map shared structures explicitly to SQL storage, domain models and native state. | 规划覆盖全部接口与协议，优先关键流程，明确共享结构与 SQL 存储、领域模型及原生状态的映射。 |
| <a name="d-061"></a>[D-061](#d-061) | Preserve public field spellings and define presence, unknown values and numeric/time representations. Test against approved protocol baselines. | 保留公开字段拼写，明确缺省、未知值、数字和时间表示，对照已批准协议基线验证。 |
| <a name="d-062"></a>[D-062](#d-062) | Separate contract and application versions. Review breaking versions, migration windows, capabilities and transport adapters with removal criteria. | 契约版本独立于应用版本，破坏性变更明确版本、迁移窗口、能力及传输适配层退出条件。 |
| <a name="d-063"></a>[D-063](#d-063) | Commit reproducible generated sources, pin generation dependencies and validate structure, compatibility and business behavior separately. | 可重现的生成源码入库，锁定生成依赖，分别验证结构、兼容与业务行为。 |

## Maintaining the register · 维护方法

- Search by topic and ID before proposing a change. Link the original discussion or review when a public record exists. Keep sensitive reports in the [private reporting process](../../governance/SECURITY.md).
- For a new decision, record the problem, options and cost, chosen behavior, affected owners, compatibility, acceptance case and human approval. Use an ADR here for expensive or hard-to-reverse choices. Reuse the decision ID in its filename.
- When a decision changes, keep the old anchor, mark it superseded, link both directions and update the affected contract and cases in the same review. Keep task status in [GitHub](../../developer/TRACEABILITY.md#github-workflow).

先按术语和编号查重。新决策记录问题、方案与成本、结论、责任方、兼容影响、验收用例和人工确认依据。高成本或难回退的取舍可在此目录补充沿用同一编号的 ADR。替代时保留旧锚点，标记失效并双向链接，同次评审更新受影响的契约和用例。公开材料只引用可公开的依据，敏感报告走[私下报告流程](../../governance/SECURITY.zh-CN.md)。

## Versioned message admission · 消息提交 v2

[Authoritative boundary / 权威契约](../../../server/proto/cheers/chat/v2/README.md)

| ID | Decision | 中文 |
|---|---|---|
| <a name="d-064"></a>[D-064](#d-064) | Add a separate v2 ProtoJSON boundary with typed text/forward content, supplementary Context prompt/references, validated Interaction and versioned extension JSON. Preserve v1. | 新增独立 v2 ProtoJSON 边界，类型化文本与转发内容，Context 只补充 Prompt 与引用，Interaction 沿用校验，扩展 JSON 带版本，保留 v1。 |
| <a name="d-065"></a>[D-065](#d-065) | Adopt the approved v2 size/depth limits and generated error envelope. Reject an invalid request as a whole; do not silently truncate or drop context. | 采用已确认的 v2 大小/深度限制与类型化错误；无效请求整体拒绝，不静默截断或丢弃 Context。 |
| <a name="d-066"></a>[D-066](#d-066) | Require account-scoped message-submission UUIDv7. First admission uses a 24-hour past window and 5-minute future-clock tolerance; changed input/channel conflicts. | 消息提交要求账号范围 UUIDv7，首次接收允许过去 24 小时及未来 5 分钟，修改输入或频道即冲突。 |
| <a name="d-067"></a>[D-067](#d-067) | Commit message, frozen dispatch targets, receipt and notification scheduling atomically. Replay precedes age checks and target resolution. COMMITTED does not imply Agent execution. | 消息、冻结派发目标、回执与通知调度原子提交；重放先于时效检查及目标解析；COMMITTED 不代表 Agent 已执行。 |
| <a name="d-068"></a>[D-068](#d-068) | Keep active receipts with their messages. First deletion leaves a minimal tombstone for 90 days. Missing lookup is not proof of failure; expired unseen IDs cannot be reused after cleanup. | 活跃回执随消息保留，首次删除后最小墓碑保留 90 天；查询不到不等于发送失败；清理后过期 UUID 不能重新接收。 |
| <a name="d-069"></a>[D-069](#d-069) | Integrate iOS first with server/account/channel-scoped durable pending sends, immutable UUID/payload retries and receipt reconciliation. Preserve later draft edits and explicit consent; never fall back to v1 POSTs. | iOS 先接入按服务器、账号、频道隔离的持久发送恢复，重试保留 UUID 与原文，以回执对账；保留后续草稿修改与显式授权，禁止回退 v1 POST。 |
| <a name="d-070"></a>[D-070](#d-070) | Apply the approved iOS submission/recovery semantics to Android using the shared generated JVM contract library and Android-owned persistence/auth/lifecycle adapters. Keep text-only UI scope; validate other capability parity separately. | Android 沿用已确认的 iOS 提交/恢复语义，复用 JVM 生成契约，持久化、鉴权与生命周期由原生端适配；保持现有文本发送范围，其他功能对等另行验收。 |
