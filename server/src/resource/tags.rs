//! Cross-entity `tags.*` resource verbs backing MCP tools (`tag_list`,
//! `tag_create`, `tag_attach`, `tag_detach`, `tag_items`, `tag_by_target`).

use crate::api::tags::{TagDto, TagLinkDto};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::{db_err, resource_error, Principal, PrincipalType, ResourceResult};

async fn resolve_acting_user_id(
    _db: &PgPool,
    principal: &Principal,
) -> Result<String, (String, String)> {
    match principal.principal_type {
        PrincipalType::User => Ok(principal.principal_id.to_string()),
        PrincipalType::Bot => Err(resource_error(
            "PERMISSION_DENIED",
            "bot tag operations require an explicit user delegation grant",
        )),
    }
}

fn require_str<'a>(params: &'a Value, key: &str) -> Result<&'a str, (String, String)> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| resource_error("BAD_REQUEST", &format!("{key} is required")))
}

fn require_cheers_uri<'a>(params: &'a Value, key: &str) -> Result<&'a str, (String, String)> {
    let uri = require_str(params, key)?;
    if !uri.starts_with("cheers:") {
        return Err(resource_error(
            "BAD_REQUEST",
            &format!("{key} must start with 'cheers:'"),
        ));
    }
    Ok(uri)
}

async fn ensure_workspace_member(
    db: &PgPool,
    workspace_id: &str,
    user_id: &str,
) -> Result<(), (String, String)> {
    let is_member: bool = sqlx::query_scalar!(
        "SELECT EXISTS(
            SELECT 1 FROM workspace_memberships
            WHERE workspace_id = $1 AND user_id = $2 AND status = 'active'
        ) AS \"exists!\"",
        workspace_id,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(db_err("tags"))?;
    if !is_member {
        return Err(resource_error(
            "PERMISSION_DENIED",
            "not an active member of this workspace",
        ));
    }
    Ok(())
}

async fn ensure_tag_access(
    db: &PgPool,
    tag_id: &str,
    user_id: &str,
) -> Result<(), (String, String)> {
    let row = sqlx::query!(
        "SELECT owner_user_id, workspace_id FROM tags WHERE tag_id = $1",
        tag_id
    )
    .fetch_optional(db)
    .await
    .map_err(db_err("tags"))?;
    let Some(row) = row else {
        return Err(resource_error("NOT_FOUND", "tag not found"));
    };
    let (owner_user_id, workspace_id) = (row.owner_user_id, row.workspace_id);
    if let Some(ws_id) = workspace_id {
        return ensure_workspace_member(db, &ws_id, user_id).await;
    }
    if owner_user_id == user_id {
        return Ok(());
    }
    Err(resource_error("PERMISSION_DENIED", "no access to this tag"))
}

pub async fn handle_list(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let user_id = resolve_acting_user_id(db, principal).await?;
    let ws = params
        .get("workspace_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let rows = match ws {
        Some(ws_id) => sqlx::query_as!(TagDto, "SELECT t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\", t.owner_user_id, t.workspace_id, t.name, t.color,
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
                 ORDER BY LOWER(t.name) ASC", ws_id, &user_id)
        .fetch_all(db)
        .await
        .map_err(db_err("tags"))?,
        None => sqlx::query_as!(TagDto, "SELECT t.tag_id, 'cheers:tag/' || t.tag_id AS \"uri!\", t.owner_user_id, t.workspace_id, t.name, t.color,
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
                 ORDER BY LOWER(t.name) ASC", &user_id)
        .fetch_all(db)
        .await
        .map_err(db_err("tags"))?,
    };
    Ok(json!({ "tags": rows }))
}

pub async fn handle_create(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let user_id = resolve_acting_user_id(db, principal).await?;
    let name = require_str(params, "name")?;
    if name.chars().count() > 64 {
        return Err(resource_error(
            "BAD_REQUEST",
            "tag name must be <= 64 chars",
        ));
    }
    let color = params
        .get("color")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("neutral");
    let description = params.get("description").and_then(Value::as_str);
    let workspace_id = params
        .get("workspace_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(ws_id) = workspace_id {
        ensure_workspace_member(db, ws_id, &user_id).await?;
    }
    let tag_id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(TagDto, "INSERT INTO tags (tag_id, owner_user_id, workspace_id, name, color, description)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING tag_id, 'cheers:tag/' || tag_id AS \"uri!\", owner_user_id, workspace_id, name, color, description,
                   created_at, updated_at, 0::bigint AS \"link_count!\"", &tag_id, &user_id, workspace_id, name, color, description)
    .fetch_one(db)
    .await
    .map_err(|err| {
        if let sqlx::Error::Database(ref db_err_val) = err {
            if db_err_val.code().as_deref() == Some("23505") {
                return resource_error("CONFLICT", "a tag with that name already exists");
            }
        }
        db_err("tags")(err)
    })?;
    Ok(json!(row))
}

pub async fn handle_attach(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let user_id = resolve_acting_user_id(db, principal).await?;
    let tag_id = require_str(params, "tag_id")?;
    let target_uri = require_cheers_uri(params, "target_uri")?;
    ensure_tag_access(db, tag_id, &user_id).await?;
    let link_id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(
        TagLinkDto,
        "INSERT INTO tag_links (link_id, tag_id, target_uri, created_by)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (tag_id, target_uri) DO UPDATE SET target_uri = EXCLUDED.target_uri
         RETURNING link_id, tag_id, target_uri, created_by, created_at",
        &link_id,
        tag_id,
        target_uri,
        &user_id
    )
    .fetch_one(db)
    .await
    .map_err(db_err("tags"))?;
    Ok(json!(row))
}

pub async fn handle_detach(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let user_id = resolve_acting_user_id(db, principal).await?;
    let tag_id = require_str(params, "tag_id")?;
    let target_uri = require_cheers_uri(params, "target_uri")?;
    ensure_tag_access(db, tag_id, &user_id).await?;
    let res = sqlx::query!(
        "DELETE FROM tag_links WHERE tag_id = $1 AND target_uri = $2",
        tag_id,
        target_uri
    )
    .execute(db)
    .await
    .map_err(db_err("tags"))?;
    Ok(json!({
        "tag_id": tag_id,
        "target_uri": target_uri,
        "removed": res.rows_affected() > 0,
    }))
}

pub async fn handle_items(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let user_id = resolve_acting_user_id(db, principal).await?;
    let tag_id = require_str(params, "tag_id")?;
    ensure_tag_access(db, tag_id, &user_id).await?;
    let rows = sqlx::query_as!(
        TagLinkDto,
        "SELECT link_id, tag_id, target_uri, created_by, created_at
         FROM tag_links
         WHERE tag_id = $1
         ORDER BY created_at DESC",
        tag_id
    )
    .fetch_all(db)
    .await
    .map_err(db_err("tags"))?;
    Ok(json!({ "tag_id": tag_id, "links": rows }))
}

pub async fn handle_by_target(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> ResourceResult {
    let user_id = resolve_acting_user_id(db, principal).await?;
    let target_uri = require_cheers_uri(params, "target_uri")?;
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
         ORDER BY LOWER(t.name) ASC", target_uri, &user_id)
    .fetch_all(db)
    .await
    .map_err(db_err("tags"))?;
    Ok(json!({ "target_uri": target_uri, "tags": rows }))
}
