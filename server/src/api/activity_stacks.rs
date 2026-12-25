//! HTTP API endpoints for channel Activity Stacks (types, stacks, items, links).

use axum::{
    extract::{Path, State},
    Extension, Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    api::middleware::Claims,
    app_state::AppState,
    domain::activity_stacks::{
        self, AttachItemInput, CreateCanvasInput, CreateStackInput, CreateStackTypeInput, LinkItemsInput,
        UpdateStackInput,
    },
    errors::AppError,
    gateway::realtime::frame::WireFrame,
};

async fn ensure_member(
    state: &AppState,
    channel: &str,
    user: &str,
    write: bool,
) -> Result<(), AppError> {
    let role: Option<String> = sqlx::query_scalar!(
        "SELECT role FROM channel_memberships WHERE channel_id=$1 AND member_id=$2 AND member_type='user'",
        channel,
        user
    )
    .fetch_optional(&state.db)
    .await?;
    let role = role.ok_or_else(|| AppError::Forbidden("not a channel member".into()))?;
    if write && !crate::resource::role_can_write(&role) {
        return Err(AppError::Forbidden("channel role is read-only".into()));
    }
    Ok(())
}

async fn notify_stacks_changed(state: &AppState, channel_id: Uuid) {
    state
        .fanout
        .broadcast_channel(
            channel_id,
            WireFrame::channel(
                channel_id,
                "activity_stacks_updated",
                json!({
                    "channel_id": channel_id.to_string(),
                }),
            ),
        )
        .await;
}

pub async fn list_types(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, false).await?;
    let types = activity_stacks::list_types(&state.db, &channel).await?;
    Ok(Json(json!({ "types": types })))
}

pub async fn create_type(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Json(body): Json<CreateStackTypeInput>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    let created = activity_stacks::create_type(&state.db, &channel, &claims.sub, body).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "type": created })))
}

pub async fn delete_type(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, key)): Path<(Uuid, String)>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    activity_stacks::delete_type(&state.db, &channel, &key).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_stacks(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, false).await?;
    let snapshot = activity_stacks::list_snapshot(&state.db, &channel).await?;
    Ok(Json(json!(snapshot)))
}

pub async fn create_canvas(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Json(body): Json<CreateCanvasInput>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    let canvas = activity_stacks::create_canvas(&state.db, &channel, &claims.sub, body).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "canvas": canvas })))
}

pub async fn create_stack(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Json(body): Json<CreateStackInput>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    let stack =
        activity_stacks::create_stack(&state.db, &channel, &claims.sub, "human", body).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "stack": stack })))
}

pub async fn get_stack(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, stack_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, false).await?;
    let (stack, items, links) =
        activity_stacks::get_stack_detail(&state.db, &channel, &stack_id.to_string()).await?;
    Ok(Json(
        json!({ "stack": stack, "items": items, "links": links }),
    ))
}

pub async fn update_stack(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, stack_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateStackInput>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    let stack = activity_stacks::update_stack(
        &state.db,
        &channel,
        &stack_id.to_string(),
        &claims.sub,
        "human",
        body,
    )
    .await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "stack": stack })))
}

pub async fn delete_stack(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, stack_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    activity_stacks::delete_stack(&state.db, &channel, &stack_id.to_string()).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn attach_item(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, stack_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<AttachItemInput>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    let item = activity_stacks::attach_item(
        &state.db,
        &channel,
        &stack_id.to_string(),
        &claims.sub,
        "human",
        body,
    )
    .await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "item": item })))
}

pub async fn detach_item(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, stack_id, item_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    activity_stacks::detach_item(
        &state.db,
        &channel,
        &stack_id.to_string(),
        &item_id.to_string(),
    )
    .await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn link_items(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Json(body): Json<LinkItemsInput>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    let link = activity_stacks::link_items(&state.db, &channel, &claims.sub, "human", body).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "link": link })))
}

pub async fn unlink_items(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, link_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, AppError> {
    let channel = channel_id.to_string();
    ensure_member(&state, &channel, &claims.sub, true).await?;
    activity_stacks::unlink_items(&state.db, &channel, &link_id.to_string()).await?;
    notify_stacks_changed(&state, channel_id).await;
    Ok(Json(json!({ "ok": true })))
}
