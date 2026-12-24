# Cheers Agent Bridge 接入指南

> **语言**：中文 | [English](AgentBridge接入指南.md)

本文档说明外部 Agent 如何接入 Cheers：

> **OpenClaw 废弃提醒**
>
> 本指南中的 OpenClaw 插件链接和下载入口仅保留给已有部署维护使用，已标记为废弃/遗留路径。新部署请优先打开 `/acp-bridge`，安装 Rust connector 和现成的 ACP agent 包，并迁移到支持 ACP 的本地 Agent，例如 Codex ACP、Claude Agent ACP、OpenCode、Gemini CLI、GitHub Copilot CLI、Qwen Code、Cline、Kilo Code 或 pi ACP。

推荐路径：ACP 协议 Agent 通过 Rust `cce-acp-connector` 接入，并以 OpenCode ACP 为例。

推荐 ACP 路径和遗留 OpenClaw 路径都使用 Cheers 的 **Agent Bridge Bot**。用户在频道或 DM 中 `@Bot` 后，Cheers 通过两条 WebSocket 把任务推给外部 provider，provider 再把流式文本、最终回复和附件回传给 Cheers。

---

## 一、统一概念

### 1.1 Agent Bridge Bot

Agent Bridge Bot 是 Cheers 中专门给外部 provider 使用的 Bot 账号。连接设备时，系统会为该设备生成一次性配对码。

关键点：

- `binding_type` 必须是 `agent_bridge`，不是旧版 `websocket`。
- 连接器兑换配对码后获得设备凭据。Agent Bridge 不接受 Bot Token。
- 外部 provider 必须把 Bot 加入目标频道，用户 `@Bot用户名` 才会触发。
- ACP Connector 是推荐的 Agent Bridge provider，不需要改 Cheers 后端协议。OpenClaw provider 仅保留为废弃/遗留入口。

### 1.2 WebSocket 地址

Agent Bridge 使用两条 WebSocket：

| 通道 | 路径 | 用途 |
|------|------|------|
| control | `/ws/agent-bridge/control` | 连接握手、频道 membership 快照、加入/移除通知、心跳 |
| data | `/ws/agent-bridge/data` | 接收 `send` / `delta` / `done` / `error` / 文件上传 |

任务由 control 通道下发，provider 必须先取得已提交的执行凭证，再运行任务。
每个 `done` 或任务 `error` 必须携带获准的 `execution` 元组和稳定的 UUID
`client_msg_id`；旧 `reply` 别名及缺少执行身份的结果都会被拒绝。
主动发布消息使用 `send` 或 MCP，完整契约见 [任务投递](../arch/TASK_DELIVERY.md)。

后端是 `server/` 下的 Rust（Axum）网关，默认监听 `8000`（`PORT` 环境变量默认值，见 `server/src/config.rs`）；Docker Compose 中该服务名为 `gateway`。下面示例用变量表示：

```bash
export CHEERS_BASE_URL=http://localhost:8000
export CHEERS_WS_BASE=ws://localhost:8000
```

如果是 HTTPS 反代部署，把 `ws://` 换成 `wss://`。

## 二、创建 Bot 并连接设备

1. 在 Fleet 中选择 **New bot**，已有 Bot 可选择 **Add host**。在 iOS 上从 Agent 列表点 **Add**。
2. 选择目标电脑上的 Agent。在本机使用 Cheers Desktop 时，可直接进行本机设置。
3. 在另一台电脑上运行时，只把生成的安装指令发给自己的 Agent。也可以在目标电脑的 Cheers Desktop 中打开 **Use pairing code**，粘贴配对码或扫描 iOS 显示的二维码。确认目标电脑后再连接。
4. 兑换配对码会让之前的活跃设备转为待机。等新设备显示在线后再打开聊天。如果一直未上线，请检查目标电脑上的连接器进程。
5. 在频道中使用时，先把 Bot 加入频道，再 @ 它。

配对码有效期为 15 分钟。配对前返回上一步会取消当前配对码。直接关闭向导后，配对码仍可使用，直到兑换或过期。手动配置详见[本地 Bot 配置指南](本地Bot配置指南.zh-CN.md)。

## 三、连接 OpenClaw（废弃/遗留）

> OpenClaw channel package 已停用，仓库不再保留 `packages/openclaw-channel-cheers` 源码包。已有部署请迁移到 `/acp-bridge` 和本地运行的 ACP Agent；新接入不要再使用 OpenClaw 包路径。

