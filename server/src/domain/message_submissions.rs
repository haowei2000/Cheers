//! Durable v2 receipts, scoped to an account and operation. No message bodies.
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::errors::AppError;

pub(crate) struct Pending {
    pub tx: Option<Transaction<'static, Postgres>>,
    pub account: Uuid,
    pub channel: Uuid,
    pub id: Uuid,
    pub fingerprint: String,
}

pub(crate) enum Admission {
    Replay(Value),
    New(Pending),
    Conflict,
    Deleted,
    Expired,
    Future,
}

pub(crate) fn check_age(id: Uuid, now: DateTime<Utc>) -> Result<(), &'static str> {
    if id.get_version_num() != 7 || id.get_variant() != uuid::Variant::RFC4122 {
        return Err("INVALID_ARGUMENT");
    }
    let b = id.as_bytes();
    let millis = b[..6]
        .iter()
        .fold(0_i64, |acc, n| (acc << 8) | i64::from(*n));
    let age = now.timestamp_millis() - millis;
    if age < -300_000 {
        return Err("CLIENT_CLOCK_AHEAD");
    }
    if age > 86_400_000 {
        return Err("SUBMISSION_EXPIRED");
    }
    Ok(())
}

// A lookup that can authorize terminal dismissal must wait for admissions
// under the same key. Start the receipt query only after obtaining the lock.
async fn locked_submission(
    db: &PgPool,
    account: Uuid,
    channel: Uuid,
    id: Uuid,
) -> Result<Transaction<'static, Postgres>, AppError> {
    let mut tx = loop {
        let mut candidate = db.begin().await?;
        let acquired: bool = sqlx::query_scalar!(
            r#"SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0)) AS "locked!""#,
            format!("message-submission:{account}:{id}")
        )
        .fetch_one(&mut *candidate)
        .await?;
        if acquired {
            break candidate;
        }
        // Waiting duplicates must release their connections: admission also uses
        // the shared pool for existing domain checks and reference reads.
        candidate.rollback().await?;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    };
    crate::resource::authorize_channel_read_tx(
        &mut tx,
        &crate::resource::Principal::user(account),
        channel,
    )
    .await
    .map_err(|(code, _)| {
        if code == "INTERNAL_ERROR" {
            AppError::Internal("Receipt access failed".into())
        } else {
            AppError::NotFound
        }
    })?;
    Ok(tx)
}

