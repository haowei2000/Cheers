# Cheers Agent Bridge Integration Guide

> **Language**: English | [中文](AgentBridge接入指南.zh-CN.md)

Agent Bridge lets external providers such as local ACP agents appear as Cheers Bots. A user mentions a Bot in a channel or DM; Cheers sends the task to the provider over WebSocket; the provider returns streaming text, final replies, and optional files.

> **OpenClaw deprecation notice**
>
> OpenClaw plugin links and package downloads in this guide are legacy/deprecated. New deployments should use `/acp-bridge` and migrate to a local ACP-capable agent installed from npm, such as Codex ACP, Claude Agent ACP, OpenCode, Gemini CLI, GitHub Copilot CLI, Qwen Code, Cline, Kilo Code, or pi ACP.

## Concepts

| Term | Meaning |
|---|---|
| Agent Bridge Bot | A Bot account with `binding_type=agent_bridge`. |
| Host credential | The connector obtains this device secret once by redeeming a pairing code. Agent Bridge rejects Bot tokens. |
| control WebSocket | `/ws/agent-bridge/control`, used for handshake, membership snapshots, join/leave events, heartbeat. |
| data WebSocket | `/ws/agent-bridge/data`, used for `send`, `delta`, `done`, `error`, and file events. |

Tasks arrive on the control connection and require a committed execution grant
before the provider runs them. Every `done` or task `error` must carry the granted
`execution` tuple and a stable UUID `client_msg_id`; `reply` and results without
an execution identity are rejected. Use `send` or MCP to publish a proactive
message. See [Task delivery](../arch/TASK_DELIVERY.md) for the complete contract.

Default local variables:

```bash
export CHEERS_BASE_URL=http://localhost:8000
export CHEERS_WS_BASE=ws://localhost:8000
```

Use `wss://` behind HTTPS reverse proxies.

## Connect an agent

1. In Fleet, choose **New bot** or **Add host** for an existing bot. On iOS, use **Add** in the agents list.
2. Select the agent that runs on the target computer. On that Mac, Cheers Desktop can set it up locally.
3. For a different computer, send the generated instructions only to your own agent. Alternatively, open **Use pairing code** in Cheers Desktop and paste the code or scan the QR code shown on iOS. Check the target computer before confirming.
4. Redeeming a code switches the previous device to standby. Wait for the new device to come online before opening chat. If it stays offline, check the connector process on that computer.
5. For channel conversations, add the bot to the channel and mention it.

Codes expire after 15 minutes. Going back from a pending setup cancels the code. Closing the wizard leaves it usable until redemption or expiry. For scripted setup see the [local configuration guide](本地Bot配置指南.md).

## OpenClaw Provider (Deprecated / Legacy)

The OpenClaw channel package is disabled and no longer maintained in this
repository. Existing deployments should migrate to `/acp-bridge` and a local
ACP-capable agent; new deployments must not use the old OpenClaw package path.

## ACP / OpenCode ACP Provider

Install — download the prebuilt binaries from the project's
[GitHub Releases](https://github.com/haowei2000/Cheers/releases)
(no Rust toolchain needed; assets are published per platform as
`cce-acp-connector-{darwin,linux}-{arm64,amd64}` by the `release-connector` workflow):

```bash
os=$(uname -s | tr 'A-Z' 'a-z'); arch=$(uname -m | sed -e 's/x86_64/amd64/' -e 's/aarch64/arm64/')
mkdir -p ~/.cheers/bin
curl -fsSL -o ~/.cheers/bin/cce-acp-connector \
  "https://github.com/haowei2000/Cheers/releases/download/connector-v0.1.37/cce-acp-connector-$os-$arch"
chmod +x ~/.cheers/bin/cce-acp-connector
~/.cheers/bin/cce-acp-connector --help   # add ~/.cheers/bin to PATH for convenience
```

> Pin a different version by swapping `connector-v0.1.37` for another `connector-v*` tag
> (do **not** use `releases/latest` — that points at the desktop app).
>
> While the repository is **private**, the plain curl URL returns 404 for anyone
> without access — use the authenticated GitHub CLI instead
> (`gh auth login` once, and repo access required):
>
> ```bash
> gh release download connector-v0.1.37 -R haowei2000/Cheers \
>   -p "cce-acp-connector-$os-$arch" -O ~/.cheers/bin/cce-acp-connector
> chmod +x ~/.cheers/bin/cce-acp-connector
> ```
>
> Cheers tools use the Gateway's native HTTP MCP OAuth endpoint. There is no
> companion binary or stdio fallback.

Alternative (from source, needs Rust):

```bash
cargo install --path packages/cheers-acp-connector-rs --locked
cce-acp-connector --help
```

Use the configuration and host credential from the same redemption. Preserve the binding selector in both WebSocket URLs. Keep the credential in a private file referenced by `host_credential_file`.

## Status and Debugging

In Fleet, check the new device under Hosts. The [pairing state table](../arch/CONNECTOR_HOSTS.md#tracking-a-pairing) explains what each status means.

Common WebSocket close codes:

| Code | Meaning | Action |
|---|---|---|
| `4401` | Invalid credential | Verify the active binding and host credential. |
| `4402` | Superseded connection | Run one connector for the active device. |
| `4403` | Bot unavailable | Check Bot status and `binding_type`. |

## Best Practices

- Keep pairing codes and host credentials private.
- Store one provider account per Cheers Bot.
- Reconnect both control and data planes.
- Add the Bot to a channel before expecting messages.
- Use structured `error` events for provider failures.
