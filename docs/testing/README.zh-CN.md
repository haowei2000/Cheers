# 跨端验收

[English](README.md) · 中文 · [决策清单](../arch/decisions/README.md#d-045) · [GitHub 追溯流程](../developer/TRACEABILITY.md#zh)

**验收计划，执行结果另行记录。** 中文版为评审原文。质量负责人和领域、终端负责人共同维护场景。按 [PR 模板](../../.github/pull_request_template.zh-CN.md#决策与验收证据)记录提交、客户端构建、Gateway 和 Connector 版本、环境、用例编号、实际结果及跳过项。使用脱敏测试数据。

<a name="session-reply"></a>

## 首个共享场景 · D-043

准备一个有写权限的 Bot，在同一频道有效绑定 A、B 两个会话，B 为默认。选用一条 A 已完成且未删除的 Bot 消息。分别从历史和实时接收该消息。对照[移动交互规则](../../design-system/mobile/INTERACTIONS.zh-CN.md#mobile-rules)和 [Gateway 路由实现](../../server/src/domain/messages.rs)。

| 编号 | 操作 | 可观察结果 |
|---|---|---|
| <a name="d-043-1"></a>D-043.1 | 自动模式下回复 A 的消息。 | 请求携带原消息的 `reply_to_msg_id` 和 A 的 `session_id`。核对提交后的目标、派发的 Turn 和实际执行标识。B 仍为默认。 |
| <a name="d-043-2"></a>D-043.2 | 手选 A，回复 B 的消息。 | 回复关系指向 B 的消息，发送目标仍为 A。手选不被自动覆盖。 |
| <a name="d-043-3"></a>D-043.3 | 回复多个 Bot 子回复的父消息，或模拟历史不完整、来源不明确。 | 不按最后加载的子回复推断原会话。明确展示自动模式或让用户选择。 |
| <a name="d-043-4"></a>D-043.4 | 在另一端解绑或关闭 A 后发送。再模拟一次临时查询失败。 | 保留草稿，确认失效后提示重选或主动切回自动。单次网络失败不能改变目标。不得改投。 |
| <a name="d-043-5"></a>D-043.5 | 单独发一条普通自动消息，Gateway 已受理并确定 B。在 Connector 接收确认前把默认改为 A，再恢复。另测确认后断线。 | 原任务仍只派给 B，协议重传不重复执行。切换发送目标不改变时间线与阅读锚点。 |

对可写目标，用请求返回的消息 ID 匹配 `bot_runs.trigger_msg_id`，并核对目标 `bot_id`。比较[已提交的 Session 和 Turn](../../server/src/gateway/dispatch_intents.rs) 与发到 Connector 的实际目标，在[接收任务](../../server/src/gateway/task_acceptance.rs)后核对 `execution_id`。不能仅凭人工消息行推断派发。

Web、iOS、Android 分别验证同一组行为。桌面端注明内嵌 Web 构建，单独记录涉及桌面外壳的检查。再用另一台客户端改变绑定，联合检查真实派发。仅有 POST 成功不足以证明目标正确。只读 Bot 可以出现人工消息已入库且没有派发的结果。现有[派发恢复测试](../../server/tests/dispatch_intents.rs)只覆盖部分服务端行为。

<a name="compatibility"></a>

## 兼容与异常场景

| 决策 | 操作 | 验收结果 |
|---|---|---|
| [D-036](../arch/decisions/README.md#d-036) | 分别漏收 51 和 201 条终态消息，补齐时叠加重复和乱序实时消息，旧卡片原位完成。 | 继续分页或明确重建支持的窗口，不静默漏页、不重复展示，重新读取可变卡片。 |
| [D-037](../arch/decisions/README.md#d-037)、[D-055](../arch/decisions/README.md#d-055) | 流式回复中离开，屏幕外完成。新端提交精确阅读位置后，旧端调用 `/read`，当前由[服务端写时间戳](../../server/src/api/channels.rs)。 | 重新读取权威位置和未读数，两者都不受旧请求影响。未看到的终态仍未读。检查降级和升级提示。另测主动全部已读，并用其他账号和频道作隔离对照。 |
| [D-038](../arch/decisions/README.md#d-038) | 响应丢失、并发重试、同键变更 Session 或 Turn 权限、撤销访问。 | 成功发送只产生一条逻辑消息。每个目标只有一个派发意图，不重复执行。同一接收方的逻辑通知不重复。允许协议重传。参数变化拒绝，返回结果前复核权限，未支持幂等的操作禁止盲重试。 |
| [D-039](../arch/decisions/README.md#d-039) | 最低支持版和当前版消费者分别对接支持的生产方，省略一项能力声明。 | 保留可用流程，依赖缺失保证的操作停用或转到可用入口。 |
| [D-041](../arch/decisions/README.md#d-041)、[D-042](../arch/decisions/README.md#d-042) | 从外部目标返回，终止并重新打开应用，切换账号，分别以手选 A 和自动沿用 A 重启后回复 B，注入上次编辑的迟到回执。 | 恢复原工作区范围、搜索和列表位置。手选保留 A，自动沿用 B。复核草稿引用，保留新输入，账号间不串数据。 |
| [D-044](../arch/decisions/README.md#d-044) | 覆盖唯一单次选项、歧义选项、登录确认、服务器或账号错配、过期、撤权、并发决定、投递失败。 | 仅在当前有权且唯一明确的一次性授权下快捷批准。身份错配不执行、不展示无关卡片。其他情况进入相应复核或提示不可用。单一终态，分别显示投递和执行结果。 |
| [D-056](../arch/decisions/README.md#d-056) | 对比已批准的 [MCP 范围契约](../arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md)与[注册表](../../packages/cheers-mcp-server/src/registry.rs)，验证原访问凭据、同一授权刷新后的凭据和独立重新授权。 | 变更映射须经人工确认。原有任务认领授权及其刷新结果均不能单独授权 Stack 写入。重新授权按新批准的契约版本验收。继续检查 Bot 和频道权限。 |

<a name="evidence"></a>

## 证据与完成条件

[Protobuf 契约包](../../packages/cheers-contracts/README.zh-CN.md)在 Rust、TypeScript、Swift 和 Kotlin 运行相同序列化样例并验证生成源码可重现。Gateway 请求兼容测试对照当前解码和权限策略。D-043 的客户端选路、实际派发、恢复和真机对齐仍需单独记录证据。

[PR 证据栏](../../.github/pull_request_template.zh-CN.md#决策与验收证据) · [关联 Issue 与发布](../developer/TRACEABILITY.md#zh)

1. **领域。** 核对事务、并发、失败与迁移。参考 [Postgres 集成任务](../../.github/workflows/ci.yml)、[会话升级](../../server/tests/session_migrations.rs)与 [Turn 投递](../../server/tests/task_acceptance_ws.rs)，标明未运行的恢复用例。
2. **消费端。** 各端独立核对同一组结果，先验证组件预览，再验证路由和真实通信。按场景覆盖大字体、读屏与系统返回。
3. **覆盖范围。** 对照实际改动核查[路径选择](../../.github/ci-paths.json)。在 `e091c6d2`，[Android JVM 子集](../../apps/android/protocol-tests/build.gradle.kts) 未覆盖 Compose 和完整聊天发送。契约工作流现已编译 Android APK、运行全部应用 JVM 测试及独立协议测试，并验证四端生成类型样例。引入后，仅改样例也要能触发对应消费端检查。
4. **交付。** 完成前关联决策、契约、受影响版本、证据和剩余缺口。发布时保留已验证摘要、上版产物和数据恢复方案。高风险升级参见 [Bot Execution 迁移说明](../arch/BOT_EXECUTION.zh-CN.md)。仅回退二进制无法恢复迁移前数据。

纯文档改动核对本地链接、锚点、双语结论和历史标记，只记录实际完成的检查。敏感内容走[私下报告流程](../governance/SECURITY.zh-CN.md)。

## 消息提交 v2

[CI 任务结构、重跑流程和待补性能证据](../developer/CI.zh-CN.md)在 #952 单独跟踪，不替代原生恢复验收。

[提交验收执行索引与已记录缺口](SUBMISSION_ACCEPTANCE.zh-CN.md)

[契约与验证命令](../../server/proto/cheers/chat/v2/README.zh-CN.md)关联四端生成类型样例、Gateway 校验、隔离 PostgreSQL 生命周期与真实 HTTP 并发/恢复测试。[iOS 持久发送与便携恢复/网络适配器检查](../../apps/ios/SubmissionCore/README.md)已实现；[Android 持久发送与真实 HTTP 适配器测试](../../apps/android/app/src/main/java/com/cheers/android/data/submissions/README.md)及 APK 编译已实现；完整模拟器、真机与真实 Gateway/Agent 恢复仍需验证，[浏览器持久化与跨标签页恢复](../../frontend/src/lib/submissions/README.md)已有单元与真实 Chromium/WebKit 验证，HTTP 使用拦截。Web v2 入口与恢复 UI 在两个引擎各通过 25 个场景，覆盖草稿、授权、转发、资源动作及 QuickPanel。[真实浏览器集成夹具](../../frontend/e2e/README.md)另行验证真实 Gateway 到已认证脚本 Agent 的投递、丢失响应后的刷新恢复及同 ID 重放只产生一个 Turn。CI 在 Linux 请求三个浏览器引擎，首轮 Linux 运行已通过全部 25 个 Firefox 场景；本机 macOS Firefox 在 profile 启动阶段失败。Safari/Tauri、macOS Firefox 及外部模型验收仍待完成。
