# Cheers 产品路线图

[English](ROADMAP.md) · 中文 · [项目概览](PROJECT_OVERVIEW.zh-CN.md) · [终端能力矩阵](product/CAPABILITIES.zh-CN.md)

**2026-12-27 评审确认的产品方向。** 中文版记录评审原意。[决策清单](arch/decisions/README.md)界定已确认的范围。具体版本的交付证据按 [GitHub 追溯流程](developer/TRACEABILITY.md#zh)查询。

## 战略方向

团队应能在频道里把任务交给外部 Agent，看清谁在处理、何时需要人介入，事后也能找到成果。即使多个 Bot 同时工作，成员也要清楚每次回复延续哪个会话、自己授权了哪些操作。这些目标适用于采用托管或自部署的中小团队。

## 首个跨端目标

**把回复发到用户选定的 Agent Session。** 假设同一个 Bot 在频道中有会话 A 和 B，默认会话为 B。使用自动模式回复一条明确来自 A 的消息，应继续发给 A。如果手选 B，则保留与 A 中原消息的回复关系，任务交给 B。选定会话失效时保留草稿，请用户重新选择。切换目标不改变频道时间线和阅读位置。

[决策 D-043](arch/decisions/README.md#d-043)规定了回复规则。Web、iOS 和 Android 按[共享回复用例](testing/README.zh-CN.md#session-reply)验证任务实际发给了哪个会话。Android 当前的发送限制见[能力矩阵](product/CAPABILITIES.zh-CN.md)。

## 终端定位与边界

### 移动协作

恢复 Android 原生功能开发，采用 Kotlin 和 Jetpack Compose。iOS 继续使用 SwiftUI。以 iOS 流程为基线，先在各自的 Gallery 验证对应组件，再按[移动交互契约](../design-system/mobile/INTERACTIONS.zh-CN.md)对齐任务结果。[移动策略](arch/MOBILE_CLIENT_STRATEGY.zh-CN.md)说明了维护两套原生实现的成本。

手机应能独立完成团队基础设置、创建 Bot、远程配对 Host、聊天、处理决策和轻量编辑。Activity 汇集跨频道的个人待办，Fleet 管理 Bot 和 Host，频道可直接进入 Stacks。

### 添加上下文

手机用户应能用点选完成资源选择，无需拖拽。Artifact 和 Stack 都可以作为引用目标。**添加上下文**将文字与选中的引用补充到 Agent 的提示词中，读取资源仍需核验权限。记忆由 Agent 自行管理。Stack 关系图的编辑手势和共享排序仍待评审。详见[资源术语](product/GLOSSARY.md#resources)和[引用传输格式](design/RESOURCE_CONTEXT.md)。

### Web 与桌面端

React Web 覆盖浏览器、窄屏适配和 PWA。Web 和桌面端负责高级管理与复杂的 Workbench 编辑。macOS 和 Windows 桌面端用 Tauri 复用 Web 体验，按平台能力提供本机 Connector 管理和系统集成。即使 Agent 在本机运行，消息和权限决定也要经过 Gateway。

## 多端落地优先级

下表用于安排后续实施。[D-057](arch/decisions/README.md#d-057)将首轮工作限定为文档，业务代码、CI 和数据库变更另行实施。

| 优先级 | 目标与启动条件 |
|---|---|
| P0 | 修正文档冲突，建立 Android 检查和[共享验收](testing/README.zh-CN.md)，从 Session 回复开始。依赖权限、精确已读与旧版兼容、重试和发布恢复能力前，先分别验证。 |
| P1 | 补齐 Gallery 与移动端流程。按需派生稳定共享类型，覆盖新旧版本、本地化、无障碍与性能。 |
| P2 | 重复维护成本、负载或隔离需求明确后，再扩展生成工具、多设备测试或独立后台任务部署。 |
| P3 | 暂缓拆分服务、共享客户端运行时、替换通信协议和通用离线写入。 |

发布前特别核对两项兼容要求。账号在某个频道启用精确阅读位置后，旧客户端的写入不能覆盖该位置。已有的任务认领授权不能自动获得编辑 Stack 的权限。详见 [D-055](arch/decisions/README.md#d-055)、[D-056](arch/decisions/README.md#d-056) 和[兼容验收](testing/README.zh-CN.md#compatibility)。

## 相关文档

- [帮助与运维](help/README.zh-CN.md) · [使用说明书](help/使用说明书.zh-CN.md)
- [设计分层与责任](arch/README.zh-CN.md#layers) · [架构总览](arch/ARCHITECTURE_OVERVIEW.md) · [Bot 执行模型](arch/BOT_EXECUTION.zh-CN.md)
- [工程执行路线图](arch/ROADMAP.md)保留早期里程碑和改造项，其中的实现快照仅反映当时情况。

## 早期计划与提案

<details>
<summary>终端、集成与多 Agent 治理的历史议题</summary>

2026 年的详细计划见[七月移动策略记录](arch/MOBILE_CLIENT_STRATEGY.zh-CN.md)和提交 `e091c6d2` 中的本路线图。具体进展请查各自的 Issue 和发布记录。

- **iOS 加固** [#318](https://github.com/haowei2000/Cheers/issues/318) 涉及间距和密集列表、本地化、登录与推送诊断、实时重连、审批深链、隐私披露、用户同意和可信设备。
- **macOS 安全与政策** [#319](https://github.com/haowei2000/Cheers/issues/319) 涉及政策入口、账号删除、升级签名与 Connector 最小权限默认值。
- **Workbench 与扩展** [#320](https://github.com/haowei2000/Cheers/issues/320) 涉及安装、文件访问、保存与重载、权限拒绝、大看板、故障恢复和第三方作者示例。
- **桌面集成** 曾讨论随应用启动和恢复 Connector、托盘、快捷键、日志、本地编辑器及直接读取本机文件或数据流。本机直连方案只传输数据，授权和消息持久化仍由 Gateway 负责。
- **协作治理** 包括 [Bot 间任务交接](design/BOT_DISPATCH.md)、频道成员简表、审批筛选、变更预览、费用上限、审计保留与导出。早期调研还涉及 Slack、Discord 和钉钉桥接。参见[竞品分析](COMPARISON.zh-CN.md)。
- **其他提案** 包括工作区隔离、远端 Bot 工作目录与清理、消息队列职责、备份与恢复演练、搜索、线程及多步任务的人工复核。

</details>

<a name="early-milestones"></a>

<details>
<summary>核心聊天、多 Agent 与门户阶段的早期里程碑原文</summary>

以下勾选项和状态只反映当时的记录。内置 Coordinator 和平台管理记忆属于旧设计。现行系统接入外部 Agent，由 Agent 自行管理记忆。

### 里程碑 1：核心链路（已完成）

**目标**：跑通「用户 @bot → Bot 回复」完整链路。

- [x] ChatCore（频道 + WebSocket 实时推送）
- [x] 单 Bot 接入（HTTP Bot / Agent Bridge 隔离层）
- [x] 基础文件上传与内容抽取（txt / md / docx 等）
- [x] @mention 解析与路由
- [x] 四层记忆结构建立（anchor / decisions / files_index / recent）
- [x] React 前端基础版（登录、发消息、历史、WebSocket）
- [x] Docker Compose 一键部署

**验收标准**：频道内 @bot 能正确回复；上传 docx 后 Bot 能读取内容；前端可登录、发消息、看历史。

---

### 里程碑 2：多 Agent 协作（已完成）

**目标**：同一频道多 Bot 协同工作，管理员无需命令行即可配置 Bot。

- [x] 3–5 个专业化 Bot 同时运行（串行执行）
- [x] MemoryManager RECENT 层自动压缩（系统 LLM 异步）
- [x] 文件类型扩展（pdf / xlsx / 图片等按能力处理）
- [x] 管理后台 Bot 添加向导（AIModel + PromptTemplate + BotAccount）
- [x] 前端 Bot 标识与上下文面板

**验收标准**：同一频道多 Bot 可分别被 @ 且共享项目上下文；管理员通过向导完成新 Bot 配置，无需命令行。

---

### 里程碑 3：智能调度（已完成）

**目标**：引入 Coordinator 主控 Bot，实现任务自动分配与结果汇总。

- [x] Coordinator Bot（`@Coordinator` 聚合频道内其他 Bot 回复）
- [x] 频道 auto_assist 直接回答模式与自动 Bot 建议
- [ ] 响应质量监控看板（任务数、平均耗时、成功率）
- [ ] ChromaDB 大文件向量检索（规划中，未实现）

**验收标准**：用户仅 `@Coordinator` 即可由主控 Bot 分配任务并汇总结果。

---

### 门户阶段一：门户基础（进行中）

**目标**：完善平台智能调度体验，不涉及公共平台。

- [x] Coordinator 作为系统内置 Bot，可加入频道
- [x] Coordinator 触发模式配置（必须 @ / 直接回答）
- [x] Coordinator 职责明确（使用引导、澄清、业务问答与路由建议）
- [x] Bot 层级与 @ 规则（内置 Bot 可 @ Bot/人）
- [x] 自动接手机制（Coordinator 建议后被建议 Bot 自动接手）
- [x] 自动接手 UI（显示「正在处理...」）
- [ ] 资源监控看板（队列、耗时、成功率）
- [ ] 用户权限管理
- [ ] 缓存优化
- [ ] 多媒体输入与响应

#### UI

- [ ] 将“优先用间距分组”的规则同步到原生 iOS 界面；移除仅为视觉呈现的分割线，
      仅在高密度数据行中保留必要的行规则。

---

### 门户阶段二：公共平台（规划中）

**目标**：开放公共知识与数据平台，支持跨团队访问申请。

- [ ] 公共知识平台（跨频道/工作空间只读知识库）
- [ ] 公共数据平台（结构化数据集接入）
- [ ] 访问申请 API（待审批与审核流程）
- [ ] Coordinator 知识扩展（能回答公共平台相关问题）

详情可参考 [文档索引](INDEX.zh-CN.md) 中的历史规范说明（已归档，不再作为日常入口）。

---

### 门户阶段三：能力发现与编排增强（规划中）

**目标**：Bot 能主动声明能力，Coordinator 动态学习并编排。

- [ ] Bot 能力描述（skills / MCP 拉取）
- [ ] Agent 自主加入协议（A2A 握手、Agent Card、Receptionist Agent）
- [ ] 资源监控增强（Task DAG 可视化、风险分级）

可参考 [文档索引](INDEX.zh-CN.md) 中的历史协议设计说明（已归档，不再作为当前实施依据）。

</details>
