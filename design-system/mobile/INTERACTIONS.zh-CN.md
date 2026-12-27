# Cheers 移动端交互契约

[English](INTERACTIONS.md) · 中文

**移动端行为于 2026-12-27 确认。** 中文版为评审原文。M01～M12 是静态核查得到的 iOS 实现基线，存在差异时以[双端规则](#mobile-rules)为准。M01～M16 属于本轮验收范围，M17 暂缓。真机结果按构建记录，见[验收计划](../../docs/testing/README.zh-CN.md#evidence)。Web 和 PWA 单独组织导航。另见[终端能力矩阵](../../docs/product/CAPABILITIES.zh-CN.md)、[设计语言](../DESIGN_LANGUAGE.zh-CN.md)和 [Item 契约](../item-contract.json)。只提供实际可用的操作。

UI 金字塔有五层可复用组件，上接页面和应用。其编号独立于[架构分层](../../docs/arch/README.zh-CN.md#layers)。双端组件共享名称、职责、属性含义和交互语义。主题、尺寸与密度由父容器定义并向下继承。先在 Gallery 验证状态与无障碍，再组合业务页面。

## 一、状态归属

| 范围 | 状态 | 职责 |
|---|---|---|
| 应用 L7 | 登录身份、服务端、当前主入口、待处理的外部目标 | 决定显示登录页还是已登录界面，处理通知和前后台恢复 |
| 页面 L6 | 工作区范围、会话列表、搜索词、当前聊天路由、上次访问频道 | 过滤、打开、替换和返回，连接业务模型与权限 |
| 频道模型 | 消息、回复对象、讨论主题、附件、上下文、所选 Agent Session、发送状态 | 按频道隔离，协调回执与实时事件 |
| 模板 L5 | 顶栏、内容、底部输入区、键盘与安全区域 | 安排插槽，适配屏幕和字号 |
| 交互模式 L4 | 操作菜单、确认阶段、编辑、面板展示 | 接收状态，发出意图，由上层执行请求 |
| 组件及基础层 L1–L3 | 输入框局部文本、焦点、按下反馈、继承的主题与密度 | 呈现内容和关键状态，提供无障碍操作 |

**三个容易混淆的状态**：工作区决定列表范围，聊天路由决定当前显示的频道，上次访问频道仅用于恢复上下文。返回列表后仍可记住上次频道。Agent Session 是消息的可选目标，与登录会话独立。

## 二、iOS 已接通的行为基线

| 编号 | 事件与前提 | 可观察结果 |
|---|---|---|
| <a name="m01"></a>M01 | 启动，无外部目标 | 无登录凭据时进入登录页。已登录时默认进入 Chats 的会话列表。恢复上次频道不会自动推入详情。 |
| <a name="m02"></a>M02 | 选择主入口 | Chats、Activity、Fleet、Friends、Settings 各自拥有导航栈。Activity 角标为待处理邀请与审批之和。工作区选择只出现在 Chats。 |
| <a name="m03"></a>M03 | 切换范围或搜索 | 全部、个人、团队。个人含私信，团队按工作区 ID 过滤。频道与私信按最近活动混排。搜索匹配显示名或消息摘要，收起搜索清空关键词。 |
| <a name="m04"></a>M04 | 创建工作区、频道或私信 | 新工作区创建成功后选中该范围。新频道默认使用所选工作区，再回退到个人或首个团队。频道或私信创建成功后插入列表、关闭创建页、打开聊天。失败留在表单。 |
| <a name="m05"></a>M05 | 从列表、好友、Fleet 或通知打开频道 | 获取有效频道后进入 Chats，聊天路径替换为单个频道详情，隐藏主导航。打开本身不改工作区。iOS 当前进入详情时本地清除该行未读，验收时按[已读位置用例](../../docs/testing/README.zh-CN.md#compatibility)判断。 |
| <a name="m06"></a>M06 | 在聊天标题横滑切换频道 | 在工作区范围内循环，忽略列表临时搜索词。当前频道不在范围内或仅有一项时无动作。A → B → 返回直接到列表。 |
| <a name="m07"></a>M07 | 对列表行执行操作 | 可切换静音。未读项可手动标记已读，成功后清角标。非私信可确认离开，取消保留，成功后移除并清理匹配路由。 |
| <a name="m08"></a>M08 | 打开频道工具或输入工具 | 顶栏提供消息搜索和频道选项。成员、Artifacts、ViewBoard、远程工作区、任务认领属于频道工具，私信隐藏频道设置。输入区提供上传、Artifacts、添加上下文、选择 Session 和模型设置。关闭工具回到原聊天。另见[频道入口与引用验收](#channel-tools)。 |
| <a name="m09"></a>M09 | 发送消息 | 空白或发送中禁止提交。提交时收起键盘并记录本次内容。显式回复优先于讨论主题；新讨论不继承旧主题。提交带上所选 Session 和适用的附件、提及及上下文。目标选择与派发按 [D-043.1～5](../../docs/testing/README.zh-CN.md#session-reply) 验收。 |
| <a name="m10"></a>M10 | 收到发送结果 | 成功回执只在当前文本仍等于已提交文本时清空输入，保留后来新增的内容。失败保留输入并显示错误。需外部 AI 数据共享授权时等待现有面板关闭，取消不重发，同意并授权成功后重试。 |
| <a name="m11"></a>M11 | 收到审批通知 | 先尝试打开频道，再按频道 ID 和请求 ID 加载审批。优先查待办，再查近期消息。请求不可用时展示可关闭的说明。审批与 M10 的数据共享授权是两种独立流程。 |
| <a name="m12"></a>M12 | 恢复前台或重连 | 刷新会话和列表。前台刷新成功且当前频道已消失时退出对应详情。列表请求失败本身不能证明失去访问权。重连后重新获取摘要与未读。 |

<a name="mobile-rules"></a>

## 三、双端规则

| 边界 | 验收结果 |
|---|---|
| [D-041](../../docs/arch/decisions/README.md#d-041) 外部导航 | 返回保留原工作区范围、搜索条件和列表位置。目标行仍可见时恢复焦点，否则聚焦工作区选择器。Android 保留系统返回，双端为手势提供可点击和无障碍操作。 |
| [D-042](../../docs/arch/decisions/README.md#d-042) 草稿 | 按服务器、账号、频道在本机持久化，进程重启后恢复正文、回复 ID、提及、资源引用、补充 Prompt 和所选 Session ID。恢复或重建手选与自动沿用的区别，以便下一次回复正确处理。重新校验权限和目标。草稿不保存任何凭据或授权。A 的迟到回执不能删除新输入 B。 |
| [D-043](../../docs/arch/decisions/README.md#d-043) 回复 | 已有手选受保护。自动模式下沿用能明确识别的原 Session。回复关系独立。确认目标失效后提示重选。 |
| [D-044](../../docs/arch/decisions/README.md#d-044) 通知 | 校验服务器、身份、频道、请求类型、有效期和当前权限。快捷批准仅允许 Gateway 可验证的唯一一次性选项。其他情况等待路由就绪并进入对应应用内复核。登录确认单独跳转，禁止在无关频道展示审批。 |
| [D-036](../../docs/arch/decisions/README.md#d-036)、[D-037](../../docs/arch/decisions/README.md#d-037)、[D-055](../../docs/arch/decisions/README.md#d-055) 恢复 | 补齐支持的窗口并重新读取可变对象。打开频道或收到数据不足以标为已读，按实际可见的终态消息或主动全部已读推进。精确已读启用后，旧端请求不得改变精确位置或未读数。旧版提供降级和升级提示。 |
| [D-027](../../docs/arch/decisions/README.md#d-027)～[D-030](../../docs/arch/decisions/README.md#d-030) 添加上下文 | 通过点按选择文本或引用。已支持的资源沿用 Cheers URI。Agent 接收补充 Prompt，自主管理记忆。 |

## 四、双端验收场景

先在 Gallery 验证组件，再用真实导航和受控数据验证跨页流程。每个场景均需结合双端规则判断，基线仅用于定位实现差异。

- **M01–M03** 已保存上次频道，冷启动仍见列表。切到个人范围，按摘要找到私信，取消搜索恢复列表。
- **M04–M07** 创建失败保留表单，重试成功进入 A，切到 B 再返回。列表中取消离开，检查频道仍在。
- **M05–M06** 团队内从好友打开私信。确认主导航隐藏，标题横滑不会跳进无关团队，返回后范围不变。
- **M08** [从频道直达 Stacks，并用点按添加引用](#channel-tools)。返回后核对草稿和阅读位置。
- **M09–M10** 选择 Session，回复讨论消息并提交。延迟回执期间修改文本，验证回复对象、Session 和新文本。再覆盖失败、授权取消与同意重试。
- **M11–M12** 用有效与过期审批分别冷启动。模拟列表请求失败、成功但频道已移除，验证两种结果不同。

## 五、Bot Execution 归属（已确认）

以下为双端目标。平台可合并实现模块，保留各自的状态边界。

1. Bot、Host 在 Fleet 中平级管理。Bot 管理开关、Host 连接和 Bridge 就绪分别展示。
2. Session 属于 Bot，通过 Binding 关联频道等作用域。Chats 选择发送目标，Fleet 查看资源和原始 Host。
3. Composer 持有当前频道的发送选择。Gateway 派生每个 Bot 在该作用域的 Primary。两者互不改写。
4. Fleet 管理 Host Binding，频道会话管理器管理 Session Binding。解绑只影响当前关联，关闭会话解除全部关联。
5. Chats 按 turn_id 展示单轮执行，按 execution_id 核对实际执行。同一触发消息可关联多个 Turn，禁止用频道推断执行身份。
6. Interaction 独立于展示消息。Chats 和 Activity 共享决定状态，ACP 另行展示投递结果。投递成功不代表执行完成。
7. Chats、Fleet 和 Activity 共用按服务端、账号与权限隔离的执行数据。Gateway 为最终依据，页面派生摘要与角标。
8. iOS 和 Android 共享领域契约、状态语义与交互流程，使用各自的原生控件。

依据：[执行模型](../../docs/arch/BOT_EXECUTION.zh-CN.md) · [绑定与路由](../../docs/arch/SESSION_MODEL.md)

## 六、频道时间线

同一频道的所有 Session 共享一条时间线，按用户的可见权限展示消息。切换 Session 只改变 Composer 后续消息的发送目标。时间线和阅读位置由频道持有，切换目标不触发过滤、重新排序或跳转。已有 Turn 和 Interaction 保持原有归属。

- <a name="m13"></a>**M13** 在同一频道交错展示 Session A、Session B 和普通成员的消息。停在历史消息上，从自动切到 A，再切到 B。核对消息顺序和阅读位置不变，下一条显式发送携带 B 的 session_id。A 的后续输出仍在原频道可见。

手动按 Session 筛选是独立提案，尚未确认。

### Composer 与会话工具

Composer 显示“自动”或“Bot / 会话”。点击打开选择器，按 Bot 分组，分开展示当前选择、默认标记和活动状态。选择时保留草稿。管理器按权限提供创建、调整优先级、设为默认、解绑、恢复和关闭。修改默认目标不会改写显式选择。

| 场景 | 网关行为 | 移动端反馈 |
|---|---|---|
| 自动且未沿用原会话，不传 `session_id` | 优先使用解析出的 Bot 提及，其次是同频道被回复消息的 Bot，最后取频道默认 Bot，频道未配置时取工作区默认。按成员、权限和同意状态校验，再为各目标解析默认路由。 | 允许多 Bot。无候选时允许普通消息。区分没有 Bot 和已有 Bot 无可用路由。 |
| 显式指定会话 | 仅以该会话所属 Bot 为候选。无需提及。群组展开后若包含其他 Bot 则拒绝。 | 明确冲突时提供“切回自动”或编辑提及，保留输入，不自动重发。 |
| 回复历史消息 | reply_to_msg_id 表达回复关系，单独使用时不保证原会话。iOS 当前可能预填 Bot 和会话。 | 自动模式下同时发送 `reply_to_msg_id` 与可明确识别的原 `session_id`，包括非默认会话。已有手选受保护，禁止按最后加载的 Bot 子回复猜测。见 [D-043 验收](../../docs/testing/README.zh-CN.md#session-reply)。 |
| 目标解绑、关闭或过期 | 网关重新校验频道与目标。繁忙或暂时失联不改变默认排序。 | 明确失效时保留草稿，提示重选或切回自动。网络失败仅提示重试，禁止静默换目标。 |

双端均需验证以下行为。在 A 显式选择非默认会话，切到 B 后让 A 的请求迟到，B 不显示 A 的选项。回到 A，模拟目标被解绑，重新选择前不改投。自动提及两个 Bot，分别核对两个 Turn 及其交互。

依据：[消息路由](../../server/src/domain/messages.rs) · [iOS 回复与发送](../../apps/ios/Sources/State/ChatModel.swift) · [iOS 选择器](../../apps/ios/Sources/Views/ChatView.swift)

## 七、消息呈现与渐进式披露（已确认）

Cheers 是人与 Agent 共同工作的协作空间。用户应能看出谁在处理什么、是否需要自己行动，以及最终交付了什么。

1. **内容优先。** 人与 Agent 共用消息布局，突出作者、正文、文件与成果。默认隐藏时间戳和 BOT 标签。
2. **自动处理常规机制。** 默认路由、绑定与同步在后台完成。显式选择的目标在输入区持续可见。同一 Bot 的多个会话并发且容易混淆时，用会话名称区分输出。
3. **进度轻量且真实。** 有可靠事件时简述当前工作，否则只提示正在处理。不得编造步骤或百分比。正文已说明结果时收起进度。
4. **决策与异常明确。** 授权前说明请求方、操作、受影响资源和授权范围。冲突、失败和过期需说明影响与可用的下一步。区分用户决定、决定投递和实际执行。
5. **技术细节按需展开。** 默认折叠工具调用与 Trace。先展示摘要，再按权限提供设备、执行标识和诊断详情。任何层级都不得泄露凭据或敏感输入。
6. **保护阅读和操作上下文。** 在底部且没有进行选择、复制或查看详情时跟随输出。离开底部后保持阅读锚点，提供跳至最新入口。按消息身份原位更新，增量不单独计数。

### 双端验收

- <a name="m14"></a>**M14** 同一 Bot 的两个会话交错输出，期间插入一条人工消息。能区分两个会话，先完成的回复不移动其他消息，每条消息只计一次。
- <a name="m15"></a>**M15** 阅读历史、选中文字或展开执行详情时接收新消息。阅读位置、选区和展开状态保持不变。主动跳至最新后恢复跟随。
- <a name="m16"></a>**M16** 在 Activity 批准请求后模拟 ACP 投递失败。聊天卡与 Activity 均显示已批准但未送达，不显示执行成功，也不自动重放。

## 八、Activity Stack（频道一级入口已确认）

<a name="channel-tools"></a>

**M08 · 频道工具。** 按 [D-026](../../docs/arch/decisions/README.md#d-026)，Stack 与 Artifact 同属普通资源。全局 Activity 继续承载跨频道的个人待办。核查时的 [iOS 实现](../../apps/ios/Sources/Views/ViewBoards.swift)仍将 Stacks 放在 ViewBoard 内。

1. [D-014](../../docs/arch/decisions/README.md#d-014)　保留一份草稿，向上翻阅历史消息。从频道直接进入 Stacks，无需经过 ViewBoard。返回后核对草稿和阅读位置。
2. [D-015](../../docs/arch/decisions/README.md#d-015)　在支持引用的资源上点按 Add to Context，核对所选引用出现在原草稿中。移除引用后，原资源仍保留。全程无需拖拽。

### 暂缓的编辑提案

按 [D-016](../../docs/arch/decisions/README.md#d-016) 暂缓 M17。下列编辑方式仍待评审，M08 可独立验收。

- 手机以列表进入 Stack 详情，按画布筛选，按需打开关系图。保留会话草稿和阅读位置。
- 从消息或成果选择“加入 Stack”，从条目选择“建立关联”并点选目标。只允许同一频道、同一画布内的条目建立连线。移除引用不删除原内容。
- 拖拽可作为快捷操作。区分移动画布节点、重排条目和建立关系。手机自动布局仅作用于本地视图，避免覆盖桌面画布。共享排序需要先明确写入接口。
- <a name="m17"></a>**M17 · 暂缓。** 在同一画布内点按关联两个条目，定位原消息。核对浏览关系图不会改写共享坐标。共享排序需单独评审后启用。

依据：[Gateway](../../server/src/domain/activity_stacks.rs) · [Web 画布](../../frontend/src/features/chat/workbench/panels/ActivityStackTopology.tsx)

## 九、代码依据

- M01–M02、M11–M12：[启动](../../apps/ios/Sources/CheersApp.swift)、[主导航与通知](../../apps/ios/Sources/Views/AppShellView.swift)、[审批加载](../../apps/ios/Sources/Views/PushApprovalLoader.swift)、[Activity](../../apps/ios/Sources/State/ActivityModel.swift)。
- M03–M07：[导航状态](../../apps/ios/Sources/State/ShellModel.swift)、[列表](../../apps/ios/Sources/Views/DrawerView.swift)、[排序与未读](../../apps/ios/Sources/State/ConversationListModel.swift)、[新建会话](../../apps/ios/Sources/Views/PlaceholderScreens.swift)、[新建工作区](../../apps/ios/Sources/Views/NewWorkspaceSheet.swift)、[好友](../../apps/ios/Sources/Views/FriendsView.swift)、[Fleet](../../apps/ios/Sources/Views/AgentsView.swift)。
- M06、M08–M10：[频道页](../../apps/ios/Sources/Views/ChatView.swift)、[输入区](../../apps/ios/Sources/Views/ComposerView.swift)、[发送与回执](../../apps/ios/Sources/State/ChatModel.swift)。
- Android 差异：[当前导航](../../apps/android/app/src/main/java/com/cheers/android/ui/CheersApp.kt)目前包含列表、聊天和设置。[发送逻辑](../../apps/android/app/src/main/java/com/cheers/android/ui/chat/ChatViewModel.kt)与 M10 有差异。五个主入口属于目标架构，按真实功能可用性逐步接入。
