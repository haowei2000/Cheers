//! Channel artifact identity and discovery. Storage providers keep their existing
//! write/authorization contracts; the transactional catalog covers every producer.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::{authorize_channel_read, files, fs, Principal, ResourceResult};

#[derive(Serialize)]
struct Artifact {
    artifact_id: String,
    channel_id: String,
    source_kind: String,
    source_id: String,
    title: String,
    path: Option<String>,
    content_type: Option<String>,
    size_bytes: i64,
    version: i64,
    source_version: i64,
    source_status: String,
    // Queries select `*`, so every catalog column needs a field; this one is
    // the trigger's change detector and is not part of the response.
    #[allow(dead_code)]
    #[serde(skip)]
    source_fingerprint: String,
    #[allow(dead_code)]
    #[serde(skip)]
    object_key: Option<String>,
    #[allow(dead_code)]
    #[serde(skip)]
    object_bucket: Option<String>,
    #[allow(dead_code)]
    #[serde(skip)]
    sha256: Option<String>,
    #[allow(dead_code)]
    #[serde(skip)]
    legacy_id: Option<String>,
    internal: bool,
    created_by: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    expires_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
}

/// Which provider holds the content. The catalog's CHECK constraint admits only these.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SourceKind {
    Text,
    Attachment,
}

impl SourceKind {
    fn as_str(self) -> &'static str {
        match self {
            SourceKind::Text => "text",
            SourceKind::Attachment => "attachment",
        }
    }
}

/// Derived on every read, never stored: expiry depends on the current time.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Availability {
    Ready,
    Pending,
    Expired,
    Deleted,
    Failed,
}

impl Availability {
    fn as_str(self) -> &'static str {
        match self {
            Availability::Ready => "ready",
            Availability::Pending => "pending",
            Availability::Expired => "expired",
            Availability::Deleted => "deleted",
            Availability::Failed => "failed",
        }
    }
}

impl Artifact {
    fn kind(&self) -> SourceKind {
        if self.source_kind == SourceKind::Text.as_str() {
            SourceKind::Text
        } else {
            SourceKind::Attachment
        }
    }

    fn availability(&self) -> Availability {
        if self.deleted_at.is_some() {
            Availability::Deleted
        } else if self.expires_at.is_some_and(|at| at <= Utc::now()) {
            Availability::Expired
        } else {
            match self.source_status.as_str() {
                "ready" | "uploaded" | "converted" => Availability::Ready,
                "failed" | "error" => Availability::Failed,
                "expired" => Availability::Expired,
                _ => Availability::Pending,
            }
        }
    }

    fn summary(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("artifact fields serialize");
        value["uri"] = json!(format!("cheers:artifact/{}", self.artifact_id));
        value["availability"] = json!(self.availability());
        value["type"] = json!(super::artifact_views::view_for(
            self.path.as_deref().unwrap_or(&self.title)
        )
        .unwrap_or(if self.kind() == SourceKind::Text {
            "source"
        } else {
            "download"
        }));
        value
    }
}

fn required_uuid(params: &Value, key: &str) -> Result<Uuid, (String, String)> {
    params
        .get(key)
        .and_then(Value::as_str)
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| super::resource_error("INVALID_PARAMS", format!("{key} must be a UUID")))
}

