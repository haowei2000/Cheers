# 部署指南

> **语言**：中文 | [English](deployment.md)

Cheers 有三种运行方式，按目标选择：

| 方式 | 适合 | 网关与前端如何运行 |
|---|---|---|
| **1. 源码运行** | 开发调试 | 本机 `cargo run` + `pnpm dev`；依赖服务用 Docker |
| **2. Docker Compose** | 单机自托管、演示 | 所有服务作为容器运行在一台主机上 |
| **3. Helm / Kubernetes** | Kubernetes 集群，单 Gateway 副本 | 所有服务作为 Kubernetes 工作负载 |

## 最低硬件要求

| 配置 | CPU | 内存 | 磁盘 |
|---|---|---|---|
| 核心栈（不含智能体 bot） | 2 核 | 4 GB | ~10 GB |
| 含智能体 bot + 余量 | 4 核 | 8 GB | ~20 GB |

这些数值与 `docker-compose.yml.template` 和 Helm 开发 values（`values-dev.yaml`）
中设置的资源上限一致：网关、PostgreSQL、RustFS、Gotenberg 各约上限 1 GB，前端与
Redis 很小，智能体 bot 最多约 2 GB。上限只是天花板 —— 实际空闲用量远低于此。
Docker Desktop 用户请把虚拟机内存至少设为 4 GB（含 bot 时 6–8 GB）。

## 三种方式的共同点

- **后端是单一的 Rust 网关。** 启动时自动执行 `sqlx` 数据库迁移 —— 没有单独的迁移步骤。
- **必需 RS256 JWT 密钥对** —— 缺失则网关无法启动。生成：
  ```bash
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out jwt_priv.pem
  openssl rsa -in jwt_priv.pem -pubout -out jwt_pub.pem
  ```
- **必需配置：** `DATABASE_URL`、`JWT_PRIVATE_KEY`、`JWT_PUBLIC_KEY`、S3 端点 +
  access/secret key，以及 `ADMIN_PASSWORD`（首次启动时用于创建管理员）。
- **依赖服务：** PostgreSQL（必需）、S3 兼容对象存储 RustFS（必需）、Gotenberg
  （可选 —— office→PDF 文档预览）、Redis（可选）。当前 Gateway 在进程内维护订阅与 Bot 路由。
- **Apple 登录由每个 gateway 显式启用。** 官方托管 gateway 配置
  `APPLE_TEAM_ID`、`APPLE_KEY_ID`、`APPLE_CLIENT_ID=app.cheers.ios` 和
  `APPLE_PRIVATE_KEY_P8`。浏览器与 macOS OAuth 还需要
  `APPLE_WEB_CLIENT_ID`、`APPLE_WEB_REDIRECT_URI` 和
  `OAUTH_WEB_RETURN_URL`。普通自托管实例应保持这些变量未设置，能力接口会将
  provider 标记为不可用；不得向自托管用户分发官方 `.p8` 私钥。
  Google OAuth 还需要同时配置 `GOOGLE_WEB_CLIENT_ID`、
  `GOOGLE_WEB_CLIENT_SECRET` 和 `GOOGLE_WEB_REDIRECT_URI`；Google 仅申请
  `openid email profile`，不申请离线访问。
  Gateway 的 GitHub 登录需要同时配置 `GITHUB_OAUTH_CLIENT_ID`、
  `GITHUB_OAUTH_CLIENT_SECRET` 和 `GITHUB_OAUTH_REDIRECT_URI`。在 GitHub Actions 的
  `production` 环境中，应分别配置为 `CHEERS_GITHUB_OAUTH_CLIENT_ID`、
  `CHEERS_GITHUB_OAUTH_CLIENT_SECRET` 和 `CHEERS_GITHUB_OAUTH_REDIRECT_URI`，因为
  GitHub 保留了 `GITHUB_` 前缀。GitHub OAuth 仅用于确认用户身份；仓库授权仍由
  GitHub App installation 负责。

  若要让工作区管理员自行连接仓库，需要配置 `GITHUB_APP_ID`、
  `GITHUB_APP_PRIVATE_KEY`、`GITHUB_APP_CLIENT_ID`、
  `GITHUB_APP_CLIENT_SECRET` 和 `GITHUB_APP_WEBHOOK_SECRET`。GitHub Actions
  的 `production` Environment 使用加上 `CHEERS_` 前缀的同名字段。GitHub App
  设置如下：

  - Callback URL：`https://www.tocheers.com/api/v1/integrations/github/installations/callback`
  - Webhook URL：`https://www.tocheers.com/api/v1/integrations/github/events`
  - **Request user authorization (OAuth) during installation**：开启
  - Repository events：Push、Pull request、Issues、Release

  Webhook secret 应使用高熵随机值，并且只保存为 Environment Secret。安装回调会
  同时校验 Cheers 一次性 state，以及完成授权的 GitHub 用户能否访问返回的
  installation；不能单独信任回调参数里的 `installation_id`。

