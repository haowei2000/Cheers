# ── build ────────────────────────────────────────────────────────────────────
# Build context is the REPO ROOT (docker build -f server/Dockerfile .) because
# Cargo.toml has a path dependency on the shared bridge-protocol crate under
# packages/ — a server/-only context can't see it.
FROM rust:1-bookworm AS builder
WORKDIR /app/server
ENV SQLX_OFFLINE=true

# ── 1) Dependency cache layer ────────────────────────────────────────────────
# Copy ONLY the manifests (server's + the path-dep crate's) and stub out both
# crates' sources, then build. This compiles the whole ~500-crate dependency
# tree into a layer cached and invalidated ONLY when Cargo.toml/Cargo.lock change
# — NOT on every source edit. Without it, any code change rebuilt every dependency
# from scratch (~50 min); with it, a redeploy recompiles only the two workspace
# crates below (~1–2 min).
COPY server/Cargo.toml server/Cargo.lock ./
COPY packages/cheers-acp-connector-rs/bridge-protocol/Cargo.toml \
     /app/packages/cheers-acp-connector-rs/bridge-protocol/Cargo.toml
COPY packages/cheers-mcp-server/Cargo.toml \
     /app/packages/cheers-mcp-server/Cargo.toml
COPY packages/cheers-interactive-core/Cargo.toml \
     /app/packages/cheers-interactive-core/Cargo.toml
COPY packages/cheers-acp-registry/Cargo.toml \
     /app/packages/cheers-acp-registry/Cargo.toml
COPY packages/cheers-contracts/Cargo.toml \
     /app/packages/cheers-contracts/Cargo.toml
RUN mkdir -p src /app/packages/cheers-acp-connector-rs/bridge-protocol/src \
       /app/packages/cheers-mcp-server/src \
       /app/packages/cheers-interactive-core/src \
       /app/packages/cheers-acp-registry/src \
       /app/packages/cheers-contracts/src /app/packages/cheers-contracts/tools \
    && echo 'fn main() {}' > src/main.rs \
    && : > src/lib.rs \
    && : > /app/packages/cheers-acp-connector-rs/bridge-protocol/src/lib.rs \
    && : > /app/packages/cheers-contracts/src/lib.rs \
    && echo 'fn main() {}' > /app/packages/cheers-contracts/tools/generate_rust.rs \
    && echo 'fn main() {}' > /app/packages/cheers-mcp-server/src/main.rs \
    && : > /app/packages/cheers-mcp-server/src/lib.rs \
    && echo 'fn main() {}' > /app/packages/cheers-interactive-core/src/main.rs \
    && : > /app/packages/cheers-interactive-core/src/lib.rs \
    && : > /app/packages/cheers-acp-registry/src/lib.rs \
    && cargo build --release \
    && rm -rf src /app/packages/cheers-acp-connector-rs/bridge-protocol/src \
       /app/packages/cheers-mcp-server/src \
       /app/packages/cheers-interactive-core/src \
       /app/packages/cheers-acp-registry/src

# ── 2) Real build ────────────────────────────────────────────────────────────
COPY packages/cheers-contracts/src /app/packages/cheers-contracts/src
COPY packages/cheers-contracts/generated/rust /app/packages/cheers-contracts/generated/rust
COPY packages/cheers-contracts/tools/generate_rust.rs /app/packages/cheers-contracts/tools/generate_rust.rs
# Copy the actual sources; only `server` + `cheers-bridge-protocol` recompile
# (their dependencies are already built and cached in the layer above).
# sqlx uses offline query data (no DB at build); migrations are embedded via the
# migrate! macro at compile time, so migrations/ must be present here.
COPY packages/cheers-acp-connector-rs/bridge-protocol \
     /app/packages/cheers-acp-connector-rs/bridge-protocol
COPY packages/cheers-mcp-server /app/packages/cheers-mcp-server
COPY packages/cheers-interactive-core /app/packages/cheers-interactive-core
COPY packages/cheers-acp-registry /app/packages/cheers-acp-registry
COPY shared/ /app/shared/
COPY design-system/a2ui-catalog.json /app/design-system/a2ui-catalog.json
COPY design-system/a2ui-catalog-v2.json /app/design-system/a2ui-catalog-v2.json
COPY frontend/src/features/chat/workbench/lens/a2ui/example.a2ui.json /app/frontend/src/features/chat/workbench/lens/a2ui/example.a2ui.json
COPY server/src ./src
COPY server/build.rs ./build.rs
COPY server/migrations ./migrations
COPY server/.sqlx ./.sqlx
COPY server/queries ./queries
# assets/ holds files embedded via include_str! (e.g. the mode-2 install.sh).
COPY server/assets ./assets
# CRITICAL: `docker COPY` preserves the source files' original mtimes, which are
# OLDER than the stub artifacts built in the cache layer above. Without bumping
# them, cargo sees "source older than artifact" and SKIPS the rebuild — shipping
# the empty stub binary (exits 0 immediately → CrashLoopBackOff). Touch the real
# sources so their mtime beats the stubs and both crates actually recompile.
# assets too: include_str! deps are tracked via dep-info mtimes — an assets-only
# change would otherwise be skipped by the same stale-artifact check. The find
# starts at the RELATIVE path `assets`, so entries print as `assets/...` —
# the pattern must be 'assets/*' (a '*/assets/*' pattern would never match).
RUN find src assets /app/packages \( -name '*.rs' -o -path 'assets/*' \) -exec touch {} + \
    && cargo build --release

# ── runtime ──────────────────────────────────────────────────────────────────
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/server/target/release/server /usr/local/bin/gateway
COPY --from=builder /app/server/target/release/artifact-backfill /usr/local/bin/artifact-backfill
EXPOSE 8000
# 启动即跑 sqlx 迁移（main.rs: sqlx::migrate!），无需独立 migrate 步骤。
# The binary is installed as `gateway` (renamed on COPY above), so run that.
CMD ["gateway"]