async fn get(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> Result<Artifact, (String, String)> {
    let channel_id = required_uuid(params, "channel_id")?;
    let artifact_id = required_uuid(params, "artifact_id")?;
    authorize_channel_read(db, principal, channel_id).await?;
    sqlx::query_as!(
        Artifact,
        "SELECT * FROM artifacts WHERE channel_id = $1 AND artifact_id = $2",
        channel_id.to_string(),
        artifact_id.to_string()
    )
    .fetch_optional(db)
    .await
    .map_err(super::db_err("artifacts.get"))?
    .ok_or_else(|| super::not_found("artifact"))
}

pub async fn handle_get(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    Ok(get(db, principal, params).await?.summary())
}

/// Legacy links resolve at one boundary; callers never infer identity from a name.
pub async fn handle_resolve(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    use cheers_mcp_server::locator::{parse, Locator};
    let channel_id = required_uuid(params, "channel_id")?;
    authorize_channel_read(db, principal, channel_id).await?;
    // Internal navigation may carry a literal path (including spaces or '#').
    // Do not manufacture a locator and reinterpret filename characters as syntax.
    if let Some(path) = params.get("path").and_then(Value::as_str) {
        if params.get("uri").is_some() {
            return Err(super::resource_error(
                "INVALID_PARAMS",
                "supply path or uri, not both",
            ));
        }
        let mut conn = db
            .acquire()
            .await
            .map_err(super::db_err("artifacts.resolve"))?;
        return for_path(&mut conn, channel_id, path).await;
    }
    let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
    let locator = parse(uri)
        .ok_or_else(|| super::resource_error("INVALID_LOCATOR", "invalid artifact reference"))?;
    let artifact_id = match &locator {
        Locator::Artifact { artifact_id, .. } => Some(artifact_id.as_str()),
        Locator::Canonical(full) => {
            if full.installation.is_some() {
                return Err(super::resource_error(
                    "INVALID_LOCATOR",
                    "federated artifact URIs cannot be resolved locally",
                ));
            }
            match &full.target {
                cheers_interactive_core::cheers_uri::CheersUri::Artifact { id, .. } => {
                    Some(id.as_str())
                }
                _ => None,
            }
        }
        _ => None,
    };
    if let Some(artifact_id) = artifact_id {
        return handle_get(
            db,
            principal,
            &json!({"channel_id":channel_id, "artifact_id":artifact_id}),
        )
        .await;
    }
    let mut conn = db
        .acquire()
        .await
        .map_err(super::db_err("artifacts.resolve"))?;
    match locator {
        Locator::Desk { path, .. } => for_path(&mut conn, channel_id, &path).await,
        Locator::Inbox { file_id } => {
            for_source(&mut conn, channel_id, SourceKind::Attachment, &file_id).await
        }
        _ => Err(super::resource_error(
            "INVALID_LOCATOR",
            "reference does not name a channel artifact",
        )),
    }
}

pub async fn handle_list(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let channel_id = required_uuid(params, "channel_id")?;
    authorize_channel_read(db, principal, channel_id).await?;
    let limit = match params.get("limit") {
        None => 50,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| super::resource_error("INVALID_PARAMS", "limit must be an integer"))?,
    };
    if !(1..=200).contains(&limit) {
        return Err(super::resource_error(
            "INVALID_PARAMS",
            "limit must be between 1 and 200",
        ));
    }
    let before = if params.get("before").is_some_and(|v| !v.is_null()) {
        Some(required_uuid(params, "before")?.to_string())
    } else {
        None
    };
    // Validate the cursor in the same scope, including tombstones so deletion of
    // the last item on a page does not invalidate subsequent pages.
    if let Some(id) = &before {
        get(
            db,
            principal,
            &json!({"channel_id":channel_id, "artifact_id":id}),
        )
        .await?;
    }
    let include_internal = params
        .get("include_internal")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // Filter before pagination, using the same suffix table as the clients.
    let suffixes: Option<Vec<String>> = match params.get("type") {
        None | Some(Value::Null) => None,
        Some(Value::String(kind)) => Some(
            super::artifact_views::VIEWS
                .iter()
                .find(|row| &row.view == kind)
                .ok_or_else(|| {
                    super::resource_error("INVALID_PARAMS", "unknown artifact view type")
                })?
                .suffixes
                .clone(),
        ),
        Some(_) => {
            return Err(super::resource_error(
                "INVALID_PARAMS",
                "type must be a string",
            ))
        }
    };
    let mut rows = sqlx::query_as!(Artifact,
        "SELECT a.* FROM artifacts a WHERE a.channel_id = $1 AND a.deleted_at IS NULL
         AND ($2 OR NOT a.internal)
         AND ($3::text IS NULL OR (a.created_at, a.artifact_id) <
              (SELECT c.created_at, c.artifact_id FROM artifacts c WHERE c.channel_id = $1 AND c.artifact_id = $3))
         AND ($5::text[] IS NULL OR EXISTS (SELECT 1 FROM unnest($5::text[]) AS suffix
              WHERE right(lower(COALESCE(a.path, a.title)), char_length(suffix)) = suffix))
         ORDER BY a.created_at DESC, a.artifact_id DESC LIMIT $4",
        channel_id.to_string(), include_internal, before, limit + 1, suffixes.as_deref()
    ).fetch_all(db).await.map_err(super::db_err("artifacts.list"))?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next_cursor = if more {
        rows.last().map(|a| a.artifact_id.clone())
    } else {
        None
    };
    Ok(
        json!({"artifacts": rows.iter().map(Artifact::summary).collect::<Vec<_>>(), "next_cursor":next_cursor}),
    )
}