### 官方生产环境 OAuth 凭据

官方 GitHub `production` Environment 将 `APPLE_PRIVATE_KEY_P8` 保存为 Secret；
Team/Key/Client ID 和两个 HTTPS 回调地址属于公开元数据，保存为 Environment
Variables。CD workflow 生成带版本号、Base64 编码且字段固定在 allowlist 中的载荷，
只通过 forced-command SSH 连接的标准输入传输。

官方 Apple Developer Key 已同时授权 Sign in with Apple 与 APNs。未显式配置
`APNS_KEY_P8`、`APNS_KEY_ID`、`APNS_TEAM_ID` 整组变量时，gateway 会将完整的
`APPLE_*` Key 组合原子地复用于 APNs；APNs 或 Apple 任一组合只配置部分字段时，
推送会安全关闭，不会混用凭据。`APNS_TOPIC` 默认是 `app.cheers.ios`，生产使用
`APNS_SANDBOX=false`。自托管部署可提供独立且完整的 `APNS_*` 组合，并始终优先使用。

Google client secret 保存为 production Environment Secret
`GOOGLE_WEB_CLIENT_SECRET`，client ID 和 callback URI 保存为 Environment
Variables。未配置整组 Google 变量时 capabilities 会关闭 Google；只配置部分字段会
直接使部署失败。

服务器脚本版本化保存在 `deploy/production/deploy.sh`，生产安装路径为
`/opt/cheers/deploy.sh`。脚本验证每个字段和 EC 私钥、验证候选 Compose 配置，并在
重建 gateway 前原子替换 `/opt/cheers/.env` 中权限为 `0600` 的受管区块。镜像拉取、
容器重建或健康检查失败时会恢复旧环境。部署日志不得打印载荷、私钥或完整环境文件。

构建生产镜像前，CD 会通过同一个 forced-command SSH key 发送不含敏感信息的
preflight 请求，并比较生产脚本与仓库版本的 SHA-256。摘要不一致时，CD 会在镜像构建
前停止，并要求管理员安装经过审查的 `deploy/production/deploy.sh`；工作流本身不会自动
改写这个由 root 持有的脚本。

不要手工修改以下标记之间的内容：

```text
# BEGIN CHEERS GITHUB-MANAGED AUTH
# END CHEERS GITHUB-MANAGED AUTH
```

---

## 方式 1 —— 源码运行（原始代码）

适合开发：迭代最快、前端热重载、可原生调试。

**前置：** 稳定版 Rust 工具链（`cargo`）、Node.js 20+、Docker（用于依赖服务）。

```bash
cp docker-compose.yml.template docker-compose.yml
cp .env.example .env

# 1) 仅用于独立安装。已有共享服务时跳过此步。
docker compose up -d postgres rustfs

# 2) 为“主机访问”修改 .env。默认值使用容器主机名（postgres、rustfs）；
#    源码运行时网关跑在你的主机上，所以要用 localhost：
#      DATABASE_URL=postgresql://cheers:<密码>@localhost:5432/cheers   （.env.example 中已是 localhost）
#      STORAGE_S3_ENDPOINT=http://localhost:9000
#      CORS_ALLOWED_ORIGINS=http://localhost:5173,http://127.0.0.1:5173
#    另外把 RS256 密钥对填入 JWT_PRIVATE_KEY / JWT_PUBLIC_KEY，并设置
#    ADMIN_PASSWORD。网关会自动加载 .env（dotenvy）。

# 3) 运行网关（自动执行 sqlx 迁移）
cd server && cargo run

# 4) 另开一个终端运行前端开发服务器（热重载）
cd frontend && pnpm install && pnpm dev       # → http://localhost:5173
```

