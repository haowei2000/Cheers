# 消息分页、重连与已读

**2026-12-27 复核。** [REST 入口](../../server/src/api/messages.rs)和 [Resource 入口](../../server/src/resource/messages.rs)分别鉴权，共用 [Gateway 消息查询](../../server/src/domain/messages.rs)。下文区分查询现状和跨端验收目标。

## 精确已读兼容目标

**现状。** [旧接口](../../server/src/api/channels.rs)收到 `POST /api/v1/channels/{channel_id}/read` 后由服务端写入 `last_read_at = NOW()`，未读统计比较消息创建时间。Bot 占位先创建，[完成时](../../server/src/gateway/stream.rs)才分配[频道序号](../../server/src/domain/channel_seq.rs)。用户在流式回复中离开时，旧逻辑可能漏计稍后才完成的消息。

**已确认目标。** 同一服务器、账号、频道内遵循三条独立规则。具体请求字段和存储迁移另行评审，见[联合验收](../testing/README.zh-CN.md#compatibility)。

- [D-036](decisions/README.md#d-036) 要求记录可靠补齐的位置。重连时继续分页或明确重建有限窗口，不能用实时收到的最大序号跳过缺页。[Interaction 投影](../../server/migrations/0152_interactions.sql)会原位更新旧消息，需另行复核可变对象。
- [D-037](decisions/README.md#d-037) 要求按实际可见的终态消息推进阅读位置。用户也可以主动标记确定范围内的全部消息为已读，之后完成的消息另行判断。
- [D-055](decisions/README.md#d-055) 要求精确阅读位置启用后，旧接口不得覆盖位置或改变其派生未读数。旧客户端按能力降级并提示升级。

---

## 1. 消息与列表投影

消息落库于 `messages` 表。列表字段由 [`MessageDto`](../../server/src/infra/db/models.rs) 定义，实时事件另有[帧信封](../../server/src/gateway/realtime/frame.rs)。文件引用以 `file_ids` 持久化，查询时批量补齐 `files`、预览与下载地址。

## 2. 查询入口

| 入口 | 读取条件 |
|---|---|
| REST `GET /api/v1/channels/{channel_id}/messages` | 校验当前用户的频道成员资格。 |
| Resource `channel.messages` | 按请求主体执行 `authorize_channel_read`。通过 MCP 调用还要检查工具权限。 |

历史分页共用 `list_channel_messages`，重连补齐共用 `list_channel_messages_since_seq`。两种查询均排除 `is_partial` 或 `is_secret` 为真的记录，可包含带 `is_deleted` 标记的消息。

## 3. 统一参数和兼容字段

| 用途 | REST 与 Resource 参数 |
|---|---|
| 较早历史 | `before`、`before_id`、`around_id` |
| 较新历史 | `after`、`after_id` |
| 重连补齐 | `since_seq` |
| 页大小 | `limit` 默认 50，服务端限制在 1 至 200 之间 |

REST 非空 `query` 优先走搜索分支。普通列表入口先处理 `since_seq`，再处理历史游标。历史查询按上列顺序选择同一方向的第一个参数，`around_id` 等同于 `before`。同时给出两个方向时，REST 返回参数错误，Resource 返回 `INVALID_PARAMS`。MCP 的 [`read_messages` 工具](../../packages/cheers-mcp-server/src/registry.rs)只公开 `channel_id`、`limit`、`before`、`after` 和 `since_seq`。

---

## 4. 分页模型（核心）

### 4.1 排序键

历史窗口按 `created_at` 排序，时间相同时按 `msg_id` 排序。

无游标和 `before` 先倒序读取，再反转本页。`after` 按升序读取。三者均按创建时间升序返回。`since_seq` 则按 `channel_seq` 升序返回，两种顺序在流式消息延后完成时可能不同。

### 4.2 窗口行为

| 请求 | 窗口 |
|---|---|
| `before = X` | 严格位于消息 X 之前的历史记录，排除锚点。 |
| `after = X` | 严格位于消息 X 之后的历史记录。流式回复的创建时间可能早于锚点，重连补齐使用 `since_seq`。 |
| 无游标 | 最近一页，供首次加载。 |
| `since_seq = N` | 满足 `channel_seq > max(N, 0)` 的终态消息。按返回窗口推进，不能按序号差推断本端能看到的消息数量。 |

### 4.3 `LIMIT + 1` 判定更多

查询最多取 `limit + 1` 行。多取到一条时，`has_more = true`，响应只保留前 `limit` 条。此判断无需统计所有记录。

## 5. 响应元数据

REST 与 Resource 都在 `messages` 和 `data` 返回同一页，客户端消费一次即可。REST 另返回本页条数 `count`。两端共用以下 `meta` 字段。

- `has_more` 表示本次查询多取到一条。历史分页使用此字段决定是否继续。
- `has_more_before` 和 `has_more_after` 在当前历史查询中标记方向。例如无游标时，即使只有一条消息，`has_more_before` 仍为真。不能对两个方向取逻辑或推导 `has_more`。
- `since_seq` 查询单独计算 `has_more_after = has_more`，`has_more_before = false`。
- `anchor_found` 记录历史锚点查找结果，无游标和 `since_seq` 查询返回真。`limit` 为生效页大小。

## 6. 已知边界

- 历史锚点找不到时，`before` 回到最近一页，`after` 返回空页，两者均设置 `anchor_found=false`。客户端需检查该字段，避免把回退页拼成连续历史。
- 文件上传下载见[文件存储](FILE_STORAGE.md)。消息携带的资源引用见[补充 Prompt 与引用](../design/RESOURCE_CONTEXT.md)。

