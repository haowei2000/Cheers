pub mod approval_sweeper;
pub mod bridge_frames;
pub mod connection_event_reaper;
pub mod conversion_worker;
pub mod dispatch_intents;
pub mod dispatcher;
pub mod integration_event_worker;
pub mod jobs;
pub mod mcp_delivery;
pub mod pairing_reaper;
pub mod presence;
pub mod realtime;
pub mod reclaimer;
// Parked for a future multi-instance / HA deployment (roadmap R1-B / M4).
// Not wired in `main.rs` — single-instance uses InProcessBotLocator (R1-A).
#[allow(dead_code)]
pub mod redis_registry;
pub mod registry;
pub mod resource_effects;
pub mod scheduled_message_scheduler;
pub mod stream;
pub mod task_acceptance;
pub mod task_claim_scheduler;
pub mod task_results;
pub mod transcription_worker;
pub mod workspace_rpc;
pub mod ws;

/// Log the real cause of an internal failure, return the opaque "db error"
/// string these gateway helpers surface. Same client-visible string as before.
pub(crate) fn log_db_err<E: std::fmt::Display>(
    ctx: &'static str,
) -> impl FnOnce(E) -> &'static str {
    move |e| {
        tracing::error!(error = %e, ctx = ctx, "gateway db error");
        "db error"
    }
}

pub mod submission_worker;
