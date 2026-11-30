//! Resource / MCP handlers for channel Activity Stacks.

use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::activity_stacks::{
    self, AttachItemInput, CreateStackInput, LinkItemsInput, UpdateStackInput,
};
use crate::errors::AppError;

use super::{
    authorize_channel_read, authorize_channel_write, resource_error, Principal, ResourceResult,
};

fn map_app_error(err: AppError) -> (String, String) {
    match err {
        AppError::BadRequest(msg) => ("BAD_REQUEST".to_string(), msg),
        AppError::Forbidden(msg) => ("FORBIDDEN".to_string(), msg),
        AppError::NotFound => ("NOT_FOUND".to_string(), "not found".to_string()),
        AppError::Conflict(msg) => ("CONFLICT".to_string(), msg),
        other => ("INTERNAL".to_string(), other.to_string()),
    }
}

fn actor_identity(principal: &Principal) -> (String, &'static str) {
    (principal.principal_id.to_string(), principal.sender_type())
}

fn parse_meta_value(v: Option<&Value>) -> Result<Option<Value>, (String, String)> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(obj @ Value::Object(_)) => Ok(Some(obj.clone())),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            let parsed: Value = serde_json::from_str(trimmed)
                .map_err(|e| resource_error("BAD_REQUEST", format!("invalid meta JSON: {e}")))?;
            if !parsed.is_object() {
                return Err(resource_error("BAD_REQUEST", "meta JSON must be an object"));
            }
            Ok(Some(parsed))
        }
        Some(_) => Err(resource_error(
            "BAD_REQUEST",
            "meta must be a JSON object or JSON string",
        )),
    }
}

pub async fn handle_list(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_read(db, principal, channel_id).await?;
    let snapshot = activity_stacks::list_snapshot(db, &channel_id.to_string())
        .await
        .map_err(map_app_error)?;
    Ok(json!(snapshot))
}

pub async fn handle_get(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_read(db, principal, channel_id).await?;
    let stack_id = params
        .get("stack_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing stack_id"))?;
    let (stack, items, links) =
        activity_stacks::get_stack_detail(db, &channel_id.to_string(), stack_id)
            .await
            .map_err(map_app_error)?;
    Ok(json!({ "stack": stack, "items": items, "links": links }))
}

pub async fn handle_create(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_write(db, principal, channel_id).await?;
    let type_key = params
        .get("type_key")
        .and_then(|v| v.as_str())
        .unwrap_or("development")
        .to_string();
    let title = params
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing title"))?
        .to_string();
    let status = params
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("active")
        .to_string();
    let meta = parse_meta_value(params.get("meta").or_else(|| params.get("meta_json")))?;
    let (actor_id, actor_type) = actor_identity(principal);
    let stack = activity_stacks::create_stack(
        db,
        &channel_id.to_string(),
        &actor_id,
        actor_type,
        CreateStackInput {
            type_key,
            title,
            status,
            meta,
        },
    )
    .await
    .map_err(map_app_error)?;
    Ok(json!({ "stack": stack }))
}

pub async fn handle_update_meta(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_write(db, principal, channel_id).await?;
    let stack_id = params
        .get("stack_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing stack_id"))?;
    let meta_patch =
        parse_meta_value(params.get("meta_patch").or_else(|| params.get("meta_json")))?;
    let title = params
        .get("title")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let status = params
        .get("status")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let type_key = params
        .get("type_key")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let expected_revision = params.get("expected_revision").and_then(|v| v.as_i64());
    let (actor_id, actor_type) = actor_identity(principal);

    let stack = activity_stacks::update_stack(
        db,
        &channel_id.to_string(),
        stack_id,
        &actor_id,
        actor_type,
        UpdateStackInput {
            title,
            status,
            type_key,
            meta_patch,
            meta: None,
            expected_revision,
        },
    )
    .await
    .map_err(map_app_error)?;
    Ok(json!({ "stack": stack }))
}

pub async fn handle_attach_node(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_write(db, principal, channel_id).await?;
    let stack_id = params
        .get("stack_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing stack_id"))?;
    let node_kind = params
        .get("node_kind")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing node_kind"))?
        .to_string();
    let target_id = params
        .get("target_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing target_id"))?
        .to_string();
    let title_override = params
        .get("title_override")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let meta = parse_meta_value(params.get("meta").or_else(|| params.get("meta_json")))?;
    let (actor_id, actor_type) = actor_identity(principal);

    let item = activity_stacks::attach_item(
        db,
        &channel_id.to_string(),
        stack_id,
        &actor_id,
        actor_type,
        AttachItemInput {
            node_kind,
            target_id,
            title_override,
            meta,
            attribution_source: if actor_type == "bot" {
                "ai_tool".to_string()
            } else {
                "manual".to_string()
            },
        },
    )
    .await
    .map_err(map_app_error)?;
    Ok(json!({ "item": item }))
}

pub async fn handle_link_nodes(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_write(db, principal, channel_id).await?;
    let source_item_id = params
        .get("source_item_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing source_item_id"))?
        .to_string();
    let target_item_id = params
        .get("target_item_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing target_item_id"))?
        .to_string();
    let relation = params
        .get("relation")
        .and_then(|v| v.as_str())
        .unwrap_or("references")
        .to_string();
    let (actor_id, actor_type) = actor_identity(principal);

    let link = activity_stacks::link_items(
        db,
        &channel_id.to_string(),
        &actor_id,
        actor_type,
        LinkItemsInput {
            source_item_id,
            target_item_id,
            relation,
            meta: None,
        },
    )
    .await
    .map_err(map_app_error)?;
    Ok(json!({ "link": link }))
}
