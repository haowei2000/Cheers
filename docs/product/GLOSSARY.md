# Product glossary · 产品术语表

[Capabilities](CAPABILITIES.md) · [能力矩阵](CAPABILITIES.zh-CN.md) · [Decisions / 决策](../arch/decisions/README.md)

Use the English names in contracts and the Chinese descriptions to disambiguate them. The Chinese definitions record the reviewed meaning. Field names and storage types belong to the [owning modules](../arch/README.md#contracts).

契约沿用英文名称，中文释义为评审原文。字段和存储类型以[所属模块](../arch/README.zh-CN.md#contracts)为准。

## Collaboration · 协作

| Term | Meaning | 中文释义 |
|---|---|---|
| Workspace | Membership and collaboration boundary. A list can aggregate several workspaces. | 工作区界定协作与成员范围。列表可跨工作区聚合。 |
| Channel / DM | Conversation with its own visible timeline and reading position. | 频道或私信持有按权限可见的时间线及阅读位置。 |
| Message | A contribution to the conversation. A reply can identify a candidate Bot when neither an explicit Session nor a Bot mention is present. `reply_to_msg_id` alone cannot pin the original Session. | 消息承载协作内容。未指定 Session 或提及 Bot 时，回复关系可影响候选 Bot。仅凭回复 ID 不能指定原 Session。 |
| Composer | Owns the current draft and send target for this account, server and channel. | 输入区持有当前服务器、账号和频道的草稿及发送选择。 |
| Activity | Personal work across channels. The originating domain handles each action. | 跨频道个人待办与历史，操作交给所属领域处理。 |
| Fleet | Management surface for Bots and Hosts, including their associations and readiness. | 管理 Bot、Host、两者关联和就绪情况的入口。 |
| Login session | The user's authenticated access to a server, revocable by device or account policy. | 登录会话代表账号访问，撤销登录不等于关闭 Agent Session。 |

<a name="execution"></a>

## Bot execution · 执行对象

[Execution model / 执行模型](../arch/BOT_EXECUTION.md) · [Routing / 路由](../arch/SESSION_MODEL.md) · [D-009](../arch/decisions/README.md#d-009)

| Term | Meaning | 中文释义 |
|---|---|---|
| Bot | The collaborator with a platform identity and permissions. | 协作身份与权限主体。同一 Bot 可以拥有多个会话。 |
| Host | An enrolled device running a Connector. Connectivity and a Bot's bridge readiness are separate signals. | 已配对的执行设备。设备在线与某个 Bot 能否执行分别判断。 |
| Agent Session | A Bot's conversation with an external Agent, identified in Cheers by `session_id`. | Bot 与外部 Agent 的会话。可作为下一次发送的目标。 |
| Binding | A Bot–Host association or a Session–scope association. Detaching a Session affects one scope. Closing it ends all bindings. | Bot 与 Host 的关联，或 Session 与作用域的关联。解绑影响一处，关闭会话解除全部关联。 |
| Primary | Default route computed by the Gateway for a Bot and scope. Manual selection leaves the default intact. | Gateway 按 Bot 和作用域派生的默认路由。手选会话不修改默认值。 |
| Turn | One execution unit. A message can trigger several Turns. Use `turn_id` and correlate the actual execution with `execution_id`. | 单轮执行。一个触发消息可对应多轮。按轮次与执行标识关联，不能凭频道判断归属。 |
| Interaction | An actionable request such as permission, form input or login confirmation. The message is a projection. | 需回应的请求，包括授权、表单、登录确认。消息仅展示，决定、投递与执行结果分别记录。 |

<a name="resources"></a>

## Resources and prompt · 资源与提示词

| Term | Meaning | 中文释义 |
|---|---|---|
| Resource | Addressable collaboration content. A Cheers URI names a resource. Resolution depends on support, identity and access. | 可寻址的协作内容。Cheers URI 标识目标，读取时仍须检查解析能力、身份与权限。 |
| Artifact / Stack | Peer resources for deliverables and organized references respectively. | 成果与引用集合是同级资源。Activity Stack 可从频道直接访问，区别于全局 Activity 和导航栈。 |
| Context / Add to Context | Supplementary prompt text for the Agent. Selected references can travel in a `context_bundle` and be rendered into that text. | 给 Agent 的补充 Prompt。用户可添加文本或资源引用。传输封装不改变语义。Agent 负责记忆与上下文窗口。 |
| OAuth scope / resource policy | A credential limits eligible operations. Resource access still depends on the acting identity and current policy. | OAuth 范围约束凭据可申请的操作，实际操作仍需验证主体和当前资源授权。 |

[Cheers URI](../../packages/cheers-interactive-core/src/cheers_uri.rs) · [Global URI](../../packages/cheers-interactive-core/src/global_uri.rs) · [Resolver / 解析入口](../../server/src/api/resources.rs) · [Prompt assembly](../../packages/cheers-acp-connector-rs/src/bridge_runtime/prompt.rs) · [D-026](../arch/decisions/README.md#d-026)–[D-030](../arch/decisions/README.md#d-030)

## Recovery · 恢复

| Term | Meaning | 中文释义 |
|---|---|---|
| Sync position | Extent of data reliably reconciled by a client. Mutable cards may need a fresh read. | 客户端可靠同步到的位置。原位更新的卡片还要复核。 |
| Read position | Accepted target for how far the user has read finalized messages in a conversation. | 目标设计中用户实际读过的已完成消息位置。仅同步或打开频道不足以证明已读。 |
| Mark all read | Deliberate user action for a bounded set of messages. | 用户在确定范围内主动清除未读，后续才完成的消息仍需独立判断。 |

[Compatibility cases / 新旧端验收](../testing/README.md#compatibility) · [D-055](../arch/decisions/README.md#d-055)
