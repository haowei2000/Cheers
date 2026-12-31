//! Versioned ProtoJSON submission boundary. v1 decoding remains unchanged.
use crate::{
    api::middleware::Claims,
    app_state::AppState,
    domain::{
        message_submissions::{self, Admission},
        messages::CreateMessageParams,
    },
    errors::AppError,
};
use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use cheers_contracts::{chat::v2 as wire, protojson};
use serde_json::{json, Value};
use uuid::Uuid;

pub const MAX_REQUEST_BYTES: usize = 256 * 1024;

/// Also wrap authentication, extraction and timeout errors for v2. This layer
/// sits outside the authenticated router and inside CORS/request-id layers.
pub async fn error_envelopes(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let v2 = request.uri().path().starts_with("/api/v2/");
    let response = next.run(request).await;
    if !v2 || response.status().is_success() {
        return response;
    }
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 64 * 1024)
        .await
        .unwrap_or_default();
    if serde_json::from_slice::<Value>(&bytes)
        .ok()
        .is_some_and(|v| v.get("error").is_some())
    {
        return Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    let code = match parts.status.as_u16() {
        400 | 422 => "INVALID_ARGUMENT",
        401 => "UNAUTHENTICATED",
        403 => "PERMISSION_DENIED",
        404 => "NOT_FOUND",
        405 => "METHOD_NOT_ALLOWED",
        408 | 504 => "UNAVAILABLE",
        409 => "CONFLICT",
        413 => "PAYLOAD_TOO_LARGE",
        415 => "UNSUPPORTED_MEDIA_TYPE",
        429 => "RATE_LIMITED",
        503 => "UNAVAILABLE",
        _ => "INTERNAL",
    };
    let mut response = Error {
        status: parts.status,
        code,
        field: String::new(),
        reason: code,
        retry_after: None,
        ai_disclosures: Vec::new(),
    }
    .into_response();
    if let Some(value) = parts.headers.get(axum::http::header::RETRY_AFTER) {
        response
            .headers_mut()
            .insert(axum::http::header::RETRY_AFTER, value.clone());
    }
    response
}

