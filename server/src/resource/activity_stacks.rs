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
    let canvas_id = params
        .get("canvas_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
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
            canvas_id,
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

fn parse_graph_payload(params: &Value) -> Result<Value, (String, String)> {
    let raw = params
        .get("graph_json")
        .or_else(|| params.get("graph"))
        .ok_or_else(|| resource_error("BAD_REQUEST", "missing graph_json"))?;
    match raw {
        Value::Object(_) => Ok(raw.clone()),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err(resource_error("BAD_REQUEST", "graph_json is empty"));
            }
            let parsed: Value = serde_json::from_str(trimmed)
                .map_err(|e| resource_error("BAD_REQUEST", format!("invalid graph_json: {e}")))?;
            if !parsed.is_object() {
                return Err(resource_error(
                    "BAD_REQUEST",
                    "graph_json must be a JSON object",
                ));
            }
            Ok(parsed)
        }
        _ => Err(resource_error(
            "BAD_REQUEST",
            "graph_json must be a JSON object or JSON string",
        )),
    }
}

fn infer_related_kind(target_id: &str) -> &'static str {
    let trimmed = target_id.trim();
    if trimmed.starts_with("cheers:artifact/") || trimmed.starts_with("cheers:desk/") {
        "artifact"
    } else if trimmed.starts_with("cheers:msg/") {
        "message"
    } else if trimmed.starts_with("cheers:session/") {
        "session"
    } else if trimmed.starts_with("cheers:discussion/") {
        "discussion"
    } else if trimmed.starts_with("cheers:stack/") {
        "stack"
    } else {
        "note"
    }
}

/// Export the channel's activity stacks, nesting, related items, and cross-stack
/// edges as a canonical JSON DSL (`version: 1`).
pub async fn handle_export(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_read(db, principal, channel_id).await?;
    let snapshot = activity_stacks::list_full_graph(db, &channel_id.to_string())
        .await
        .map_err(map_app_error)?;

    let mut key_by_id = std::collections::HashMap::<String, String>::new();
    for s in &snapshot.stacks {
        let key = s
            .meta
            .get("dsl_key")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| s.id.clone());
        key_by_id.insert(s.id.clone(), key);
    }

    let mut items_by_stack = std::collections::HashMap::<String, Vec<Value>>::new();
    let mut stack_of_item = std::collections::HashMap::<String, String>::new();
    for item in &snapshot.items {
        stack_of_item.insert(item.id.clone(), item.stack_id.clone());
        items_by_stack
            .entry(item.stack_id.clone())
            .or_default()
            .push(json!({
                "node_kind": item.node_kind,
                "target_id": item.target_id,
                "title": item.title_override,
            }));
    }

    let nodes: Vec<Value> = snapshot
        .stacks
        .iter()
        .map(|s| {
            let key = key_by_id
                .get(&s.id)
                .cloned()
                .unwrap_or_else(|| s.id.clone());
            let parent = s
                .meta
                .get("parent_id")
                .and_then(|v| v.as_str())
                .and_then(|pid| key_by_id.get(pid))
                .cloned();
            let is_group = s
                .meta
                .get("is_group")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let content = s.meta.get("content").and_then(|v| v.as_str());
            let mut position = serde_json::Map::new();
            for axis in ["x", "y", "w", "h"] {
                if let Some(n) = s.meta.get(axis).and_then(|v| v.as_f64()) {
                    position.insert(axis.to_string(), json!(n));
                }
            }
            let mut out = serde_json::Map::new();
            out.insert("key".to_string(), json!(key));
            out.insert("stack_id".to_string(), json!(s.id));
            out.insert("title".to_string(), json!(s.title));
            out.insert("type".to_string(), json!(s.type_key));
            out.insert("status".to_string(), json!(s.status));
            if let Some(p) = parent {
                out.insert("parent".to_string(), json!(p));
            }
            if is_group {
                out.insert("is_group".to_string(), json!(true));
            }
            if let Some(c) = content {
                out.insert("content".to_string(), json!(c));
            }
            if !position.is_empty() {
                out.insert("position".to_string(), Value::Object(position));
            }
            let related = items_by_stack.remove(&s.id).unwrap_or_default();
            if !related.is_empty() {
                out.insert("related".to_string(), Value::Array(related));
            }
            Value::Object(out)
        })
        .collect();

    let mut seen_edges = std::collections::HashSet::<(String, String, String)>::new();
    let mut edges = Vec::new();
    for link in &snapshot.links {
        let Some(src_stack) = stack_of_item.get(&link.source_item_id) else {
            continue;
        };
        let Some(dst_stack) = stack_of_item.get(&link.target_item_id) else {
            continue;
        };
        if src_stack == dst_stack {
            continue;
        }
        let from = key_by_id
            .get(src_stack)
            .cloned()
            .unwrap_or_else(|| src_stack.clone());
        let to = key_by_id
            .get(dst_stack)
            .cloned()
            .unwrap_or_else(|| dst_stack.clone());
        let triple = (from.clone(), to.clone(), link.relation.clone());
        if seen_edges.insert(triple) {
            edges.push(json!({
                "from": from,
                "to": to,
                "relation": link.relation,
            }));
        }
    }

    Ok(json!({
        "version": 1,
        "nodes": nodes,
        "edges": edges,
    }))
}

