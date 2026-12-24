//! Universal cross-entity Tags / Labels API.
//!
//! Tags live in `tags` (personal when `workspace_id` is null, or workspace-scoped)
//! and attach to any Cheers entity via `tag_links.target_uri` (`cheers:...`).

use axum::{
    extract::{Path, Query, State},
    Extension, Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{api::middleware::Claims, app_state::AppState, errors::AppError};

#[derive(Debug, Serialize)]
pub struct TagDto {
    pub tag_id: String,
    pub uri: String,
    pub owner_user_id: String,
    pub workspace_id: Option<String>,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub link_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct TagLinkDto {
    pub link_id: String,
    pub tag_id: String,
    pub target_uri: String,
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ListTagsQuery {
    pub workspace_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateTagRequest {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTagRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TagTargetRequest {
    pub target_uri: String,
}

#[derive(Debug, Deserialize)]
pub struct TargetQuery {
    pub target_uri: String,
}

#[derive(Debug, Deserialize)]
pub struct BatchTargetsRequest {
    pub target_uris: Vec<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct TagByTargetRow {
    target_uri: String,
    tag_id: String,
    uri: String,
    owner_user_id: String,
    workspace_id: Option<String>,
    name: String,
    color: String,
    description: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    link_count: i64,
}

const MAX_BATCH_TAG_TARGETS: usize = 200;

fn validate_tag_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("tag name is required".into()));
    }
    if name.chars().count() > 64 {
        return Err(AppError::BadRequest(
            "tag name must be 64 characters or fewer".into(),
        ));
    }
    Ok(name.to_string())
}

fn validate_target_uri(raw: &str) -> Result<String, AppError> {
    let uri = raw.trim();
    if uri.is_empty() {
        return Err(AppError::BadRequest("target_uri is required".into()));
    }
    if !uri.starts_with("cheers:") {
        return Err(AppError::BadRequest(
            "target_uri must start with 'cheers:'".into(),
        ));
    }
    Ok(uri.to_string())
}

async fn ensure_tag_access(
    db: &sqlx::PgPool,
    tag_id: &str,
    user_id: &str,
) -> Result<(String, Option<String>), AppError> {
    let row = sqlx::query!(
        "SELECT owner_user_id, workspace_id FROM tags WHERE tag_id = $1",
        tag_id
    )
    .fetch_optional(db)
    .await?;
    let Some(row) = row else {
        return Err(AppError::NotFound);
    };
    let (owner_user_id, workspace_id) = (row.owner_user_id, row.workspace_id);
    if let Some(ref ws_id) = workspace_id {
        let is_member: bool = sqlx::query_scalar!(
            "SELECT EXISTS(
                SELECT 1 FROM workspace_memberships
                WHERE workspace_id = $1 AND user_id = $2 AND status = 'active'
            ) AS \"exists!\"",
            ws_id,
            user_id
        )
        .fetch_one(db)
        .await?;
        if is_member {
            return Ok((owner_user_id, workspace_id));
        }
        return Err(AppError::Forbidden(
            "you do not have access to this tag".into(),
        ));
    }
    if owner_user_id == user_id {
        return Ok((owner_user_id, workspace_id));
    }
    Err(AppError::Forbidden(
        "you do not have access to this tag".into(),
    ))
}

/// GET /api/v1/tags
pub async fn list_tags(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Query(query): Query<ListTagsQuery>,
) -> Result<Json<Value>, AppError> {
    let rows = match query
        .workspace_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(ws_id) => {
            sqlx::query_as!(TagDto, "SELECT t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\", t.owner_user_id, t.workspace_id, t.name, t.color,
                        t.description, t.created_at, t.updated_at,
                        COUNT(tl.link_id)::bigint AS \"link_count!\"
                 FROM tags t
                 LEFT JOIN tag_links tl ON tl.tag_id = t.tag_id
                 WHERE t.workspace_id = $1
                   AND EXISTS (
                        SELECT 1 FROM workspace_memberships wm
                        WHERE wm.workspace_id = t.workspace_id
                          AND wm.user_id = $2 AND wm.status = 'active'
                   )
                 GROUP BY t.tag_id
                 ORDER BY LOWER(t.name) ASC", ws_id.trim(), &claims.sub)
            .fetch_all(&state.db)
            .await?
        }
        None => {
            sqlx::query_as!(TagDto, "SELECT t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\", t.owner_user_id, t.workspace_id, t.name, t.color,
                        t.description, t.created_at, t.updated_at,
                        COUNT(tl.link_id)::bigint AS \"link_count!\"
                 FROM tags t
                 LEFT JOIN tag_links tl ON tl.tag_id = t.tag_id
                 WHERE (t.workspace_id IS NULL AND t.owner_user_id = $1)
                    OR (t.workspace_id IS NOT NULL AND EXISTS (
                        SELECT 1 FROM workspace_memberships wm
                        WHERE wm.workspace_id = t.workspace_id
                          AND wm.user_id = $1 AND wm.status = 'active'
                    ))
                 GROUP BY t.tag_id
                 ORDER BY LOWER(t.name) ASC", &claims.sub)
            .fetch_all(&state.db)
            .await?
        }
    };
    Ok(Json(json!({ "tags": rows })))
}

/// POST /api/v1/tags
pub async fn create_tag(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CreateTagRequest>,
) -> Result<Json<TagDto>, AppError> {
    let name = validate_tag_name(&body.name)?;
    let color = body
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("neutral")
        .to_string();
    let workspace_id = body
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref ws_id) = workspace_id {
        let is_member: bool = sqlx::query_scalar!(
            "SELECT EXISTS(
                SELECT 1 FROM workspace_memberships
                WHERE workspace_id = $1 AND user_id = $2 AND status = 'active'
            ) AS \"exists!\"",
            ws_id,
            &claims.sub
        )
        .fetch_one(&state.db)
        .await?;
        if !is_member {
            return Err(AppError::Forbidden(
                "must be an active workspace member to create workspace tags".into(),
            ));
        }
    }
    let tag_id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(TagDto, "INSERT INTO tags (tag_id, owner_user_id, workspace_id, name, color, description)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING tag_id, 'cheers:tag/' || tag_id AS \"uri!\", owner_user_id, workspace_id, name, color, description,
                   created_at, updated_at, 0::bigint AS \"link_count!\"", &tag_id, &claims.sub, workspace_id.as_deref(), &name, &color, body.description.as_deref())
    .fetch_one(&state.db)
    .await
    .map_err(|err| {
        if let sqlx::Error::Database(ref db_err) = err {
            if db_err.code().as_deref() == Some("23505") {
                return AppError::Conflict("a tag with that name already exists".into());
            }
        }
        AppError::Db(err)
    })?;
    Ok(Json(row))
}

/// PATCH /api/v1/tags/:tag_id
pub async fn update_tag(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(tag_id): Path<String>,
    Json(body): Json<UpdateTagRequest>,
) -> Result<Json<TagDto>, AppError> {
    let (owner_user_id, _ws) = ensure_tag_access(&state.db, &tag_id, &claims.sub).await?;
    if owner_user_id != claims.sub && !crate::api::bots::is_admin(&claims) {
        return Err(AppError::Forbidden("only the tag owner can edit it".into()));
    }
    let name = match body.name.as_deref() {
        Some(raw) => Some(validate_tag_name(raw)?),
        None => None,
    };
    let color = body
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let row = sqlx::query_as!(TagDto, "UPDATE tags t
         SET name = COALESCE($2, t.name),
             color = COALESCE($3, t.color),
             description = COALESCE($4, t.description),
             updated_at = NOW()
         WHERE t.tag_id = $1
         RETURNING t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\", t.owner_user_id, t.workspace_id, t.name, t.color,
                   t.description, t.created_at, t.updated_at,
                   (SELECT COUNT(*)::bigint FROM tag_links tl WHERE tl.tag_id = t.tag_id) AS \"link_count!\"", &tag_id, name, color, body.description)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

/// DELETE /api/v1/tags/:tag_id
pub async fn delete_tag(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(tag_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    let (owner_user_id, _ws) = ensure_tag_access(&state.db, &tag_id, &claims.sub).await?;
    if owner_user_id != claims.sub && !crate::api::bots::is_admin(&claims) {
        return Err(AppError::Forbidden(
            "only the tag owner can delete it".into(),
        ));
    }
    sqlx::query!("DELETE FROM tags WHERE tag_id = $1", &tag_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "tag_id": tag_id, "deleted": true })))
}

