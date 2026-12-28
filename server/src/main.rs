//! Cheers backend entrypoint.
//!
//! Builds runtime dependencies (config, database pool, in-process gateway
//! registries), initializes tracing, applies migrations, and starts the Axum
//! server that exposes REST and WebSocket routes.

use std::sync::Arc;

use tracing::{error, info};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use server::domain::runtime_settings::{self, RuntimeSettingsStore, RuntimeValues};
use server::gateway::realtime::manager::ConnectionManager;
use server::gateway::stream::StreamRegistry;
use server::{api, gateway, infra, router, AppState, Config};

/// Migration 0090 originally moved existing voice-channel rows and then altered
/// `channels` in one transaction. The foreign-key insert leaves pending trigger
/// events on PostgreSQL, which prevents the later ALTER TABLE when voice rows
/// actually exist. Keep the published migration checksum stable by committing
/// that data move immediately before 0090; the migration then completes its
/// schema constraint change with no rows left to move.
async fn prepare_channel_feature_migration(db: &sqlx::PgPool) -> anyhow::Result<()> {
    let migrations_table_exists: bool =
        sqlx::query_scalar!(r#"SELECT to_regclass('_sqlx_migrations') IS NOT NULL AS "value!""#,)
            .fetch_one(db)
            .await?;
    if !migrations_table_exists {
        return Ok(());
    }

    let migration_pending: bool = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 AS present FROM _sqlx_migrations WHERE version = 89)AND NOT EXISTS (SELECT 1 AS present FROM _sqlx_migrations WHERE version = 90) AS "value!" "#,
    )
    .fetch_one(db)
    .await?;
    if !migration_pending {
        return Ok(());
    }

    let has_voice_channels: bool = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 AS present FROM channels WHERE kind = 'voice') AS "value!" "#,
    )
    .fetch_one(db)
    .await?;
    if !has_voice_channels {
        return Ok(());
    }

    let mut tx = db.begin().await?;
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query!(
            "CREATE TABLE IF NOT EXISTS channel_features (\
             channel_id VARCHAR(36) NOT NULL REFERENCES channels(channel_id) ON DELETE CASCADE,\
             feature VARCHAR(64) NOT NULL,\
             config JSONB NOT NULL DEFAULT '{}'::jsonb,\
             enabled BOOLEAN NOT NULL DEFAULT TRUE,\
             created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),\
             updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),\
             PRIMARY KEY (channel_id, feature)\
         )",
        ),
    )
    .await?;
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query!(
            "CREATE INDEX IF NOT EXISTS ix_channel_features_enabled \
         ON channel_features(feature, channel_id) WHERE enabled = TRUE",
        ),
    )
    .await?;
    sqlx::query!(
        "INSERT INTO channel_features (channel_id, feature, config, enabled) \
         SELECT channel_id, 'voice', voice_config, TRUE FROM channels WHERE kind = 'voice' \
         ON CONFLICT (channel_id, feature) DO UPDATE \
         SET enabled = TRUE, \
             config = CASE WHEN channel_features.config = '{}'::jsonb \
                           THEN EXCLUDED.config ELSE channel_features.config END, \
             updated_at = NOW()",
    )
    .execute(&mut *tx)
    .await?;
    let migrated = sqlx::query!("UPDATE channels SET kind = 'text' WHERE kind = 'voice'",)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;

    info!(
        migrated,
        "prepared existing voice channels for migration 0090"
    );
    Ok(())
}