Vite 开发服务器会把 `/api` 和 `/ws` 代理到 `http://127.0.0.1:8000` 的网关
（显式使用 IPv4，避免 `localhost` 被解析为 `::1`）。

最简运行时，从宿主机环境和对应的 `.env` 中移除 `GOTENBERG_URL`。
需要 Office 预览时，[Gateway](../../server/src/main.rs) 必须能访问转换服务。
[Compose 模板](../../docker-compose.yml.template)中的 `http://gotenberg:3000` 是容器网络地址。
若在宿主机上运行 Gateway，请把转换服务映射到回环地址的空闲端口，并让 `GOTENBERG_URL` 指向该地址。
单实例 Gateway 可不启用 Redis。

---

## 方式 2 —— Docker Compose（单机）

适合单机自托管或演示：全部容器化，一条命令启动。

```bash
cp docker-compose.yml.template docker-compose.yml
cp .env.example .env
# 在 .env 中生成 JWT 密钥对，并设置 ADMIN_PASSWORD、POSTGRES_PASSWORD、
# STORAGE_S3_ACCESS_KEY / STORAGE_S3_SECRET_KEY 与 CORS。
docker compose up -d
```

- UI：`http://localhost` · API：`http://localhost:8000` · 健康检查：`/health`
- 生产 HTTPS（Caddy）：追加 `-f docker-compose.production.tls.yml`。

**完整流程**（JWT、TLS、运维、排查）：
[docker-compose-deploy.zh-CN.md](docker-compose-deploy.zh-CN.md) /
[English](docker-compose-deploy.md)。

---

## 方式 3 —— Helm / Kubernetes

[Chart](../../deploy/helm/cheers/README.md) 当前只运行一个 Gateway 副本，采用 Recreate 升级，需要预留短暂维护窗口。订阅和 Connector 会话保存在进程内，单独启用 Redis 无法跨副本路由。详见[副本数限制](../../deploy/helm/cheers/values.schema.json)。

```bash
# 本地 kind 集群：先创建集群（配置文件把 NodePort 30080 映射到 localhost:30080），
# 再构建镜像、加载、安装 release。
kind create cluster --name cheers --config deploy/kind-config.yaml

docker build -t cheers/gateway:dev server
docker build -t cheers/frontend:dev --build-arg VITE_API_BASE_URL=/api/v1 frontend
kind load docker-image cheers/gateway:dev cheers/frontend:dev --name cheers

openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out jwt_priv.pem
openssl rsa -in jwt_priv.pem -pubout -out jwt_pub.pem

helm upgrade --install cheers deploy/helm/cheers -n cheers --create-namespace \
  -f deploy/helm/cheers/values-dev.yaml \
  --set-file secrets.jwtPrivateKey=jwt_priv.pem \
  --set-file secrets.jwtPublicKey=jwt_pub.pem
```

- UI：前端 NodePort → `http://localhost:30080`（登录 `admin` / `admin12345`，
  开发默认值，正式环境务必修改）。
- 不想本地构建？GHCR 上有预构建的公开镜像
  （`ghcr.io/eleperson/cheers-gateway`、`ghcr.io/eleperson/cheers-frontend`；
  tag 用 `main` 或某个发布版本）—— `--set *.image.repository/tag` 覆盖方式见
  chart README。
- 启用 OpenCode 智能体 bot：`--set bot.enabled=true`，并提供其 token / API-key secret。

**chart values、secrets、ingress、生产 overlay 与 bot：**
[../../deploy/helm/cheers/README.md](../../deploy/helm/cheers/README.md)。

---

## 该用哪种？

- **要改代码？** → 方式 1（源码运行）。
- **在一台机器上跑？** → 方式 2（Docker Compose）。
- **集群或生产？** → 方式 3（Helm / Kubernetes）。
