# ACP 单次操作审批流（Per-operation Approval）

> 版本：v1.0（2026-06-25，M-permissions / M3 之后）
> 分支：`feat/m3-hardening`
> 配套：[BOT_PERMISSION](./BOT_PERMISSION.md) · [AGENT_BRIDGE_RESOURCE](./AGENT_BRIDGE_RESOURCE.md) · [ACP_INTEGRATION](./ACP_INTEGRATION.md)

本文定义 **ACP agent 在执行中遇到敏感工具调用（跑命令 / 写本地文件 / 删除…）时，
向频道发起一次性审批、由人裁决、回灌给 agent** 的完整链路。

> **与 [BOT_PERMISSION](./BOT_PERMISSION.md) 的关系（务必分清两个「审批」）**：
> - BOT_PERMISSION §9 的审批流是给 **Grant 签发**用的——而 Grant/trust_level 整套**已搁置**（channel-role 唯一事实源）。
> - 本文是 **ACP 单次操作审批**：一次一议、不签发 Grant、不进 `bot_grants` 表。它管的是
>   **bot owner 本地机器上的工具调用**（`local:*`，按 BOT_PERMISSION §12 归 daemon/agent 管），
>   平台只做**路由 + 谁能裁决 + 审计**。
> 两者**不复用同一套引擎**，只复用「审批卡片」这一 UX 词汇。

---

## 0. 决策摘要

| 维度 | 决策 | 理由 |
|------|------|------|
| 默认裁决人 | **仅 bot owner** | 操作执行在 owner 的本地机器，爆炸半径归他 |
| 频道成员 | **可见**审批卡 + **可申请**裁决权 | 透明 + 可用性，但看见 ≠ 能批 |
| 授权管理 | bot owner **随时签发 / 收回** 裁决权（委托） | owner 是机器主人，掌控委托 |
| 「记住决定」 | `allow_always`/`reject_always` 由 **agent 自己记**，平台不持久化 | 贴合 ACP；本地决策归 daemon/agent（§12） |
| 审计 | 每一次**裁决 / 申请 / 授权 / 收回 / 超时**都落 `audit_approvals`（append-only） | **本特性的核心**：可追溯即威慑 |
| 委托存储 | 独立轻量表 `approval_delegations`，**不复用 `bot_grants`** | 不复活已搁置的 Grant 引擎 |

---

## 0.5 权限三层职责模型（**最重要，先读这个**）

> **核心原则**：**「要不要审批」由 agent 侧决定；connector 只决定「审批消息要不要回频道」；平台只决定「谁能裁决 + 审计」。** 平台与 connector **都不执行工具、也不是是否询问的决策者**——真正的执行权限控制在 **agent 侧**（claude-agent-acp + Claude Code 设置）。

```
┌─ Agent 侧（claude-agent-acp + Claude Code）──────────────────────────┐
│  决定「这次工具调用要不要审批」：                                      │
│   · permission mode（default / acceptEdits / plan / bypassPermissions）│
│   · allow / deny 规则（~/.claude/settings*.json、项目 .claude/…）      │
│  → 命中 allow 规则 or bypassPermissions → 直接执行，**永不发审批请求**  │
│  → 否则调用 client.requestPermission（session/request_permission）     │
└───────────────────────────┬──────────────────────────────────────────┘
                            │ ACP session/request_permission（仅当 agent 决定要问）
┌───────────────────────────▼─ Connector（daemon，本地事件网关）────────┐
│  **不执行工具、不决定要不要问**；只决定这条审批请求的去向：            │
│   · auto_allow=true        → 本地直接答 allow（工具继续），**不回频道** │
│   · forward_to_backend=true→ 把审批消息**转发回频道**，等人裁决         │
│   · 两者皆否               → 本地直接拒                                 │
│   · wait_timeout_ms/on_timeout → 等不到裁决就按超时动作                 │
└───────────────────────────┬──────────────────────────────────────────┘
                            │ permission_request 帧（仅当 forward_to_backend）
┌───────────────────────────▼─ Platform（网关 + 前端）──────────────────┐
│  落库 + 广播审批卡；决定 **谁能点**（bot owner ∪ 委托人，§2）；审计。   │
│  裁决经控制帧 permission_resolution 回灌给 agent。                      │
└───────────────────────────────────────────────────────────────────────┘
```