pub(crate) async fn admit(
    db: &PgPool,
    account: Uuid,
    channel: Uuid,
    id: Uuid,
    fingerprint: String,
) -> Result<Admission, AppError> {
    let mut tx = locked_submission(db, account, channel, id).await?;
    let row = sqlx::query!("SELECT channel_id, request_hash, receipt, deleted_at FROM message_submissions WHERE account_id=$1 AND submission_id=$2", account.to_string(), id.to_string()).fetch_optional(&mut *tx).await?;
    if let Some(row) = row {
        if row.channel_id != channel.to_string() || row.request_hash != fingerprint {
            return Ok(Admission::Conflict);
        }
        if row.deleted_at.is_some() {
            return Ok(Admission::Deleted);
        }
        return Ok(Admission::Replay(row.receipt.ok_or_else(|| {
            AppError::Internal("active receipt missing".into())
        })?));
    }
    let now: DateTime<Utc> = sqlx::query_scalar!(r#"SELECT clock_timestamp() AS "now!""#)
        .fetch_one(&mut *tx)
        .await?;
    match check_age(id, now) {
        Err("SUBMISSION_EXPIRED") => return Ok(Admission::Expired),
        Err("CLIENT_CLOCK_AHEAD") => return Ok(Admission::Future),
        Err(_) => return Err(AppError::BadRequest("submission_id must be UUIDv7".into())),
        Ok(()) => {}
    }
    Ok(Admission::New(Pending {
        tx: Some(tx),
        account,
        channel,
        id,
        fingerprint,
    }))
}

pub(crate) async fn complete(
    tx: &mut Transaction<'_, Postgres>,
    pending: &Pending,
    message: Uuid,
) -> Result<(), AppError> {
    let rows = sqlx::query!("SELECT bot_id, session_id, bot_run_id FROM bot_runs WHERE trigger_msg_id=$1 ORDER BY bot_id, bot_run_id", message.to_string()).fetch_all(&mut **tx).await?;
    let targets: Vec<Value> = rows
        .iter()
        .map(|r| {
            let session = r.session_id.as_deref().ok_or_else(|| {
                AppError::Internal("admitted target is missing its session".into())
            })?;
            Ok(json!({
                "bot_id": r.bot_id,
                "session_id": session,
                "turn_id": r.bot_run_id,
            }))
        })
        .collect::<Result<_, AppError>>()?;
    let accepted: DateTime<Utc> = sqlx::query_scalar!(r#"SELECT clock_timestamp() AS "now!""#)
        .fetch_one(&mut **tx)
        .await?;
    let receipt = json!({"submission_id":pending.id.to_string(), "message_id":message.to_string(),
        "submission_status":"COMMITTED", "accepted_targets":targets,
        "accepted_at":accepted.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)});
    // Store canonical ProtoJSON, including consistent timestamp formatting.
    let receipt: cheers_contracts::chat::v2::SubmissionReceipt =
        cheers_contracts::protojson::from_value(receipt)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    let receipt = cheers_contracts::protojson::to_value(&receipt)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    sqlx::query!("INSERT INTO message_submissions(account_id,submission_id,channel_id,request_hash,message_id,receipt,accepted_at) VALUES($1,$2,$3,$4,$5,$6,$7)", pending.account.to_string(), pending.id.to_string(), pending.channel.to_string(), pending.fingerprint, message.to_string(), receipt, accepted)
        .execute(&mut **tx).await?;
    crate::gateway::jobs::enqueue(
        &mut **tx,
        crate::gateway::jobs::EnqueueRequest {
            job_type: "v2_message_notifications",
            payload: json!({"message_id":message.to_string(),
            "channel_id":pending.channel.to_string(),"account_id":pending.account.to_string()}),
            idempotency_key: Some(&format!("v2-message:{message}")),
            max_attempts: None,
            run_at: None,
        },
    )
    .await?;
    Ok(())
}

pub(crate) enum Lookup {
    Found(Value),
    Expired,
    Future,
    Unknown,
}

pub(crate) async fn lookup(
    db: &PgPool,
    account: Uuid,
    channel: Uuid,
    id: Uuid,
) -> Result<Lookup, AppError> {
    let mut tx = locked_submission(db, account, channel, id).await?;
    let row = sqlx::query!("SELECT receipt, deleted_at FROM message_submissions WHERE account_id=$1 AND submission_id=$2 AND channel_id=$3", account.to_string(), id.to_string(), channel.to_string()).fetch_optional(&mut *tx).await?;
    if let Some(row) = row {
        return Ok(Lookup::Found(if row.deleted_at.is_some() {
            json!({"deleted":true})
        } else {
            row.receipt.expect("database active receipt constraint")
        }));
    }
    let now = sqlx::query_scalar!(r#"SELECT clock_timestamp() AS "now!""#)
        .fetch_one(&mut *tx)
        .await?;
    Ok(match check_age(id, now) {
        Err("SUBMISSION_EXPIRED") => Lookup::Expired,
        Err("CLIENT_CLOCK_AHEAD") => Lookup::Future,
        _ => Lookup::Unknown,
    })
}

pub async fn cleanup(db: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!("DELETE FROM message_submissions WHERE deleted_at <= clock_timestamp() - INTERVAL '90 days'")
        .execute(db).await?.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id_at(millis: i64) -> Uuid {
        let mut bytes = [0u8; 16];
        bytes[..6].copy_from_slice(&millis.to_be_bytes()[2..]);
        bytes[6] = 0x70;
        bytes[8] = 0x80;
        Uuid::from_bytes(bytes)
    }
    #[test]
    fn unseen_id_windows_are_exact() {
        let now = Utc::now();
        let ms = now.timestamp_millis();
        assert!(check_age(id_at(ms - 86_400_000), now).is_ok());
        assert_eq!(
            check_age(id_at(ms - 86_400_001), now),
            Err("SUBMISSION_EXPIRED")
        );
        assert!(check_age(id_at(ms + 300_000), now).is_ok());
        assert_eq!(
            check_age(id_at(ms + 300_001), now),
            Err("CLIENT_CLOCK_AHEAD")
        );
        assert_eq!(check_age(Uuid::new_v4(), now), Err("INVALID_ARGUMENT"));
        let mut malformed = *id_at(ms).as_bytes();
        malformed[8] = 0;
        assert_eq!(
            check_age(Uuid::from_bytes(malformed), now),
            Err("INVALID_ARGUMENT")
        );
    }
}

#[cfg(all(test, feature = "integration"))]
#[path = "../../tests/unit/message_submissions.rs"]
mod database_tests;
