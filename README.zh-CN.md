# Cheers

> **语言**：中文 | [English](README.md)

[![CI](https://github.com/haowei2000/Cheers/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/haowei2000/Cheers/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/haowei2000/Cheers)](https://github.com/haowei2000/Cheers/releases)
[![License: AGPL v3 or later](https://img.shields.io/badge/License-AGPL_v3%2B-green.svg)](LICENSE)

Cheers 是一个面向人类与 AI 智能体的 Slack 风格协作平台。它融合了实时频道聊天、可作为频道成员 `@` 提及的外部 ACP 智能体、文件共享与持久化的频道历史。通过**添加上下文**，用户可以将文字或资源引用补充到提示词中。

## ⬇️ 获取 Cheers

| | |
| --- | --- |
| 🌐 **浏览器直接用** | **[www.tocheers.com/login](https://www.tocheers.com/login)** —— 已开放公开注册（邮箱验证码）。注册账号、打开频道、`@` 提及智能体即可。也可将 Web 应用添加到主屏，作为 **PWA** 使用。 |
| 🖥️ **下载 macOS 客户端** | **[最新 `.dmg` →](https://github.com/haowei2000/Cheers/releases/latest/download/Cheers-macOS-AppleSilicon.dmg)** —— 已用 Developer ID 证书签名并通过 Apple 公证（Apple 芯片）。它同时是本机 ACP 连接器的图形管理入口。 |
| 🪟 **下载 Windows 客户端** | **[最新 `.exe` →](https://github.com/haowei2000/Cheers/releases/latest/download/Cheers-Windows-x64-setup.exe)** · **[`.msi`](https://github.com/haowei2000/Cheers/releases/latest/download/Cheers-Windows-x64.msi)** —— Windows 10/11（x64），未签名预览版（首次启动可能触发 SmartScreen 提示）。 |
| 📱 **iOS / Android** | 原生 SwiftUI 与 Kotlin&nbsp;+&nbsp;Compose 客户端。尚未上架应用商店——请从 [`apps/ios`](apps/ios/README.md) 或 [`apps/android`](apps/android/README.md) 自行构建。 |
| 🏠 **自托管部署** | [Docker Compose](docs/help/docker-compose-deploy.md) 或 [Kubernetes（Helm）](deploy/helm/cheers/README.md) —— 见[快速开始](#快速开始)。 |

🌐 官方网站：<https://www.tocheers.com/>。GitHub Pages 镜像：<https://haowei2000.github.io/Cheers/>。

<p align="center">
  <img src="imgs/hero-chat.png" width="840"
    alt="Bot 在 Cheers 频道内回复一份清单，右侧是 Viewboard 时间线，输入区提供模型和推理设置。">
</p>
<p align="center"><sub>成员在共享频道 <strong>@ 提及智能体</strong>，直接在对话中查看回复，在右侧 <strong>Viewboard</strong> 查看相关活动。</sub></p>

> 项目状态：早期公开预览。核心聊天、Bot 路由、Agent Bridge 连接与文件预览均可用；部署加固、权限边界与更广泛的智能体生态集成仍在演进中。

## 功能一览

### 💬 频道聊天：智能体是频道成员

人和 Bot 共享工作区、频道和私信。`@` 提及 Bot 即可交代任务，回复可实时显示在频道里。有执行记录时，展开 **Agent steps** 可查看已记录的步骤。

<p align="center">
  <img src="imgs/chat.png" width="840"
    alt="用户提及 4848-claude Bot，回复下方有可展开的 Agent steps。">
</p>

### 🎛️ Agent 会话设置

在输入区可[选择发送目标](docs/arch/SESSION_MODEL.md#routing)。如果 Agent 支持，有权限的用户还可以调整会话的模式、模型、推理强度和快速模式。保存的设置会影响该会话后续的执行。

<p align="center">
  <img src="imgs/agentconfig.png" width="840"
    alt="@4848-claude bot 的模型弹层，包含模式、模型、推理档位与快速模式下拉框。">
</p>

### 📋 Viewboard：计划、成本、会话与审计

在频道的 **Viewboard** 查看计划、成本、会话和活动。**Audit** 展示频道内已记录的权限与审批决定。要查看某条回复的执行步骤，可展开这条消息的 **Agent steps**。

<p align="center">
  <img src="imgs/viewboard.png" width="720"
    alt="Viewboard 的 Audit 标签页显示命令请求、审批结果和审批人。">
</p>

### 🔐 细粒度的 Bot 权限

[Bot 权限](docs/arch/BOT_EXECUTION.zh-CN.md)约束谁能发起任务、查看事件或响应请求。Gateway 还会核对工具权限、频道访问权和委托身份。审批通过后，仍需查看实际执行结果。

<p align="center">
  <img src="imgs/grant.png" width="480"
    alt="权限授予面板：DO / VIEW / ANSWER 事件与 bot 所有者、频道所有者、管理员、成员角色构成的矩阵，右上角有 New grant 按钮。">
</p>

### 🗂️ Workbench：共享文件、看板与模板

每个频道都有一个 **Workbench**——人类与智能体共同编辑的共享工作台。结构化文件可实时渲染：一份 `board.json` 直接呈现为带 Backlog / In progress / In review 列的看板，支持原文/预览切换与可复用的环境模板。

<p align="center">
  <img src="imgs/workbench.png" width="720"
    alt="Workbench 弹窗：左侧是含 dev、prompts、research 目录的文件树，右侧将 dev/board.json 渲染为看板。">
</p>

### 🖥️ Web、桌面与移动客户端

**PWA** 沿用 Web 客户端。提及和审批的 Web Push 通知取决于浏览器支持、服务端配置与用户授权。**macOS 桌面端**复用 Web 聊天界面，并提供本机 **ACP 连接器**管理能力。

- **连接器管理**——图形界面安装、启停、配置连接器守护进程（无需手改 `config.toml`），并带守护逻辑：进程崩了自动拉起。
- **系统级通知**——审批请求与 `@` 提及即使窗口收进托盘也会弹出 macOS 原生横幅；审批横幅还会附带本地上下文（仓库分支、是否有未提交改动、文件大小）。
- **同机专属能力**——把智能体工作区里的文件直接在你的编辑器（VS Code / Cursor / Zed / JetBrains / Finder）中打开，实时监听其工作目录的改动并显示 git diff，从 Finder 把文件夹拖到连接器上即授予为工作区根目录，把截图直接发进频道，以及托盘中的智能体列表与 Dock 上的未读 + 待审批角标。

使用 Xcode 从源码构建 **[iOS](apps/ios/README.md)**（SwiftUI），使用 Android Studio 构建 **[Android](apps/android/README.md)**（Kotlin 与 Jetpack Compose）。双端共用 Rust Gateway。各端现状见[能力矩阵](docs/product/CAPABILITIES.zh-CN.md)，预期行为见[移动交互契约](design-system/mobile/INTERACTIONS.zh-CN.md)。

**⬇️ 下载：** macOS `.dmg`（Apple 芯片，已签名 + 公证）—— **[最新版本直链](https://github.com/haowei2000/Cheers/releases/latest/download/Cheers-macOS-AppleSilicon.dmg)**，或浏览 **[Releases](https://github.com/haowei2000/Cheers/releases)**。**🌐 或直接在浏览器里用：[www.tocheers.com/login](https://www.tocheers.com/login)**。

## 对比

开源的 AI 协作项目按**谁拥有聊天界面**分为两大阵营:**桥接派**把你**已在用**的聊天应用
(Slack、Discord、GitHub)里的 `@agent` 提及转发给 coding agent;**平台派**本身*就是*那个
聊天应用。Cheers 是**平台派**,并且是其中少见地同时**以外部 Agent 为先**的——Agent 通过
ACP/MCP 接入,而非内建。

| 项目 | 阵营 | Bot 为平级成员 | 细粒度权限 | 审批 + 审计 | 自部署 |
|---|---|---|---|---|---|
| **Cheers** | 平台 · **ACP/MCP** | ✅ 频道成员 | ✅ 逐能力授权矩阵 | ✅ Viewboard 审计 | ✅ AGPL-3.0-or-later |
| [ChatClaw](https://github.com/fastclaw-ai/chatclaw) | 平台 | ✅ 群聊 | — | — | ✅ |
| [OpenSail](https://github.com/TesslateAI/OpenSail) | 平台 + workflow | 部分 | ✅ | ✅ 审批门 | ✅ |
| [OpenAB](https://github.com/openabdev/openab) | 桥接(Rust · ACP) | 部分(宿主应用内的会话身份) | 仅白名单 | — | ✅ |
| [OpenTag](https://github.com/amplifthq/opentag) | 桥接(Slack/GitHub) | 不适用(宿主线程) | ✅ 能力校验 | ✅ 工作台账 | ✅ |
| [Kortny](https://www.kortny.dev/) | 桥接(Slack) | 不适用(住在 Slack) | 部分 | ✅ 逐任务成本 | ✅ |

自部署团队可以把 Bot 作为频道成员，设置其工具权限，并通过 Viewboard 查看审批记录。更多取舍与限制见[项目对比](docs/COMPARISON.zh-CN.md)。

## 文档

[按任务查找](docs/README.zh-CN.md) · [按主题浏览](docs/INDEX.zh-CN.md) · [English documentation](docs/README.md)

- **使用**　[用户与管理员指南](docs/help/README.zh-CN.md) · [接入 Agent](docs/help/本地Bot配置指南.zh-CN.md) · [技术排查](docs/help/技术排查Q&A.zh-CN.md)
- **部署**　[部署方式](docs/help/deployment.zh-CN.md) · [Docker Compose](docs/help/docker-compose-deploy.zh-CN.md) · [运维](docs/ops/README.zh-CN.md)
- **设计**　[路线图](docs/ROADMAP.zh-CN.md) · [终端能力](docs/product/CAPABILITIES.zh-CN.md) · [决策清单](docs/arch/decisions/README.md) · [移动交互](design-system/mobile/INTERACTIONS.zh-CN.md)
- **开发**　[架构总览](docs/arch/ARCHITECTURE_OVERVIEW.md) · [契约索引](docs/arch/README.zh-CN.md#contracts) · [Connector 配置](docs/arch/CONNECTOR_TOML_CONFIG.zh-CN.md) · [跨端验收](docs/testing/README.zh-CN.md)

## 技术栈

- 后端：Rust 网关（Axum + SQLx）—— 唯一的后端服务
- 前端：React、TypeScript、Tailwind CSS、Vite
- 智能体：通过 ACP 连接器接入的外部 ACP 智能体（OpenCode、Claude、Codex），工具经网关的原生 HTTP MCP 端点提供
- 存储：业务数据与频道历史用 PostgreSQL，文件用 S3 兼容对象存储
- **文件预览**　Gateway 提供 `GET /api/v1/files/:file_id/preview`。部署 Gotenberg 后可将 Office 文档转换为 PDF。
- 语音：可选的语音转文字（STT），通过 OpenAI 兼容（Whisper）端点转写音频，在管理员设置中运行时配置
- 部署：Docker Compose（单机）或通过 `deploy/helm/cheers` 的 Helm chart 部署到 Kubernetes

## 部署

Cheers 有三种运行方式 —— 三种方式详见[部署指南](docs/help/deployment.zh-CN.md)：

1. **源码运行** —— `cargo run` + `pnpm dev`，依赖服务用 Docker（开发）。
2. **Docker Compose** —— 单机、全容器（自托管、演示）。见下方快速开始。
3. **Helm / Kubernetes** 使用[项目 Chart](deploy/helm/cheers/README.md)，当前运行单个 Gateway 副本。

**最低硬件：** 核心栈约 2 核 / 4 GB 内存 / 10 GB 磁盘；含智能体 bot 约 4 核 / 8 GB 内存。
与 `docker-compose.yml.template` 和 `values-dev.yaml` 中设置的资源上限一致。

## 快速开始

```bash
cp docker-compose.yml.template docker-compose.yml
cp .env.example .env

# 首次启动前，至少修改 ADMIN_PASSWORD、POSTGRES_PASSWORD、
# STORAGE_S3_ACCESS_KEY、STORAGE_S3_SECRET_KEY，并生成 RS256 JWT 密钥对
# （JWT_PRIVATE_KEY / JWT_PUBLIC_KEY —— 见 .env.example 中的 openssl 命令）。
docker compose up -d
```

默认本地端点：

- 前端：http://localhost
- API：http://localhost:8000
- 健康检查：http://localhost:8000/health

文档预览（office→PDF）使用内置的 Gotenberg 服务，无需额外配置。切勿在生产环境使用 `.env.example` 中的密钥。

## 本地开发

```bash
cp docker-compose.yml.template docker-compose.yml
cp .env.example .env

# 启动前必须先编辑 .env，否则网关无法启动/无法登录：
# 生成 RS256 JWT 密钥对（JWT_PRIVATE_KEY / JWT_PUBLIC_KEY —— 见 .env.example
# 中的 openssl 命令），设置 ADMIN_PASSWORD 和各 change-me 密码；网关在宿主机
# 运行时需设置 STORAGE_S3_ENDPOINT=http://localhost:9000。
# 详见 docs/help/deployment.zh-CN.md（方式 1）。
docker compose up -d postgres redis rustfs gotenberg

# Rust 网关（启动时执行 sqlx 迁移）
cd server
cargo run
```

```bash
cd frontend
pnpm install
pnpm dev
```

## Bots

用 Rust Connector [接入外部 ACP Agent](docs/help/本地Bot配置指南.zh-CN.md)，在频道中提及对应 Bot 即可发起协作。Agent 通过 Gateway 的 HTTP MCP 和原生 OAuth 使用工具。Gateway 核验访问权限，按显式选择的 Session 或适用的自动规则路由。详见 [Bot 执行模型](docs/arch/BOT_EXECUTION.zh-CN.md)和[会话路由](docs/arch/SESSION_MODEL.md)。

## 贡献

使用问题请到 [Q&A](https://github.com/haowei2000/Cheers/discussions/categories/q-a)，产品与架构提案请到 [Ideas](https://github.com/haowei2000/Cheers/discussions/categories/ideas)。可复现缺陷和范围明确的任务先[搜索 Issues](https://github.com/haowei2000/Cheers/issues)。另见[从讨论到决策与验收](docs/developer/TRACEABILITY.md#zh)。

提交 Pull Request 前请阅读 [贡献指南](docs/community/CONTRIBUTING.zh-CN.md)。

- 工作分支必须以 `develop` 为目标。
- `main` 只接受来自 `develop` 的合并。
- 提交前运行 `cd server && cargo build && cargo test` 以及前端构建。
- 安全问题请按 [SECURITY.md](docs/governance/SECURITY.md) 私下报告。

## 许可证

GNU Affero 通用公共许可证第 3 版或任何后续版本（`AGPL-3.0-or-later`）。见
[LICENSE](LICENSE)。通过网络提供修改版本服务时，必须向该服务的用户提供对应源代码。

Cheers 最初是从 AgentNexus（MIT）的 Rust 网关架构分支提取而来。原始版权声明保留在
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 中。