### 3.1 配置 OpenClaw account（仅已有部署迁移参考）

编辑 `~/.openclaw/openclaw.json`，在顶层 `channels` 下加入：

```jsonc
{
  "channels": {
    "cheers": {
      "enabled": true,
      "accounts": {
        "openclaw-main": {
          "enabled": true,
          "botToken": "agb_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
          "controlUrl": "ws://localhost:8000/ws/agent-bridge/control",
          "dataUrl": "ws://localhost:8000/ws/agent-bridge/data",
          "advanced": {
            "reconnectBaseMs": 1000,
            "reconnectMaxMs": 30000,
            "heartbeatIntervalMs": 30000,
            "sendAckTimeoutMs": 600000
          }
        }
      }
    }
  }
}
```

也可以用脚本快速写入配置。先确认插件已安装并在 `openclaw plugins list | grep cheers` 中显示 `loaded`，再执行：

```bash
CHEERS_BOT_TOKEN='agb_替换成最新token' python3 - <<'PY'
import json
import os
import sys
from pathlib import Path

token = os.environ.get("CHEERS_BOT_TOKEN", "").strip()
if not token.startswith("agb_"):
    sys.exit("CHEERS_BOT_TOKEN 必须是最新的 agb_... token")

plugin_dir = Path.home() / ".openclaw" / "extensions" / "cheers"
if not plugin_dir.exists():
    sys.exit(f"插件目录不存在：{plugin_dir}\n请先安装插件，再添加 channels.cheers")

p = Path.home() / ".openclaw" / "openclaw.json"
backup = p.with_suffix(".json.bak.add-cheers")
backup.write_text(p.read_text())

data = json.loads(p.read_text())

plugins = data.setdefault("plugins", {})
entries = plugins.setdefault("entries", {})
entries["cheers"] = {"enabled": True}

allow = plugins.setdefault("allow", [])
if "cheers" not in allow:
    allow.append("cheers")

data.setdefault("channels", {})["cheers"] = {
    "enabled": True,
    "accounts": {
        "remote-bot": {
            "enabled": True,
            "botToken": token,
            "controlUrl": "wss://cheers.example.com/ws/agent-bridge/control",
            "dataUrl": "wss://cheers.example.com/ws/agent-bridge/data",
            "advanced": {
                "reconnectBaseMs": 1000,
                "reconnectMaxMs": 30000,
                "heartbeatIntervalMs": 30000,
                "sendAckTimeoutMs": 600000,
            },
        },
    },
}

p.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n")
print(f"已写入 {p}")
print(f"备份文件 {backup}")
PY

openclaw daemon restart
openclaw channels status --probe
```

如果 OpenClaw 报 `channels.cheers: unknown channel id: cheers`，通常是还没安装或启用插件就先写入了 channel 配置。先删除 `channels.cheers`，安装并确认插件 `loaded` 后再执行上面的脚本。

字段说明：

| 字段 | 必填 | 说明 |
|------|------|------|
| `botToken` | 是 | Cheers 创建 Bot 时返回的 `agb_...` |
| `controlUrl` | 是 | Cheers control WS |
| `dataUrl` | 是 | Cheers data WS |
| `enabled` | 否 | 临时启停该 account，默认 `true` |
| `advanced.sendAckTimeoutMs` | 否 | 大文件或长任务建议设置到 10 分钟左右 |

一个 OpenClaw 进程可以挂多个 account。每个 account 对应一个 Cheers Agent Bridge Bot。

### 3.2 重启 OpenClaw 并验证

```bash
openclaw daemon restart
openclaw channels status --probe
openclaw channels logs | grep cheers | tail -50
```

也可以从 Cheers 后端看在线状态：

```bash
curl -H "X-Agent-Bridge-Token: $AGENT_BRIDGE_TOKEN" \
  "$CHEERS_BASE_URL/api/v1/agent-bridge/status"
```

期望 `bot_sessions` 数量增加，OpenClaw 日志中出现类似：

```text
cheers: openclaw-main ready bot_id=...
cheers: openclaw-main inbound channel=... task=...
```

### 3.4 发送测试消息

在 Cheers 目标频道中发送：

```text
@openclaw-main 你好，确认一下你已经连上 Cheers
```

如果 Bot 在频道中、token 正确、OpenClaw 插件在线，Cheers 会显示 Bot 的流式回复或最终回复。

---

## 四、连接 ACP 协议 Agent：以 OpenCode ACP 为例

ACP Connector 适合把本机 stdio ACP agent 接到 Cheers。它本身负责：