#[derive(Debug)]
pub struct Error {
    pub status: StatusCode,
    pub code: &'static str,
    pub field: String,
    pub reason: &'static str,
    pub retry_after: Option<u64>,
    pub ai_disclosures: Vec<wire::AiDataDisclosure>,
}
impl Error {
    fn invalid(field: impl Into<String>, reason: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "INVALID_ARGUMENT",
            field: field.into(),
            reason,
            retry_after: None,
            ai_disclosures: Vec::new(),
        }
    }
    fn limit(field: impl Into<String>) -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            code: "PAYLOAD_TOO_LARGE",
            field: field.into(),
            reason: "SIZE_LIMIT_EXCEEDED",
            retry_after: None,
            ai_disclosures: Vec::new(),
        }
    }
    fn outcome(code: &'static str, status: StatusCode) -> Self {
        Self {
            status,
            code,
            field: "submission_id".into(),
            reason: code,
            retry_after: None,
            ai_disclosures: Vec::new(),
        }
    }
}
impl From<AppError> for Error {
    fn from(error: AppError) -> Self {
        let ai_disclosures = match &error {
            AppError::PreconditionRequired(raw) => serde_json::from_str::<Value>(raw)
                .ok()
                .filter(|value| value["code"] == "ai_consent_required")
                .and_then(|value| value["disclosures"].as_array().cloned())
                .unwrap_or_default()
                .into_iter()
                .map(|value| wire::AiDataDisclosure {
                    bot_id: value["bot_id"].as_str().unwrap_or_default().into(),
                    bot_name: value["bot_name"].as_str().unwrap_or_default().into(),
                    provider_name: value["provider_name"].as_str().map(String::from),
                    privacy_url: value["privacy_url"].as_str().map(String::from),
                    data_use: value["data_use"].as_str().map(String::from),
                    policy_version: value["policy_version"].as_str().unwrap_or_default().into(),
                })
                .collect(),
            _ => Vec::new(),
        };
        let retry_after = match &error {
            AppError::TooManyRequests { retry_after_secs } => Some(*retry_after_secs),
            _ => None,
        };
        let (status, code) = match error {
            AppError::SubmissionBotUnavailable => (StatusCode::CONFLICT, "BOT_UNAVAILABLE"),
            AppError::SubmissionReplyUnavailable => (StatusCode::NOT_FOUND, "REPLY_UNAVAILABLE"),
            AppError::SubmissionReferenceUnavailable => {
                (StatusCode::FORBIDDEN, "REFERENCE_UNAVAILABLE")
            }
            AppError::Unauthorized(_) => (StatusCode::UNAUTHORIZED, "UNAUTHENTICATED"),
            AppError::Forbidden(_) => (StatusCode::FORBIDDEN, "PERMISSION_DENIED"),
            AppError::NotFound => (StatusCode::NOT_FOUND, "NOT_FOUND"),
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "INVALID_ARGUMENT"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "CONFLICT"),
            AppError::PreconditionRequired(_) => {
                (StatusCode::PRECONDITION_REQUIRED, "PRECONDITION_REQUIRED")
            }
            AppError::PayloadTooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, "PAYLOAD_TOO_LARGE"),
            AppError::TooManyRequests { .. } => (StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED"),
            AppError::ServiceUnavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, "UNAVAILABLE"),
            AppError::Db(ref error) if matches!(error,sqlx::Error::Database(db) if db.is_unique_violation()) => {
                (StatusCode::CONFLICT, "CONFLICT")
            }
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL"),
        };
        let code = if ai_disclosures.is_empty() {
            code
        } else {
            "AI_CONSENT_REQUIRED"
        };
        Self {
            status,
            code,
            field: String::new(),
            reason: code,
            retry_after,
            ai_disclosures,
        }
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let envelope = wire::ErrorEnvelope {
            error: Some(wire::ApiError {
                code: self.code.into(),
                ai_disclosures: self.ai_disclosures,
                message: match self.code {
                    "AI_CONSENT_REQUIRED" => {
                        "Review the external AI data notice before sending this message."
                    }
                    "BOT_UNAVAILABLE" => {
                        "A mentioned bot is offline or not ready. Edit the mention or retry later."
                    }
                    "REPLY_UNAVAILABLE" => {
                        "The reply target is unavailable. Remove the reply and send again."
                    }
                    "REFERENCE_UNAVAILABLE" => "Remove the unavailable reference and send again.",
                    "INTERNAL" => "The request could not be completed.",
                    "INVALID_ARGUMENT" => "The request contains an invalid field.",
                    "PAYLOAD_TOO_LARGE" => "The request exceeds a size limit.",
                    "SUBMISSION_UNKNOWN" => {
                        "No committed receipt is visible. This does not prove submission failed."
                    }
                    "SUBMISSION_EXPIRED" => "This submission ID cannot be admitted as a new send.",
                    "SUBMISSION_DELETED" => "The original message was deleted.",
                    "IDEMPOTENCY_CONFLICT" => "This submission ID was used for different input.",
                    _ => "The requested operation is unavailable.",
                }
                .into(),
                violations: if self.field.is_empty() {
                    vec![]
                } else {
                    vec![wire::FieldViolation {
                        field: self.field,
                        reason: self.reason.into(),
                    }]
                },
            }),
        };
        let mut response = (
            self.status,
            Json(protojson::to_value(&envelope).expect("generated error is serializable")),
        )
            .into_response();
        if let Some(seconds) = self.retry_after {
            if let Ok(value) = seconds.to_string().parse() {
                response
                    .headers_mut()
                    .insert(axum::http::header::RETRY_AFTER, value);
            }
        }
        response
    }
}

