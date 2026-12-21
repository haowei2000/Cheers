//! Durable Postgres-backed background job queue (`background_jobs`).
//!
//! Design:
//! - Enqueue inside the same Postgres transaction as business writes (`PgExecutor`)
//!   to avoid dual-write loss between Postgres and external brokers.
//! - Claim due `pending` jobs and lease-expired `running` jobs using
//!   `FOR UPDATE SKIP LOCKED`, allowing safe horizontal scaling across workers.
//! - Retry failures with exponential backoff + jitter; move poisoned jobs to `dead`
//!   once `attempts >= max_attempts` so they can be inspected and replayed.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor, PgPool};
use uuid::Uuid;

pub const DEFAULT_MAX_ATTEMPTS: i32 = 5;
pub const DEFAULT_LEASE_SECS: i64 = 60;
const BASE_BACKOFF_SECS: u64 = 5;
const MAX_BACKOFF_SECS: u64 = 3600;
const MAX_ERROR_LEN: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Succeeded,
    Dead,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Dead => "dead",
        }
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct BackgroundJob {
    pub id: String,
    pub job_type: String,
    pub payload: Value,
    pub idempotency_key: Option<String>,
    pub status: String,
    pub attempts: i32,
    pub max_attempts: i32,
    pub run_at: DateTime<Utc>,
    pub locked_until: Option<DateTime<Utc>>,
    pub locked_by: Option<String>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobQueueStats {
    pub pending: i64,
    pub running: i64,
    pub succeeded: i64,
    pub dead: i64,
}

#[derive(Debug, Clone)]
pub struct EnqueueRequest<'a> {
    pub job_type: &'a str,
    pub payload: Value,
    pub idempotency_key: Option<&'a str>,
    pub max_attempts: Option<i32>,
    pub run_at: Option<DateTime<Utc>>,
}

/// Compute exponential backoff with deterministic/bounded jitter so recovering
/// upstreams aren't slammed by synchronized retry storms.
pub fn compute_backoff(attempts: i32, jitter_seed: u64) -> Duration {
    let exp = attempts.saturating_sub(1).clamp(0, 12) as u32;
    let raw = BASE_BACKOFF_SECS.saturating_mul(1u64 << exp);
    let capped = raw.min(MAX_BACKOFF_SECS);
    // Add up to 20% positive jitter (at least 1s when capped > 0).
    let max_jitter = (capped / 5).max(1);
    let jitter = jitter_seed % max_jitter;
    Duration::seconds((capped + jitter) as i64)
}

fn truncate_error(err: &str) -> String {
    if err.len() <= MAX_ERROR_LEN {
        err.to_string()
    } else {
        let mut end = MAX_ERROR_LEN;
        while !err.is_char_boundary(end) {
            end -= 1;
        }
        err[..end].to_string()
    }
}

/// Enqueue a durable job using any `PgExecutor` (`&PgPool` or `&mut PgConnection`
/// inside a transaction). Duplicate `idempotency_key` returns the existing job ID.
pub async fn enqueue<'e, E>(executor: E, req: EnqueueRequest<'_>) -> Result<String, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let id = Uuid::new_v4().to_string();
    let max_attempts = req.max_attempts.unwrap_or(DEFAULT_MAX_ATTEMPTS).max(1);
    let run_at = req.run_at.unwrap_or_else(Utc::now);

    if let Some(key) = req.idempotency_key {
        let row: (String,) = sqlx::query_as(
            "INSERT INTO background_jobs (id, job_type, payload, idempotency_key, max_attempts, run_at)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (idempotency_key) DO UPDATE
               SET idempotency_key = EXCLUDED.idempotency_key
             RETURNING id",
        )
        .bind(&id)
        .bind(req.job_type)
        .bind(&req.payload)
        .bind(key)
        .bind(max_attempts)
        .bind(run_at)
        .fetch_one(executor)
        .await?;
        Ok(row.0)
    } else {
        sqlx::query(
            "INSERT INTO background_jobs (id, job_type, payload, max_attempts, run_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&id)
        .bind(req.job_type)
        .bind(&req.payload)
        .bind(max_attempts)
        .bind(run_at)
        .execute(executor)
        .await?;
        Ok(id)
    }
}

