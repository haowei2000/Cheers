# Deployment Guide

> **Language**: English | [中文](deployment.zh-CN.md)

Cheers can be run three ways. Pick by goal:

| Method | Best for | How the gateway & frontend run |
|---|---|---|
| **1. From source** | Active development, debugging | `cargo run` + `pnpm dev` on your machine; backing services in Docker |
| **2. Docker Compose** | Single-host self-hosting, demos | All services as containers on one host |
| **3. Helm / Kubernetes** | Kubernetes clusters, one Gateway replica | All services as Kubernetes workloads |

## Minimum hardware

| Setup | CPU | RAM | Disk |
|---|---|---|---|
| Core stack (no agent bot) | 2 cores | 4 GB | ~10 GB |
| With an agent bot + headroom | 4 cores | 8 GB | ~20 GB |

These track the resource limits shipped in `docker-compose.yml.template` and the
Helm dev values (`values-dev.yaml`): gateway, PostgreSQL, RustFS, and Gotenberg
are capped around 1 GB each, the frontend and Redis are small, and the agent bot
may use up to 2 GB. Limits are ceilings — real idle usage is much lower. Docker
Desktop users should give the VM at least 4 GB of memory (6–8 GB with the bot).

## Common to every method

- **Backend is a single Rust gateway.** It runs its `sqlx` database migrations
  automatically on startup — there is no separate migration step.
- **RS256 JWT keypair is required** — the gateway will not start without it.
  Generate one:
  ```bash
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out jwt_priv.pem
  openssl rsa -in jwt_priv.pem -pubout -out jwt_pub.pem
  ```
- **Required configuration:** `DATABASE_URL`, `JWT_PRIVATE_KEY`, `JWT_PUBLIC_KEY`,
  the S3 endpoint + access/secret keys, and `ADMIN_PASSWORD` (to seed the admin
  user on first startup).
- **Backing services:** PostgreSQL (required), an S3-compatible object store —
  RustFS (required), Gotenberg (optional — office→PDF document preview), Redis (optional). The Gateway uses in-process subscriptions and Bot routing.
- **Sign in with Apple is opt-in per gateway.** The official hosted gateway sets
  `APPLE_TEAM_ID`, `APPLE_KEY_ID`, `APPLE_CLIENT_ID=app.cheers.ios`, and
  `APPLE_PRIVATE_KEY_P8`. Browser and macOS OAuth additionally require
  `APPLE_WEB_CLIENT_ID`, `APPLE_WEB_REDIRECT_URI`, and `OAUTH_WEB_RETURN_URL`.
  Google OAuth additionally requires `GOOGLE_WEB_CLIENT_ID`,
  `GOOGLE_WEB_CLIENT_SECRET`, and `GOOGLE_WEB_REDIRECT_URI`; all three must be
  set together. Google requests only `openid email profile` and no offline access.
  GitHub login similarly requires `GITHUB_OAUTH_CLIENT_ID`,
  `GITHUB_OAUTH_CLIENT_SECRET`, and `GITHUB_OAUTH_REDIRECT_URI` in the Gateway.
  For the GitHub Actions `production` environment, configure these respectively as
  `CHEERS_GITHUB_OAUTH_CLIENT_ID`, `CHEERS_GITHUB_OAUTH_CLIENT_SECRET`, and
  `CHEERS_GITHUB_OAUTH_REDIRECT_URI`, because GitHub reserves the `GITHUB_` prefix.
  GitHub OAuth is identity-only; repository authorization remains on the GitHub
  App installation.

  To let workspace administrators connect repositories themselves, configure the
  GitHub App with `GITHUB_APP_ID`, `GITHUB_APP_PRIVATE_KEY`,
  `GITHUB_APP_CLIENT_ID`, `GITHUB_APP_CLIENT_SECRET`, and
  `GITHUB_APP_WEBHOOK_SECRET`. In the GitHub Actions `production` environment,
  use the same names prefixed with `CHEERS_`. The App settings must use:

  - Callback URL: `https://www.tocheers.com/api/v1/integrations/github/installations/callback`
  - Webhook URL: `https://www.tocheers.com/api/v1/integrations/github/events`
  - **Request user authorization (OAuth) during installation:** enabled
  - Repository events: Push, Pull request, Issues, and Release

  Generate a high-entropy webhook secret and store it only as the environment
  Secret. The installation callback verifies the one-time Cheers state and then
  verifies that the authorized GitHub user can access the returned installation;
  the `installation_id` callback parameter alone is never trusted.
  Leave these unset on normal self-hosted instances; `/api/v1/auth/capabilities`
  then reports the provider disabled. Never distribute the official `.p8` key
  to self-hosted operators.

### Official production OAuth credentials

The official GitHub `production` Environment stores `APPLE_PRIVATE_KEY_P8` as a
Secret. Team/key/client identifiers and the two HTTPS callback URLs are
Environment Variables because they are public metadata. The CD workflow creates
a versioned, Base64-encoded allowlist payload and sends it only through the
forced-command SSH connection's standard input.

The official Apple Developer key is authorized for both Sign in with Apple and
APNs. When no explicit `APNS_KEY_P8`, `APNS_KEY_ID`, or `APNS_TEAM_ID` tuple is
configured, the gateway atomically reuses the complete `APPLE_*` key tuple for
APNs; partial APNs or Apple tuples disable push rather than mixing credentials.
`APNS_TOPIC` defaults to `app.cheers.ios` and production uses
`APNS_SANDBOX=false`. Self-hosted deployments may provide a separate complete
`APNS_*` tuple, which always takes precedence.