fn uuid(value: &str, field: &str) -> Result<Uuid, Error> {
    Uuid::parse_str(value).map_err(|_| Error::invalid(field, "INVALID_UUID"))
}
fn optional_uuid(value: &Option<String>, field: &str) -> Result<Option<Uuid>, Error> {
    value.as_ref().map(|v| uuid(v, field)).transpose()
}
fn json_text(text: &str, field: &str, maximum: usize) -> Result<Value, Error> {
    if text.len() > maximum {
        return Err(Error::limit(field));
    }
    let value: Value =
        serde_json::from_str(text).map_err(|_| Error::invalid(field, "INVALID_JSON"))?;
    fn depth(value: &Value) -> usize {
        match value {
            Value::Array(values) => 1 + values.iter().map(depth).max().unwrap_or(0),
            Value::Object(values) => 1 + values.values().map(depth).max().unwrap_or(0),
            _ => 0,
        }
    }
    if depth(&value) > 32 {
        return Err(Error::invalid(field, "NESTING_LIMIT_EXCEEDED"));
    }
    Ok(value)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<(wire::SendMessageRequest, String), Error> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(Error::limit("request"));
    }
    let raw: Value =
        serde_json::from_slice(bytes).map_err(|_| Error::invalid("request", "INVALID_JSON"))?;
    for field in [
        "submission_id",
        "session_id",
        "reply_to_msg_id",
        "turn_profile",
        "context_prompt",
        "file_ids",
        "mention_ids",
        "mention_names",
        "context_refs",
        "extensions",
        "turn_permissions",
        "interaction",
    ] {
        if raw.get(field).is_some_and(Value::is_null) {
            return Err(Error::invalid(field, "NULL_NOT_ALLOWED"));
        }
    }
    let request: wire::SendMessageRequest =
        protojson::from_value(raw).map_err(|_| Error::invalid("request", "INVALID_PROTOJSON"))?;
    let id = uuid(&request.submission_id, "submission_id")?;
    if id.get_version_num() != 7 || id.get_variant() != uuid::Variant::RFC4122 {
        return Err(Error::invalid("submission_id", "UUIDV7_REQUIRED"));
    }
    optional_uuid(&request.session_id, "session_id")?;
    optional_uuid(&request.reply_to_msg_id, "reply_to_msg_id")?;
    for id in &request.file_ids {
        uuid(id, "file_ids")?;
    }
    for id in &request.mention_ids {
        uuid(id, "mention_ids")?;
    }
    if request
        .context_prompt
        .as_ref()
        .is_some_and(|s| s.len() > 16 * 1024)
    {
        return Err(Error::limit("context_prompt"));
    }
    if request.context_refs.len() > 16 {
        return Err(Error::limit("context_refs"));
    }
    if request.extensions.len() > 8 {
        return Err(Error::limit("extensions"));
    }
    let mut total = 0;
    for (i, ext) in request.extensions.iter().enumerate() {
        json_text(
            &ext.payload_json,
            &format!("extensions[{i}].payload_json"),
            16 * 1024,
        )?;
        total += ext.payload_json.len();
    }
    if total > 64 * 1024 {
        return Err(Error::limit("extensions"));
    }
    // No v2 extension handler is registered yet. Never silently discard one.
    if !request.extensions.is_empty() {
        return Err(Error::invalid(
            "extensions[0].namespace",
            "UNSUPPORTED_NAMESPACE",
        ));
    }
    if let Some(wire::send_message_request::Body::Text(text)) = &request.body {
        if text.content.trim().is_empty() {
            return Err(Error::invalid("text.content", "EMPTY_CONTENT"));
        }
        if text.content.len() > 64 * 1024 {
            return Err(Error::limit("text.content"));
        }
    } else if let Some(wire::send_message_request::Body::Forward(forward)) = &request.body {
        uuid(&forward.source_channel_id, "forward.source_channel_id")?;
        optional_uuid(&forward.source_workspace_id, "forward.source_workspace_id")?;
        if forward.message_ids.is_empty()
            || forward.message_ids.len() > 100
            || forward
                .message_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != forward.message_ids.len()
        {
            return Err(Error::invalid(
                "forward.message_ids",
                "DISTINCT_ITEMS_1_TO_100_REQUIRED",
            ));
        }
        for id in &forward.message_ids {
            uuid(id, "forward.message_ids")?;
        }
    } else {
        return Err(Error::invalid("body", "BODY_REQUIRED"));
    }
    let canonical = protojson::to_value(&request)
        .map_err(|_| Error::invalid("request", "INVALID_PROTOJSON"))?;
    let fingerprint = crate::infra::crypto::json_fingerprint(&canonical, &["submission_id"]);
    Ok((request, fingerprint))
}