/// Apply a declarative JSON Activity Graph DSL (`version: 1`) idempotently.
/// Pass `dry_run: true` to preview the exact diff without mutating storage.
pub async fn handle_apply(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id: Uuid = super::channel_id_or_bad_request(params)?;
    authorize_channel_write(db, principal, channel_id).await?;
    let channel_id_str = channel_id.to_string();
    let dry_run = params
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let graph = parse_graph_payload(params)?;
    let raw_nodes = graph
        .get("nodes")
        .and_then(|v| v.as_array())
        .ok_or_else(|| resource_error("BAD_REQUEST", "graph.nodes must be an array"))?;
    let raw_edges = graph
        .get("edges")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let snapshot = activity_stacks::list_full_graph(db, &channel_id_str)
        .await
        .map_err(map_app_error)?;
    let (actor_id, actor_type) = actor_identity(principal);
    let attribution = if actor_type == "bot" {
        "ai_tool".to_string()
    } else {
        "manual".to_string()
    };

    let mut existing_by_id = std::collections::HashMap::<String, activity_stacks::StackRow>::new();
    let mut id_by_key = std::collections::HashMap::<String, String>::new();
    for s in snapshot.stacks {
        if let Some(dsl_key) = s
            .meta
            .get("dsl_key")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            id_by_key.insert(dsl_key.to_string(), s.id.clone());
        }
        id_by_key.insert(s.id.clone(), s.id.clone());
        existing_by_id.insert(s.id.clone(), s);
    }

    let mut first_item_by_stack = std::collections::HashMap::<String, String>::new();
    let mut attached_targets = std::collections::HashSet::<(String, String)>::new();
    for item in &snapshot.items {
        first_item_by_stack
            .entry(item.stack_id.clone())
            .or_insert_with(|| item.id.clone());
        attached_targets.insert((item.stack_id.clone(), item.target_id.clone()));
    }
    let mut stack_of_item = std::collections::HashMap::<String, String>::new();
    for item in &snapshot.items {
        stack_of_item.insert(item.id.clone(), item.stack_id.clone());
    }
    let mut existing_edges = std::collections::HashSet::<(String, String, String)>::new();
    for link in &snapshot.links {
        if let (Some(src), Some(dst)) = (
            stack_of_item.get(&link.source_item_id),
            stack_of_item.get(&link.target_item_id),
        ) {
            existing_edges.insert((src.clone(), dst.clone(), link.relation.clone()));
        }
    }

    let requested_canvas_id = params
        .get("canvas_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let inferred_canvas_id = requested_canvas_id.clone().or_else(|| {
        raw_nodes.iter().find_map(|node| {
            let key = node
                .get("key")
                .or_else(|| node.get("stack_id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty())?;
            let stack_id = id_by_key.get(key)?;
            existing_by_id.get(stack_id)?.canvas_id.clone()
        })
    });

    // Order nodes so parents are created/resolved before children.
    let mut pending_nodes: Vec<&Value> = raw_nodes.iter().collect();
    let mut ordered_nodes: Vec<&Value> = Vec::with_capacity(pending_nodes.len());
    let mut seen_keys = std::collections::HashSet::<String>::new();
    for _ in 0..=pending_nodes.len() {
        if pending_nodes.is_empty() {
            break;
        }
        let mut next_pending = Vec::new();
        let mut progressed = false;
        for node in pending_nodes {
            let parent_key = node
                .get("parent")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            let ready = match parent_key {
                None => true,
                Some(pk) => seen_keys.contains(pk) || id_by_key.contains_key(pk),
            };
            if ready {
                if let Some(k) = node
                    .get("key")
                    .or_else(|| node.get("stack_id"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    seen_keys.insert(k.to_string());
                }
                ordered_nodes.push(node);
                progressed = true;
            } else {
                next_pending.push(node);
            }
        }
        pending_nodes = next_pending;
        if !progressed {
            // Remaining nodes have missing or cyclic parent references; fail
            // before writing anything so dry_run and real apply agree.
            let bad_keys: Vec<String> = pending_nodes
                .iter()
                .filter_map(|n| {
                    n.get("key")
                        .or_else(|| n.get("stack_id"))
                        .and_then(|v| v.as_str())
                })
                .map(str::to_string)
                .collect();
            return Err(resource_error(
                "BAD_REQUEST",
                format!(
                    "graph contains missing or cyclic parent references for node(s): {}",
                    bad_keys.join(", ")
                ),
            ));
        }
    }

    // Validate all edge endpoints before mutating storage.
    for edge in &raw_edges {
        if let Some(from_key) = edge
            .get("from")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if !seen_keys.contains(from_key) && !id_by_key.contains_key(from_key) {
                return Err(resource_error(
                    "BAD_REQUEST",
                    format!("edge references unknown source '{from_key}'"),
                ));
            }
        }
        if let Some(to_key) = edge
            .get("to")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if !seen_keys.contains(to_key) && !id_by_key.contains_key(to_key) {
                return Err(resource_error(
                    "BAD_REQUEST",
                    format!("edge references unknown target '{to_key}'"),
                ));
            }
        }
    }

    // Validate required node fields before mutating storage.
    for node in &ordered_nodes {
        let key = node
            .get("key")
            .or_else(|| node.get("stack_id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| resource_error("BAD_REQUEST", "each node requires a non-empty key"))?;
        node.get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                resource_error(
                    "BAD_REQUEST",
                    format!("node '{key}' requires a non-empty title"),
                )
            })?;
    }

    let mut created = Vec::new();
    let mut updated = Vec::new();
    let mut related_added = Vec::new();
    let mut edges_added = Vec::new();

    for node in ordered_nodes {
        let key = node
            .get("key")
            .or_else(|| node.get("stack_id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| resource_error("BAD_REQUEST", "each node requires a non-empty key"))?
            .to_string();
        let title = node
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                resource_error(
                    "BAD_REQUEST",
                    format!("node '{key}' requires a non-empty title"),
                )
            })?
            .to_string();
        let type_key = node
            .get("type")
            .or_else(|| node.get("type_key"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("development")
            .to_string();
        let status = node
            .get("status")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string);

        let mut meta_patch = serde_json::Map::new();
        meta_patch.insert("dsl_key".to_string(), json!(key));
        if let Some(extra_meta) = node.get("meta").and_then(|v| v.as_object()) {
            for (k, v) in extra_meta {
                meta_patch.insert(k.clone(), v.clone());
            }
        }
        if let Some(is_group) = node.get("is_group").and_then(|v| v.as_bool()) {
            meta_patch.insert("is_group".to_string(), json!(is_group));
        }
        if let Some(content) = node.get("content").and_then(|v| v.as_str()) {
            meta_patch.insert("content".to_string(), json!(content));
        }
        if let Some(pos) = node.get("position").and_then(|v| v.as_object()) {
            for axis in ["x", "y", "w", "h"] {
                if let Some(val) = pos.get(axis) {
                    meta_patch.insert(axis.to_string(), val.clone());
                }
            }
        }
        if let Some(parent_key) = node
            .get("parent")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if let Some(pid) = id_by_key.get(parent_key) {
                meta_patch.insert("parent_id".to_string(), json!(pid));
            } else if !dry_run {
                return Err(resource_error(
                    "BAD_REQUEST",
                    format!("node '{key}' references unknown parent '{parent_key}'"),
                ));
            }
        }

        let explicit_id = node
            .get("stack_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let existing_id = id_by_key.get(&key).cloned().or_else(|| {
            explicit_id.and_then(|id| existing_by_id.contains_key(id).then(|| id.to_string()))
        });

        let resolved_id = if let Some(sid) = existing_id {
            let needs_update = match existing_by_id.get(&sid) {
                Some(existing) => {
                    let meta_changed = meta_patch
                        .iter()
                        .any(|(k, v)| existing.meta.get(k) != Some(v));
                    let status_changed = status.as_deref().is_some_and(|st| st != existing.status);
                    existing.title != title
                        || existing.type_key != type_key
                        || status_changed
                        || meta_changed
                }
                None => true,
            };
            if needs_update {
                updated.push(key.clone());
                if !dry_run {
                    let expected_revision = existing_by_id.get(&sid).map(|s| s.revision);
                    let patched = activity_stacks::update_stack(
                        db,
                        &channel_id_str,
                        &sid,
                        &actor_id,
                        actor_type,
                        UpdateStackInput {
                            title: Some(title),
                            status,
                            type_key: Some(type_key),
                            meta: None,
                            meta_patch: Some(Value::Object(meta_patch)),
                            expected_revision,
                        },
                    )
                    .await
                    .map_err(map_app_error)?;
                    existing_by_id.insert(patched.id.clone(), patched);
                }
            }
            sid
        } else {
            created.push(key.clone());
            if dry_run {
                let placeholder = format!("planned:{key}");
                id_by_key.insert(key.clone(), placeholder.clone());
                placeholder
            } else {
                let created_stack = activity_stacks::create_stack(
                    db,
                    &channel_id_str,
                    &actor_id,
                    actor_type,
                    CreateStackInput {
                        type_key,
                        title,
                        canvas_id: node
                            .get("canvas_id")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(ToString::to_string)
                            .or_else(|| inferred_canvas_id.clone()),
                        status: status.unwrap_or_else(|| "active".to_string()),
                        meta: Some(Value::Object(meta_patch)),
                    },
                )
                .await
                .map_err(map_app_error)?;
                let sid = created_stack.id.clone();
                id_by_key.insert(key.clone(), sid.clone());
                existing_by_id.insert(sid.clone(), created_stack);
                sid
            }
        };

        if let Some(related_list) = node.get("related").and_then(|v| v.as_array()) {
            for rel in related_list {
                let (target_id, node_kind, rel_title) = match rel {
                    Value::String(uri) => (
                        uri.trim().to_string(),
                        infer_related_kind(uri).to_string(),
                        None,
                    ),
                    Value::Object(obj) => {
                        let Some(tid) = obj
                            .get("target_id")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                        else {
                            continue;
                        };
                        let kind = obj
                            .get("node_kind")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| infer_related_kind(tid).to_string());
                        let t = obj
                            .get("title")
                            .or_else(|| obj.get("title_override"))
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        (tid.to_string(), kind, t)
                    }
                    _ => continue,
                };
                if target_id.is_empty()
                    || attached_targets.contains(&(resolved_id.clone(), target_id.clone()))
                {
                    continue;
                }
                related_added.push(json!({ "node": key, "target_id": target_id }));
                attached_targets.insert((resolved_id.clone(), target_id.clone()));
                if !dry_run {
                    let item = activity_stacks::attach_item(
                        db,
                        &channel_id_str,
                        &resolved_id,
                        &actor_id,
                        actor_type,
                        AttachItemInput {
                            node_kind,
                            target_id,
                            title_override: rel_title,
                            meta: None,
                            attribution_source: attribution.clone(),
                        },
                    )
                    .await
                    .map_err(map_app_error)?;
                    first_item_by_stack
                        .entry(resolved_id.clone())
                        .or_insert_with(|| item.id.clone());
                }
            }
        }
    }

    for edge in &raw_edges {
        let Some(from_key) = edge
            .get("from")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        let Some(to_key) = edge
            .get("to")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        let relation = edge
            .get("relation")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("references")
            .to_string();
        let Some(src_id) = id_by_key.get(from_key).cloned() else {
            return Err(resource_error(
                "BAD_REQUEST",
                format!("edge references unknown source '{from_key}'"),
            ));
        };
        let Some(dst_id) = id_by_key.get(to_key).cloned() else {
            return Err(resource_error(
                "BAD_REQUEST",
                format!("edge references unknown target '{to_key}'"),
            ));
        };
        if src_id == dst_id
            || existing_edges.contains(&(src_id.clone(), dst_id.clone(), relation.clone()))
        {
            continue;
        }
        edges_added.push(json!({ "from": from_key, "to": to_key, "relation": relation }));
        existing_edges.insert((src_id.clone(), dst_id.clone(), relation.clone()));
        if !dry_run {
            let src_item_id = match first_item_by_stack.get(&src_id).cloned() {
                Some(id) => id,
                None => {
                    let title = existing_by_id.get(&src_id).map(|s| s.title.clone());
                    let item = activity_stacks::attach_item(
                        db,
                        &channel_id_str,
                        &src_id,
                        &actor_id,
                        actor_type,
                        AttachItemInput {
                            node_kind: "note".to_string(),
                            target_id: format!("cheers:stack/{src_id}"),
                            title_override: title,
                            meta: None,
                            attribution_source: attribution.clone(),
                        },
                    )
                    .await
                    .map_err(map_app_error)?;
                    first_item_by_stack.insert(src_id.clone(), item.id.clone());
                    item.id
                }
            };
            let dst_item_id = match first_item_by_stack.get(&dst_id).cloned() {
                Some(id) => id,
                None => {
                    let title = existing_by_id.get(&dst_id).map(|s| s.title.clone());
                    let item = activity_stacks::attach_item(
                        db,
                        &channel_id_str,
                        &dst_id,
                        &actor_id,
                        actor_type,
                        AttachItemInput {
                            node_kind: "note".to_string(),
                            target_id: format!("cheers:stack/{dst_id}"),
                            title_override: title,
                            meta: None,
                            attribution_source: attribution.clone(),
                        },
                    )
                    .await
                    .map_err(map_app_error)?;
                    first_item_by_stack.insert(dst_id.clone(), item.id.clone());
                    item.id
                }
            };
            activity_stacks::link_items(
                db,
                &channel_id_str,
                &actor_id,
                actor_type,
                LinkItemsInput {
                    source_item_id: src_item_id,
                    target_item_id: dst_item_id,
                    relation,
                    meta: None,
                },
            )
            .await
            .map_err(map_app_error)?;
        }
    }

    Ok(json!({
        "dry_run": dry_run,
        "created": created,
        "updated": updated,
        "related_added": related_added,
        "edges_added": edges_added,
    }))
}