pub async fn handle_read(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let artifact = get(db, principal, params).await?;
    if artifact.availability() != Availability::Ready {
        return Err(super::resource_error(
            "ARTIFACT_UNAVAILABLE",
            format!("artifact is {}", artifact.availability().as_str()),
        ));
    }
    let mut content = if artifact.kind() == SourceKind::Text {
        // Honor pinned `version` requests against `artifact_revisions`, and slice
        // optional `start_line` / `end_line` anchors so canonical URIs resolve accurately.
        let requested_version = params
            .get("version")
            .and_then(Value::as_i64)
            .unwrap_or(artifact.version);
        if requested_version < 1 {
            return Err(super::resource_error(
                "INVALID_PARAMS",
                "version must be >= 1",
            ));
        }
        let row = sqlx::query!(
            "SELECT snapshot FROM artifact_revisions WHERE artifact_id = $1 AND version = $2",
            artifact.artifact_id,
            requested_version
        )
        .fetch_optional(db)
        .await
        .map_err(super::db_err("artifacts.read revision"))?
        .ok_or_else(|| {
            super::resource_error(
                "NOT_FOUND",
                format!("artifact revision v{requested_version} not found"),
            )
        })?;
        let snapshot = row.snapshot.ok_or_else(|| {
            super::resource_error(
                "E_STORAGE_UNAVAILABLE",
                "revision provider snapshot is unavailable",
            )
        })?;
        let full_text = snapshot
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("");
        let start_line = params
            .get("start_line")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let end_line = params
            .get("end_line")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let sliced_owned;
        let text = if let Some(start) = start_line {
            let lines: Vec<&str> = full_text.split('\n').collect();
            let lo = start.saturating_sub(1).min(lines.len());
            let hi = end_line.unwrap_or(start).min(lines.len()).max(lo);
            sliced_owned = lines[lo..hi].join("\n");
            sliced_owned.as_str()
        } else {
            full_text
        };
        let service = crate::api::resources::service_id(db)
            .await
            .map_err(|e| super::resource_error("INTERNAL", e.to_string()))?;
        // `uri` is the provider's resource URI, the same one fs.read returns for this file:
        // editor sessions and interaction events match on it. `artifact.uri` is the link.
        json!({"content":text, "version":requested_version, "data":fs::parse_structured(artifact.path.as_deref().unwrap_or(""), full_text),
               "uri":cheers_interactive_core::global_uri::format(&service,"desk",&artifact.source_id,None),
               "kind":"text", "truncated":false})
    } else {
        files::handle_read(db, principal, &json!({"channel_id":artifact.channel_id,
            "file_id":artifact.source_id, "as_base64":params.get("as_base64").and_then(Value::as_bool).unwrap_or(false)})).await?
    };
    content["artifact"] = artifact.summary();
    Ok(content)
}

pub async fn handle_create(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    if params.get("content").and_then(Value::as_str).is_none() {
        return Err(super::resource_error(
            "INVALID_PARAMS",
            "content is required",
        ));
    }
    let mut input = params.clone();
    input["if_version"] = json!(0);
    input["is_dir"] = json!(false);
    let key = super::idempotency::IdempotencyKey::from_params(
        principal,
        "channel.artifacts.create",
        params,
    )?;
    fs::write_with_idempotency(db, principal, &input, key).await
}

/// Binary content has no text provider: delivery stores an attachment, and the
/// response carries the artifact the catalog trigger created in the same transaction.
pub async fn handle_deliver(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    files::handle_create(db, principal, params).await
}

pub async fn handle_update(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    mutate(db, principal, params, false).await
}

pub async fn handle_patch(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    mutate(db, principal, params, true).await
}

