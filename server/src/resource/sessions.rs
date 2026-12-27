//! Channel-wide projection in the same routing order as REST and dispatch.
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::{authorize_channel_read, Principal, ResourceResult};

/// `resource_req { resource: "channel.sessions.read", params: { channel_id } }`
pub async fn handle_read(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_read(db, principal, channel_id).await?;

    let sessions =
        crate::domain::bot_execution::routing::channel_sessions(db, &channel_id.to_string(), None)
            .await
            .map_err(super::db_err("sessions.read"))?;
    Ok(json!({ "channel_id": channel_id, "sessions": sessions }))
}