/// Atomically claim up to `limit` actionable jobs (due `pending` or lease-expired `running`)
/// matching `job_types`. Safe for concurrent multi-instance workers via `SKIP LOCKED`.
pub async fn claim_next(
    pool: &PgPool,
    job_types: &[&str],
    worker_id: &str,
    lease_secs: i64,
    limit: i64,
) -> Result<Vec<BackgroundJob>, sqlx::Error> {
    if job_types.is_empty() || limit <= 0 {
        return Ok(Vec::new());
    }
    let types: Vec<String> = job_types.iter().map(|s| (*s).to_string()).collect();
    let locked_until = Utc::now() + Duration::seconds(lease_secs.max(5));

    // Dead-letter expired running jobs that have already exhausted max_attempts
    // so poison jobs that crash workers cannot be reclaimed forever.
    sqlx::query(
        "UPDATE background_jobs
         SET status = 'dead',
             locked_until = NULL,
             locked_by = NULL,
             last_error = COALESCE(last_error, 'worker lease expired after max attempts'),
             updated_at = now()
         WHERE job_type = ANY($1)
           AND status = 'running'
           AND locked_until < now()
           AND attempts >= max_attempts",
    )
    .bind(&types)
    .execute(pool)
    .await?;

    sqlx::query_as::<_, BackgroundJob>(
        "WITH candidates AS (
            SELECT id
            FROM background_jobs
            WHERE job_type = ANY($1)
              AND (
                (status = 'pending' AND run_at <= now())
                OR (status = 'running' AND locked_until < now() AND attempts < max_attempts)
              )
            ORDER BY run_at ASC, created_at ASC
            LIMIT $2
            FOR UPDATE SKIP LOCKED
        )
        UPDATE background_jobs j
        SET status = 'running',
            attempts = j.attempts + 1,
            locked_until = $3,
            locked_by = $4,
            updated_at = now()
        FROM candidates c
        WHERE j.id = c.id
        RETURNING j.id, j.job_type, j.payload, j.idempotency_key, j.status,
                  j.attempts, j.max_attempts, j.run_at, j.locked_until,
                  j.locked_by, j.last_error, j.created_at, j.updated_at",
    )
    .bind(&types)
    .bind(limit)
    .bind(locked_until)
    .bind(worker_id)
    .fetch_all(pool)
    .await
}

/// Mark a job as succeeded and clear its lease, fenced by `worker_id` and the
/// claim's unique `attempts` generation so even a reclaimed job under the same
/// worker ID cannot be overwritten by a stale attempt.
pub async fn complete(
    pool: &PgPool,
    job_id: &str,
    worker_id: &str,
    claim_attempt: i32,
) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE background_jobs
         SET status = 'succeeded',
             locked_until = NULL,
             locked_by = NULL,
             last_error = NULL,
             updated_at = now()
         WHERE id = $1
           AND status = 'running'
           AND locked_by = $2
           AND attempts = $3",
    )
    .bind(job_id)
    .bind(worker_id)
    .bind(claim_attempt)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Record a job failure fenced by `worker_id` and `claim_attempt`: either