### 怎么配置（按层）

**① Agent 侧 —— 决定「要不要问」**

| 想要的效果 | 配法 |
|---|---|
| 风险操作弹审批、安全工具静默 | mode=`default`（默认）+ 把常用安全工具放进 allow 规则 |
| 编辑文件自动放行、其余照问 | mode=`acceptEdits` |
| 只读规划、任何动作都先问 | mode=`plan` |
| **全部静默执行（永不问）** | mode=`bypassPermissions` ← 等于「全权限」 |

- **mode 配在 connector toml**：`[accounts.<name>.adapter] permission_mode = "default"`
  → connector 在 `session/new`/`load` 后调 `session/set_mode`
  → claude-agent-acp `session.query.setPermissionMode(modeId)`（`acp-agent.js:1004`）。
- **allow / deny 规则**：Claude Code 的 `~/.claude/settings.json`、`~/.claude/settings.local.json`、
  **项目** `<cwd>/.claude/settings.local.json` 的 `permissions.allow[]`。**命中即静默执行,不发审批请求。**
  > ⚠️ 实战坑：bot 的 cwd（如 `~/.cheers/workspace`）里若 `permissions.allow` 放行了 `mcp__cheers__*`、
  > `Write`、`Edit`、`Bash(git *)` 等,这些操作**永远不会弹卡**——这是 agent 侧的决定,不是平台的 bug。
  > 想看到卡片,要么用**没被 allow 的操作**(如裸 `Bash(ls -la)`),要么把对应条目从 allow 列表移除。

**② Connector 侧 —— 决定「要不要回频道」**（`[accounts.<name>.policy.permission]`）

| 字段 | 作用 |
|---|---|
| `auto_allow` | true=本地直接放行、**不回频道**；false=按下面转发 |
| `forward_to_backend` | true=审批消息**转发回频道**等人裁决；false=本地直接拒 |
| `wait_timeout_ms` / `on_timeout` | 等不到裁决的超时与动作（`cancel`/`deny`） |

> 这就是你说的「connector 只会阻止/放行消息回频道」。它**不改变 agent 是否询问**——agent 没问,这里没东西可转发。

**③ Platform 侧 —— 决定「谁能裁决」+ 审计**：见 §2（裁决人集合）、§4（审计表）。

### 排障：「为什么没弹卡」决策树

```
agent 直接执行了，没弹卡
  → agent 侧没发审批请求：mode=bypassPermissions？或该操作命中了 allow 规则？
     用没被 allow 的裸命令(ls -la / echo)在 default 模式下重试。
agent 卡住不动、也没卡片
  → 多半 agent 侧发了请求但 connector 没转发：看 connector stdout 有无
     "timed out" / send_ack 失败；确认 auto_allow=false 且 forward_to_backend=true。
卡片出现但没按钮
  → 你不是 bot owner 也不是委托人（§2）；或前端没加载新构建（硬刷新）。
点了没反应 / agent 没继续
  → 网关 resolve 是否 404（旧网关,无端点）；连接器是否仍在线接 permission_resolution。
```

---

## 1. ACP 协议：三套枚举（实现的事实来源）

`session/request_permission` 请求经 connector 转发（`acp_adapter.rs:603`），落到三套**互不相同**的枚举：

### 1.1 PermissionOptionKind —— 用户「点什么」（4 种）

agent 在 `params.options[].kind` 里发来，connector **原样透传**（`acp_adapter.rs:451`），到达网关
`content_data.options`：

| kind | 含义 | 「记住」归属 |
|---|---|---|
| `allow_once` | 仅此次允许 | — |
| `allow_always` | 始终允许（本 session / 此工具） | **agent 端**，平台不存 |
| `reject_once` | 仅此次拒绝 | — |
| `reject_always` | 始终拒绝 | **agent 端**，平台不存 |

> 选项集合**不硬编码**：agent 发几个就渲染几个；`name` 用 agent 给的；`kind` 用于归类成
> allow / reject 两族（`prompt.rs:194` `permission_option_id_for_resolution` 用 `kind.starts_with`）。