- 连接 Cheers 的 control/data WS；
- 启动本机 ACP agent，例如 `opencode acp`；
- 把 Cheers 用户消息转成 ACP session prompt；
- 把 ACP 的流式输出、最终回复和文件资源回传给 Cheers。

### 4.1 安装 Rust ACP Connector

推荐直接下载 [GitHub Releases](https://github.com/haowei2000/Cheers/releases)
上的预编译二进制（无需 Rust 工具链；`release-connector` workflow 会按平台发布
`cce-acp-connector-{darwin,linux}-{arm64,amd64}`）：

```bash
os=$(uname -s | tr 'A-Z' 'a-z'); arch=$(uname -m | sed -e 's/x86_64/amd64/' -e 's/aarch64/arm64/')
mkdir -p ~/.cheers/bin
curl -fsSL -o ~/.cheers/bin/cce-acp-connector \
  "https://github.com/haowei2000/Cheers/releases/download/connector-v0.1.37/cce-acp-connector-$os-$arch"
chmod +x ~/.cheers/bin/cce-acp-connector
~/.cheers/bin/cce-acp-connector --help   # 建议把 ~/.cheers/bin 加进 PATH
```

> 换版本时把 `connector-v0.1.37` 换成其他 `connector-v*` tag
> （**不要**用 `releases/latest`——那指向桌面端）。
>
> 仓库还是**私有**时，匿名 curl 会 404 —— 有仓库权限的用户请改用
> GitHub CLI 认证下载（先 `gh auth login`）：
>
> ```bash
> gh release download connector-v0.1.37 -R haowei2000/Cheers \
>   -p "cce-acp-connector-$os-$arch" -O ~/.cheers/bin/cce-acp-connector
> chmod +x ~/.cheers/bin/cce-acp-connector
> ```
>
> Cheers 工具由 Gateway 的原生 HTTP MCP OAuth 端点提供，不安装伴生二进制，也没有 stdio 回退。

也可以从当前仓库源码安装（需要 Rust）：

```bash
cargo install --path packages/cheers-acp-connector-rs --locked
```

确认命令可用：

```bash
cce-acp-connector --help
```

### 4.2 配对 OpenCode ACP Bot

按第二节创建或选择 Bot，选择 OpenCode，再用目标电脑兑换配对码。

### 4.3 配置 `cheers-daemon.toml`

使用同一次兑换返回的配置与设备凭据，保留两条 WebSocket 地址中的绑定参数。将凭据保存在仅自己可读的文件中，由 `host_credential_file` 指向该文件。需要自定义本地策略时，可参考下列配置片段。

```toml
[accounts."opencode-acp".adapter]
type = "stdio"
command = "opencode"
args = ["acp", "--cwd", "/Users/haowei/Projects/Cheers"]

[accounts."opencode-acp".policy.workspace]
default_cwd = "/Users/haowei/Projects/Cheers"
allowed_roots = ["/Users/haowei/Projects/Cheers"]
backend_may_set_cwd = false

[accounts."opencode-acp".policy.env]
inherit = false
allow = ["PATH", "HOME", "OPENCODE_OPENAI_API_KEY"]

[accounts."opencode-acp".policy.permission]
forward_to_backend = true
wait_timeout_ms = 900000
on_timeout = "cancel"

[accounts."opencode-acp".policy.mcp]
backend_may_inject_extra_servers = false
allowed_servers = ["cheers"]
```

注意：

- `adapter` 只描述如何启动 ACP agent。
- `cwd` 和环境变量由 connector 本地 policy 控制；文件系统和 terminal 访问由 ACP agent
  进程自己使用 OS 权限完成，connector 不代理 ACP client-side fs/terminal 方法。
- 频道 resource 读写由 Backend 按设备绑定的 Bot 身份和频道 membership role 鉴权。
- 本地没有 `permissionMode = "ask"`；ACP permission request 必须转发给 Backend，再由
  `permission_resolution` 返回 ACP outcome。

### 4.4 启动 ACP Connector

前台调试：

```bash
cce-acp-connector run --config ./cheers-daemon.toml
```

后台守护进程：

```bash
cce-acp-connector start --config ./cheers-daemon.toml --name opencode-acp
cce-acp-connector status --name opencode-acp
cce-acp-connector logs --name opencode-acp --lines 200
```

停止或重启：

```bash
cce-acp-connector restart --name opencode-acp
cce-acp-connector stop --name opencode-acp
```

### 4.5 在 Cheers 中测试 OpenCode ACP

先把 `opencode-acp` Bot 加入目标频道，然后发送：

```text
@opencode-acp 请读取当前消息并回复一句你已经通过 ACP 接入 Cheers
```

测试图片输入：

1. 在 Cheers 消息框上传一张图片。
2. 发送：

```text
@opencode-acp 请分析这张图片的内容
```

当前 ACP Connector 会在 agent 声明 `image` capability 时，把图片通过 `/api/v1/agent-bridge/files/{file_id}/binary` 读取后作为 ACP `image` content block 传给 agent。

测试文档/resource 输入：

1. 上传 `.txt`、`.md`、`.pdf` 或 `.docx`。
2. 发送：

```text
@opencode-acp 请总结这个附件
```

当前 ACP Connector 会在 agent 声明 `embeddedContext` capability 时，通过 `/api/v1/agent-bridge/files/{file_id}/content` 读取文件正文，并作为 ACP `resource` content block 传给 agent。

### 4.6 让 OpenCode ACP 返回文件到 Cheers

ACP Connector 支持两条文件回传路径：

1. ACP agent 在 `agent_message_chunk` 中返回 `resource` 内容，connector 会上传到 Cheers 并把 `file_id` 附到最终回复。
2. ACP agent 在最终文本里提到 `file://...` 或 Markdown 文件链接，且文件位于 `agent.cwd` 内，connector 会扫描并上传新增或修改过的文件。

可以在 Cheers 中这样测试：

```text
@opencode-acp 在当前工作区生成一个 outputs/acp-test.md，内容写一段 Cheers ACP 文件回传测试，然后把文件链接返回给我
```

配置要求：

- `policy.workspace.default_cwd` 必须是该文件所在工作区或其父目录。
- ACP agent 进程需要在 OS 层拥有读写该工作区的权限。
- 返回文件必须位于配置的 workspace roots 内，避免误传工作区外的本地文件。

---

## 五、常见问题

### 5.1 Bot 没反应

检查顺序：

1. Bot 是否已经加入当前频道。
2. 用户消息里的 `@username` 是否和 Bot 用户名完全一致。
3. 当前设备是否已激活，设备凭据文件是否与配置匹配。
4. `controlUrl` / `dataUrl` 是否能从 provider 所在机器访问。
5. 当前设备的两条 WebSocket 是否均已连接。

### 5.2 OpenClaw（废弃/遗留）显示 loaded 但没有 inbound

优先看：

```bash
openclaw channels status --probe
openclaw channels logs | grep cheers | tail -100
```

常见原因是 Bot 未加入频道，或 OpenClaw 配置中的 account 没有写到 `channels.cheers.accounts` 下。

### 5.3 ACP Connector 启动失败

常见原因：

- TOML 字段放错层级，或旧 JSON config 尚未迁移。
- `adapter.command` 找不到，例如本机没有 `opencode`。
- `OPENCODE_CONFIG_CONTENT` 或其中引用的 API Key 没有在环境中设置。
- `policy.workspace.default_cwd` 不存在。

### 5.4 生成 PPT、文档或长任务被取消

ACP 的默认请求超时较短。长任务建议在 TOML policy 里设置：

```toml
[accounts."opencode-acp".policy.sessions]
request_timeout_ms = 1200000

[accounts."opencode-acp".policy.prompt]
max_duration_ms = 1200000
```

同时保持后端：

```bash
AGENT_BRIDGE_TIMEOUT_SECONDS=600
```

后端超过等待阈值后会把前台占位消息转为后台任务，不会主动终止 provider；真正取消通常来自 ACP agent 请求超时或权限请求被拒绝。

### 5.5 如何更换设备凭据

在 Hosts 中为目标设备轮换凭据，更新本机凭据文件后重启对应的连接器。轮换会立即使原凭据失效。也可以配对替代设备，验证上线后再撤销旧设备。

## 六、参考路径

当前仓库中的实现入口：

- Agent Bridge WS 处理器：`server/src/gateway/ws/agent_bridge.rs`（`control_handler` / `data_handler`；路由 `/ws/agent-bridge/control` 与 `/ws/agent-bridge/data` 注册在 `server/src/router.rs`）
- 任务派发（Backend → Agent）：`server/src/gateway/dispatcher.rs`
- Agent Bridge 机器可读注册页：随 Python 后端一并移除，尚未在 Rust 网关重建
- OpenClaw 插件包：已停用并从仓库删除
- ACP Connector：`packages/cheers-acp-connector-rs/`