/// reschedule with exponential backoff + jitter, or transition to `dead` once
/// `attempts >= max_attempts`. Returns `Ok(None)` when the lease was lost.
pub async fn fail(
    pool: &PgPool,
    job_id: &str,
    worker_id: &str,
    claim_attempt: i32,
    error: &str,
) -> Result<Option<JobStatus>, sqlx::Error> {
    let err_text = truncate_error(error);
    let row: Option<(i32, i32)> = sqlx::query_as(
        "SELECT attempts, max_attempts
         FROM background_jobs
         WHERE id = $1 AND status = 'running' AND locked_by = $2 AND attempts = $3",
    )
    .bind(job_id)
    .bind(worker_id)
    .bind(claim_attempt)
    .fetch_optional(pool)
    .await?;

    let Some((attempts, max_attempts)) = row else {
        return Ok(None);
    };

    if attempts >= max_attempts {
        let res = sqlx::query(
            "UPDATE background_jobs
             SET status = 'dead',
                 locked_until = NULL,
                 locked_by = NULL,
                 last_error = $4,
                 updated_at = now()
             WHERE id = $1
               AND status = 'running'
               AND locked_by = $2
               AND attempts = $3",
        )
        .bind(job_id)
        .bind(worker_id)
        .bind(claim_attempt)
        .bind(&err_text)
        .execute(pool)
        .await?;
        Ok((res.rows_affected() > 0).then_some(JobStatus::Dead))
    } else {
        let seed = Uuid::new_v4().as_u128() as u64;
        let run_at = Utc::now() + compute_backoff(attempts, seed);
        let res = sqlx::query(
            "UPDATE background_jobs
             SET status = 'pending',
                 run_at = $4,
                 locked_until = NULL,
                 locked_by = NULL,
                 last_error = $5,
                 updated_at = now()
             WHERE id = $1
               AND status = 'running'
               AND locked_by = $2
               AND attempts = $3",
        )
        .bind(job_id)
        .bind(worker_id)
        .bind(claim_attempt)
        .bind(run_at)
        .bind(&err_text)
        .execute(pool)
        .await?;
        Ok((res.rows_affected() > 0).then_some(JobStatus::Pending))
    }
}

/// Manually replay a dead job from admin/operations tooling.
pub async fn requeue_dead(pool: &PgPool, job_id: &str) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE background_jobs
         SET status = 'pending',
             attempts = 0,
             run_at = now(),
             locked_until = NULL,
             locked_by = NULL,
             updated_at = now()
         WHERE id = $1 AND status = 'dead'",
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Snapshot queue counts by status for observability endpoints.
pub async fn stats(pool: &PgPool) -> Result<JobQueueStats, sqlx::Error> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*)::bigint FROM background_jobs GROUP BY status")
            .fetch_all(pool)
            .await?;

    let mut out = JobQueueStats::default();
    for (status, count) in rows {
        match status.as_str() {
            "pending" => out.pending = count,
            "running" => out.running = count,
            "succeeded" => out.succeeded = count,
            "dead" => out.dead = count,
            _ => {}
        }
    }
    Ok(out)
}

/// List recent background jobs filtered by optional status (`pending` / `running` / `succeeded` / `dead`).
pub async fn list_by_status(
    pool: &PgPool,
    status: Option<&str>,
    limit: i64,
) -> Result<Vec<BackgroundJob>, sqlx::Error> {
    let clamped = limit.clamp(1, 200);
    if let Some(st) = status {
        sqlx::query_as::<_, BackgroundJob>(
            "SELECT id, job_type, payload, idempotency_key, status,
                    attempts, max_attempts, run_at, locked_until,
                    locked_by, last_error, created_at, updated_at
             FROM background_jobs
             WHERE status = $1
             ORDER BY created_at DESC
             LIMIT $2",
        )
        .bind(st)
        .bind(clamped)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query_as::<_, BackgroundJob>(
            "SELECT id, job_type, payload, idempotency_key, status,
                    attempts, max_attempts, run_at, locked_until,
                    locked_by, last_error, created_at, updated_at
             FROM background_jobs
             ORDER BY created_at DESC
             LIMIT $1",
        )
        .bind(clamped)
        .fetch_all(pool)
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_exponentially_and_caps() {
        assert_eq!(compute_backoff(1, 0).num_seconds(), 5);
        assert_eq!(compute_backoff(2, 0).num_seconds(), 10);
        assert_eq!(compute_backoff(3, 0).num_seconds(), 20);
        assert_eq!(compute_backoff(20, 0).num_seconds(), 3600);
    }

    #[test]
    fn backoff_adds_bounded_jitter() {
        let d = compute_backoff(2, 99);
        assert!((10..12).contains(&d.num_seconds()));
    }

    #[test]
    fn truncate_error_respects_utf8_boundary() {
        let text = "错误".repeat(1200);
        let truncated = truncate_error(&text);
        assert!(truncated.len() <= MAX_ERROR_LEN);
        assert!(std::str::from_utf8(truncated.as_bytes()).is_ok());
    }
}
