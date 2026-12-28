# Claude Code 工作笔记

> **语言**：中文 | [English](CLAUDE.md)

面向在本仓库工作的 AI 编码助手的指引。

英文版是为开源文档集准备的默认公开版本，本文件是其中文镜像。

## 关键主题

- 项目概览
- 常用命令
- 架构
- 测试与迁移
- 仓库约定

## 当前指引

- 优先以英文 `.md` 文件作为默认公开入口。
- `.zh-CN.md` 文件作为中文镜像。
- 先按 [AGENTS 指引](AGENTS.zh-CN.md)核对[决策清单](docs/arch/decisions/README.md)和[契约责任](docs/arch/README.zh-CN.md#contracts)。已交付行为以目标版本代码和[使用文档](docs/help/README.zh-CN.md)为依据。
- 授权需结合[执行身份、委托人和资源规则](docs/arch/BOT_EXECUTION.zh-CN.md#权限与审批)。[Context](docs/design/RESOURCE_CONTEXT.md) 是补充 Prompt，引用本身不授予访问权。修改会话回复时核对 [D-043](docs/testing/README.zh-CN.md#session-reply)。
- 包括热修复在内的工作 PR 均进入 `develop`。[分支检查](.github/workflows/main-source-gate.yml)只接受从 `develop` 合入 `main` 的 PR。参见[追溯流程](docs/developer/TRACEABILITY.md#zh)。
- 前端 UI 工作必须遵循 [frontend/DESIGN.zh-CN.md](frontend/DESIGN.zh-CN.md)：优先使用 `frontend/src/components/ui/` 下的共享组件，复制文档里的标准写法，不要发明新样式。

## 问题优先修复（强制）

- **不要**用临时兼容占位来掩盖真实的 API/领域不一致
  （例如添加 `_after`、`_after_limit` 这类未使用的参数，或仅为了不破坏旧调用方而返回
  fallback 字段）。
- 当契约不一致时（分页、响应形状、状态格式等），先修复事实源，让两端遵循同一协议。
- 优先采用明确的迁移计划（弃用 + 移除窗口），而不是无声的垫片。

## 技术栈与测试

[Rust Gateway](server/) 为 [React Web 客户端](frontend/)和原生客户端提供服务。外部 ACP Agent 通过 [Rust Connector](packages/cheers-acp-connector-rs/) 接入。工具调用使用 Gateway 提供的 [HTTP MCP](docs/arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md)。参见[架构总览](docs/arch/ARCHITECTURE_OVERVIEW.md)。

```bash
# 网关单元/构建检查（无需集群）
cd server && cargo build && cargo test
```

前端推送前需要跑的命令（含 typecheck/test/lint 覆盖不到的 CI 门禁）见
[CLAUDE.md](CLAUDE.md) 的 Commands 一节。

`frontend/` 使用 pnpm 作为首选包管理器，以 `frontend/pnpm-lock.yaml` 为准；安装和运行脚本使用
`pnpm install`、`pnpm <脚本>`。CI、Docker、Tauri 前端钩子和 Make 目标也统一使用 pnpm。

### 本地运行：Kubernetes（规范路径）

本地服务栈通过 `deploy/helm/cheers` 的 **Helm chart** 运行在 **kind** 集群上 ——
gateway + frontend + postgres + rustfs（redis 可选启用）。
这是受支持的「启动服务栈」路径；`docker-compose.*` 文件是遗留后备方案（gitignore 的
本地 `docker-compose.yml` 可能已过期 —— 如需使用请从 `docker-compose.yml.template`
重新复制）。完整 chart 文档：[deploy/helm/cheers/README.md](deploy/helm/cheers/README.md)。

集群：kind 集群 `cheers`（kube context `kind-cheers`），命名空间 `cheers`。
UI：前端 NodePort → <http://localhost:30080>（登录 `admin` / `admin12345`）。

```bash
# 首次安装：创建集群 → 构建镜像 → 加载进 kind → 安装 release
# 该 config 会把 NodePort 30080 映射到宿主机；不带它则 localhost:30080 无法访问
# （普通的 `kind create cluster` 只在节点容器 IP 上暴露 NodePort）。
kind create cluster --name cheers --config deploy/kind-config.yaml
docker build -t cheers/gateway:dev -f server/Dockerfile .   # 根上下文：server 依赖 packages/.../bridge-protocol
docker build -t cheers/frontend:dev --build-arg VITE_API_BASE_URL=/api/v1 -f frontend/Dockerfile .
kind load docker-image cheers/gateway:dev cheers/frontend:dev --name cheers
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out /tmp/jwt_priv.pem
openssl rsa -in /tmp/jwt_priv.pem -pubout -out /tmp/jwt_pub.pem
helm upgrade --install cheers deploy/helm/cheers -n cheers --create-namespace \
  -f deploy/helm/cheers/values-dev.yaml \
  --set-file secrets.jwtPrivateKey=/tmp/jwt_priv.pem \
  --set-file secrets.jwtPublicKey=/tmp/jwt_pub.pem   # 网关在启动时执行 sqlx 迁移
```

```bash
# 代码变更后重新部署：重建 → 重新加载进 kind → 滚动重启 pod。
# 以下步骤的快捷方式：./scripts/redeploy.sh [gateway|frontend|both]
docker build -t cheers/frontend:dev --build-arg VITE_API_BASE_URL=/api/v1 -f frontend/Dockerfile .  # gateway 用：docker build -t cheers/gateway:dev -f server/Dockerfile .
kind load docker-image cheers/frontend:dev --name cheers
kubectl -n cheers rollout restart deployment/cheers-frontend   # 或 deployment/cheers-gateway
kubectl -n cheers rollout status  deployment/cheers-frontend

# 不重建只重启服务（仅弹跳 pod）
kubectl -n cheers rollout restart deployment/cheers-gateway

# 状态 / 日志 / 卸载
kubectl get pods -n cheers
kubectl -n cheers logs deploy/cheers-gateway -f
helm uninstall cheers -n cheers           # 移除 release（保留 kind 集群）
```

> 前端专用的快速内循环：可以让 Vite（`pnpm --dir frontend dev`）指向集群内的
> 网关，但规范、可复现的服务栈是上面的 Helm/kind 路径 —— 用 k8s 启动。

> 针对运行中服务栈的集成测试正在 Rust 网关上重建（旧的 `pytest -m integration` 套件
> 随 Python 后端一起移除）。新增时必须从 `INTEGRATION_BASE_URL` 读取目标 URL（绝不
> 硬编码端口），以便通过唯一的 `COMPOSE_PROJECT_NAME` + 不同宿主机端口并行运行多套
> 服务栈。

## 相关文档

- [文档主页](docs/help/README.zh-CN.md)
- [使用说明书](docs/help/使用说明书.zh-CN.md)
- [路线图](docs/ROADMAP.zh-CN.md)
