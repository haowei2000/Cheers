//! Admin observability and replay endpoints for the durable `background_jobs` queue.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Extension, Json,
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    api::{bots::is_admin, middleware::Claims},
    app_state::AppState,
    gateway::jobs,
};

#[derive(Debug, Deserialize)]
pub struct ListJobsQuery {
    pub status: Option<String>,
    pub limit: Option<i64>,
}

/// `GET /api/v1/admin/jobs/stats`
pub async fn job_stats(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
) -> impl IntoResponse {
    if !is_admin(&claims) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "Admin access required" })),
        )
            .into_response();
    }

    match jobs::stats(&state.db).await {
        Ok(stats) => (StatusCode::OK, Json(stats)).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "failed to load background_jobs stats");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "detail": "Database error" })),
            )
                .into_response()
        }
    }
}

/// `GET /api/v1/admin/jobs?status=dead&limit=50`
pub async fn list_jobs(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Query(query): Query<ListJobsQuery>,
) -> impl IntoResponse {
    if !is_admin(&claims) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "Admin access required" })),
        )
            .into_response();
    }

    let status_filter = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(st) = status_filter {
        if !matches!(st, "pending" | "running" | "succeeded" | "dead") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "detail": "Invalid status filter" })),
            )
                .into_response();
        }
    }

    match jobs::list_by_status(&state.db, status_filter, query.limit.unwrap_or(50)).await {
        Ok(items) => (StatusCode::OK, Json(json!({ "jobs": items }))).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "failed to list background_jobs");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "detail": "Database error" })),
            )
                .into_response()
        }
    }
}

/// `POST /api/v1/admin/jobs/:job_id/requeue`
pub async fn requeue_job(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(job_id): Path<String>,
) -> impl IntoResponse {
    if !is_admin(&claims) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "Admin access required" })),
        )
            .into_response();
    }

    match jobs::requeue_dead(&state.db, &job_id).await {
        Ok(requeued) => (
            StatusCode::OK,
            Json(json!({ "job_id": job_id, "requeued": requeued })),
        )
            .into_response(),
        Err(e) => {
            tracing::error!(error = %e, job_id = %job_id, "failed to requeue background job");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "detail": "Database error" })),
            )
                .into_response()
        }
    }
}