pub async fn send(
    State(state): State<AppState>,
    Extension(claims): Extension<crate::api::middleware::Claims>,
    Path(channel): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Error> {
    if !headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| {
            s.split(';')
                .next()
                .is_some_and(|s| s.trim() == "application/json")
        })
    {
        return Err(Error::outcome(
            "UNSUPPORTED_MEDIA_TYPE",
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ));
    }
    let bytes = body.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Error::limit("request")
        } else {
            Error::invalid("request", "INVALID_BODY")
        }
    })?;
    let (request, fingerprint) = decode(&bytes)?;
    let channel = uuid(&channel, "channel_id")?;
    let account = uuid(&claims.sub, "account_id")?;
    let id = uuid(&request.submission_id, "submission_id")?;
    let _admission = state
        .submission_admissions
        .acquire()
        .await
        .map_err(|_| Error::outcome("UNAVAILABLE", StatusCode::SERVICE_UNAVAILABLE))?;
    let receipt = match message_submissions::admit(&state.db, account, channel, id, fingerprint)
        .await?
    {
        Admission::Replay(receipt) => return Ok((StatusCode::OK, Json(receipt)).into_response()),
        Admission::Conflict => {
            return Err(Error::outcome("IDEMPOTENCY_CONFLICT", StatusCode::CONFLICT))
        }
        Admission::Deleted => return Err(Error::outcome("SUBMISSION_DELETED", StatusCode::GONE)),
        Admission::Expired => return Err(Error::outcome("SUBMISSION_EXPIRED", StatusCode::GONE)),
        Admission::Future => return Err(Error::invalid("submission_id", "CLIENT_CLOCK_AHEAD")),
        Admission::New(pending) => {
            let (params, policy) = command(&state, account, channel, &request).await?;
            crate::domain::messages::create_message_with_submission(
                &state.db,
                &state.fanout,
                &state.stream_registry,
                &state.bot_locator,
                params,
                policy,
                pending,
            )
            .await?;
            checked_receipt(&state.db, account, channel, id).await?
        }
    };
    if receipt.get("deleted") == Some(&Value::Bool(true)) {
        return Err(Error::outcome("SUBMISSION_DELETED", StatusCode::GONE));
    }
    Ok((StatusCode::CREATED, Json(receipt)).into_response())
}

pub async fn lookup(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel, id)): Path<(String, String)>,
) -> Result<Response, Error> {
    let account = uuid(&claims.sub, "account_id")?;
    let channel = uuid(&channel, "channel_id")?;
    let id = uuid(&id, "submission_id")?;
    if id.get_version_num() != 7 || id.get_variant() != uuid::Variant::RFC4122 {
        return Err(Error::invalid("submission_id", "UUIDV7_REQUIRED"));
    }
    let receipt = checked_receipt(&state.db, account, channel, id).await?;
    if receipt.get("deleted") == Some(&Value::Bool(true)) {
        return Err(Error::outcome("SUBMISSION_DELETED", StatusCode::GONE));
    }
    Ok(Json(receipt).into_response())
}

async fn checked_receipt(
    db: &sqlx::PgPool,
    account: Uuid,
    channel: Uuid,
    id: Uuid,
) -> Result<Value, Error> {
    use message_submissions::Lookup;
    match message_submissions::lookup(db, account, channel, id).await? {
        Lookup::Found(receipt) => Ok(receipt),
        Lookup::Expired => Err(Error::outcome("SUBMISSION_EXPIRED", StatusCode::GONE)),
        Lookup::Future => Err(Error::invalid("submission_id", "CLIENT_CLOCK_AHEAD")),
        Lookup::Unknown => Err(Error::outcome("SUBMISSION_UNKNOWN", StatusCode::NOT_FOUND)),
    }
}

async fn command(
    state: &AppState,
    account: Uuid,
    channel: Uuid,
    request: &wire::SendMessageRequest,
) -> Result<
    (
        CreateMessageParams,
        crate::domain::bot_execution::authorization::TurnPolicy,
    ),
    Error,