/// Start the HTTP/WebSocket gateway service.
///
/// Runtime flow:
/// 1. Initialize tracing/logging.
/// 2. Load configuration from environment.
/// 3. Build database pool and run migrations.
/// 4. Initialize in-process gateway components (fan-out + bot registry).
/// 5. Compose shared application state.
/// 6. Build router and start Axum listener.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            // `cheers=info` covers the custom `cheers::*` targets (e.g. the
            // dev-mode email delivery that logs verification codes when Brevo
            // is unconfigured) — they sit outside the `server` module tree, so
            // without it the documented "grep the logs for the code" path is
            // silently filtered out.
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=debug,cheers=info,sqlx=warn,redis=warn".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Bootstrap in startup order: config -> db -> migrations -> gateway services.
    let config = Arc::new(Config::from_env());
    info!(port = config.port, "starting server");
    // Fail loud on a stale release pin (#539): install.sh already writes the
    // current config schema, and the download proxy refuses binaries that
    // cannot parse it. Better an operator reads this than machines crash-loop.
    if let Some(pin) = &config.connector_release_version {
        if api::pairing::connector_version_below_floor(pin) {
            error!(
                pin = %pin,
                floor = api::pairing::MIN_CONNECTOR_VERSION,
                "CHEERS_CONNECTOR_RELEASE_VERSION is below the connector config-schema floor; \
                 connector downloads and install.sh will be refused until it is bumped"
            );
        }
    }

    let db = infra::db::create_pool(&config.database_url).await?;
    info!("database pool ready");

    prepare_channel_feature_migration(&db).await?;
    infra::db::migrate(&db).await?;
    info!("migrations applied");

    // Bootstrap a default admin on an empty database (there is no seed
    // migration), so the gateway is reachable for the login/demo flow.
    server::domain::seed::ensure_admin_user(&db).await?;

    // S3 / RustFS client for gateway-proxied file storage. Bucket bootstrap is
    // best-effort: a missing object store must not block the core chat loop.
    let s3 = infra::s3::build_client(&config);
    if let Err(e) = infra::s3::ensure_bucket(&s3, &config.s3_bucket).await {
        tracing::warn!(error = %e, bucket = %config.s3_bucket, "S3 bucket bootstrap failed; file upload/download will be unavailable until storage is reachable");
    }
    // Let the resource layer (channel.files.read / inbox_open) read chat-file bytes.
    server::resource::files::init_s3(s3.clone(), config.s3_bucket.clone());
    server::resource::artifact_backfill::spawn(db.clone());
    server::resource::artifact_store::spawn(db.clone(), s3.clone(), config.s3_bucket.clone());
    server::resource::uploads::init(
        config.agent_upload_url_base(),
        config.agent_upload_max_mib as i64 * 1024 * 1024,
    );

    // Single-instance deployment (R1-A): in-process fan-out + bot registry.
    // Redis is NOT a startup dependency on the realtime path. The Redis impls
    // (redis_fanout.rs / redis_registry.rs) stay compiled for a future
    // multi-instance / HA switch but are intentionally not wired here.
    let fanout_inner = gateway::realtime::fanout::InProcessFanout::new();
    let conn_manager = ConnectionManager::new(fanout_inner.clone(), db.clone());
    let fanout = fanout_inner as Arc<dyn gateway::realtime::fanout::Fanout>;

    // One in-process locator serves both roles: bind_control/bind_data store the
    // bot sessions, dispatch_task/send_data read them. They MUST share a single
    // instance — the Redis path can split registry/locator because it coordinates
    // through Redis, but in-process the shared DashMap is the only coordination.
    let locator = gateway::registry::InProcessBotLocator::new();
    let bot_registry = locator.clone() as Arc<dyn gateway::registry::BotRegistry>;
    let bot_locator = locator as Arc<dyn gateway::registry::BotLocator>;

    let stream_registry = StreamRegistry::new();
    // Return prepaid Delta capability uses of streams that ended on any path
    // (cancel, reclaim, finalize, disconnect) without spending them.
    if let Some(mut refunds) = stream_registry.take_refund_receiver() {
        let db = db.clone();
        tokio::spawn(async move {
            while let Some(refund) = refunds.recv().await {
                server::domain::acp_capability::refund_delta_uses(
                    &db,
                    &refund.delegation_id,
                    refund.unused,
                )
                .await;
            }
        });
    }
    let workspace_rpc = Arc::new(gateway::workspace_rpc::WorkspaceRpc::new());

    // Web Push (PWA notifications): disabled unless a VAPID key is configured.
    let web_push = infra::web_push::WebPushSender::from_config(&config).map(Arc::new);
    if web_push.is_none() {
        tracing::info!(
            "VAPID_PRIVATE_KEY unset — Web Push disabled (in-app WS notifications only)"
        );
    }

    // OS push — direct APNs (store app) or relay (self-hosted); optional.
    let push = server::notify::PushTransport::from_env().map(Arc::new);
    if push.is_none() {
        tracing::info!("push not configured (APNS_* or PUSH_RELAY_URL) — OS push disabled");
    }

    let webauthn = match server::domain::webauthn::WebauthnService::from_config(&config) {
        Ok(Some(service)) => {
            tracing::info!(rp_id = %service.rp_id(), "WebAuthn / Passkeys enabled");
            Some(Arc::new(service))
        }
        Ok(None) => {
            tracing::info!("WebAuthn not configured (WEBAUTHN_RP_ID / WEBAUTHN_RP_ORIGIN unset)");
            None
        }
        Err(e) => {
            tracing::error!(error = %e, "invalid WebAuthn configuration; Passkeys disabled");
            None
        }
    };

    let runtime_settings = Arc::new(RuntimeSettingsStore::new(RuntimeValues::from_config(
        &config,
    )));
    runtime_settings.reload(&db).await?;
    runtime_settings::spawn_reloader(db.clone(), runtime_settings.clone());

    let state = AppState {
        submission_admissions: Arc::new(tokio::sync::Semaphore::new(
            (db.options().get_max_connections() as usize / 2).max(1),
        )),
        db,
        config: config.clone(),
        webauthn,
        s3,
        fanout,
        conn_manager,
        bot_locator,
        bot_registry,
        stream_registry,
        workspace_rpc,
        session_control_acks: Arc::new(gateway::workspace_rpc::WorkspaceRpc::new()),
        web_push,
        push,
        mcp_delivery: Arc::default(),
        runtime_settings,
    };

    // Recover admitted dispatches from the existing run ledger. Socket
    // enqueue is not a receipt; only an execution grant ends delivery retries.
    gateway::dispatch_intents::spawn(
        state.db.clone(),
        state.stream_registry.clone(),
        state.fanout.clone(),
        state.bot_locator.clone(),
    );

    // Orphan-placeholder reclaimer (flow 8 gap): finalize placeholders that
    // never got a `done` (backend restart lost the in-memory registry, or a bot
    // vanished mid-task) so chat bubbles don't hang on "thinking" forever.
    gateway::reclaimer::spawn(
        state.db.clone(),
        state.stream_registry.clone(),
        state.fanout.clone(),
        config.orphan_reclaim_interval_secs,
        config.orphan_reclaim_threshold_secs,
    );

    // Approval-card TTL sweeper: finalize permission cards that were never
    // resolved and whose connector died before its own timeout could cancel
    // them, so they don't hang pending forever (no other server-side expiry).
    gateway::approval_sweeper::spawn(state.clone(), config.approval_sweep_interval_secs);

    // Reap spent/expired host pairing codes (audit follow-up L2):
    // the per-owner/per-bot caps count only live codes, so terminal rows would
    // otherwise accumulate without bound. Hourly, keeping rows 1 day for audit.
    gateway::pairing_reaper::spawn(state.db.clone(), 3600, 86_400);

    // Prune bot bridge connection history (bot_connection_events) — kept 30 days
    // for uptime inspection, then reaped hourly so a flapping connector can't
    // grow the table without bound.
    gateway::connection_event_reaper::spawn(state.db.clone(), 3600, 30 * 86_400);

    // Office→PDF preview conversion (Gotenberg). Only runs when GOTENBERG_URL is
    // configured; otherwise office files simply have no preview rendition.
    if let Some(gotenberg_url) = config.gotenberg_url.clone() {
        gateway::conversion_worker::spawn(
            state.db.clone(),
            state.s3.clone(),
            state.config.clone(),
            gotenberg_url,
            config.conversion_poll_interval_secs,
        );
        info!("gotenberg conversion worker started");
    } else {
        info!("GOTENBERG_URL unset; office→PDF preview conversion disabled");
    }

    // Audio→text transcription via the admin-configured STT endpoint. Always
    // spawned: whether it does anything is a runtime DB setting (admin UI),
    // re-read each poll cycle — enabling STT needs no restart.
    gateway::transcription_worker::spawn(
        state.db.clone(),
        state.s3.clone(),
        state.config.clone(),
        state.fanout.clone(),
        config.conversion_poll_interval_secs,
    );

    // Opt-in proactive task claiming. Policies default to `off`; PostgreSQL
    // persists rate limits and cursors so restarts never replay claimed ranges.
    // Feature-gated: TASK_CLAIMS_ENABLED=true to activate the scheduler. The
    // REST/resource endpoints stay mounted so clients can persist policy, but
    // without the scheduler no evaluations run behind the flag.
    if state.config.task_claims_enabled {
        gateway::task_claim_scheduler::spawn(state.clone());
    } else {
        tracing::info!("task-claim scheduler disabled (TASK_CLAIMS_ENABLED != true)");
    }

    // Claim-expiry sweeper: pending/executing claims with `expires_at <= NOW()`
    // transition to `failed` so a stale claim never blocks a channel forever.
    let sweep_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            match server::domain::task_claims::expire(&sweep_state.db).await {
                Ok(updates) => {
                    if !updates.is_empty() {
                        tracing::info!(expired = updates.len(), "task-claim expiry sweep");
                    }
                    for update in updates {
                        gateway::resource_effects::publish_claim_update(
                            sweep_state.fanout.as_ref(),
                            &update,
                        )
                        .await;
                    }
                }
                Err(e) => tracing::warn!(err = %e, "task-claim expiry sweep failed"),
            }
        }
    });

    // Idempotency-key retention sweep: keys answer retries for 24 hours, and an
    // expired key is reclaimed on use anyway, so an hourly delete only bounds storage.
    let idempotency_db = state.db.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            match server::resource::idempotency::sweep_expired(&idempotency_db).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(removed = n, "idempotency-key retention sweep"),
                Err(e) => tracing::warn!(err = %e, "idempotency-key retention sweep failed"),
            }
        }
    });

    // Scheduled bot self-status refresh (audit item 6). The connector was
    // historically meant to run this loop but ships no implementation, so the
    // gateway owns it. Best-effort; never panics (per-tick/per-bot errors logged).
    let uploads_db = state.db.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            match server::resource::uploads::sweep_expired(&uploads_db).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(removed = n, "agent upload retention sweep"),
                Err(e) => tracing::warn!(err = %e, "agent upload retention sweep failed"),
            }
        }
    });
    tokio::spawn(server::domain::bot_status_scheduler::run(state.clone()));

    // Verified inbound webhooks are stored by the ingress handler and turned
    // into channel messages here, off the provider's request path.
    gateway::integration_event_worker::spawn(state.clone());
    gateway::submission_worker::spawn(state.clone());

    // User-owned scheduled messages use durable PostgreSQL state and leases, so
    // multiple gateway replicas can poll without posting the same run twice.
    gateway::scheduled_message_scheduler::spawn(state.clone());

    let app = router::build(state);

    // Local worktree/demo processes can bind loopback without exposing their
    // development credentials on LAN interfaces. Containers retain the default.
    let bind_address: std::net::IpAddr = std::env::var("BIND_ADDRESS")
        .unwrap_or_else(|_| "0.0.0.0".into())
        .parse()?;
    let addr = std::net::SocketAddr::new(bind_address, config.port);
    // Docker sends SIGTERM to the gateway as PID 1. Install the handlers
    // before advertising readiness, then let Axum drain active HTTP requests.
    let shutdown = shutdown_signal()?;
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!(addr = %addr, "listening");
    serve(listener, app, shutdown).await?;
    info!("gateway HTTP shutdown complete");
    Ok(())
}

fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        Ok(async move {
            let signal = tokio::select! {
                _ = terminate.recv() => "SIGTERM",
                _ = interrupt.recv() => "SIGINT",
            };
            info!(signal, "draining gateway HTTP requests");
        })
    }
    #[cfg(not(unix))]
    {
        Ok(async {
            if let Err(err) = tokio::signal::ctrl_c().await {
                error!(%err, "failed to listen for Ctrl-C");
            }
            info!("draining gateway HTTP requests");
        })
    }
}

async fn serve(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    // ConnectInfo gives handlers the peer socket address — the rate limiter keys
    // on it unless TRUST_PROXY_HEADERS explicitly opts into proxy headers.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    // Realtime WS frames (stream deltas, bridge frames) are small; Nagle plus
    // delayed ACK would hold each one for tens of milliseconds.
    .tcp_nodelay(true)
    .with_graceful_shutdown(shutdown)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Notify;

    #[tokio::test]
    async fn shutdown_drains_an_in_flight_request() {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let started = Arc::new(Notify::new());
            let release = Arc::new(Notify::new());
            let app = axum::Router::new().route(
                "/",
                axum::routing::get({
                    let started = started.clone();
                    let release = release.clone();
                    move || async move {
                        started.notify_one();
                        release.notified().await;
                        "finished"
                    }
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let shutdown = Arc::new(Notify::new());
            let server = tokio::spawn(serve(listener, app, shutdown.clone().notified_owned()));
            let request = tokio::spawn(reqwest::get(format!("http://{addr}/")));
            started.notified().await;
            shutdown.notify_one();
            // Wait for the listener to close while the handler is still blocked.
            while tokio::net::TcpStream::connect(addr).await.is_ok() {
                tokio::task::yield_now().await;
            }
            assert!(!server.is_finished());
            release.notify_one();
            let response = request.await.unwrap().unwrap();
            assert_eq!(response.text().await.unwrap(), "finished");
            server.await.unwrap().unwrap();
        })
        .await
        .expect("gateway did not drain");
    }
}
