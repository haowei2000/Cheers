# Bot 执行链路与数据模型

[English](BOT_EXECUTION.md) · 目标设计，非当前数据库快照

0145 增加会话活动状态、关闭原因和绑定优先级。0146 移除绑定 role 列，REST、WebSocket 和派发统一按有效绑定的优先级选择默认会话。0147 将会话活动状态、运行时状态、关闭原因和作用域迁移到 PostgreSQL 原生枚举。status 保留给 Connector 诊断和现有能力校验。0152 将审批、表单及登录确认写入 interactions，消息用于展示。

## 代码边界

- Web 的 `frontend/src/features/bot-execution/` 管理跨页面的执行状态和会话标签。聊天页面、面板和通用控件留在各自功能目录。
- 网关将执行规则和相应事务集中在 [domain/bot_execution](../../server/src/domain/bot_execution/)。HTTP 和 WebSocket 入口负责身份提取、接口权限、限流、响应和连接管理。登录会话、语音会话和通用频道逻辑保留在各自模块。迁移继续按序追加到 `server/migrations/`。
- Connector 保留 ACP 和 MCP 版本适配。协议事件映射到领域对象，外部 ID 按来源和执行上下文限定作用域。禁止单凭频道 ID 推断并发执行的身份。

| 模块 | 职责 |
|---|---|
| [hosts.rs](../../server/src/domain/bot_execution/hosts.rs) | 设备归属、管理状态、凭证轮换、撤销、删除和连接时间 |
| [host_bindings.rs](../../server/src/domain/bot_execution/host_bindings.rs) | Host 凭证认证、Bot 选择、绑定切换、禁用和 Bridge 就绪判断 |
| [pairing.rs](../../server/src/domain/bot_execution/pairing.rs) | 配对码限额、签发、查询、取消、清理、兑换事务和配置生成 |
| [mcp_check.rs](../../server/src/domain/bot_execution/mcp_check.rs) | 根据设备、网关和 Agent 的观测数据判断 MCP 连接情况 |
| [sessions.rs](../../server/src/domain/bot_execution/sessions.rs) | 会话生命周期和活动状态 |
| [routing.rs](../../server/src/domain/bot_execution/routing.rs) | 会话绑定优先级、默认路由和 REST 与 WebSocket 共享查询 |
| [turns.rs](../../server/src/domain/bot_execution/turns.rs) | 执行身份校验、首次活动、审批归属、MCP 授权与 Turn 查询 |
| [types.rs](../../server/src/domain/bot_execution/types.rs) | 会话相关的持久化枚举 |

配对兑换、重新绑定和手动激活共用同一把 Bot 事务锁。切换只将该 Bot 的其他活动绑定降为 standby。设备管理操作在持有设备行锁时核对归属，事务提交后再由入口断开受影响的连接。

## 目标字段和存储枚举