> {
    use crate::domain::bot_execution::authorization::{Permissions, TurnPolicy, TurnProfile};
    let profile: TurnProfile =
        serde_json::from_value(json!(request.turn_profile.as_deref().unwrap_or("default")))
            .map_err(|_| Error::invalid("turn_profile", "UNKNOWN_PROFILE"))?;
    let permissions: Option<Permissions> = request
        .turn_permissions
        .as_ref()
        .map(|p| {
            serde_json::from_value(json!(p.entries))
                .map_err(|_| Error::invalid("turn_permissions", "INVALID_POLICY"))
        })
        .transpose()?;
    let policy = TurnPolicy::new(profile, permissions)?;
    let (content, msg_type, content_data) = match request.body.as_ref().expect("decoded body") {
        wire::send_message_request::Body::Text(body) => (body.content.clone(), None, None),
        wire::send_message_request::Body::Forward(body) => {
            let data = json!({"forward":{"source_channel_id":body.source_channel_id,
                "source_workspace_id":body.source_workspace_id,"items":body.message_ids.iter().map(|id|json!({"msg_id":id})).collect::<Vec<_>>()}});
            let (text, snapshot) =
                super::messages::resolve_forward(&state.db, account, &data).await?;
            (text, Some("forward".to_string()), Some(snapshot))
        }
    };
    let mut items = Vec::new();
    for (i, reference) in request.context_refs.iter().enumerate() {
        let field = format!("context_refs[{i}]");
        if reference
            .label
            .as_ref()
            .is_some_and(|l| l.chars().count() > 200)
        {
            return Err(Error::limit(format!("{field}.label")));
        }
        let (verb, params, raw) = match reference.target.as_ref() {
            Some(wire::context_reference::Target::Read(read)) => {
                let params = json_text(
                    &read.params_json,
                    &format!("{field}.read.params_json"),
                    8000,
                )?;
                if !params.is_object() {
                    return Err(Error::invalid(&field, "PARAMS_OBJECT_REQUIRED"));
                }
                (read.verb.clone(), params, Some(read.params_json.clone()))
            }
            Some(wire::context_reference::Target::Uri(uri)) => {
                let parsed = cheers_mcp_server::locator::parse(uri)
                    .ok_or_else(|| Error::invalid(&field, "UNSUPPORTED_URI"))?;
                let (verb, params) =
                    cheers_mcp_server::locator::resolve(&parsed, &channel.to_string())
                        .map_err(|_| Error::invalid(&field, "UNSUPPORTED_URI"))?;
                (verb.to_string(), params, None)
            }
            None => return Err(Error::invalid(&field, "TARGET_REQUIRED")),
        };
        if !crate::domain::context_bundle::is_human_verb(&verb) {
            return Err(Error::invalid(&field, "READ_OPERATION_REQUIRED"));
        }
        let result = crate::resource::dispatch_user(
            &state.db,
            account,
            &json!({"req_id":"v2-reference-check","resource":verb,"params":params}),
            &state.bot_locator,
        )
        .await;
        if result["ok"] != true {
            return Err(Error {
                status: StatusCode::FORBIDDEN,
                code: "REFERENCE_UNAVAILABLE",
                field,
                reason: "REFERENCE_UNAVAILABLE",
                retry_after: None,
                ai_disclosures: Vec::new(),
            });
        }
        let mut item = json!({"verb":verb,"params":params});
        if let Some(raw) = raw {
            item["params_json"] = json!(raw);
        }
        if let Some(label) = &reference.label {
            item["label"] = json!(label);
        }
        items.push(item);
    }
    let mut bundle = json!({"origin":"human","items":items});
    if let Some(prompt) = &request.context_prompt {
        bundle["prompt"] = json!(prompt);
    }
    if let Some(action) = &request.interaction {
        let input = json_text(&action.input_json, "interaction.input_json", 20_000)?;
        let event = json!({"v":1,"sourceUri":action.source_uri,"sourceVersion":action.source_version,
            "surfaceId":action.surface_id,"componentId":action.component_id,"actionId":action.action_id,
            "botId":action.bot_id,"invocationId":action.invocation_id,"input":input});
        cheers_mcp_server::interactive::validate_interaction(&event)
            .map_err(|_| Error::invalid("interaction", "INVALID_INTERACTION"))?;
        bundle["interaction"] = event;
    }
    Ok((
        CreateMessageParams {
            user_id: account,
            channel_id: channel,
            content,
            msg_type,
            content_data,
            reply_to_msg_id: optional_uuid(&request.reply_to_msg_id, "reply_to_msg_id")?,
            session_id: optional_uuid(&request.session_id, "session_id")?,
            file_ids: request.file_ids.clone(),
            mention_ids: request
                .mention_ids
                .iter()
                .map(|id| uuid(id, "mention_ids"))
                .collect::<Result<_, _>>()?,
            mention_names: request.mention_names.clone(),
            context_bundle: Some(bundle),
            msg_id: None,
        },
        policy,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"submission_id":"019b0000-0000-7000-8000-000000000001","text":{"content":"Hello"}})
    }
    fn parse(value: Value) -> Result<(wire::SendMessageRequest, String), Error> {
        decode(&serde_json::to_vec(&value).unwrap())
    }
    #[test]
    fn v2_request_validation_and_optional_presence() {
        let (_, absent) = parse(request()).unwrap();
        let mut present = request();
        present["context_prompt"] = json!("");
        let (decoded, present_hash) = parse(present).unwrap();
        assert_eq!(decoded.context_prompt, Some(String::new()));
        assert_ne!(absent, present_hash);
        let mut null = request();
        null["context_prompt"] = Value::Null;
        assert_eq!(parse(null).unwrap_err().reason, "NULL_NOT_ALLOWED");
        let mut invalid = request();
        invalid["submission_id"] = json!(Uuid::new_v4());
        assert_eq!(parse(invalid).unwrap_err().reason, "UUIDV7_REQUIRED");
        let mut invalid = request();
        invalid["text"]["content"] = json!(" ");
        assert_eq!(parse(invalid).unwrap_err().reason, "EMPTY_CONTENT");
        let mut invalid = request();
        invalid["text"]["content"] = json!("a".repeat(64 * 1024 + 1));
        assert_eq!(
            parse(invalid).unwrap_err().status,
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let mut invalid = request();
        invalid["context_refs"] = json!(vec![json!({"uri":"cheers:plan"}); 17]);
        assert_eq!(parse(invalid).unwrap_err().field, "context_refs");
        let mut invalid = request();
        invalid["extensions"] =
            json!([{"namespace":"unknown.example","schema_version":"1","payload_json":"{}"}]);
        assert_eq!(parse(invalid).unwrap_err().reason, "UNSUPPORTED_NAMESPACE");
        let mut invalid = request();
        invalid["forward"] = json!({"source_channel_id":Uuid::new_v4()});
        assert_eq!(parse(invalid).unwrap_err().reason, "INVALID_PROTOJSON");
    }
    #[test]
    fn v2_fingerprint_covers_context_content_and_policy() {
        let (_, original) = parse(request()).unwrap();
        for (field, value) in [
            ("context_prompt", json!("Extra prompt")),
            ("turn_profile", json!("safe")),
            ("turn_permissions", json!({"entries":{"filesystem":"read"}})),
        ] {
            let mut changed = request();
            changed[field] = value;
            assert_ne!(original, parse(changed).unwrap().1);
        }
        let mut another_id = request();
        another_id["submission_id"] = json!("019b0000-0000-7000-8000-000000000002");
        assert_eq!(original, parse(another_id).unwrap().1);
    }
    #[test]
    fn v2_raw_json_preserves_large_integer_and_checks_depth() {
        let value = json_text("{\"n\":9007199254740993}", "params", 8000).unwrap();
        assert_eq!(value["n"].as_u64(), Some(9007199254740993));
        assert_eq!(
            json_text(
                &format!("{}0{}", "[".repeat(33), "]".repeat(33)),
                "params",
                8000
            )
            .unwrap_err()
            .reason,
            "NESTING_LIMIT_EXCEEDED"
        );
    }
}
