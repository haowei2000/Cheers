//! Durable notification scheduling for committed v2 messages.
//! Provider delivery is best effort; a crash after delivery can repeat a nudge.
use super::jobs;
use crate::{app_state::AppState, domain::message_submissions, errors::AppError};
use serde_json::json;
use uuid::Uuid;

const JOB: &str = "v2_message_notifications";

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let worker = format!("submissions:{}", Uuid::new_v4());
        let mut cleanup_at = tokio::time::Instant::now();
        loop {
            if cleanup_at <= tokio::time::Instant::now() {
                if let Err(error) = message_submissions::cleanup(&state.db).await {
                    tracing::warn!(%error, "submission retention cleanup failed");
                }
                cleanup_at = tokio::time::Instant::now() + std::time::Duration::from_secs(3600);
            }
            match drain_once(&state, &worker).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "submission notification drain failed"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
}

pub(crate) async fn drain_once(state: &AppState, worker: &str) -> Result<bool, AppError> {
    // One claim at a time: later jobs must not expire while earlier ones run.
    if let Some(job) = jobs::claim_next(&state.db, &[JOB], worker, 120, 1)
        .await?
        .pop()
    {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(90),
            deliver(state, &job.payload),
        )
        .await;
        match result {
            Ok(Ok(())) => {
                jobs::complete(&state.db, &job.id, worker, job.attempts).await?;
            }
            _ => {
                jobs::fail(
                    &state.db,
                    &job.id,
                    worker,
                    job.attempts,
                    "notification attempt failed",
                )
                .await?;
            }
        }
        return Ok(true);
    }
    Ok(false)
}

async fn deliver(state: &AppState, payload: &serde_json::Value) -> Result<(), AppError> {
    let message = payload["message_id"]
        .as_str()
        .ok_or_else(|| AppError::Internal("invalid notification job".into()))?;
    let row = sqlx::query!(
        "SELECT m.channel_id,m.sender_id FROM messages m WHERE m.msg_id=$1 AND NOT m.is_deleted",
        message
    )
    .fetch_optional(&state.db)
    .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let channel: Uuid = row
        .channel_id
        .parse()
        .map_err(|_| AppError::Internal("invalid channel ID".into()))?;
    let account: Uuid = row
        .sender_id
        .parse()
        .map_err(|_| AppError::Internal("invalid sender ID".into()))?;
    let targets: Vec<String> = sqlx::query_scalar!("SELECT member_id FROM message_mentions WHERE msg_id=$1 AND member_type='user' AND member_id<>$2", message, account.to_string()).fetch_all(&state.db).await?;
    // Recheck access: a queued notification must not disclose channel content
    // to somebody removed after the message committed. Payload contains IDs only.
    let mut allowed = Vec::new();
    for target in targets {
        let user: Uuid = target
            .parse()
            .map_err(|_| AppError::Internal("invalid mention ID".into()))?;
        if crate::resource::authorize_channel_read(
            &state.db,
            &crate::resource::Principal::user(user),
            channel,
        )
        .await
        .is_ok()
        {
            allowed.push(user);
        }
    }
    crate::notify::deliver_message_fanout(state, channel, account, allowed.clone()).await;
    let nudge = json!({"kind":"mention","channel_id":channel,"msg_id":message});
    for user in allowed {
        let id = user.to_string();
        crate::api::notifications::broadcast_user_notification(state, &id, nudge.clone()).await;
        if let Some(sender) = &state.web_push {
            crate::infra::web_push::push_to_user(&state.db, sender, &id, nudge.clone()).await;
        }
    }
    Ok(())
}