仅列相关字段，省略部分时间戳和现有业务列。内部 ID 用 VARCHAR(36)，时间用 TIMESTAMPTZ，? 表示可空。固定取值采用 PostgreSQL 原生 ENUM、Rust enum 和 TypeScript enum，JSON 保持 snake_case。当前已落地范围见[会话字段映射](SESSION_MODEL.md#session-enums)，其他实体随各阶段实施。provider、agent_type、stop_reason、event_type、operation_kind、resource 和外部 ID 保持开放。

| Table | Columns |
|---|---|
| bots | bot_id PK, created_by, username, display_name, description, avatar_url, scope, is_disabled, permissions JSONB, status_text, status_emoji, status_updated_at |
| host_pairing_codes | code_id PK, code_hash UNIQUE, created_by, bot_id, agent_type, device_name?, reserved_host_id?, reserved_binding_id?, host_id?, expires_at, redeemed_at?, revoked |
| hosts | host_id PK, owner_user_id, device_name, credential_hash?, credential_prefix?, credential_rotated_at, is_disabled, connector_version, capabilities JSONB, allowed_roots JSONB, connected_at?, disconnected_at?, last_seen_at?, revoked_at? |
| bot_host_bindings | binding_id PK, bot_id, host_id, agent_type, status, root_scope JSONB?, revoked_at?, UNIQUE(bot_id, host_id) |
| agent_sessions | session_id PK, bot_id, host_id?, provider, provider_account_id, provider_agent_id, provider_session_key UNIQUE, provider_session_id?, status, state, state_updated_at?, metadata JSONB, last_used_at, closed_at?, close_reason? |
| agent_session_bindings | binding_id PK, bot_id, session_id, scope_type, scope_id, priority INTEGER, created_at, updated_at, detached_at?, UNIQUE(session_id, scope_type, scope_id) |
| bot_runs | bot_run_id PK, task_id, execution_id? UNIQUE, chain_id?, session_id?, bot_id, host_id?, channel_id, trigger_msg_id, placeholder_msg_id UNIQUE, initiator_user_id?, origin, profile turn_profile, permissions JSONB, status, turn_state (generated), stop_reason?, error_message?, accepted_at?, started_at?, terminal_committed_at? |
| messages | msg_id PK, channel_id, channel_seq?, sender_id, sender_type, session_id?, turn_id?, task_id?, msg_type, content, content_data JSONB, is_partial, is_deleted |
| interactions | interaction_id PK, source, kind, state, external_request_id?, bot_id, channel_id, session_id?, turn_id?, execution_id?, tool_call_id?, msg_id, approver_user_id?, operation_kind?, resource?, args_hash?, request JSONB, response JSONB?, decision?, resolved_by?, resolved_at?, expires_at?, consumed_at?, data_connection_id?, delivery_state?, created_at, updated_at |
| channel_memberships | channel_id, member_id, member_type, role, joined_at, added_by? |
| bot_event_access | bot_id, channel_id, subject_kind, subject_id, event_class, capability, decision, updated_by, updated_at |
| approval_delegations | bot_id, channel_id, user_id, operation_kind, granted_by, revoked_at? |
| audit_approvals | id PK, interaction_id?, request_id?, bot_id?, channel_id, event_type, actor_id?, detail JSONB, created_at |

```text
BotScope              private | friend | everyone
PermissionEffect      deny | ask | allow
BotHostBindingStatus  active | standby | disabled
ActivityState         unknown | idle | running | requires_action
RuntimeSessionStatus  active | busy | idle | paused | terminated | revoked | expired | error
SessionCloseReason    closed | revoked | expired
SessionScopeType      channel | task | workspace | user | global
RunStatus             placeholder_created | pending | prepared | accepted | completed | failed | cancelled
TurnProfile           default | read_only | edit | custom
TurnOrigin            user | bot | scheduled | autonomous | system
InteractionSource     acp | mcp | cheers
InteractionKind       permission | approval | elicitation | confirmation
InteractionState      pending | resolved | cancelled | expired
ApprovalDecision      allow | reject
DeliveryState         pending | delivered | failed
MemberType            user | bot
ChannelRole           owner | admin | member | readonly
EventSubjectKind      role | user
EventCapability       initiate | see | respond
EventAccessDecision   allow | deny
BotPermission         channel.read | channel.write | messages.write | files.read | files.write
                      files.delete | workspace.read | membership.write | profile.write
```

## 派生状态和领域映射

```text
ConnectionState      unknown | offline | online
HostLifecycle        active | disabled | revoked
PairingState         pending | redeemed | expired | revoked
SessionLifecycle     open | closed
SessionBindingState  bound | detached
TurnState            queued | accepted | running | completed | failed | cancelled
ToolCallState        pending | in_progress | completed | failed
EventSource          cheers | gateway | connector | acp | mcp
```

## 生命周期与约束

1. 配对码按已兑换、已撤销、已过期、待兑换判定。兑换时原子消费并创建 Host 和绑定。Host 撤销优先于禁用。共享设备可服务多个 Bot，每个 Bot 最多一个未撤销的 active 绑定。root_scope 只能缩小 allowed_roots。设备连接与 Bot Bridge 就绪分别判断。Bot 仅持久化管理开关 is_disabled，个性签名不参与调度。
2. Session 保存工作目录、配置和原始 Host。关闭时同时写 closed_at 和 close_reason，解除关联。迟到的 ACK 不得重新激活会话。切换 Host 不自动迁移上下文。空闲不解除绑定。
3. 同一 Bot 和 Scope 内只选未解绑、未关闭的会话，按非负 priority、created_at、binding_id 升序选第一个，初始间隔 10。is_primary 动态计算。显式指定会话必须校验 Bot、Scope 和存活状态。忙碌或失联不改变默认会话。关闭或解绑后才递补。
4. Turn 复用 bot_runs，turn_id 引用 bot_run_id，execution_id 标识实际执行。保留派发租约、接收确认、重试和终态幂等。触发消息可启动多个 Turn，messages.turn_id 记录产出方。ACP v1 的响应与 v2 的接收确认分别适配，接收不等于完成。前台 idle 允许后台事件继续到达。
5. ToolCall 由 message_traces 和协议事件投影。复用 acp_event_logs、agent_bridge_events、bot_connection_events、task_chains 和 imported_session_histories。事件关联来源、Session、Turn、ToolCall、Interaction、顺序及时间。避免写入凭证和敏感输入。

## 权限与审批

按资源注册表将操作映射到 bots.permissions，例如 `{"files.read":"allow","files.write":"ask","files.delete":"deny"}`。新敏感操作默认拒绝。验证 Token、Host、绑定、Scope、频道和执行身份后，取 Bot 配置、Bot 成员权限、委托用户权限、资源规则的交集，deny 优先于 ask，ask 优先于 allow。各入口复用同一业务检查。用户任务必须保留原始委托人，自动化任务单独授权。bot_event_access 控制谁可发起、查看和响应事件。

### AUTH-01 的实际行为

Bot 所有者或管理员在 **Agent Access → Tool permissions** 配置。[注册表](../../packages/cheers-mcp-server/src/registry.rs) 将资源映射到上述九组权限，[授权模块](../../server/src/domain/bot_execution/authorization.rs) 在每次调用时计算有效权限。普通聊天回复仍通过 Turn 交付。

- `GET /api/v1/bots/{bot_id}/mcp-policy` 返回 `permissions` 覆盖项、`defaults` 和支持审批的 `approvable`。同一路径 PUT 接收 `{"permission":"files.write","effect":"ask"}`，一次原子合并一项。旧的 `narrow_to_sender` 参数失效。
- 默认允许已分类的常规操作，删除或移动文件默认询问。仅 `messages.write`、`files.write`、`files.delete` 提供询问选项。删除或移动要求频道角色为管理员或所有者，用户任务即使设为允许也要审批。收紧文件写权限时，待上传票据立即过期。
- 用户发起和 Bot 转派的执行都必须保留原始用户。存在这类执行时，仅绑定该频道的 Token 无权代替任务 Token 操作资源。无法按执行刷新 Token 的客户端应使用 gateway 或 acp 模式。定时、自主和系统执行可以使用 Bot 身份。没有委托人时，询问等同于拒绝。
- Bridge 上传图片时，网关用 Connector 的 `client_file_id` 中的任务 ID 查询当前 Bot、Host 和频道下的唯一有效执行，并重新校验委托人。旧任务和无法确定归属的图片上传会被拒绝。
- 仅原始用户可批准。卡片从创建起十分钟内可用。申请和执行分别检查目标工具 Scope 与当前授权。拒绝不消费审批。通过校验后原子消费一次，后续资源操作失败需要重新申请。

### AUTH-02 和 AUTH-03 的实际行为

[ExecutionContext](../../server/src/domain/bot_execution/execution_context.rs) 负责解析有效执行，[Authorization](../../server/src/domain/bot_execution/authorization.rs) 负责权限决策。Session 保存对话，Turn 保存一次执行的授权上限。切换主会话或修改模型都不会改变已派发的上限。

在输入区的 **Tools** 选择下一条消息的权限。发送成功后恢复默认，失败保留选择。也可在 `POST /api/v1/channels/{channel_id}/messages` 传入 `turn_profile`。只有 `custom` 同时要求 `turn_permissions`，例如 `{"content":"检查资料","turn_profile":"custom","turn_permissions":{"channel.read":"allow","files.read":"allow","messages.write":"ask"}}`。

| Profile | 本轮可以申请的最大权限 |
|---|---|
| `default` | 继承派发时的 Bot 权限与双方频道角色限制 |
| `read_only` | 频道、文件、共享工作区读取。正常的 Turn 回复仍可交付 |
| `edit` | 读取、发消息和写文件。删除与移动需要审批。禁止频道管理、成员变更和修改 Bot 状态 |
| `custom` | 只允许明确指定的操作，未列出的全部拒绝。空对象关闭本轮所有 Cheers 工具 |

1. 消息和每个目标 Bot 的授权快照在同一事务提交。读取 Turn 接口可查 `profile` 和 `permissions`。终态转派和 MCP 消息转派按父 execution_id 继承原用户与快照，再结合子 Bot 限制。
2. 签发及续签按工具注册表取请求 Scope 与有效操作的交集，交集为空返回 `invalid_scope`。每次 MCP 请求验证 Host 凭证、绑定、Bot、频道、执行和原用户。执行结束返回 403。频道级 Token 无法代替该频道内正在执行的任务。
3. `tools/list` 按本轮权限过滤。包含多个资源的 Scope 仍需逐个校验目标，审批申请同样检查目标权限。Bot 或角色收紧立即生效，放宽不能突破快照。审批只授权一次精确调用。
4. Connector 的 Direct、Gateway、ACP 都使用本轮凭证。旧路由不会切换到新执行。忽略新服务器配置的 Agent 会失去 MCP 访问。该限制只覆盖 Cheers 资源，本地 Shell、文件系统和其他 MCP 服务使用各自的权限机制。

旧版主动发帖没有 execution 时，只有唯一匹配且没有执行记录的旧任务链可用于保留取消状态和级联限制。存在多条候选链时保留发帖，停止子任务派发。两种情况都不推断委托用户或 Turn 权限。

### INT-01 交互记录

Interaction 从 pending 原子转为 resolved、cancelled 或 expired。拒绝也属于 resolved。ACP 可由 Owner、符合操作范围的受托人或获 RESPOND 授权的用户处理，保留原始 option ID。需要回传时单独记录投递结果。MCP 强制审批仅允许指定用户决定，绑定 Bot、频道、执行、资源及参数摘要，执行前复核权限、有效期并原子消费一次。消息仅展示，审计追加记录。只有实际阻塞前台工作的请求才触发 requires_action。

[交互模块](../../server/src/domain/bot_execution/interactions.rs) 与消息在同一事务内创建记录。更新以数据库时钟和有效执行为准，触发器同步更新消息和 audit_approvals。修改消息 JSON 无法更改选项、授权或已消费状态。

插入关联 Turn 的交互时，事务对匹配且仍处于 accepted 的执行加共享锁，持有到提交。若执行已结束，卡片和频道序号一并回滚。Turn 正常结束或被回收时取消未决请求，提交后广播已保存的卡片。若迟到响应先于扫描器完成过期处理，网关在返回 HTTP 409 前广播过期卡片。权限审批的 Trace 和卡片使用同一份实时可见性检查结果。

- ACP 的 delivery_state 单独记录回传。delivered 表示网关已将决定放入原数据连接对应的控制队列，无法证明 Agent 已执行。连接被替换或入队失败时显示 failed。扫描器将超过一分钟仍未确认投递的决定标记为失败，不自动重放。表单提交值仅转发，不写入交互响应、消息或审批审计。
- MCP 无需通过 ACP 回传，delivery_state 为空。授权从创建时起最多有效十分钟。使用前重新检查本轮权限，按原始用户、执行和参数摘要原子消费一次。

## 实施顺序与验收

1. Web 统一显示。busy → running，active → unknown。paused 和 error 保留提示，工作状态暂记 unknown。网关升级时同时更新 REST、WS 和 Connector。
2. 新增 Session 字段并回填。旧 terminated/revoked/expired 写入关闭原因，旧 primary 优先。历史 detached_at 可能源于空闲，不能直接用来判断解绑。验证关闭与 ACK 竞争、默认递补、越权关闭和显式路由。
3. 关联 Turn、消息及 Trace，验证同频道并发任务的 Token 隔离。调整配对，验证重复兑换、撤销、共享 Host 和旧凭证。
4. 迁移 Interaction 和权限，验证多人响应、超时、离线投递、参数变更、重复消费、权限收紧和无委托身份。新旧数据核对后再移除旧字段。每阶段验证空库安装和现有库升级。

参考 [Session](SESSION_MODEL.md) · [任务投递](TASK_DELIVERY.md) · [MCP 权限](MCP_AUTH_ISOLATION.md) · [ACP 审批](ACP_APPROVAL_FLOW.md)

### 0144 → 0152 上线与核对

1. 排空旧网关写入，备份数据库，执行[只读预检](../../scripts/session-0145-preflight.sql)并保存结果。按 Bot 和作用域复核旧 detached_at、无主和多主记录。此前唯一索引包含 Provider 维度，同一 Bot 和 Scope 可能有多个旧 primary。若有歧义先核对预期目标。
2. 部署包含 0147、0146 和 [0145](../../server/migrations/0145_session_lifecycle_and_binding_priority.sql) 的新网关。旧写入端没有 priority，不能与新版本混跑。回滚到 0144 需恢复备份并核对切换后的新增数据，不能仅回退二进制。
3. 回填保留旧网关可寻址的所有开放绑定。关闭时间取历史 updated_at 估值，旧 state_updated_at 留空。优先级按开放、旧 primary、最近使用时间降序，再按创建时间和 ID 升序，间隔 10。核对关闭原因、路由与预检清单。
4. [0146](../../server/migrations/0146_session_routes.sql) 删除旧 role 列及相关索引。升级后从 agent_session_routes 核对每个 Bot 和作用域的首选会话。禁止混跑 0145 写入端，回滚到 0145 同样需要恢复备份并核对新增写入。
5. 从 0146 升级时，先运行[枚举预检](../../scripts/session-0147-preflight.sql)。遇到未识别作用域或同一会话的 dm/channel 冲突，先核对数据。停止旧 Gateway 并备份，预留表重写和排他锁时间。[0147](../../server/migrations/0147_session_enums.sql) 将 dm 归为 channel，重建路由视图。核对迁移前后的会话、绑定和默认路由。回滚需恢复备份并核对新增写入。
6. [0148](../../server/migrations/0148_host_lifecycle.sql) 删除 hosts.status，增加 is_disabled 和 disconnected_at，将 bot_host_bindings.status 改成 PostgreSQL 原生枚举。升级前停止旧网关并备份，回退需要恢复备份并核对新增写入。迁移会把旧待配对设备的 ID、绑定 ID 和名称移到配对码，清理没有凭证的待配对记录。无法确定归属的旧码作废。
7. 升级 [0149](../../server/migrations/0149_turn_lifecycle.sql) 前停止旧网关写入并备份，在 0148 上执行[只读预检](../../scripts/turn-0149-preflight.sql)。未知派发状态或重复 execution_id 会阻止迁移。核对原始授权和终态回执，禁止自动重编号。预留表重写和索引构建时间。回滚需要恢复备份并核对新增写入。
8. 部署 [0150](../../server/migrations/0150_bot_resource_permissions.sql) 前停止旧网关写入，备份数据库并记录关闭过用户权限限制的 Bot。迁移会删除旧开关，所有 Bot 继承资源默认值。网关和 Web 同步升级。检查依赖旧开关的自动化，回滚须恢复备份并核对新增写入。
9. 升级 [0151](../../server/migrations/0151_turn_profiles.sql) 前停止旧网关写入并备份。历史 Turn 使用升级时 Bot 权限回填，无法复原历史角色。同步升级 Connector 至 0.1.66，旧本地代理可能复用跨轮凭证。
10. 升级 [0152](../../server/migrations/0152_interactions.sql) 前停止旧网关写入，备份数据库并尽量处理完待审批项。迁移保留历史结果，取消无法验证原连接的旧待处理卡，旧授权不可消费。需要继续时重新发起请求。

### 0149 至 0151 升级前的只读检查

在旧网关停止写入后运行[升级预检](../../scripts/bot-execution-0152-preflight.sql)。从仓库根目录执行下方命令，使用指向待检查数据库的只读连接。结果按 Bot 汇总，同一条记录可能出现在多行。脚本纳入软删除的卡片，与 0152 迁移范围一致。

```sh
psql "$DATABASE_URL" -X -v ON_ERROR_STOP=1 -f scripts/bot-execution-0152-preflight.sql
```

| 结果 | 上线前的处理 |
|---|---|
| `delegation_opt_out` | 仅 0149 可查。核对依赖旧权限开关的自动化，0150 会删除该开关。 |
| `active_turns`、`missing_initiator` | 核对已接受且无终态回执的任务。后者为其中缺少原始委托人的用户或 Bot 任务，不能补用 Bot 所有者身份。 |
| `pending_cards`、`unspent_mcp_approvals` | 尽量完成待处理请求。后者统计最近十分钟已批准但尚未消费的 MCP 请求。升级会取消旧待处理卡，旧授权需重新申请。 |
| `skipped_cards`、`unlinked_request_ids` | 前者的 JSON 不是对象，迁移会跳过。后者的请求 ID 缺失、长度无效或重复，保留历史但不关联外部请求 ID。 |
| `no_findings`、`unsupported_schema` | 前者表示本次检查未发现受影响的记录。后者提示核对迁移版本及成功标记，不能当作零风险结果。 |

### Host 与配对接口

[领域规则](../../server/src/domain/bot_execution/hosts.rs) 区分设备管理、连接、绑定和配对。Web 类型见 [hosts.ts](../../frontend/src/api/hosts.ts)。

- `POST /bots/{bot_id}/hosts` 仅签发一次性配对码。返回的 host_id 和 binding_id 是安装命令预留的 ID。只有 `POST /hosts/redeem` 成功才写入设备和绑定，并将原活动绑定转为 standby。
- `GET /bots/{bot_id}/hosts?pairing_id=…` 单独返回 pairing_state，hosts 里只有已配对设备。用预留 ID 调用 `DELETE /bots/{bot_id}/hosts/{host_id}/pairing` 取消配对。已兑换返回 409。
- `POST /bots/{bot_id}/hosts/{host_id}/disable` 只禁用该 Bot 的绑定，使用同路径下的 activate 恢复。`PATCH /me/hosts/{host_id}` 修改 is_disabled，作用于所有绑定，保留凭证。撤销设备会清除凭证哈希并撤销所有绑定，恢复使用需要重新配对。
- Bot 视角的 status 表示绑定角色，lifecycle 表示设备管理状态。任意已认证连接使 connection_state 为 online，未连接时按是否有 last_seen_at 区分 offline 和 unknown。只有该 Bot 在同一台设备上的控制和数据连接都可用，且设备和绑定有效时，online 才为真。

### Turn 身份与状态

Bot 所有者或管理员通过 `GET /api/v1/bots/{bot_id}/turns/{turn_id}` 读取单次执行。Web 使用 [BotTurn](../../frontend/src/api/bots.ts)。新请求独立生成 turn_id 和 task_id。turn_id 对应 bot_runs.bot_run_id，task_id 标识可重复投递的任务。Connector 在接受时提供全局唯一的 execution_id，Gateway 从认证连接记录 host_id。旧记录缺少可靠证据时保留空关联，不根据当前主会话或设备补猜。

| 内部派发状态 | 对外 TurnState |
|---|---|
| placeholder_created、pending、prepared | queued |
| accepted，尚无执行活动 | accepted |
| accepted，已收到有效增量、执行 Trace、交互请求或 MCP 工具调用 | running |
| completed、failed、cancelled | 对应终态 |

派发前取消产生 cancelled，回收孤立占位产生 failed。收到 done 或 error 时，消息与终态回执同事务提交。没有中间事件时可直接从 accepted 到终态。晚到的 prompt_finished 可补充 stop_reason，保留原回执。仅排队、签发 Token 或列出工具均不会启动计时。

产出消息及审批卡保存 turn_id、session_id。旧 Bridge 帧通过占位消息定位执行，同时核对携带的身份。Trace 保留 Agent 的 run_id，工具事件按执行范围合并。Connector 0.1.66 按执行隔离本地凭证和 MCP serverId。三个传输模式下，普通任务都携带 execution_id。

### 分阶段验收清单

会话、Host、Turn、资源授权、交互和 Connector 恢复阶段均已验收。保留文件存储，只有决定采用 SQLite 后才启动 SQL-01。勾选时附提交号、测试命令或手工步骤及实际结果。未验证项保持未勾选。

- [x] **WEB-01 · Web** 选择器和管理面板对同一会话显示一致。覆盖四种状态及旧值映射，切换频道后不展示上个频道的记录。
  - 基于 c1cbbe29 的工作区，Chromium 真实组件与模拟数据验证通过。覆盖九种输入、切换时新频道尚未加载及旧请求晚到。未连接真实网关。 `cd frontend && INTEGRATION_BASE_URL=http://127.0.0.1:5187 E2E_GATEWAY_URL=http://127.0.0.1:18187 pnpm exec playwright test session-activity.e2e.ts`
- [x] **DB-01 · Gateway** 空库安装及从 0144 测试快照升级均成功，重复启动无校验和错误。按 Bot 和作用域核对会话数、默认会话和终态原因。历史空闲记录仍可寻址，无法判定的记录列出待核对。
  - 基于 c1cbbe29 工作区，SQLx 空库及 0144 样本均达到 145/145，重复启动成功。两 Bot、三类作用域、八种旧状态，保留 9 个会话，7 个有效绑定和 4 个关闭关联。测试使用专属连接池执行以下用例，标准 SQLx 测试命令适用于隔离 CI。 `cd server && cargo test --features integration --test session_migrations --test session_attach --test session_lock_order`
  - 0147 回归通过。session_migrations 验证空库、0144 样本升级、重复执行、非法标签拒绝和 dm 归一化。逐一校验四种枚举的 20 个标签在 PostgreSQL、SQLx 和 JSON 间往返一致。
  - 未识别作用域和 dm/channel 冲突分别触发回滚，旧路由视图可读。工作树 Gateway 达到 147/147，升级前后会话、绑定和路由摘要一致。使用 TOTP 测试账号创建会话，REST 与 WebSocket 的 state、status、role 和数字 priority 一致，Chromium 解绑与恢复通过。
- [x] **SES-01 · Gateway** 新建会话和绑定同事务提交。注入绑定失败后无孤儿会话。完成最后一轮仅转空闲，解绑仅影响指定关联，关闭同时写关闭原因并解绑，迟到 ACK 不得重开。
  - 工作树 c1cbbe29 上的 session_attach、session_lock_order 通过。故意触发频道外键失败后残留会话为零，跨作用域解绑保留另一条关联，关闭后 ACK 被拒绝。
- [x] **SES-02 · Gateway** 同一 Bot 和 Scope 下用优先级 10、10、20 验证稳定排序和递补。忙碌、未知或断线不换目标。显式选择覆盖默认。跨 Bot 或跨频道的关闭、改序和发送均被拒绝，数据不变。
  - session_lock_order、flows 和 dispatch_intents 的定向用例通过。断线时拒绝发送，排序保持不变。通过真实消息事务捕获派发帧，自动和显式目标 ID 均符合预期。未连接外部 Agent。
- [x] **SES-03 · Gateway** REST、channel.sessions.read、Web 和实际派发选择相同默认会话。并发改序与关闭后，最多一个有效默认会话，无候选时返回空。
  - 工作树专属连接池共通过 13 个后端用例，含两种迁移和审批投影。无缓存构建并重建 Gateway 后健康检查正常，迁移 146/146。测试账号启用 TOTP 后新建三个会话，检查同分、零优先级和提升。Chromium 组件接入真实 REST 和 WS 数据验证默认选择、解绑及恢复。并发关闭和改序后仅一个默认，移除最后候选后列表为空。模拟数据 Playwright 回归 2/2 通过。
- [x] **HOST-01 · Host** 过期、撤销、未兑换的配对码不产生设备。并发兑换仅一次成功。共享 Host 上禁用一个绑定不影响另一 Bot，撤销设备后旧凭证失效。
  - 基于 cc44f994 的工作树使用隔离连接池，host_migrations、flows 和 task_acceptance_ws 共 6 项定向测试通过。真实网关与模拟 Bridge 验证并发兑换、共享设备双通道和 OAuth 授权隔离。注入绑定主键冲突后，配对码仍可用，原连接保持在线，未留下新设备。无缓存重建网关后健康检查正常，迁移 148/148。Chromium 使用模拟接口通过 6 个配对与 Fleet 用例。
  - 领域规则集中后，使用工作树专属连接池复跑 [task_acceptance_ws](../../server/tests/task_acceptance_ws.rs) 的 4 个 Host 用例。验证配对竞争与回滚、共享设备隔离、MCP 连接信息，以及重新绑定和轮换凭证。重复绑定保持原 ID，轮换后旧凭证被拒，新凭证可建立双通道。
- [x] **TURN-01 · Turn** 同频道并发两个 Session，交错回传消息、调用和审批，按 execution_id 核对身份与 Token，零串用。接收确认不结束 Turn，重复终态只提交一次。
  - 基于 944e4f7f 的工作树使用专属连接池，通过 13 项 [Gateway 与模拟 Bridge 测试](../../server/tests/task_acceptance_ws.rs)、10 项派发与回收测试、2 项迁移与枚举测试。双会话交错测试覆盖重复工具 ID、错误身份、跨执行审批、设备切换、回执重放和单侧 Token 失效。前端 traceEvent 和 agentRunSummary 共 21 项通过。
  - Connector 0.1.65 执行 `cargo test --locked --offline`，292 项通过，覆盖本地代理及 MCP over ACP 的同频道执行隔离。另用本机 codex-acp 通过真实 Agent 与模拟 MCP 上游的初始化测试，未发送模型提示。
  - 工作树 Gateway 通过 0149 预检，备份后无缓存构建并强制重建。迁移 149/149 成功，/health 返回 ok。隔离安装的 Connector 0.1.65 发布版两次通过 desktop_onboarding_smoke。
- [x] **AUTH-01 · Authorization** 分别撤销 Bot、用户、Scope 和资源权限，受限操作均无副作用。缺失委托身份不得升级权限。审批后收紧权限仍须拒绝。
  - 基于 92f5f467 的工作树使用专属测试库，通过 9 项 task_acceptance_ws、3 项 agent_uploads、11 项 flows 和 2 项 session_migrations。验证空库、0149 旧开关升级、非法枚举、审批前后分别撤权、缺失委托人、Scope 不足、重复审批、Bridge 图片和上传票据失效。拒绝后文件保留，审批未消费，未生成额外消息。
  - MCP 注册表与工具目录 37 项测试通过。Bot 和 Fleet 前端单测 29 项、模拟接口的 Chromium Fleet 路由 3 项通过，覆盖 390、768 和 1280 像素。类型检查和构建通过。本次修改的组件设计扫描无问题，全局扫描当时报告了 SessionsPanel.tsx 问题。
  - SQLx 离线查询校验通过。网关单测 571 项通过，另在隔离库通过一项历史导入测试。无缓存构建并强制重建独立验证网关，空库迁移 150/150 成功，`/health` 返回 `ok`。原开发库未升级，旧开关使用量未核对。
- [x] **AUTH-02 · 统一执行身份和权限决策** 签发、调用、审批、Bridge 上传和票据校验复用执行上下文与资源决策。结束、身份错配和撤权后拒绝。
  - 基于 92f5f467 的工作树通过 SQLx 校验、572 项网关单测及一项隔离历史导入测试。独立测试库运行 12 项 task_acceptance_ws、11 项 flows、3 项 agent_uploads 和 3 项 session_migrations。覆盖并发 Session、原始委托人、角色收紧、审批重放、上传失效和空库及升级。
- [x] **AUTH-03 · Turn Profile 和跨轮隔离** 在同一 Session 连续发送只读、编辑和自定义消息，验证 Scope、公开工具、旧 Token 403、子 Bot 继承及权限上限。网关无缓存构建并强制重建后，专用验证库升级至 151/151，健康检查通过。
  - Connector 0.1.66 常规测试 293 项通过。隔离安装的发布版通过启动检查。另用本机 codex-acp 和模拟上游验证初始化及工具发现。跨轮请求使用模拟 Agent，未发送真实模型提示。
  - Web 通过 8 项定向单测、4 项输入区及 1 项 Bot 权限模拟 Chromium 测试、两类类型检查和生产构建。全局设计扫描当时报告了 SessionsPanel.tsx 问题。
- [x] **INT-01 · Interaction** 多人响应与超时竞争仅一个终态。拒绝、过期、参数变化和重复消费均不能执行。已批准但投递失败可见，重连后旧决定不能应用于新请求。
  - 基于 253e7c19 的工作树使用隔离库运行 task_acceptance_ws、bot_visibility_policy、dispatch_intents 和 session_migrations 的定向用例。覆盖并发响应、连接替换、表单隐私、拒绝及过期授权、修改消息、跨轮重放、空库与 0151 升级。SQLx 校验通过，网关无缓存构建并强制重建，专属验证库迁移 152/152，健康检查通过。
  - Web 通过 18 项定向单测和 3 项使用模拟 HTTP 响应的 Chromium 审批卡测试。类型检查和生产构建通过，设计扫描当时报告了 SessionsPanel.tsx 问题。
  - 面板复查通过。优先级采用 InlineEditActions，取消后保留原值。解绑会话归入独立的 ItemSection，使用 OperationsItem 执行重新绑定。7 处违规已修复。Web 通过 pnpm design-system:check、20 项定向单测、5 项 Chromium 测试、两类类型检查及生产构建。
  - 基于 64f0d7e6 的复查覆盖了分配频道序号时的竞争、正常结束和异常回收时的取消、事务回滚不广播，以及审批、表单、登录确认三类迟到响应。[WebSocket 测试](../../server/tests/task_acceptance_ws.rs)核对实时卡片与持久化结果。[回收测试](../../server/tests/abandoned_execution_recovery.rs)分别注入语句失败和提交失败。
- [x] **REC-01 · Connector** 在接受后、终态落盘后和 ACK 丢失时分别杀进程重启。核对未重复执行、结果按原 ID 重传且只提交一次，跨账户或 Host 不回放。
  - 基于 253e7c19 的工作树，使用独立 PostgreSQL 测试库、真实网关、Connector 0.1.66 和模拟 ACP Agent。[进程测试](../../server/tests/support/connector_recovery.rs)在本地拦截指定帧，强制终止测试专用 Connector。两项测试均通过，未使用真实模型。Connector 常规测试通过 293 项，跳过一项需外部 Agent 的测试。
  - 首次 prompt 进入后杀进程，重启并重复投递相同任务，网关返回 owned，调用日志只有一次。将占位消息调至宽限期外并重启网关，回收后原执行 ID 保留，无成功回执。
  - 结果落盘后中断，切换账户和 Host 各观察 6 秒，均未回放。恢复原绑定后提交结果，丢弃 ACK 并再次杀进程。重传帧与原帧一致，数据库回执不变，仅有一条结果消息。收到匹配的 ACK 后待发文件清除。
- [ ] **SQL-01 · SQLite** 仅在启用 SQLite 时验收。重复导入无重复记录，模拟磁盘满、崩溃、写竞争及回退，已确认映射和待投递结果无丢失。

## Connector 崩溃恢复与 SQLite

当前保留文件存储。[state.rs](../../packages/cheers-acp-connector-rs/src/state.rs) 原子替换会话映射文件，按账户和 provider_session_key 查找 ACP session ID，空闲映射保留 30 天。[terminal_outbox.rs](../../packages/cheers-acp-connector-rs/src/terminal_outbox.rs) 单独保存不可变终态帧，按端点、账户、Bot 和 Host 隔离。只有对应的已提交 ACK 才能删除记录。PostgreSQL 的 bot_runs 决定执行归属。

持久化保证从终态写入完成时开始。如果 Agent 已执行操作但 Connector 尚未落盘就崩溃，结果可能丢失。网关保留执行归属并等待回收，不自动重做该操作。

在具备 Python 3 和独立 SQLx 测试库的 Unix CI 中，从仓库根目录执行以下命令。默认测试跳过这两个需要独立二进制的用例。

```sh
cargo build --locked --manifest-path packages/cheers-acp-connector-rs/Cargo.toml
export CHEERS_CONNECTOR_SMOKE_BINARY="$PWD/packages/cheers-acp-connector-rs/target/debug/cce-acp-connector"
cd server
cargo test --locked --features integration --test task_acceptance_ws connector_crash_ -- --ignored --test-threads=1
```

| 重启时看到的事实 | 恢复动作 |
|---|---|
| 仅有会话 ID | 先标 unknown，确认 Host 和 Gateway 会话仍有效，再尝试恢复原生会话。恢复失败时明确提示上下文丢失。 |
| 已接受但没有终态 | 与 Gateway 核对 execution_id，禁止根据本地 running 重发 prompt 或工具调用。无法确认结果时进入现有对账和回收流程。 |
| 终态已落盘，ACK 丢失 | 重发相同 client_msg_id 的结果。网关幂等提交，匹配 ACK 后清理。 |
| 审批尚未完成 | 以 Gateway 为准。原等待者消失时取消或过期，禁止将旧决定应用于新请求。 |

多进程写入、跨记录原子提交或积压扫描成本成为实际问题时，再引入 Connector 本地 recovery 模块和 SQLite。候选表为 session_mappings(scope, provider_session_key, acp_session_id, updated_at, prompt_context)、terminal_outbox(scope, client_msg_id, execution_id, frame, created_at)，主键为各表前两列。scope 包含上面的隔离维度。需要对账时可加 execution_checkpoints(scope, execution_id, phase, updated_at)。仅记录恢复线索，禁止存放访问令牌或可重用审批授权。

切换前验证旧文件幂等导入、版本回退、断电、磁盘满、两进程竞争、跨 Host 隔离和 ACK 丢失。导入校验通过前保留旧文件，切换后只允许一个存储后端写入。SQLite 无法恢复进程内等待者，也无法证明外部命令是否已产生副作用。