### 1.2 RequestPermissionOutcome —— connector「回什么」（2 种）

connector 只能回这两个（`runtime_adapter.rs:44` `to_acp_value`）：

| outcome | 语义 |
|---|---|
| `selected { optionId }` | 用户选了某选项——**allow 与 reject 都走这个！** |
| `cancelled` | 回合被**取消**（超时 / 用户取消）——**不等于「拒绝」** |

> **关键纠偏**：`reject_*` 必须回 `selected{ 该 reject 选项的 optionId }`，**不是** `cancelled`。
> `cancelled` = 整轮中止；`reject_once` = 只否这一个工具调用、agent 可换路。
> 详见 §6「连接器 bug 纠偏」。

### 1.3 ToolKind —— 「在批什么」（用于风险展示）

`params.toolCall.kind`：`read / edit / delete / move / search / execute / fetch / think / other`。
卡片应展示 `toolCall.kind` + 关键 `rawInput`（命令 / 路径），`execute`/`delete`/`move` 标红高危。
当前 `permission_body_from_params`（`prompt.rs:178`）只取了 tool name —— UI 侧用 `content_data` 补全。

---

## 2. 角色与裁决人集合

```
裁决人集合(bot, channel) = { bot owner } ∪ { (bot,channel) 的有效 approval_delegations }
```

- **bot owner**：`bot_accounts.owner_id`（网关已带进 `content_data.bot_owner_id`，`agent_bridge.rs:776`）。永远可裁决、可管理委托。
- **被委托人**：bot owner 经 `grant_approver` 加入；`revoke_approver` 移除（随时）。
- **其余频道成员**：只读卡片 + 可 `request_access` 申请裁决权。
- **频道 admin/owner**：v1 **不**自动成为裁决人（本模型以 bot owner 为权威；如需 break-glass 再加）。

> 看见 ≠ 能批：审批卡 `broadcast_channel` 给全频道（`agent_bridge.rs:831`，透明 / 审计），
> 但 `resolve` 在服务端校验调用者 ∈ 裁决人集合。

---

## 3. 端到端时序

```
1. ACP agent 触发 session/request_permission
     connector handle_permission_request (permission.rs:10)
       · auto_allow 本地策略命中 → 直接 Selected（不打扰频道）
       · 否则 forward_to_backend → 发 PermissionRequest 帧 + 起 wait_timeout
2. 网关 handle_permission_request_frame (agent_bridge.rs:733)
       · 在同一事务创建 interactions 和 permission 消息，并写入 audit_approvals
       · 按 SEE 策略向可见用户广播
       · send_ack_ok（异步，不带 resolution）
3. 前端渲染交互卡（§5）
       · 裁决人 → 显示按钮（按 option kind）
       · 非裁决人 → 只读 + 「申请裁决权」
4. 裁决人点击 → POST .../resolve { option_id }
       · 服务端校验 Owner、委托或 RESPOND 权限
       · 检查执行和有效期，原子更新 interactions，触发器写审计并同步消息
       · 按原始 data_connection_id 定位控制连接
       · 保留 option_id，记录控制队列的投递结果，失败不重放
       · 按 SEE 策略广播更新后的卡片
5. connector ControlInbound::PermissionResolution (mod.rs:307)
       → handle_permission_resolution → Selected{optionId} → ACP（§6 修正后）
6. allow_always / reject_always 的「记住」：agent 自己留，平台不持久化
超时/取消：connector wait_timeout → Cancelled（permission.rs:161）
           + 网关补一条终态卡片「⏱ 审批超时，已自动拒绝」+ audit('timeout')
```

---

## 4. 历史 Schema（migration 0019）

