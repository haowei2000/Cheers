# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

> **Language**: English | [中文](CLAUDE.zh-CN.md)

## Project Overview

Start with [AGENTS.md](AGENTS.md) for contract ownership, review and verification. Use the [decision register](docs/arch/decisions/README.md) for design intent and the target code and [help pages](docs/help/README.md) for current behavior.

The [Rust Gateway](server/) serves the [React Web client](frontend/) and native apps. The [Rust Connector](packages/cheers-acp-connector-rs/) connects external ACP Agents. The Gateway serves [HTTP MCP](docs/arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md) for tool access. See the [architecture overview](docs/arch/ARCHITECTURE_OVERVIEW.md).

Repo layout:

- `server/` — Rust (axum + sqlx/Postgres) gateway: REST API, client WebSockets, Agent Bridge and HTTP MCP
- `frontend/` — React 18 + Vite + Tailwind + zustand + react-query web client (also the Tauri webview)
- `packages/cheers-acp-connector-rs/` — Rust ACP connector daemon (the supported connector; the old npm connector was removed and must not be reintroduced). `bridge-protocol/` inside it is shared with the server build.
- `packages/cheers-mcp-server/` — MCP tools and [registry](packages/cheers-mcp-server/src/registry.rs) used by the Gateway
- `apps/macos/` — Tauri desktop shell wrapping the frontend; `apps/ios/`, `apps/android/` — mobile apps
- `deploy/helm/cheers/` — Helm chart, the canonical local/dev deployment
- [Architecture index](docs/arch/README.md#contracts) — governing contracts, owners, usage and historical notes

## Architecture Big Picture

A [single Gateway process](docs/arch/decisions/README.md#d-033) exposes the following interfaces through its [router](server/src/router.rs).

1. **REST API** (`server/src/api/`) — CRUD for users, channels, messages, bots, workspaces, files…
2. **WS Gateway** (`server/src/gateway/`, `ws/`, `realtime/`) — browser/mobile realtime connections, presence, fan-out
3. **Agent Bridge** (`server/src/gateway/bridge_frames.rs`, `dispatcher.rs`) — bot connector connections, task dispatch, streamed delta forwarding, ACP session management
4. **HTTP MCP** ([handler](server/src/api/mcp.rs)) — OAuth-protected tools. Check the [frozen scope contract and known discrepancy](docs/arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md) before changing any tool mapping.

Supporting layers: `server/src/domain/` (business logic; sessions, mentions, chains, ACP policy/events), `server/src/resource/` (the typed resource-access protocol bots use to read/write platform state — messages, files, fs, members, plans…), `server/src/infra/` (Postgres, S3/rustfs, email, web push, STT, rate limiting), `server/src/notify/` (APNs, relay).

Check the following boundaries before editing a feature.

- [Bot execution](docs/arch/BOT_EXECUTION.md#authorization-and-interaction) defines execution identity, Bot policy, delegated authority and resource checks. Review the [authorization code](server/src/domain/bot_execution/authorization.rs) and event permissions for the operation.
- [Context](docs/design/RESOURCE_CONTEXT.md) adds prompt text and optional user-selected resource references. The Agent manages its own memory. A reference grants no access.
- [Session routing](docs/arch/SESSION_MODEL.md#routing) distinguishes the selected target from the primary binding. Check [D-043](docs/testing/README.md#session-reply) when changing replies.
- Message bodies are text + flat tokens (`<@bot:id>`, `<#file:id>`…); operations never go in the body — they use typed resource requests
- Bot@bot triggering happens via the `post_message` resource tool with `mention_names`, not literal `@name` text in a reply

## Commands

```bash
# Gateway (run from server/)
cargo build && cargo test          # unit/build checks, no cluster needed
cargo test <name>                  # single test filter
cargo clippy --all-targets         # lint (also: make lint from repo root)
cargo fmt                          # format — run `cargo fmt --check` per-crate before pushing; CI's fmt gate fails PRs that cargo check/test won't catch

# Frontend (run from frontend/, managed with pnpm)
pnpm dev                           # Vite dev server
pnpm typecheck                     # tsc --noEmit
pnpm test                          # vitest run
pnpm build
pnpm design-system:check           # DESIGN.md conformance — CI gate; typecheck/test/lint do NOT catch it
pnpm design-system:test            # the checker's own tests
pnpm security:check                # frontend security rules + pnpm audit — CI gate

# Connector / MCP crates: cargo fmt --check, cargo test, cargo check inside each package dir
```

Use **pnpm** as the preferred package manager for `frontend/`: run `pnpm install` and
`pnpm <script>`, and keep `frontend/pnpm-lock.yaml` authoritative. CI, Docker builds,
Tauri frontend hooks, Make targets, and frontend setup docs should use pnpm. Other
independent Node packages may continue using their own package manager and lockfile.

## Rust Build Cache and Worktree Maintenance

On macOS, use a separate Cargo `target/` per worktree, one global `sccache` cache, and
Worktrunk's APFS copy-on-write (CoW) copy to warm up new worktrees. Do not set a shared
`CARGO_TARGET_DIR` for concurrently active worktrees; Cargo locks target directories.

- `.cargo/config.toml` disables incremental compilation and sets line-table debug info
  for dev/test profiles to limit local target growth. Full LLDB variable/type debugging
  may need a temporary profile override.
- `.worktreeinclude` selects ignored `target/` files and `.config/wt.toml` copies them
  during Worktrunk's `pre-start` hook. Build in the primary worktree first and avoid
  copying while Cargo is rewriting its artifacts. CoW shares unchanged blocks; later
  writes allocate private blocks.
- Set `RUSTC_WRAPPER=sccache`, `CARGO_INCREMENTAL=0`,
  `SCCACHE_DIR=$HOME/Library/Caches/sccache`, and `SCCACHE_CACHE_SIZE=100G` in the local
  shell configuration. Check `sccache --show-stats`; do not commit local paths or
  credentials.
- Build focused crates (`cargo check -p server`, `cargo test -p server`) during module
  development and run workspace-wide commands for integration validation. Independent
  Rust packages can have separate target directories.
- Before cleanup, confirm no Cargo build is active. Preview with
  `cargo clean-all --dry-run --keep-days 21 --keep-size 2GiB <directory>` and review
  candidates. Keep the primary target warm. `du` over CoW clones is not physical disk
  usage; check `df -h /` instead. Preview merged worktree removal with
  `wt step prune --dry-run`.

## Local Run: Kubernetes (canonical)

The local stack runs on a **kind** cluster via the **Helm chart** at
`deploy/helm/cheers` — gateway + frontend + postgres + rustfs (redis is opt-in).
This is the supported "start the stack" path; the `docker-compose.*` files are a
legacy fallback (the gitignored local `docker-compose.yml` may be stale —
re-copy from `docker-compose.yml.template` if you use it). Full chart docs:
[deploy/helm/cheers/README.md](deploy/helm/cheers/README.md).

Cluster: kind cluster `cheers` (kube context `kind-cheers`), namespace `cheers`.
UI: frontend NodePort → <http://localhost:30080> (sign in `admin` / `admin12345`).

```bash
# First-time install: create the cluster → build images → load into kind → install.
# The config maps NodePort 30080 to the host; without it the UI is NOT reachable at
# localhost:30080 (a plain `kind create cluster` exposes NodePorts on the node IP only).
kind create cluster --name cheers --config deploy/kind-config.yaml
docker build -t cheers/gateway:dev -f server/Dockerfile .   # root context: server needs packages/.../bridge-protocol
docker build -t cheers/frontend:dev --build-arg VITE_API_BASE_URL=/api/v1 -f frontend/Dockerfile .
kind load docker-image cheers/gateway:dev cheers/frontend:dev --name cheers
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out /tmp/jwt_priv.pem
openssl rsa -in /tmp/jwt_priv.pem -pubout -out /tmp/jwt_pub.pem
helm upgrade --install cheers deploy/helm/cheers -n cheers --create-namespace \
  -f deploy/helm/cheers/values-dev.yaml \
  --set-file secrets.jwtPrivateKey=/tmp/jwt_priv.pem \
  --set-file secrets.jwtPublicKey=/tmp/jwt_pub.pem   # gateway runs sqlx migrations on startup
```

```bash
# Redeploy after a code change: rebuild → reload into kind → roll the pod.
# Shortcut for all of the below: ./scripts/redeploy.sh [gateway|frontend|both]
docker build -t cheers/frontend:dev --build-arg VITE_API_BASE_URL=/api/v1 -f frontend/Dockerfile .  # gateway: docker build -t cheers/gateway:dev -f server/Dockerfile .
kind load docker-image cheers/frontend:dev --name cheers
kubectl -n cheers rollout restart deployment/cheers-frontend   # or deployment/cheers-gateway
kubectl -n cheers rollout status  deployment/cheers-frontend

# Status / logs / teardown
kubectl get pods -n cheers
kubectl -n cheers logs deploy/cheers-gateway -f
helm uninstall cheers -n cheers           # remove the release (keeps the kind cluster)
```

> Fast frontend-only inner loop: you can still run Vite
> (`pnpm --dir frontend dev`) pointed at the in-cluster gateway, but the
> canonical, reproducible stack is the Helm/kind path above — start it with k8s.

> Integration tests against the running stack are being re-established on the Rust
> gateway (the old `pytest -m integration` suite was removed with the Python backend).
> When added, they must read the target URL from `INTEGRATION_BASE_URL` (never hard-code
> a port) so multiple stacks can run in parallel via a unique `COMPOSE_PROJECT_NAME` +
> distinct host ports.

## Parallel Worktree Runtime Services

For concurrent local worktrees, use the opt-in `docker-compose.dev-infra.yml` to share
PostgreSQL, Redis, and RustFS processes while isolating mutable data and app processes.
Start the shared services once with `make dev-infra-up`; `make dev-infra-down` stops
them but retains their named volumes. Defaults bind only to localhost: PostgreSQL
`15432`, Redis `16379`, RustFS S3 `19000`, and RustFS console `19001`.

- Use one PostgreSQL database per worktree (`db_main`, `db_auth`, etc.). Set that
  worktree's `DATABASE_URL` to its database. Gateway startup applies sqlx migrations,
  so never point parallel branches at the same database.
- Use one RustFS bucket per worktree via `S3_BUCKET` / `STORAGE_S3_BUCKET`; the gateway
  bootstraps its configured bucket.
- Run one gateway and one Vite dev server per active worktree, each on unique host
  ports. The repo `.envrc` sets deterministic `GATEWAY_PORT` and `VITE_PORT` values and
  points Vite at that worktree's gateway. Use `make dev-worktree-gateway` and
  `make dev-worktree-frontend` to launch them.
- Redis is shared at `redis://127.0.0.1:16379/0`. The current single-instance gateway
  uses in-process realtime fan-out and does not wire its Redis fan-out/registry code
  into startup. If Redis-backed multi-instance support is enabled later, isolate key
  and pub/sub channel names with a unique per-worktree prefix.
- Keep the existing Helm/kind deployment as the canonical reproducible full-stack
  setup. The legacy full Compose template starts its own dependencies and is not the
  shared-services path for parallel worktrees.

```bash
# Install direnv once (`brew install direnv`) and add
# `eval "$(direnv hook zsh)"` to ~/.zshrc, then open a new shell.
direnv allow
make dev-infra-up
make dev-worktree-db        # create db_<worktree> once in shared PostgreSQL
make dev-worktree-gateway  # Infisical injects JWT and other secrets
make dev-worktree-frontend
```

direnv loads settings when entering a worktree and unloads them on exit. Run
`direnv allow` once per new worktree. Ports derive from the checkout directory name;
if one collides, set `GATEWAY_PORT` or `VITE_PORT` in that worktree's ignored `.env`
file and re-allow it.

## sqlx Migration Discipline (Mandatory)

Migrations live in `server/migrations/<NNNN>_<desc>.sql` and run automatically on
gateway startup (`sqlx::migrate!`). Treat them as database protocol changes:

- **Sequential, linear, never reused prefixes.** If two branches add migrations in parallel, rebase and renumber — never two `0003_*.sql`.
- **Never edit an already-applied migration's body** — sqlx checksums them; changing one breaks startup. Add a new numbered migration instead.
- **Idempotent DDL** (`IF NOT EXISTS` / `IF EXISTS`). Postgres has no `ADD CONSTRAINT IF NOT EXISTS` — put constraints inline in `CREATE TABLE`.
- **ids are `VARCHAR(36)`**, not `UUID`; keep FKs consistent.
- Verify from an empty DB before release (clean Postgres + gateway boot, or `sqlx migrate run` on a scratch DB).

## Branch Strategy

Target `develop` for working PRs, including hotfixes. The [source gate](.github/workflows/main-source-gate.yml) requires `develop` as the source for every PR targeting `main`. Follow the [issue and release workflow](docs/developer/TRACEABILITY.md#github-workflow).

## Problem-First Fixing (Required)

- Do **not** use temporary compatibility placeholders to hide real API/domain mismatches
  (for example adding unused arguments like `_after`, `_after_limit`, or returning fallback
  fields only to keep old callers from breaking).
- When contracts differ (pagination, response shape, status format, etc.), fix the source of truth
  first and make both ends follow the same protocol.
- Prefer an explicit migration plan (deprecation + removal window) over silent shims.

## Frontend Conventions

UI work must follow [frontend/DESIGN.md](frontend/DESIGN.md): use the shared
components in `frontend/src/components/ui/`, and copy the documented canonical
recipes instead of inventing new styles. Feature code lives under
`frontend/src/features/<area>/` (auth, bots, chat, desktop, fleet, friends,
invite, settings, workbench).

## Connector Releases

When `packages/cheers-acp-connector-rs` behavior materially changes, follow the
release order in [AGENTS.md](AGENTS.md) (version bump → fmt/test/check → upgrade
local daemons;
auto-update requires the signed `connector-manifest.json` from the tag's CI job).

## Related Documentation

- [Documentation Home](docs/help/README.md)
- [User Manual](docs/help/使用说明书.md)
- [Roadmap](docs/ROADMAP.md)