/// An available text artifact at the caller's `if_version`. The provider rechecks
/// both source identity and version under its row lock.
async fn editable(
    db: &PgPool,
    principal: &Principal,
    params: &Value,
) -> Result<Artifact, (String, String)> {
    let artifact = get(db, principal, params).await?;
    let expected = params
        .get("if_version")
        .and_then(Value::as_i64)
        .ok_or_else(|| super::resource_error("INVALID_PARAMS", "if_version is required"))?;
    if artifact.availability() != Availability::Ready || artifact.kind() != SourceKind::Text {
        return Err(super::resource_error(
            "ARTIFACT_NOT_EDITABLE",
            "only available text artifacts can be edited",
        ));
    }
    if expected != artifact.version {
        return Err(super::resource_error(
            "VERSION_CONFLICT",
            format!("current artifact version is {}", artifact.version),
        ));
    }
    Ok(artifact)
}

async fn mutate(db: &PgPool, principal: &Principal, params: &Value, patch: bool) -> ResourceResult {
    let artifact = editable(db, principal, params).await?;
    // A concurrent rename or delete/recreate must not redirect this ID-based edit.
    let mut input = json!({"channel_id":artifact.channel_id, "path":artifact.path,
        "if_version":artifact.source_version, "expected_file_id":artifact.source_id});
    if patch {
        input["ops"] = params.get("ops").cloned().unwrap_or(Value::Null);
        fs::handle_patch(db, principal, &input).await
    } else {
        input["content"] = json!(params
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| super::resource_error("INVALID_PARAMS", "content is required"))?);
        fs::handle_write(db, principal, &input).await
    }
}

/// Delete a text artifact. Attachments have no delete path yet; they expire.
pub async fn handle_delete(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let artifact = editable(db, principal, params).await?;
    fs::rm_file(
        db,
        principal,
        &json!({"channel_id":artifact.channel_id, "path":artifact.path,
            "expected_file_id":artifact.source_id, "if_version":artifact.source_version}),
    )
    .await?;
    committed_artifact(db, principal, params).await
}

/// Move a text artifact to `new_path`. Its ID survives the move.
pub async fn handle_rename(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let new_path = params
        .get("new_path")
        .and_then(Value::as_str)
        .ok_or_else(|| super::resource_error("INVALID_PARAMS", "new_path is required"))?;
    let artifact = editable(db, principal, params).await?;
    fs::mv_file(
        db,
        principal,
        &json!({"channel_id":artifact.channel_id, "from":artifact.path, "to":new_path,
            "expected_file_id":artifact.source_id, "if_version":artifact.source_version}),
    )
    .await?;
    committed_artifact(db, principal, params).await
}

/// The provider committed; report the catalog row it produced, as create/update do.
async fn committed_artifact(db: &PgPool, principal: &Principal, params: &Value) -> ResourceResult {
    let artifact = get(db, principal, params).await?;
    Ok(json!({"channel_id": artifact.channel_id, "artifact": artifact.summary()}))
}

pub(super) async fn for_path(
    db: &mut sqlx::PgConnection,
    channel_id: Uuid,
    path: &str,
) -> ResourceResult {
    let artifact = sqlx::query_as!(Artifact,
        "SELECT * FROM artifacts WHERE channel_id = $1 AND source_kind = 'text' AND path = $2 AND deleted_at IS NULL",
        channel_id.to_string(), path
    ).fetch_optional(db).await.map_err(super::db_err("artifacts.path"))?
        .ok_or_else(|| super::not_found("artifact"))?;
    Ok(artifact.summary())
}

/// Resolve a producer's provider identity once, at the boundary. All callers
/// receive the canonical artifact instead of inventing a Desk/Inbox reference.
pub(super) async fn for_source(
    db: &mut sqlx::PgConnection,
    channel_id: Uuid,
    source_kind: SourceKind,
    source_id: &str,
) -> ResourceResult {
    let artifact = sqlx::query_as!(
        Artifact,
        "SELECT * FROM artifacts WHERE channel_id = $1 AND source_kind = $2 AND source_id = $3",
        channel_id.to_string(),
        source_kind.as_str(),
        source_id
    )
    .fetch_optional(db)
    .await
    .map_err(super::db_err("artifacts.source"))?
    .ok_or_else(|| super::not_found("artifact"))?;
    Ok(artifact.summary())
}