/// GET /api/v1/tags/:tag_id/links
pub async fn list_tag_links(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(tag_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    ensure_tag_access(&state.db, &tag_id, &claims.sub).await?;
    let rows = sqlx::query_as!(
        TagLinkDto,
        "SELECT link_id, tag_id, target_uri, created_by, created_at
         FROM tag_links
         WHERE tag_id = $1
         ORDER BY created_at DESC",
        &tag_id
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "tag_id": tag_id, "links": rows })))
}

/// POST /api/v1/tags/:tag_id/links — idempotently attach a CheersUri to a tag.
pub async fn attach_tag(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(tag_id): Path<String>,
    Json(body): Json<TagTargetRequest>,
) -> Result<Json<TagLinkDto>, AppError> {
    ensure_tag_access(&state.db, &tag_id, &claims.sub).await?;
    let target_uri = validate_target_uri(&body.target_uri)?;
    let link_id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(
        TagLinkDto,
        "INSERT INTO tag_links (link_id, tag_id, target_uri, created_by)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (tag_id, target_uri) DO UPDATE SET target_uri = EXCLUDED.target_uri
         RETURNING link_id, tag_id, target_uri, created_by, created_at",
        &link_id,
        &tag_id,
        &target_uri,
        &claims.sub
    )
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

/// DELETE /api/v1/tags/:tag_id/links?target_uri=...
pub async fn detach_tag(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(tag_id): Path<String>,
    Query(query): Query<TargetQuery>,
) -> Result<Json<Value>, AppError> {
    ensure_tag_access(&state.db, &tag_id, &claims.sub).await?;
    let target_uri = validate_target_uri(&query.target_uri)?;
    let result = sqlx::query!(
        "DELETE FROM tag_links WHERE tag_id = $1 AND target_uri = $2",
        &tag_id,
        &target_uri
    )
    .execute(&state.db)
    .await?;
    Ok(Json(json!({
        "tag_id": tag_id,
        "target_uri": target_uri,
        "removed": result.rows_affected() > 0,
    })))
}

/// GET /api/v1/tags/by-target?target_uri=...
pub async fn list_tags_by_target(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Query(query): Query<TargetQuery>,
) -> Result<Json<Value>, AppError> {
    let target_uri = validate_target_uri(&query.target_uri)?;
    let rows = sqlx::query_as!(TagDto, "SELECT t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\", t.owner_user_id, t.workspace_id, t.name, t.color,
                t.description, t.created_at, t.updated_at,
                (SELECT COUNT(*)::bigint FROM tag_links tl2 WHERE tl2.tag_id = t.tag_id) AS \"link_count!\"
         FROM tags t
         JOIN tag_links tl ON tl.tag_id = t.tag_id
         WHERE tl.target_uri = $1
           AND (t.owner_user_id = $2
                OR (t.workspace_id IS NOT NULL AND EXISTS (
                    SELECT 1 FROM workspace_memberships wm
                    WHERE wm.workspace_id = t.workspace_id
                      AND wm.user_id = $2 AND wm.status = 'active'
                )))
         ORDER BY LOWER(t.name) ASC", &target_uri, &claims.sub)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "target_uri": target_uri, "tags": rows })))
}

/// POST /api/v1/tags/by-targets — batch load visible tags for up to 200 CheersUris.
pub async fn list_tags_by_targets(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<BatchTargetsRequest>,
) -> Result<Json<Value>, AppError> {
    if body.target_uris.len() > MAX_BATCH_TAG_TARGETS {
        return Err(AppError::BadRequest(format!(
            "target_uris must contain at most {MAX_BATCH_TAG_TARGETS} entries"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    let mut target_uris = Vec::with_capacity(body.target_uris.len());
    for raw in &body.target_uris {
        let uri = validate_target_uri(raw)?;
        if seen.insert(uri.clone()) {
            target_uris.push(uri);
        }
    }
    let mut tags_by_target: std::collections::HashMap<String, Vec<TagDto>> = target_uris
        .iter()
        .map(|uri| (uri.clone(), Vec::new()))
        .collect();
    if target_uris.is_empty() {
        return Ok(Json(json!({ "tags_by_target": tags_by_target })));
    }

    let rows: Vec<TagByTargetRow> = sqlx::query_as!(TagByTargetRow,
        "SELECT tl.target_uri, t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\",
                t.owner_user_id, t.workspace_id, t.name, t.color,
                t.description, t.created_at, t.updated_at,
                (SELECT COUNT(*)::bigint FROM tag_links tl2 WHERE tl2.tag_id = t.tag_id) AS \"link_count!\"
         FROM tags t
         JOIN tag_links tl ON tl.tag_id = t.tag_id
         WHERE tl.target_uri = ANY($1)
           AND (t.owner_user_id = $2
                OR (t.workspace_id IS NOT NULL AND EXISTS (
                    SELECT 1 FROM workspace_memberships wm
                    WHERE wm.workspace_id = t.workspace_id
                      AND wm.user_id = $2 AND wm.status = 'active'
                )))
         ORDER BY LOWER(t.name) ASC", &target_uris, &claims.sub,
    )
    .fetch_all(&state.db)
    .await?;

    for row in rows {
        tags_by_target
            .entry(row.target_uri)
            .or_default()
            .push(TagDto {
                tag_id: row.tag_id,
                uri: row.uri,
                owner_user_id: row.owner_user_id,
                workspace_id: row.workspace_id,
                name: row.name,
                color: row.color,
                description: row.description,
                link_count: row.link_count,
                created_at: row.created_at,
                updated_at: row.updated_at,
            });
    }

    Ok(Json(json!({ "tags_by_target": tags_by_target })))
}
