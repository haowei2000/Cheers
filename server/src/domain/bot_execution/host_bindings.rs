//! Host credentials authenticate a device. Only a binding selects a bot.

use super::hosts::{BotHostBindingStatus, HostActor};
use crate::errors::AppError;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(crate) struct ActiveBinding {
    pub binding_id: String,
    pub host_id: String,
    pub bot_id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub binding_config: Option<serde_json::Value>,
    pub owner_id: Option<String>,
}

/// Older clients omit the selector. Never let a change in ordering, a disabled
/// bot, or an invalid explicit selector silently switch such a client to a sibling.
pub(crate) async fn authenticate(
    db: &PgPool,
    credential_hash: &str,
    host_id: Option<&str>,
    binding_id: Option<&str>,
) -> Result<Option<ActiveBinding>, sqlx::Error> {
    sqlx::query_as!(
        ActiveBinding,
        "SELECT bhb.binding_id, h.host_id, b.bot_id, b.username, b.display_name,
                b.binding_config, COALESCE(b.owner_user_id, b.created_by) AS owner_id
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         JOIN bots b ON b.bot_id = bhb.bot_id
         WHERE h.credential_hash = $1 AND ($2::text IS NULL OR h.host_id = $2)
           AND NOT h.is_disabled AND h.revoked_at IS NULL
           AND bhb.status = 'active' AND bhb.revoked_at IS NULL AND NOT b.is_disabled
           AND (bhb.binding_id = $3 OR ($3::text IS NULL AND NOT EXISTS (
               SELECT FROM bot_host_bindings other
               WHERE other.host_id = h.host_id AND other.binding_id <> bhb.binding_id
                 AND other.status = 'active' AND other.revoked_at IS NULL
           )))",
        credential_hash,
        host_id,
        binding_id,
    )
    .fetch_optional(db)
    .await
}

pub(crate) fn is_online(
    live: Option<Uuid>,
    host_id: &str,
    status: BotHostBindingStatus,
    unavailable: bool,
) -> bool {
    !unavailable
        && status == BotHostBindingStatus::Active
        && live.is_some_and(|id| Uuid::parse_str(host_id) == Ok(id))
}

pub(crate) async fn is_active(
    db: &PgPool,
    bot_id: &str,
    host_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT EXISTS(
            SELECT 1 FROM hosts h
            JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
            WHERE h.host_id = $1 AND bhb.bot_id = $2
              AND NOT h.is_disabled AND h.revoked_at IS NULL
              AND bhb.status = 'active' AND bhb.revoked_at IS NULL
        ) AS \"exists!\"",
        host_id,
        bot_id
    )
    .fetch_one(db)
    .await
}

/// Serialize every change of the active device for a bot, including pairing.
pub(super) async fn lock_bot(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::Executor::execute(
        &mut **tx,
        sqlx::query!("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)", bot_id),
    )
    .await?;

    Ok(())
}

/// Only the target bot changes route. Leave other bots on a shared device alone.
pub(super) async fn demote_others(
    tx: &mut Transaction<'_, Postgres>,
    bot_id: &str,
    host_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE bot_host_bindings
         SET status = 'standby', updated_at = NOW()
         WHERE bot_id = $1 AND host_id <> $2 AND status = 'active' AND revoked_at IS NULL",
        bot_id,
        host_id
    )
    .execute(&mut **tx)
    .await?;

    Ok(())
}

pub(crate) struct Binding {
    pub binding_id: String,
    pub agent_type: String,
    pub status: BotHostBindingStatus,
    pub root_scope: Option<Value>,
}