当前交互表、终态、消息展示及审计规则见 [INT-01](BOT_EXECUTION.zh-CN.md#int-01-交互记录) 和 [0152](../../server/migrations/0152_interactions.sql)。下方保留早期表名。

```sql
-- 裁决权委托：bot owner 把「裁决某 bot 在某频道的审批」的权力委托给某用户。
-- 当前态表（可吊销）；历史在 approval_audit。
CREATE TABLE approval_delegations (
    id          VARCHAR(36) PRIMARY KEY,
    bot_id      VARCHAR(36) NOT NULL,
    channel_id  VARCHAR(36) NOT NULL,
    user_id     VARCHAR(36) NOT NULL,        -- 被委托的裁决人
    granted_by  VARCHAR(36) NOT NULL,        -- bot owner
    granted_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at  TIMESTAMPTZ,                 -- NULL = 有效
    revoked_by  VARCHAR(36),
    UNIQUE (bot_id, channel_id, user_id)     -- 一三元组一行；重新授权 = 清空 revoked_at
);
CREATE INDEX idx_deleg_active ON approval_delegations (bot_id, channel_id)
  WHERE revoked_at IS NULL;

-- 审批审计：append-only，本特性核心。
CREATE TABLE approval_audit (
    id             VARCHAR(36) PRIMARY KEY,
    event_type     VARCHAR(32) NOT NULL,     -- resolved|access_requested|access_granted|access_revoked|timeout
    bot_id         VARCHAR(36),
    channel_id     VARCHAR(36) NOT NULL,
    request_id     VARCHAR(64),              -- ACP permission request_id（resolved/timeout）
    msg_id         VARCHAR(36),              -- 审批消息
    actor_id       VARCHAR(36),              -- 谁做的（裁决人/申请人/owner）
    target_user_id VARCHAR(36),             -- access_* 的对象用户
    decision       VARCHAR(32),              -- resolved: allow_once|allow_always|reject_once|reject_always
    option_id      VARCHAR(128),
    detail         JSONB,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_audit_channel ON approval_audit (channel_id, created_at DESC);
```

> VARCHAR(36) id + 运行时 `query_as`/`Row`，与全仓现状一致（R12 UUID 列迁移未做）。

---

## 5. REST 契约

所有路由在 authed 组（带 `Claims`）。`{cid}` = channel_id，`{bid}` = bot_id。

| 方法 + 路径 | 谁可调用 | 作用 |
|---|---|---|
| `POST /channels/{cid}/permissions/{request_id}/resolve` `{ option_id }` | **裁决人** | 裁决：校验 → audit → 更新卡片 → 发 resolution 给 bot |
| `POST /channels/{cid}/permissions/{request_id}/request-access` | 任意频道成员 | 申请裁决权：audit('access_requested') + 通知 owner |
| `GET  /bots/{bid}/approvers?channel_id={cid}` | 频道成员 | 列出有效委托 |
| `POST /bots/{bid}/approvers` `{ channel_id, user_id }` | **bot owner** | 授予裁决权（upsert，清 revoked_at）+ audit |
| `DELETE /bots/{bid}/approvers/{user_id}?channel_id={cid}` | **bot owner** | 收回裁决权 + audit |
| `GET  /channels/{cid}/permissions/audit?limit=` | 频道成员 | 读审计日志 |

错误：`403`（非裁决人 / 非 owner）、`404`（无此 request_id 的 pending 卡 / 无此 bot）、`409`（已被裁决）。

---

## 6. 连接器 bug 纠偏（必做）

`bridge_runtime/permission.rs:199-208` 现状：
```rust
let outcome = if resolution.resolution == "allow" {
    ... Selected{option_id} ...
} else {
    PermissionOutcome::Cancelled   // ← reject 被塌成 cancelled，语义错
};
```
**修正**：优先用 `option_id`——只要带了 `option_id` 就 `Selected{option_id}`（allow / reject 同处理）；
仅当无 option 且 resolution 表示取消时才 `Cancelled`。网关 `resolve` 始终回传所选 `option_id`。

---

## 7. 安全边界回顾（defense in depth）

平台层的「裁决人集合」是**第二道门，不是唯一的门**（BOT_PERMISSION §12）：

1. **daemon（bot owner 本地）**：目录/命令白名单、`auto_allow`/`forward_to_backend` 策略——平台改不了。
   owner 选择 `forward_to_backend` 本身就是「授权频道里的人替我决定」的显式委托。
2. **平台裁决人集合**（本文）：谁能点 allow/reject。
3. **审计**：谁批了什么、谁授/收了权——全留痕，可追溯即威慑。

---

## 7.5 Posture 指南：强制提交 / 推送审查（mandatory commit review）

> **这是 posture 建议，不是平台强制拦截。** 平台**不会**静默改写 agent 行为，也**不会**在
> agent 没主动询问时凭空插入一张审批卡。

审批卡只在 **agent 侧决定要问**（`client.requestPermission`）时才出现（§0.5）。因此：

- 若 agent 侧的 allow 规则放行了 `Bash(git *)`（或整体 `bypassPermissions`），
  `git commit` / `git push` 会**直接静默执行、永不弹卡**——平台看不到，也无从拦截。
- 想让「**提交 / 推送必须人工复核**」的团队，应把 `git commit` / `git push`
  **从 agent 的自动放行（allow）列表里排除**（或用 `default` 模式且不把它们放进 allow），
  让这两类操作每次都回频道走审批卡。这在 [BOT_PERMISSION](./BOT_PERMISSION.md) 的
  agent 侧配置里做，不是平台开关。

### 读侧增强：从审批卡预览「这次提交会包含什么」

当一张审批卡对应真实的 `git commit` 时，`PermissionCard`
（`frontend/src/features/chat/PermissionCard.tsx`）会在命令行下方渲染一个
**「View staged diff」** 小按钮：

- 命中判定用 `looksLikeGitCommit(command)`（`workspaceLink.tsx`），能容忍
  `/bin/zsh -lc "git commit …"` / `bash -c 'git commit …'` 这类 shell 包装，
  但**不会**误判 `git commit --help`、`git log`、`echo "git commit"` 或仅在提交信息里
  提到「git commit」的命令。
- 点开后调 `getGitDiff(channelId, botId, tool.cwd, staged=true)`，用共享的 `DiffView`
  内联展示 `git diff --staged`。这**纯读侧**：不改仓库、不新增协议，**且绝不阻塞裁决**——
  approve/deny 只看审批自身的 `busy` 状态，diff 拉取失败（连接器离线 / `E_NOT_A_REPO`）
  只显示一行「couldn't load staged diff」，卡片照常可批可拒。

> 组合关系：mode / allow 规则决定「**是否产生**这张卡」（agent 侧）；本节的按钮只是在卡片
> **已经出现**时，帮裁决人**看清**将被提交的内容。二者正交。

---

## 8.5 会话模式 / 模型：ACP 原生 session-state（mode & model）

agent 是否「会问权限」由 **ACP session mode** 决定，与模型选择是**对称的一等机制**：

| | 权限/操作模式 | 模型 |
|---|---|---|
| 发现（session/new 返回） | `modes: { currentModeId, availableModes[] }` | `models: { currentModelId, availableModels[] }` |
| 切换 | `session/set_mode { sessionId, modeId }` | `session/set_model { sessionId, modelId }` |
| 通知（session/update） | `current_mode_update` | `current_model_update` |

claude-code-acp 的 `availableModes` 常见为 `default`(放行白名单、其余询问) / `acceptEdits` / `bypassPermissions` / `plan`。

### 主机默认值
连接器 `adapter.permission_mode`（toml）是该主机的默认 mode：在 `new_session`/`load_session`
后调 `session/set_mode`（best-effort，未知 modeId 仅告警）。网关按 `agent_catalog` 的预设
生成该值。

### 平台 bot posture（已落地，覆盖主机默认值）
- `PUT /api/v1/bots/:bot_id/permissions/posture` 写入
  `binding_config.connector_control.agentNativePermissionMode`，并以 `config_update`
  推送给在线连接器；连接器经 `policy.permission.allowed_modes` 再次收窄后应用。
- 会话级 config options（含 model）同样走平台期望状态，连接器上报 agent 实际公布的选项。
- 概念锁定：**mode/model 是 bot 的设置项**，运行时落为 ACP session-state，平台不硬编码选项。

> 这与本审批流正交但相邻：mode 决定「**是否产生**审批请求」，本文其余部分决定「**谁能裁决**」。

---

## 8. 实现落点（file:line 索引）

| 关注点 | 位置 |
|---|---|
| ACP 请求转发 | `packages/.../acp_adapter.rs:595` `handle_peer_request` |
| 选项透传 | `acp_adapter.rs:435` `permission_options` |
| outcome 序列化 | `runtime_adapter.rs:44` `to_acp_value` |
| 连接器审批入口 | `bridge_runtime/permission.rs:10` |
| 连接器裁决回灌（**待修**） | `bridge_runtime/permission.rs:186` |
| 控制帧入口 | `bridge_runtime/mod.rs:307` `ControlInbound::PermissionResolution` |
| 裁决契约 | `bridge.rs:587` `PermissionResolution`（已含 option_id/resolved_by/resolved_at） |
| 网关审批落库+广播 | `server/.../agent_bridge.rs:733` `handle_permission_request_frame` |
| 网关 send_ack（异步） | `agent_bridge.rs:547` |
| 发控制帧给 bot | `gateway/registry.rs:15` `BotLocator::dispatch_task` |
| 裁决/委托逻辑（**新增**） | `server/src/domain/approval.rs` |
| REST handler（**新增**） | `server/src/api/approval.rs` |
| 前端卡片（**新增**） | `frontend/src/features/chat/PermissionCard.tsx` |

---

## 9. 对照 Zed：本地 UI 客户端 vs 中继客户端

同一套 ACP 协议、同一个 agent（`claude-agent-acp`），Zed 与 Cheers 的复杂度差异**全部来自拓扑**——「人」离 agent 多远。

```
Zed（本地 UI 客户端，单人同步）
  编辑器 ── 子进程 claude-agent-acp
    request_permission → Zed 在 agent 面板内联渲染按钮 → 你点 → 立即回 outcome
  「always」→ 响应带 updatedPermissions:[{addRules}] → SDK 写本地规则（acp-agent.js:1118）

Cheers（中继客户端，远程多人异步）
  agent ─ACP→ connector(headless,无 UI) ─bridge→ 平台 ─广播→ 频道(可能多人)
    ↑ 有权限的人点 ─resolve→ 平台 ─控制帧→ connector ─outcome→ agent
```

| 维度 | Zed | Cheers |
|---|---|---|
| client 形态 | 本地编辑器,**有 UI** | connector 是 **headless 中继**,本地无 UI |
| 人在哪 | 就在 agent 旁,1 人 | **远程**,频道里**可能多人** |
| 渲染 | 内联按钮,**同步** | 转发→频道卡片,**异步** |
| 谁能批 | 不用问(就你) | 需 **who-can-resolve**(bot owner/委托)+ 审计 |
| 「always」 | SDK 写本地 allow 规则 | 交给 agent 侧,平台不存 |

> 结论：Zed 简单是因为它是「本地 UI 客户端」,`request_permission` 直接画成按钮。Cheers 的 connector 是「**中继客户端**」,被迫多出「转发 / 谁能批 / 裁决回灌 / 审计」——本质是把 Zed 那张本地卡片，拆成**跨网络、多用户、可审计**的版本。`request_permission` 是两者唯一共享的协议事件。

---

## 10. 工具集由 agent 决定（`AskUserQuestion` 等不在 ACP 路径）

**事实源在 agent 的 ACP 实现里，不在客户端。** 客户端（Zed / Cheers connector）只声明 `fs`/`terminal` 等少数能力（`config.rs:918` `client_capabilities()`），**无法**给 agent 增删工具。

- `AskUserQuestion`（多选澄清）是**交互式 Claude Code CLI/TUI** 的工具；headless 的 **Agent SDK 路径不暴露**它。验证：`claude-agent-acp/dist/acp-agent.js` **零** `AskUserQuestion` 引用,只暴露 `requestPermission` / `ExitPlanMode` / `setPermissionMode` / `canUseTool`。
- 因此模型在 ACP 下会说「AskUserQuestion isn't available here」并降级为**文本提问**——这跟客户端是 Zed 还是 Cheers **无关**(Zed 接 Claude 也一样没有)。
- 易混淆点：Zed 里看到的「计划评审」UI 是 **`ExitPlanMode`**(映射到 `request_permission`),**不是** `AskUserQuestion`。`ExitPlanMode` 两边都有——它**无条件**触发 `request_permission`(`acp-agent.js:1064`),是验证审批闭环最稳的触发器。

> 推论：要不要支持 `AskUserQuestion` 式的「问人」,取决于 **agent 端**是否把它作为工具暴露并映射到某个 ACP 原语;换个 agent(如 Gemini ACP)可能有不同的问答原语。客户端补不了。
