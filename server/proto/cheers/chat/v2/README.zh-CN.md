# 消息提交 v2

[English（权威原文）](README.md) · 中文

结构由 [submissions.proto](submissions.proto) 定义，生成 Rust、TypeScript、Swift 和 Java/Kotlin 类型。新增 HTTP 入口使用 ProtoJSON；既有 v1 保持原解码与返回格式。iOS 与 Android 已接入各自的持久待发送队列与 v2；Web 已有经过测试的生成类型适配器，线上发送仍保持 v1，等待浏览器持久化与恢复接入。

- `POST /api/v2/channels/{channel_id}/messages`：必须携带客户端生成的 UUIDv7 `submission_id`，正文只能选择 `text` 或 `forward`。Context 只是补充 Prompt 与资源引用；真正上下文管理仍归 Agent。
- `GET /api/v2/channels/{channel_id}/submissions/{submission_id}`：恢复已提交的回执；当前频道访问权限仍然有效。
- 首次提交 201，原请求重放 200。`COMMITTED` 只代表消息与派发意图已持久化，不代表 Agent 已执行。
- 同一账号与操作内复用 UUID，但修改内容或频道，返回 409。重试必须保留原 UUID 与原请求。回执先于时效检查及目标解析。
- 未出现过的 UUID 只允许在数据库时间之前 24 小时、之后 5 分钟内首次接收；过期返回 410，时钟超前返回 400。
- 消息、冻结的 Bot/Session/Turn 目标、回执与通知调度在同一事务提交。进程内并发接收限制为连接池一半，给校验留出连接。
- 活跃回执随消息保留。首次软删除或物理删除后清除回执内容与消息链接，保留最小墓碑 90 天；重复删除不延长。清理后旧 UUID 的时效检查防止重新发送。
- 查询不到返回 `SUBMISSION_UNKNOWN`，不证明原发送失败。必须用原 UUID 恢复，不能自动更换 ID 重发。
- 整体请求 256 KiB、文本 64 KiB、Prompt 16 KiB、引用最多 16、标签 200 个 Unicode 标量、读取参数 JSON 8,000 字节、转发 1～100 个不同消息、JSON 嵌套最多 32 层。扩展最多 8 个、单个 16 KiB、合计 64 KiB，但当前没有注册处理器，未知命名空间整体拒绝。Interaction 输入沿用既有 20,000 字节及动作校验。
- 无效、不可访问、超限或目标过滤后会丢失的引用整体拒绝，不静默截断。缺失的可选字段与显式空字符串不同，显式 null 拒绝。错误采用生成的 `error/code/message/violations` 信封。
- 通知任务只持久化 ID，重放不再次调度。后台 worker 等待既有尽力投递流程后确认任务；崩溃可能重复外部通知，不承诺 exactly-once 推送。Agent 派发恢复继续归既有 dispatch worker。

完整字段、错误语义、验证命令与剩余客户端迁移工作见[英文原文](README.md)。四端共享序列化样例与 Gateway 真实数据库/HTTP 测试分别验证结构兼容和业务行为。

AI_CONSENT_REQUIRED 错误通过类型化 ai_disclosures 保留原有用户审查资料，不自动授权。新增 v1 单条消息读取复用现有 DTO 与权限检查，供回执对账。iOS 与 Android 在频道进入及重订阅时恢复，未打开频道留到进入后处理；Android 已验证 APK 编译、JVM 持久化与真实 HTTP 适配器测试。便携测试与 JVM 测试不替代模拟器、真机和真实 Gateway/Agent 联合验证。

Web 后续切换需统一服务器/账号/频道隔离的浏览器持久队列与多标签页协调，再接入频道进入/重连、保留新草稿修改、显式授权、转发、桌面 QuickPanel 与资源动作；确认旧发送时保留后续新增 Context。需验证存储不可用、刷新、标签页竞态、退出/切换服务器、Cookie 续期及桌面 WebView 能力。当前纯适配器不新增线上 v2 发送。
