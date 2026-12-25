//! Activity Stacks domain logic: typed workstreams (default + channel-custom),
//! structured + KV metadata with optimistic-locking revisions, mounted nodes,
//! cross-stack node links, and deterministic auto-attribution.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::errors::AppError;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct StackTypeRow {
    pub id: String,
    pub channel_id: Option<String>,
    pub key: String,
    pub label: String,
    pub color_tone: String,
    pub icon: String,
    pub recommended_meta_keys: Value,
    pub is_default: bool,
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct StackRow {
    pub id: String,
    pub channel_id: String,
    pub canvas_id: Option<String>,
    pub type_key: String,
    pub title: String,
    pub status: String,
    pub meta: Value,
    pub revision: i64,
    pub created_by: String,
    pub created_by_type: String,
    pub updated_by: String,
    pub updated_by_type: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct CanvasRow {
    pub id: String,
    pub channel_id: String,
    pub title: String,
    pub meta: Value,
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct StackItemRow {
    pub id: String,
    pub stack_id: String,
    pub channel_id: String,
    pub node_kind: String,
    pub target_id: String,
    pub title_override: Option<String>,
    pub meta: Value,
    pub attribution_source: String,
    pub position: i32,
    pub created_by: String,
    pub created_by_type: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct StackLinkRow {
    pub id: String,
    pub channel_id: String,
    pub source_item_id: String,
    pub target_item_id: String,
    pub relation: String,
    pub meta: Value,
    pub created_by: String,
    pub created_by_type: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelStacksSnapshot {
    pub canvases: Vec<CanvasRow>,
    pub types: Vec<StackTypeRow>,
    pub stacks: Vec<StackRow>,
    pub items: Vec<StackItemRow>,
    pub links: Vec<StackLinkRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCanvasInput {
    pub title: String,
    #[serde(default)]
    pub meta: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateStackTypeInput {
    pub key: String,
    pub label: String,
    #[serde(default = "default_tone")]
    pub color_tone: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default)]
    pub recommended_meta_keys: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateStackInput {
    pub type_key: String,
    pub title: String,
    #[serde(default)]
    pub canvas_id: Option<String>,
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub meta: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateStackInput {
    pub title: Option<String>,
    pub status: Option<String>,
    pub type_key: Option<String>,
    /// Field-level JSON merge patch into `meta` (null removes a key).
    pub meta_patch: Option<Value>,
    /// Full replacement of `meta` when explicitly provided.
    pub meta: Option<Value>,
    pub expected_revision: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AttachItemInput {
    pub node_kind: String,
    pub target_id: String,
    pub title_override: Option<String>,
    #[serde(default)]
    pub meta: Option<Value>,
    #[serde(default = "default_attribution")]
    pub attribution_source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LinkItemsInput {
    pub source_item_id: String,
    pub target_item_id: String,
    #[serde(default = "default_relation")]
    pub relation: String,
    #[serde(default)]
    pub meta: Option<Value>,
}

fn default_tone() -> String {
    "neutral".to_string()
}

fn default_icon() -> String {
    "layers".to_string()
}

fn default_status() -> String {
    "active".to_string()
}

fn default_attribution() -> String {
    "manual".to_string()
}

fn default_relation() -> String {
    "references".to_string()
}

const VALID_STATUSES: &[&str] = &["active", "blocked", "done", "archived"];
const VALID_TONES: &[&str] = &["neutral", "accent", "success", "warning", "danger"];
const VALID_NODE_KINDS: &[&str] = &[
    "message",
    "trace",
    "artifact",
    "discussion",
    "session",
    "note",
    "stack",
];
const VALID_ATTRIBUTION_SOURCES: &[&str] = &["manual", "ai_tool", "auto"];
const MAX_SNAPSHOT_STACKS: i64 = 200;

async fn ensure_stack_type_exists(
    db: &PgPool,
    channel_id: &str,
    type_key: &str,
) -> Result<(), AppError> {
    let exists: Option<String> = sqlx::query_scalar!(
        "SELECT id FROM activity_stack_types WHERE (channel_id IS NULL OR channel_id = $1) AND key = $2 LIMIT 1",
        channel_id,
        type_key
    )
    .fetch_optional(db)
    .await?;
    if exists.is_none() {
        return Err(AppError::BadRequest(format!(
            "unknown stack type '{type_key}'"
        )));
    }
    Ok(())
}

pub async fn list_canvases(db: &PgPool, channel_id: &str) -> Result<Vec<CanvasRow>, AppError> {
    Ok(sqlx::query_as!(
        CanvasRow,
        "SELECT id, channel_id, title, meta, created_by, created_at, updated_at
         FROM activity_stack_canvases
         WHERE channel_id = $1
         ORDER BY created_at ASC, id ASC",
        channel_id
    )
    .fetch_all(db)
    .await?)
}

pub async fn create_canvas(
    db: &PgPool,
    channel_id: &str,
    actor_id: &str,
    input: CreateCanvasInput,
) -> Result<CanvasRow, AppError> {
    let title = input.title.trim();
    if title.is_empty() || title.len() > 256 {
        return Err(AppError::BadRequest(
            "canvas title must be 1..256 characters".into(),
        ));
    }
    let meta = validate_meta_object(input.meta)?;
    let id = Uuid::new_v4().to_string();
    Ok(sqlx::query_as!(
        CanvasRow,
        "INSERT INTO activity_stack_canvases (id, channel_id, title, meta, created_by)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, channel_id, title, meta, created_by, created_at, updated_at",
        &id,
        channel_id,
        title,
        &meta,
        actor_id
    )
    .fetch_one(db)
    .await?)
}

/// Apply an RFC 7396 JSON Merge Patch onto a JSON object.
pub fn merge_meta_object(existing: &Value, patch: &Value) -> Result<Value, AppError> {
    let mut base = existing.as_object().cloned().unwrap_or_default();
    let patch_obj = patch
        .as_object()
        .ok_or_else(|| AppError::BadRequest("meta_patch must be a JSON object".into()))?;
    for (k, v) in patch_obj {
        let key = k.trim();
        if key.is_empty() || key.len() > 64 {
            return Err(AppError::BadRequest(
                "meta key must be 1..64 characters".into(),
            ));
        }
        if v.is_null() {
            base.remove(key);
        } else {
            base.insert(key.to_string(), v.clone());
        }
    }
    let out = Value::Object(base);
    if out.to_string().len() > 32_768 {
        return Err(AppError::BadRequest(
            "meta payload exceeds 32 KB limit".into(),
        ));
    }
    Ok(out)
}

fn validate_meta_object(meta: Option<Value>) -> Result<Value, AppError> {
    match meta {
        None => Ok(Value::Object(Map::new())),
        Some(v) => {
            if !v.is_object() {
                return Err(AppError::BadRequest("meta must be a JSON object".into()));
            }
            if v.to_string().len() > 32_768 {
                return Err(AppError::BadRequest(
                    "meta payload exceeds 32 KB limit".into(),
                ));
            }
            Ok(v)
        }
    }
}

pub async fn list_types(db: &PgPool, channel_id: &str) -> Result<Vec<StackTypeRow>, AppError> {
    let rows = sqlx::query_as!(
        StackTypeRow,
        "SELECT id, channel_id, key, label, color_tone, icon, recommended_meta_keys, is_default, created_by, created_at \
         FROM activity_stack_types \
         WHERE channel_id IS NULL OR channel_id = $1 \
         ORDER BY is_default DESC, created_at ASC",
        channel_id
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub async fn create_type(
    db: &PgPool,
    channel_id: &str,
    actor_id: &str,
    input: CreateStackTypeInput,
) -> Result<StackTypeRow, AppError> {
    let key = input.key.trim().to_lowercase();
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::BadRequest(
            "type key must be 1..64 ASCII alphanumeric, '_' or '-' characters".into(),
        ));
    }
    let label = input.label.trim();
    if label.is_empty() || label.len() > 128 {
        return Err(AppError::BadRequest(
            "type label must be 1..128 characters".into(),
        ));
    }
    let tone = input.color_tone.trim().to_lowercase();
    if !VALID_TONES.contains(&tone.as_str()) {
        return Err(AppError::BadRequest("invalid color_tone".into()));
    }
    let icon = input.icon.trim();
    if icon.is_empty() || icon.len() > 64 {
        return Err(AppError::BadRequest("invalid icon".into()));
    }
    let meta_keys = json!(input.recommended_meta_keys.unwrap_or_else(|| vec![
        "owner".into(),
        "priority".into(),
        "tags".into(),
        "summary".into()
    ]));

    let id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(
        StackTypeRow,
        "INSERT INTO activity_stack_types (id, channel_id, key, label, color_tone, icon, recommended_meta_keys, is_default, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, FALSE, $8) \
         RETURNING id, channel_id, key, label, color_tone, icon, recommended_meta_keys, is_default, created_by, created_at",
        &id,
        channel_id,
        &key,
        label,
        &tone,
        icon,
        &meta_keys,
        actor_id
    )
    .fetch_one(db)
    .await
    .map_err(|e| {
        if e.to_string().contains("duplicate key") {
            AppError::Conflict(format!("stack type '{key}' already exists in this channel"))
        } else {
            AppError::Db(e)
        }
    })?;
    Ok(row)
}

pub async fn delete_type(db: &PgPool, channel_id: &str, key: &str) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    let target = sqlx::query_scalar!(
        "SELECT id FROM activity_stack_types WHERE channel_id = $1 AND key = $2 AND is_default = FALSE FOR UPDATE",
        channel_id,
        key
    )
    .fetch_optional(&mut *tx)
    .await?;
    if target.is_none() {
        return Err(AppError::NotFound);
    }
    let in_use = sqlx::query_scalar!(
        "SELECT EXISTS(SELECT 1 FROM activity_stacks WHERE channel_id = $1 AND type_key = $2)",
        channel_id,
        key
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(false);
    if in_use {
        return Err(AppError::Conflict(format!(
            "cannot delete stack type '{key}' while stacks still reference it"
        )));
    }
    sqlx::query!(
        "DELETE FROM activity_stack_types WHERE channel_id = $1 AND key = $2 AND is_default = FALSE",
        channel_id,
        key
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn list_snapshot(
    db: &PgPool,
    channel_id: &str,
) -> Result<ChannelStacksSnapshot, AppError> {
    list_snapshot_with_limit(db, channel_id, MAX_SNAPSHOT_STACKS).await
}

/// Full channel graph snapshot (without the 200-row UI cap) for declarative DSL
/// export and idempotent apply so older stacks are never omitted or duplicated.
pub async fn list_full_graph(
    db: &PgPool,
    channel_id: &str,
) -> Result<ChannelStacksSnapshot, AppError> {
    list_snapshot_with_limit(db, channel_id, i64::MAX).await
}

async fn list_snapshot_with_limit(
    db: &PgPool,
    channel_id: &str,
    limit: i64,
) -> Result<ChannelStacksSnapshot, AppError> {
    let canvases = list_canvases(db, channel_id).await?;
    let types = list_types(db, channel_id).await?;
    let stacks = sqlx::query_as!(
        StackRow,
        "SELECT id, channel_id, canvas_id, type_key, title, status, meta, revision, created_by, created_by_type, updated_by, updated_by_type, created_at, updated_at \
         FROM activity_stacks \
         WHERE channel_id = $1 \
         ORDER BY updated_at DESC, created_at DESC \
         LIMIT $2",
        channel_id,
        limit
    )
    .fetch_all(db)
    .await?;
    if stacks.is_empty() {
        return Ok(ChannelStacksSnapshot {
            canvases,
            types,
            stacks,
            items: Vec::new(),
            links: Vec::new(),
        });
    }
    let stack_ids: Vec<String> = stacks.iter().map(|s| s.id.clone()).collect();
    let items = sqlx::query_as!(
        StackItemRow,
        "SELECT id, stack_id, channel_id, node_kind, target_id, title_override, meta, attribution_source, position, created_by, created_by_type, created_at \
         FROM activity_stack_items \
         WHERE channel_id = $1 AND stack_id = ANY($2) \
         ORDER BY position ASC, created_at ASC",
        channel_id,
        &stack_ids
    )
    .fetch_all(db)
    .await?;
    let item_ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
    let links = if item_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as!(
            StackLinkRow,
            "SELECT id, channel_id, source_item_id, target_item_id, relation, meta, created_by, created_by_type, created_at \
             FROM activity_stack_links \
             WHERE channel_id = $1 AND (source_item_id = ANY($2) OR target_item_id = ANY($2)) \
             ORDER BY created_at DESC",
            channel_id,
            &item_ids
        )
        .fetch_all(db)
        .await?
    };
    Ok(ChannelStacksSnapshot {
        canvases,
        types,
        stacks,
        items,
        links,
    })
}

pub async fn get_stack_detail(
    db: &PgPool,
    channel_id: &str,
    stack_id: &str,
) -> Result<(StackRow, Vec<StackItemRow>, Vec<StackLinkRow>), AppError> {
    let stack = sqlx::query_as!(
        StackRow,
        "SELECT id, channel_id, canvas_id, type_key, title, status, meta, revision, created_by, created_by_type, updated_by, updated_by_type, created_at, updated_at \
         FROM activity_stacks WHERE channel_id = $1 AND id = $2",
        channel_id,
        stack_id
    )
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound)?;

    let items = sqlx::query_as!(
        StackItemRow,
        "SELECT id, stack_id, channel_id, node_kind, target_id, title_override, meta, attribution_source, position, created_by, created_by_type, created_at \
         FROM activity_stack_items WHERE channel_id = $1 AND stack_id = $2 ORDER BY position ASC, created_at ASC",
        channel_id,
        stack_id
    )
    .fetch_all(db)
    .await?;

    let item_ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
    let links = if item_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as!(
            StackLinkRow,
            "SELECT id, channel_id, source_item_id, target_item_id, relation, meta, created_by, created_by_type, created_at \
             FROM activity_stack_links \
             WHERE channel_id = $1 AND (source_item_id = ANY($2) OR target_item_id = ANY($2))",
            channel_id,
            &item_ids
        )
        .fetch_all(db)
        .await?
    };
    Ok((stack, items, links))
}

pub async fn create_stack(
    db: &PgPool,
    channel_id: &str,
    actor_id: &str,
    actor_type: &str,
    input: CreateStackInput,
) -> Result<StackRow, AppError> {
    let type_key = input.type_key.trim().to_lowercase();
    if type_key.is_empty() || type_key.len() > 64 {
        return Err(AppError::BadRequest("invalid type_key".into()));
    }
    ensure_stack_type_exists(db, channel_id, &type_key).await?;
    let title = input.title.trim();
    if title.is_empty() || title.len() > 256 {
        return Err(AppError::BadRequest(
            "stack title must be 1..256 characters".into(),
        ));
    }
    let status = input.status.trim().to_lowercase();
    if !VALID_STATUSES.contains(&status.as_str()) {
        return Err(AppError::BadRequest("invalid stack status".into()));
    }
    let meta = validate_meta_object(input.meta)?;
    let id = Uuid::new_v4().to_string();

    let canvas_id = if let Some(canvas_id) = input.canvas_id.as_deref() {
        let exists: Option<String> = sqlx::query_scalar!(
            "SELECT id FROM activity_stack_canvases WHERE channel_id = $1 AND id = $2",
            channel_id,
            canvas_id
        )
        .fetch_optional(db)
        .await?;
        exists.ok_or_else(|| AppError::BadRequest("canvas does not belong to this channel".into()))?
    } else if let Some(existing) = sqlx::query_scalar!(
        "SELECT id FROM activity_stack_canvases WHERE channel_id = $1 ORDER BY created_at ASC LIMIT 1",
        channel_id
    )
    .fetch_optional(db)
    .await?
    {
        existing
    } else {
        create_canvas(
            db,
            channel_id,
            actor_id,
            CreateCanvasInput {
                title: "Default canvas".into(),
                meta: None,
            },
        )
        .await?
        .id
    };

    let row = sqlx::query_as!(
        StackRow,
        "INSERT INTO activity_stacks (id, channel_id, canvas_id, type_key, title, status, meta, revision, created_by, created_by_type, updated_by, updated_by_type) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 1, $8, $9, $8, $9) \
         RETURNING id, channel_id, canvas_id, type_key, title, status, meta, revision, created_by, created_by_type, updated_by, updated_by_type, created_at, updated_at",
        &id,
        channel_id,
        &canvas_id,
        &type_key,
        title,
        &status,
        &meta,
        actor_id,
        actor_type
    )
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn update_stack(
    db: &PgPool,
    channel_id: &str,
    stack_id: &str,
    actor_id: &str,
    actor_type: &str,
    input: UpdateStackInput,
) -> Result<StackRow, AppError> {
    let current = sqlx::query_as!(
        StackRow,
        "SELECT id, channel_id, canvas_id, type_key, title, status, meta, revision, created_by, created_by_type, updated_by, updated_by_type, created_at, updated_at \
         FROM activity_stacks WHERE channel_id = $1 AND id = $2",
        channel_id,
        stack_id
    )
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound)?;

    if let Some(expected) = input.expected_revision {
        if expected != current.revision {
            return Err(AppError::Conflict(format!(
                "stack revision mismatch: expected {expected}, current is {}",
                current.revision
            )));
        }
    }

    let next_title = match input.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() || trimmed.len() > 256 {
                return Err(AppError::BadRequest(
                    "stack title must be 1..256 characters".into(),
                ));
            }
            trimmed
        }
        None => current.title,
    };
    let next_status = match input.status {
        Some(s) => {
            let lower = s.trim().to_lowercase();
            if !VALID_STATUSES.contains(&lower.as_str()) {
                return Err(AppError::BadRequest("invalid stack status".into()));
            }
            lower
        }
        None => current.status,
    };
    let next_type = match input.type_key {
        Some(tk) => {
            let lower = tk.trim().to_lowercase();
            if lower.is_empty() || lower.len() > 64 {
                return Err(AppError::BadRequest("invalid type_key".into()));
            }
            ensure_stack_type_exists(db, channel_id, &lower).await?;
            lower
        }
        None => current.type_key,
    };
    let next_meta = if let Some(patch) = input.meta_patch {
        merge_meta_object(&current.meta, &patch)?
    } else if let Some(full) = input.meta {
        validate_meta_object(Some(full))?
    } else {
        current.meta
    };

    let updated = sqlx::query_as!(
        StackRow,
        "UPDATE activity_stacks \
         SET title = $3, status = $4, type_key = $5, meta = $6, revision = revision + 1, \
             updated_by = $7, updated_by_type = $8, updated_at = NOW() \
         WHERE channel_id = $1 AND id = $2 AND revision = $9 \
         RETURNING id, channel_id, canvas_id, type_key, title, status, meta, revision, created_by, created_by_type, updated_by, updated_by_type, created_at, updated_at",
        channel_id,
        stack_id,
        next_title,
        next_status,
        next_type,
        next_meta,
        actor_id,
        actor_type,
        current.revision
    )
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::Conflict("stack changed concurrently; refresh and retry".into()))?;
    Ok(updated)
}

pub async fn delete_stack(db: &PgPool, channel_id: &str, stack_id: &str) -> Result<(), AppError> {
    let result = sqlx::query!(
        "DELETE FROM activity_stacks WHERE channel_id = $1 AND id = $2",
        channel_id,
        stack_id,
    )
    .execute(db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn attach_item(
    db: &PgPool,
    channel_id: &str,
    stack_id: &str,
    actor_id: &str,
    actor_type: &str,
    input: AttachItemInput,
) -> Result<StackItemRow, AppError> {
    let node_kind = input.node_kind.trim().to_lowercase();
    if !VALID_NODE_KINDS.contains(&node_kind.as_str()) {
        return Err(AppError::BadRequest("invalid node_kind".into()));
    }
    let target_id = input.target_id.trim();
    if target_id.is_empty() || target_id.len() > 128 {
        return Err(AppError::BadRequest(
            "target_id must be 1..128 characters".into(),
        ));
    }
    let attr = input.attribution_source.trim().to_lowercase();
    if !VALID_ATTRIBUTION_SOURCES.contains(&attr.as_str()) {
        return Err(AppError::BadRequest("invalid attribution_source".into()));
    }
    let meta = validate_meta_object(input.meta)?;

    // Verify stack exists in channel.
    let exists: Option<String> = sqlx::query_scalar!(
        "SELECT id FROM activity_stacks WHERE channel_id = $1 AND id = $2",
        channel_id,
        stack_id,
    )
    .fetch_optional(db)
    .await?;
    if exists.is_none() {
        return Err(AppError::NotFound);
    }

    let id = Uuid::new_v4().to_string();
    let title_override = input
        .title_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let row = sqlx::query_as!(
        StackItemRow,
        "INSERT INTO activity_stack_items (id, stack_id, channel_id, node_kind, target_id, title_override, meta, attribution_source, position, created_by, created_by_type) \
         VALUES ($1, $2::VARCHAR(36), $3, $4, $5, $6, $7, $8, COALESCE((SELECT MAX(position) + 1 FROM activity_stack_items WHERE stack_id = $2::VARCHAR(36)), 0), $9, $10) \
         ON CONFLICT (stack_id, node_kind, target_id) DO UPDATE SET \
             title_override = COALESCE(EXCLUDED.title_override, activity_stack_items.title_override), \
             meta = activity_stack_items.meta || EXCLUDED.meta \
         RETURNING id, stack_id, channel_id, node_kind, target_id, title_override, meta, attribution_source, position, created_by, created_by_type, created_at",
        id,
        stack_id,
        channel_id,
        node_kind,
        target_id,
        title_override,
        meta,
        attr,
        actor_id,
        actor_type,
    )
    .fetch_one(db)
    .await?;

    sqlx::query!(
        "UPDATE activity_stacks SET updated_at = NOW(), revision = revision + 1 WHERE channel_id = $1 AND id = $2",
        channel_id,
        stack_id,
    )
    .execute(db)
    .await?;

    Ok(row)
}

pub async fn detach_item(
    db: &PgPool,
    channel_id: &str,
    stack_id: &str,
    item_id: &str,
) -> Result<(), AppError> {
    let result = sqlx::query!(
        "DELETE FROM activity_stack_items WHERE channel_id = $1 AND stack_id = $2 AND id = $3",
        channel_id,
        stack_id,
        item_id,
    )
    .execute(db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    sqlx::query!(
        "UPDATE activity_stacks SET updated_at = NOW(), revision = revision + 1 WHERE channel_id = $1 AND id = $2",
        channel_id,
        stack_id,
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn link_items(
    db: &PgPool,
    channel_id: &str,
    actor_id: &str,
    actor_type: &str,
    input: LinkItemsInput,
) -> Result<StackLinkRow, AppError> {
    if input.source_item_id == input.target_item_id {
        return Err(AppError::BadRequest("cannot link an item to itself".into()));
    }
    let relation = input.relation.trim().to_lowercase();
    if relation.is_empty() || relation.len() > 64 {
        return Err(AppError::BadRequest(
            "relation must be 1..64 characters".into(),
        ));
    }
    let meta = validate_meta_object(input.meta)?;

    let count: i64 = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM activity_stack_items WHERE channel_id = $1 AND id IN ($2, $3)"#,
        channel_id,
        input.source_item_id,
        input.target_item_id,
    )
    .fetch_one(db)
    .await?;
    if count != 2 {
        return Err(AppError::NotFound);
    }
    let same_canvas: bool = sqlx::query_scalar!(
        "SELECT COALESCE(src.canvas_id, '') = COALESCE(dst.canvas_id, '') AS \"same_canvas!\"
         FROM activity_stack_items src_item
         JOIN activity_stacks src ON src.id = src_item.stack_id
         JOIN activity_stack_items dst_item ON dst_item.id = $3 AND dst_item.channel_id = $1
         JOIN activity_stacks dst ON dst.id = dst_item.stack_id
         WHERE src_item.channel_id = $1 AND src_item.id = $2",
        channel_id,
        &input.source_item_id,
        &input.target_item_id
    )
    .fetch_optional(db)
    .await?
    .unwrap_or(false);
    if !same_canvas {
        return Err(AppError::BadRequest(
            "stacks must belong to the same canvas".into(),
        ));
    }

    let id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(
        StackLinkRow,
        "INSERT INTO activity_stack_links (id, channel_id, source_item_id, target_item_id, relation, meta, created_by, created_by_type) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (source_item_id, target_item_id, relation) DO UPDATE SET meta = activity_stack_links.meta || EXCLUDED.meta \
         RETURNING id, channel_id, source_item_id, target_item_id, relation, meta, created_by, created_by_type, created_at",
        id,
        channel_id,
        input.source_item_id,
        input.target_item_id,
        relation,
        meta,
        actor_id,
        actor_type,
    )
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn unlink_items(db: &PgPool, channel_id: &str, link_id: &str) -> Result<(), AppError> {
    let result = sqlx::query!(
        "DELETE FROM activity_stack_links WHERE channel_id = $1 AND id = $2",
        channel_id,
        link_id,
    )
    .execute(db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn contains_term_with_boundaries(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    for (idx, _) in haystack.match_indices(needle) {
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let after_idx = idx + needle.len();
        let after_ok = haystack[after_idx..]
            .chars()
            .next()
            .is_none_or(|c| !is_word_char(c));
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

/// Pure matcher for deterministic auto-attribution based on active stack titles or `meta.tags`.
pub fn match_stack_ids_by_text(text: &str, stacks: &[(String, String, Value)]) -> Vec<String> {
    let lower = text.to_lowercase();
    if lower.trim().is_empty() {
        return Vec::new();
    }
    let mut matched = Vec::new();
    for (id, title, meta) in stacks {
        let title_trimmed = title.trim().to_lowercase();
        let title_hit = title_trimmed.chars().count() >= 4
            && contains_term_with_boundaries(&lower, &title_trimmed);
        let tag_hit = meta
            .get("tags")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter()
                    .filter_map(|t| t.as_str())
                    .map(|t| t.trim().to_lowercase())
                    .any(|tag| {
                        tag.chars().count() >= 3
                            && (contains_term_with_boundaries(&lower, &format!("#{tag}"))
                                || contains_term_with_boundaries(&lower, &tag))
                    })
            });
        if title_hit || tag_hit {
            matched.push(id.clone());
        }
    }
    matched
}

/// Automatically attribute a new message into matching active stacks:
/// 1) Explicit `cheers:stack/<id>` references or inherited references from `context_bundle`
/// 2) Deterministic title/tag keyword match against active stacks in the channel.
///
/// Returns `true` if at least one stack item was attached/updated.
pub async fn auto_attribute_message(
    db: &PgPool,
    channel_id: &str,
    msg_id: &str,
    actor_id: &str,
    actor_type: &str,
    content: &str,
    context_bundle: Option<&Value>,
) -> bool {
    let mut target_stacks: Vec<String> = Vec::new();

    if let Some(bundle) = context_bundle {
        if let Some(items) = bundle.get("items").and_then(|v| v.as_array()) {
            let mut ref_targets: Vec<String> = Vec::new();
            for item in items {
                if let Some(uri) = item.get("uri").and_then(|v| v.as_str()) {
                    if let Some(rest) = uri.strip_prefix("cheers:stack/") {
                        let sid = rest.split(['#', '?']).next().unwrap_or("").trim();
                        if !sid.is_empty() {
                            target_stacks.push(sid.to_string());
                        }
                    }
                }
                if let Some(tid) = item.get("id").and_then(|v| v.as_str()) {
                    ref_targets.push(tid.to_string());
                }
            }
            if !ref_targets.is_empty() {
                if let Ok(inherited) = sqlx::query_scalar!(
                    "SELECT DISTINCT stack_id FROM activity_stack_items WHERE channel_id = $1 AND target_id = ANY($2)",
                    channel_id,
                    &ref_targets,
                )
                .fetch_all(db)
                .await
                {
                    target_stacks.extend(inherited);
                }
            }
        }
    }

    if let Ok(active_stacks) = sqlx::query!(
        "SELECT id, title, meta FROM activity_stacks WHERE channel_id = $1 AND status = 'active'",
        channel_id,
    )
    .fetch_all(db)
    .await
    {
        let active_stacks: Vec<(String, String, Value)> = active_stacks
            .into_iter()
            .map(|r| (r.id, r.title, r.meta))
            .collect();
        target_stacks.extend(match_stack_ids_by_text(content, &active_stacks));
    }

    target_stacks.sort();
    target_stacks.dedup();

    let preview: String = content.chars().take(80).collect();
    let mut attached_any = false;
    for stack_id in target_stacks {
        if attach_item(
            db,
            channel_id,
            &stack_id,
            actor_id,
            actor_type,
            AttachItemInput {
                node_kind: "message".to_string(),
                target_id: msg_id.to_string(),
                title_override: if preview.trim().is_empty() {
                    None
                } else {
                    Some(preview.clone())
                },
                meta: None,
                attribution_source: "auto".to_string(),
            },
        )
        .await
        .is_ok()
        {
            attached_any = true;
        }
    }
    attached_any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_meta_patch_updates_and_deletes_keys() {
        let base = json!({ "owner": "alice", "priority": "p1", "obsolete": true });
        let patch = json!({ "priority": "p0", "branch": "feat/stacks", "obsolete": null });
        let merged = merge_meta_object(&base, &patch).unwrap();
        assert_eq!(merged["owner"], "alice");
        assert_eq!(merged["priority"], "p0");
        assert_eq!(merged["branch"], "feat/stacks");
        assert!(merged.get("obsolete").is_none());
    }

    #[test]
    fn match_stack_ids_matches_title_and_tags_deterministically() {
        let stacks = vec![
            (
                "s1".to_string(),
                "Auth Migration".to_string(),
                json!({ "tags": ["oauth", "security"] }),
            ),
            (
                "s2".to_string(),
                "Billing".to_string(),
                json!({ "tags": ["stripe"] }),
            ),
        ];
        let matched = match_stack_ids_by_text("Working on #oauth token refresh today", &stacks);
        assert_eq!(matched, vec!["s1"]);

        let matched2 = match_stack_ids_by_text("Completed Auth Migration rollout", &stacks);
        assert_eq!(matched2, vec!["s1"]);

        let api_stacks = vec![(
            "s3".to_string(),
            "API".to_string(),
            json!({ "tags": ["api"] }),
        )];
        assert!(match_stack_ids_by_text("The capital city", &api_stacks).is_empty());
        assert_eq!(
            match_stack_ids_by_text("Fix the api endpoint", &api_stacks),
            vec!["s3"]
        );
    }
}