Google's client secret is stored as the `GOOGLE_WEB_CLIENT_SECRET` production
Environment Secret. Its client ID and callback URI are production Environment
Variables. If the Google group is absent, capabilities report Google disabled;
partial Google configuration fails deployment.

The server-side script is versioned at
`deploy/production/deploy.sh` and installed as `/opt/cheers/deploy.sh`. It
validates every field and the EC private key, validates the candidate Compose
configuration, and atomically replaces the root-only (`0600`) managed block in
`/opt/cheers/.env` before recreating the gateway. Pull, recreate, and health
failures restore the previous environment. Deployment logs must never print the
payload, private key, or complete environment file.

Before building production images, CD sends a secret-free preflight request
through the same forced-command key and compares the installed script's SHA-256
with the repository copy. A mismatch stops CD before image builds and requires
an administrator to install the reviewed `deploy/production/deploy.sh`. The
workflow deliberately cannot update this root-owned script by itself.

Do not manually edit content between these markers:

```text
# BEGIN CHEERS GITHUB-MANAGED AUTH
# END CHEERS GITHUB-MANAGED AUTH
```

---

## Method 1 — From source (original code)

Best for development: fastest iteration, frontend hot-reload, native debugging.

**Prerequisites:** stable Rust toolchain (`cargo`), Node.js 20+, and Docker (for
the backing services).

```bash
cp docker-compose.yml.template docker-compose.yml
cp .env.example .env

# 1) For an isolated installation only. Skip this if you already have shared services.
docker compose up -d postgres rustfs

# 2) Edit .env for HOST access. The defaults use container hostnames
#    (postgres, rustfs); from source the gateway runs on your host, so use
#    localhost:
#      DATABASE_URL=postgresql://cheers:<password>@localhost:5432/cheers   (already localhost in .env.example)
#      STORAGE_S3_ENDPOINT=http://localhost:9000
#      CORS_ALLOWED_ORIGINS=http://localhost:5173,http://127.0.0.1:5173
#    Also paste the RS256 keypair into JWT_PRIVATE_KEY / JWT_PUBLIC_KEY and set
#    ADMIN_PASSWORD. The gateway auto-loads .env (dotenvy).

# 3) Run the gateway (auto-applies sqlx migrations)
cd server && cargo run

# 4) In another terminal, the frontend dev server (hot reload)
cd frontend && pnpm install && pnpm dev       # → http://localhost:5173
```

The Vite dev server proxies `/api` and `/ws` to the gateway at
`http://127.0.0.1:8000` (explicit IPv4 avoids a `localhost`/`::1` mismatch).

For a minimal host run, remove `GOTENBERG_URL` from the host environment and its
`.env` file. For Office preview, the [Gateway](../../server/src/main.rs) needs a
reachable converter. The [Compose template](../../docker-compose.yml.template)
uses `http://gotenberg:3000` inside its network. If the Gateway runs on the host,
publish the converter's port on a free loopback port and set `GOTENBERG_URL` to
that host address. Redis is optional for the single Gateway.

---

## Method 2 — Docker Compose (single host)

Best for self-hosting on one machine or demos: everything containerized, one command.

```bash
cp docker-compose.yml.template docker-compose.yml
cp .env.example .env
# Generate the JWT keypair and set ADMIN_PASSWORD, POSTGRES_PASSWORD,
# STORAGE_S3_ACCESS_KEY / STORAGE_S3_SECRET_KEY, and CORS in .env.
docker compose up -d
```

- UI: `http://localhost` · API: `http://localhost:8000` · health: `/health`
- Production HTTPS via Caddy: add `-f docker-compose.production.tls.yml`.

**Full walkthrough** (JWT, TLS, operations,
troubleshooting): [docker-compose-deploy.md](docker-compose-deploy.md) /
[中文](docker-compose-deploy.zh-CN.md).

---

## Method 3 — Helm / Kubernetes

The [chart](../../deploy/helm/cheers/README.md) runs one Gateway replica and uses Recreate during upgrades. Plan for a short interruption. Subscriptions and Connector sessions live in that process. Enabling Redis alone cannot route them across replicas. See the [replica constraint](../../deploy/helm/cheers/values.schema.json).

```bash
# Local kind cluster: create it (the config maps NodePort 30080 → localhost:30080),
# build images, load them, install the release.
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

- UI: frontend NodePort → `http://localhost:30080` (sign in `admin` /
  `admin12345`, the dev default — change it for anything real).
- Prefer not to build? Prebuilt public images are on GHCR
  (`ghcr.io/eleperson/cheers-gateway`, `ghcr.io/eleperson/cheers-frontend`;
  tag `main` or a release version) — see the chart README for the
  `--set *.image.repository/tag` overrides.
- Enable the OpenCode agent bot with `--set bot.enabled=true` plus its token /
  API-key secret.

**Chart values, secrets, ingress, the production overlay, and the bot:**
[../../deploy/helm/cheers/README.md](../../deploy/helm/cheers/README.md).

---

## Which should I use?

- **Changing the code?** → Method 1 (from source).
- **Running it on one box?** → Method 2 (Docker Compose).
- **Cluster or production?** → Method 3 (Helm / Kubernetes).
