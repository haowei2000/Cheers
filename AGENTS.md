# AGENTS Instructions

> **Language**: English | [中文](AGENTS.zh-CN.md)

## Start with the affected contract

- Check shipped behavior against the code, README and `docs/help/`. For design intent, look up the relevant [decision ID](docs/arch/decisions/README.md) and [owning definition](docs/arch/README.md#contracts). Surface conflicts with historical proposals.
- For product changes read the [capability matrix](docs/product/CAPABILITIES.md) and [glossary](docs/product/GLOSSARY.md). Native UI work also follows the [mobile contract](design-system/mobile/INTERACTIONS.md). Execution changes start in [Bot Execution](docs/arch/BOT_EXECUTION.md).
- Reuse existing implementations and case IDs. Coordinate overlapping edits. Have a human decide changes to business meaning, authorization or breaking contracts. Preserve approved baselines when reporting drift.
- Check the [affected cases](docs/testing/README.md). Record outcomes, skips and [issue references](docs/developer/TRACEABILITY.md#github-workflow) in the PR. Use English public entry points and keep Chinese mirrors aligned.

## Frontend UI Inheritance Standard (Mandatory)

The frontend UI follows a controlled inheritance model. Containers define the
ambient visual environment; components inherit it by default; semantic changes
are explicit and must use registered tokens.

- Use `ControlSizeProvider` (or the owning shared primitive) at surface
  boundaries such as pages, dialogs, toolbars, floating-panel chrome, and form
  sections. Child controls must read the inherited value through
  `useControlSize()` unless their semantic role is intentionally different.
- Inherit visual-density concerns by default: `controlSize`, typography density,
  surface/material, and interaction density belong to the parent environment.
- Keep semantic behavior explicit: `variant`, `role`, `presentation`,
  `content`, `controlWidth`, selection state, and workflow behavior must be
  declared by the component or its caller.
- An explicit `controlSize` override is allowed only at a documented semantic
  boundary, such as a form primary action, data-table row action, compact
  toolbar action, or comfortable mobile control. It must use a registered
  `ControlSize` token (`compact`, `regular`, or `comfortable`), never an ad-hoc
  height, padding, or width class.
- Controls in the same visual band must share one effective `controlSize`.
  Navigation, context selectors, and actions in one toolbar or floating-panel
  chrome must not mix sizes merely because they come from different features.
- Feature components must not re-declare a local size token that overrides the
  ambient surface without a semantic reason. Role tokens such as
  `workbenchControlSize` describe defaults for that role, not permission to
  override a stronger parent surface contract.
- Shared primitives remain the source of truth for geometry, focus, selected
  state, hover/active feedback, and accessibility. Do not repair a mismatch in
  a feature component with local `h-*`, `min-h-*`, padding, shadow, opacity, or
  border classes when a primitive/token can express the rule.
- Add or update a focused primitive/component test when changing inheritance or
  an override rule. Tests should assert the effective rendered token (for
  example `data-control-size`), not only the prop passed by a caller.
- The design-system check must remain clean. If a new pattern cannot be
  expressed through the existing primitives and tokens, extend the shared
  primitive first, then migrate callers.

## Problem-First Fixing (Required)

- Do **not** add temporary compatibility placeholders to pass compilation (for example, fake
  arguments like `_after`, `_after_limit`, `TODO` defaults, or hardcoded branches) without
  first fixing the real contract mismatch.
- When behavior contracts disagree (for example API and resource responses, or pagination
  shapes), resolve the root cause in the actual caller/producer path first, then align both
  sides to one explicit shape.
- Changes must be traceable: state the root cause, the chosen direction, and why the
  compatibility shim (if any) is no longer needed.

## sqlx Migration Discipline (Mandatory)

The gateway uses sqlx migrations (`server/migrations/<NNNN>_<desc>.sql`), run
automatically on startup (`main.rs: sqlx::migrate!`). Treat them as database protocol
changes, not ordinary source files.

- **Sequential, linear, never reused prefixes.** The chain is `0001 -> 0002 -> 0003 …`.
  When two branches add migrations in parallel, rebase first and renumber so there are no
  two `0003_*.sql` files.
- **Never edit an already-applied migration's body.** sqlx checksums each applied
  migration; changing its content makes startup fail with a checksum mismatch. To change
  schema, add a **new** numbered migration (e.g. `ALTER … ADD COLUMN IF NOT EXISTS …`,
  `DROP … IF EXISTS …`).
- **Idempotent DDL.** Use `IF NOT EXISTS` / `IF EXISTS` so a partially-applied or
  re-run migration is safe. Note Postgres does **not** support `ADD CONSTRAINT IF NOT
  EXISTS` — put constraints inline in `CREATE TABLE`.
- **ids are `VARCHAR(36)`**, matching the baseline (not `UUID`); keep FKs consistent.
- **Verify from an empty DB** before release: `cd server && cargo build` embeds the
  migrations; start a clean Postgres and let the gateway run them on boot, or
  `sqlx migrate run` against a scratch database.
- After a gateway code or migration change, **rebuild and recreate** the service (do not
  only restart):

```bash
docker compose build --no-cache gateway
docker compose up -d --force-recreate --no-deps gateway
```

## ACP Connector Release Order (Mandatory)

The TypeScript `packages/cheers-acp-connector` npm package has been removed.
The supported connector is the Rust crate in `packages/cheers-acp-connector-rs`.

Required order when connector behavior materially changes:

1. Update `packages/cheers-acp-connector-rs/Cargo.toml` and `Cargo.lock` when the Rust connector version or dependencies change.
2. Run `cargo fmt --check`, `cargo test`, and `cargo check` for `packages/cheers-acp-connector-rs`.
3. Upgrade machines that run the connector locally by installing the Rust binary from the repo or the approved release artifact, then restart the corresponding connector daemon. Once the tag's `manifest` CI job succeeds (it signs `connector-manifest.json` with the `CONNECTOR_SIGNING_KEY` repo secret; the matching public key is `packages/cheers-acp-connector-rs/release-signing-pubkey.pem`, compiled into the binary), the release workflow's `sync-pin` job bumps the gateway's `CHEERS_CONNECTOR_RELEASE_VERSION` to the tag through the same forced-command deploy that ships auth config — no manual step. Hosts that opted into `[update] auto = true` pick the release up from that pin. The order matters: the pin is the update signal, so it moves only after the signed manifest exists. (Before this was automated, a forgotten manual bump shipped install configs the pinned binary could not parse — installs crash-looped; #538. The gateway now also refuses connector downloads and install.sh below the config-schema floor, `MIN_CONNECTOR_VERSION` in `server/src/api/pairing.rs`; bump it in the same change that adds a config field older binaries reject.)

Do not reintroduce the old npm connector package or the retired `@haowei0520/acp-connector` release workflow.

## Stack & Tests

The [Rust Gateway](server/) serves the [React Web client](frontend/) and native apps. The [Rust Connector](packages/cheers-acp-connector-rs/) connects external ACP Agents. The Gateway serves [HTTP MCP](docs/arch/MCP_HTTP_OAUTH_TOOL_SCOPE.md) for tool access. See the [architecture overview](docs/arch/ARCHITECTURE_OVERVIEW.md).

```bash
# Gateway unit/build checks
cd server && cargo build && cargo test

# Full stack (gateway + frontend + postgres + redis + rustfs)
cp docker-compose.yml.template docker-compose.yml
docker compose up -d --wait     # gateway runs sqlx migrations on startup
docker compose ps
docker compose port gateway 8000   # never assume a port; read the real mapping
docker compose down
```

> The old `pytest -m integration` suite was removed with the Python backend. Integration
> tests are being re-established on the gateway; when added they must read the target URL
> from `INTEGRATION_BASE_URL` (never hard-code a port) so multiple stacks can run in
> parallel via a unique `COMPOSE_PROJECT_NAME` + distinct host ports.

## Parallel Worktree Runtime Services

For local development with multiple Git worktrees, share service processes and container
images, but isolate mutable application data and host processes per worktree. The
opt-in `docker-compose.dev-infra.yml` starts shared PostgreSQL, Redis, and RustFS
services on loopback ports `15432`, `16379`, and `19000` (RustFS console `19001`).
Start them once with `make dev-infra-up`; stop containers while retaining their named
volumes with `make dev-infra-down`.

- Give every worktree its own PostgreSQL database (for example `db_main`, `db_auth`),
  and point `DATABASE_URL` at that database. sqlx migrations run on gateway startup,
  so they must only affect that worktree's database.
- Give each worktree a unique S3 bucket (`S3_BUCKET` or `STORAGE_S3_BUCKET`) on the
  shared RustFS instance. The gateway creates its configured bucket during startup.
- A worktree's local Rust gateway and Vite frontend are separate processes. The repo
  `.envrc` sets distinct deterministic `GATEWAY_PORT` and `VITE_PORT` values, and
  points Vite at that worktree's gateway. `make dev-worktree-gateway` and
  `make dev-worktree-frontend` launch them with those settings.
- Redis may use the shared `redis://127.0.0.1:16379/0` endpoint. Current gateway startup
  uses in-process realtime fan-out; its Redis fan-out/registry implementations are not
  wired into the single-instance runtime. If Redis-backed multi-instance behavior is
  enabled later, every worktree/instance must use disjoint key and pub/sub channel
  prefixes; a shared Redis database number alone does not isolate keys.
- Do not run multiple copies of the full `docker-compose.yml.template` stack for this
  workflow. That template owns its own database, Redis, and object-store processes.
  The canonical reproducible cluster setup remains Helm/kind as described in
  `CLAUDE.md`.

Example:

```bash
# Install direnv once (`brew install direnv`) and add
# `eval "$(direnv hook zsh)"` to ~/.zshrc, then open a new shell.
direnv allow               # once in each worktree
make dev-infra-up
make dev-worktree-db        # create db_<worktree> once in shared PostgreSQL
make dev-worktree-gateway  # Infisical supplies JWT and other secrets
make dev-worktree-frontend # opens the generated Vite port
```

direnv loads the current worktree's settings on directory entry and unloads them on
exit. Run `direnv allow` once in each newly created worktree. Ports are derived from
the checkout directory name; if a generated port collides with another process, set
`GATEWAY_PORT` or `VITE_PORT` in that worktree's ignored `.env` file and re-allow it.

The frontend package in `frontend/` uses **pnpm** as its preferred package manager.
Use `pnpm install` and `pnpm <script>` there; keep its `pnpm-lock.yaml` authoritative.
CI, Docker builds, Tauri's frontend hooks, Make targets, and frontend setup docs should
use pnpm. Other independent Node packages may retain their existing package manager and
lockfile until they are explicitly migrated.

## Rust Build Cache and Worktree Maintenance

This macOS development setup uses separate Cargo `target/` directories per worktree,
one global `sccache` cache, and Worktrunk's APFS copy-on-write (CoW) copy to warm up
new worktrees. Never point parallel worktrees at one shared `CARGO_TARGET_DIR`:
Cargo serializes access to a target directory and concurrent agents can wait on its
locks or interfere with artifacts.

- `.cargo/config.toml` keeps incremental compilation off and uses line-table debug
  information for dev and test profiles. This is a local repo setting to reduce target
  growth; remove it only after measuring a need for full LLDB variable/type information.
- Keep `target/` ignored and local to each worktree. `.worktreeinclude` selects it for
  `wt step copy-ignored --require-include`, and `.config/wt.toml` runs that step in the
  `pre-start` hook. APFS shares unchanged file blocks; changed files consume separate
  blocks. Copy from a quiet, already-built primary worktree when possible.
- Configure `RUSTC_WRAPPER=sccache`, `CARGO_INCREMENTAL=0`,
  `SCCACHE_DIR=$HOME/Library/Caches/sccache`, and `SCCACHE_CACHE_SIZE=100G` in the
  developer's shell environment. Do not commit machine-specific absolute paths or
  credentials. Verify with `sccache --show-stats` and `du -sh "$SCCACHE_DIR"`.
- Prefer focused commands such as `cargo check -p server` or `cargo test -p server`;
  run workspace-wide commands when integration coverage is needed. Each Rust package
  with its own manifest may own a separate target directory.
- Before cleaning, confirm no `cargo`/`rustc` build is using the target. Preview broad
  cleanup with `cargo clean-all --dry-run --keep-days 21 --keep-size 2GiB <directory>`.
  Only clean inactive targets after reviewing the preview; use `cargo clean --release`
  or `cargo clean --doc` for narrower cleanup. Keep the primary worktree's target warm
  for CoW copies. Do not sum `du` sizes of CoW clones as physical usage; use `df -h /`.
- Review merged worktrees with `wt step prune --dry-run` before pruning. Worktrunk
  skips worktrees with uncommitted changes, but always review the candidates first.

## Related Documentation

- [Documentation Home](docs/help/README.md)
- [User Manual](docs/help/使用说明书.md)
- [Roadmap](docs/ROADMAP.md)
