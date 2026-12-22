-- Durable Postgres-backed background job queue (FOR UPDATE SKIP LOCKED + lease + backoff).
-- Enqueue inside the same ACID transaction as business writes to prevent dual-write loss.

CREATE TABLE IF NOT EXISTS background_jobs (
    id VARCHAR(36) PRIMARY KEY,
    job_type VARCHAR(64) NOT NULL,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    idempotency_key VARCHAR(128) UNIQUE,
    status VARCHAR(16) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'running', 'succeeded', 'dead')),
    attempts INT NOT NULL DEFAULT 0,
    max_attempts INT NOT NULL DEFAULT 5
        CHECK (max_attempts > 0),
    run_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    locked_until TIMESTAMPTZ,
    locked_by VARCHAR(64),
    last_error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Partial index covers only actionable rows so polling stays fast as history accumulates.
CREATE INDEX IF NOT EXISTS idx_background_jobs_pending_run_at
    ON background_jobs (run_at, job_type)
    WHERE status = 'pending';

CREATE INDEX IF NOT EXISTS idx_background_jobs_running_lease
    ON background_jobs (locked_until)
    WHERE status = 'running';

CREATE INDEX IF NOT EXISTS idx_background_jobs_dead_created
    ON background_jobs (created_at DESC)
    WHERE status = 'dead';