pub(crate) async fn rebind(
    db: &PgPool,
    actor: HostActor<'_>,
    bot_id: &str,
    host_id: &str,
    agent_type: Option<&str>,
    root_scope: Option<&Value>,
) -> Result<Binding, AppError> {
    if root_scope.is_some() {
        return Err(AppError::BadRequest(
            "root_scope narrowing is not yet enforced".into(),
        ));
    }

    let mut tx = db.begin().await?;
    lock_bot(&mut tx, bot_id).await?;
    let host_row = sqlx::query!(
        "SELECT owner_user_id, is_disabled, revoked_at, credential_hash
         FROM hosts
         WHERE host_id = $1
         FOR UPDATE",
        host_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    actor.check_owner(&host_row.owner_user_id)?;
    if host_row.revoked_at.is_some() || host_row.is_disabled || host_row.credential_hash.is_none() {
        return Err(AppError::BadRequest(
            "host must be active and paired before binding a bot".into(),
        ));
    }

    demote_others(&mut tx, bot_id, host_id).await?;
    let agent_type = agent_type.map(str::trim).filter(|s| !s.is_empty());
    let binding_id = Uuid::new_v4().to_string();
    let row = sqlx::query_as!(
        Binding,
        "INSERT INTO bot_host_bindings (binding_id, bot_id, host_id, agent_type, status, root_scope)
         VALUES ($1, $2, $3, COALESCE($4, 'generic'), 'active', $5)
         ON CONFLICT (bot_id, host_id) DO UPDATE SET
             status = 'active',
             revoked_at = NULL,
             agent_type = COALESCE($4, bot_host_bindings.agent_type),
             root_scope = COALESCE($5, bot_host_bindings.root_scope),
             updated_at = NOW()
         RETURNING binding_id, agent_type, status AS \"status!: BotHostBindingStatus\", root_scope",
        &binding_id, bot_id, host_id, agent_type, root_scope
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(row)
}

pub(crate) async fn disable(
    db: &PgPool,
    bot_id: &str,
    host_id: &str,
) -> Result<BotHostBindingStatus, AppError> {
    let mut tx = db.begin().await?;
    lock_bot(&mut tx, bot_id).await?;
    let previous = sqlx::query_scalar!(
        "SELECT status AS \"status!: BotHostBindingStatus\" FROM bot_host_bindings
         WHERE host_id = $1 AND bot_id = $2 AND revoked_at IS NULL FOR UPDATE",
        host_id,
        bot_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    sqlx::query!(
        "UPDATE bot_host_bindings SET status = 'disabled', updated_at = NOW()
         WHERE host_id = $1 AND bot_id = $2 AND revoked_at IS NULL",
        host_id,
        bot_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(previous)
}

pub(crate) async fn activate(db: &PgPool, bot_id: &str, host_id: &str) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    lock_bot(&mut tx, bot_id).await?;
    let exists: bool = sqlx::query_scalar!(
        "SELECT EXISTS(
            SELECT 1 FROM hosts h
            JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
            WHERE h.host_id = $1 AND bhb.bot_id = $2
              AND h.revoked_at IS NULL AND bhb.revoked_at IS NULL
              AND NOT h.is_disabled AND h.credential_hash IS NOT NULL
              FOR UPDATE OF h, bhb
        ) AS \"exists!\"",
        host_id,
        bot_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(AppError::NotFound);
    }

    demote_others(&mut tx, bot_id, host_id).await?;
    sqlx::query!(
        "UPDATE bot_host_bindings SET status = 'active', updated_at = NOW()
         WHERE host_id = $1 AND bot_id = $2 AND revoked_at IS NULL",
        host_id,
        bot_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(())
}

pub(crate) async fn known_credential(
    db: &PgPool,
    credential_hash: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT FROM hosts WHERE credential_hash = $1) AS "known!""#,
        credential_hash
    )
    .fetch_one(db)
    .await
}

/// Recheck eligibility in the same statement that records the new socket.
pub(crate) async fn record_connection(
    db: &PgPool,
    host_id: Uuid,
    binding_id: &str,
    credential_hash: &str,
    connector_version: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let touched = sqlx::query!(
        "UPDATE hosts
         SET connector_version = COALESCE($2, connector_version),
             last_seen_at = NOW(), connected_at = NOW(), updated_at = NOW()
         WHERE host_id = $1 AND NOT is_disabled AND revoked_at IS NULL
           AND credential_hash = $3 AND EXISTS (
               SELECT FROM bot_host_bindings bhb WHERE bhb.host_id = hosts.host_id
               AND bhb.binding_id = $4 AND bhb.status = 'active' AND bhb.revoked_at IS NULL
           )",
        host_id.to_string(),
        connector_version,
        credential_hash,
        binding_id
    )
    .execute(db)
    .await?;

    Ok(touched.rows_affected() != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_readiness_requires_the_selected_active_host() {
        let host = Uuid::new_v4();
        let host_id = host.to_string();
        let active = BotHostBindingStatus::Active;
        assert!(is_online(Some(host), &host_id, active, false));
        assert!(!is_online(Some(host), &host_id, active, true));
        assert!(!is_online(Some(Uuid::new_v4()), &host_id, active, false));
        assert!(!is_online(None, &host_id, active, false));
        for status in [
            BotHostBindingStatus::Standby,
            BotHostBindingStatus::Disabled,
        ] {
            assert!(!is_online(Some(host), &host_id, status, false));
        }
    }
}
