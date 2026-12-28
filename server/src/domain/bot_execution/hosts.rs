//! Host management, observed transport and routing are independent axes.
use crate::{
    errors::AppError,
    infra::crypto::{generate_host_credential, hash_host_credential},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "bot_host_binding_status", rename_all = "snake_case")]
pub enum BotHostBindingStatus {
    Active,
    Standby,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HostLifecycle {
    Active,
    Disabled,
    Revoked,
}

impl HostLifecycle {
    pub fn derive(disabled: bool, revoked: bool) -> Self {
        if revoked {
            Self::Revoked
        } else if disabled {
            Self::Disabled
        } else {
            Self::Active
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Unknown,
    Offline,
    Online,
}

impl ConnectionState {
    pub fn derive(connected: bool, seen: bool) -> Self {
        if connected {
            Self::Online
        } else if seen {
            Self::Offline
        } else {
            Self::Unknown
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingState {
    Pending,
    Redeemed,
    Expired,
    Revoked,
}

impl PairingState {
    pub fn derive(redeemed: bool, revoked: bool, expired: bool) -> Self {
        if redeemed {
            Self::Redeemed
        } else if revoked {
            Self::Revoked
        } else if expired {
            Self::Expired
        } else {
            Self::Pending
        }
    }
}

/// Device ownership is independent of permission to manage a bot.
#[derive(Clone, Copy)]
pub(crate) struct HostActor<'a> {
    pub user_id: &'a str,
    pub is_admin: bool,
}

impl HostActor<'_> {
    pub(super) fn check_owner(self, owner: &str) -> Result<(), AppError> {
        if self.is_admin || self.user_id == owner {
            return Ok(());
        }
        Err(AppError::Forbidden("host belongs to another user".into()))
    }

    /// Authorize under the device lock so a concurrent change cannot invalidate
    /// ownership between the check and the write.
    async fn lock_owned(
        self,
        tx: &mut Transaction<'_, Postgres>,
        host_id: &str,
    ) -> Result<(), AppError> {
        let owner_user_id: String = sqlx::query_scalar!(
            "SELECT owner_user_id FROM hosts WHERE host_id = $1 FOR UPDATE",
            host_id
        )
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(AppError::NotFound)?;

        self.check_owner(&owner_user_id)
    }
}

async fn active_bots(
    tx: &mut Transaction<'_, Postgres>,
    host_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT bot_id FROM bot_host_bindings
         WHERE host_id = $1 AND status = 'active' AND revoked_at IS NULL",
        host_id
    )
    .fetch_all(&mut **tx)
    .await
}

pub(crate) async fn delete_owned(
    db: &PgPool,
    actor: HostActor<'_>,
    host_id: &str,
) -> Result<Vec<String>, AppError> {
    let mut tx = db.begin().await?;
    actor.lock_owned(&mut tx, host_id).await?;
    let active_bot_ids = active_bots(&mut tx, host_id).await?;
    // Historical sessions survive device deletion without a dangling host reference.
    sqlx::query!(
        "UPDATE agent_sessions SET host_id = NULL WHERE host_id = $1",
        host_id
    )
    .execute(&mut *tx)
    .await?;
    let deleted = sqlx::query!("DELETE FROM hosts WHERE host_id = $1", host_id)
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;

    Ok(active_bot_ids)
}

/// Return the bots to disconnect after commit. Enabling preserves all bindings.
pub(crate) async fn set_disabled(
    db: &PgPool,
    actor: HostActor<'_>,
    host_id: &str,
    disabled: bool,
) -> Result<Vec<String>, AppError> {
    let mut tx = db.begin().await?;
    actor.lock_owned(&mut tx, host_id).await?;
    sqlx::query!(
        "UPDATE hosts SET is_disabled = $2, updated_at = NOW()
         WHERE host_id = $1 AND revoked_at IS NULL RETURNING host_id",
        host_id,
        disabled
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    let affected = if disabled {
        active_bots(&mut tx, host_id).await?
    } else {
        Vec::new()
    };
    tx.commit().await?;
    Ok(affected)
}

pub(crate) struct RotatedCredential {
    pub credential: String,
    pub prefix: String,
    pub active_bot_ids: Vec<String>,
}

pub(crate) async fn rotate_credential(
    db: &PgPool,
    actor: HostActor<'_>,
    bot_id: &str,
    host_id: &str,
) -> Result<RotatedCredential, AppError> {
    let mut tx = db.begin().await?;
    actor.lock_owned(&mut tx, host_id).await?;
    let credential = generate_host_credential();
    let hash = hash_host_credential(&credential);
    let prefix = credential[..credential.len().min(13)].to_string();
    sqlx::query_scalar!(
        "UPDATE hosts h
         SET credential_hash = $1, credential_prefix = $2,
             credential_rotated_at = NOW(), updated_at = NOW(),
             mcp_connection_state = 'unconfigured', mcp_state_updated_at = NOW(),
             mcp_connected_at = NULL, mcp_last_seen_at = NULL,
             mcp_token_issued_at = NULL, mcp_protocol_version = NULL,
             mcp_client_name = NULL, mcp_client_version = NULL,
             mcp_rejected_at = NULL, mcp_rejection = NULL
         FROM bot_host_bindings bhb
         WHERE h.host_id = $3 AND bhb.host_id = h.host_id AND bhb.bot_id = $4
           AND h.revoked_at IS NULL AND bhb.revoked_at IS NULL
           AND NOT h.is_disabled AND bhb.status IN ('active', 'standby') AND h.credential_hash IS NOT NULL
         RETURNING bhb.status AS \"status!: BotHostBindingStatus\"",
        &hash,
        &prefix,
        host_id,
        bot_id
    )
    .fetch_optional(&mut *tx)
    .await?.ok_or(AppError::NotFound)?;

    let active_bot_ids = active_bots(&mut tx, host_id).await?;
    tx.commit().await?;
    Ok(RotatedCredential {
        credential,
        prefix,
        active_bot_ids,
    })
}

pub(crate) struct Revocation {
    pub previous_status: BotHostBindingStatus,
    pub active_bot_ids: Vec<String>,
}

pub(crate) async fn revoke(
    db: &PgPool,
    actor: HostActor<'_>,
    bot_id: &str,
    host_id: &str,
) -> Result<Revocation, AppError> {
    let mut tx = db.begin().await?;
    actor.lock_owned(&mut tx, host_id).await?;
    let previous_status = sqlx::query_scalar!(
        "SELECT bhb.status AS \"status!: BotHostBindingStatus\"
         FROM hosts h JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE h.host_id = $1 AND bhb.bot_id = $2 FOR UPDATE OF h, bhb",
        host_id,
        bot_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    let active_bot_ids = active_bots(&mut tx, host_id).await?;
    sqlx::query!(
        "UPDATE bot_host_bindings
         SET revoked_at = COALESCE(revoked_at, NOW()), status = 'disabled', updated_at = NOW()
         WHERE host_id = $1 AND revoked_at IS NULL",
        host_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE hosts
         SET revoked_at = COALESCE(revoked_at, NOW()), credential_hash = NULL,
             mcp_connection_state = 'revoked', mcp_state_updated_at = NOW(), updated_at = NOW()
         WHERE host_id = $1",
        host_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Revocation {
        previous_status,
        active_bot_ids,
    })
}

pub(crate) async fn delete_revoked(
    db: &PgPool,
    actor: HostActor<'_>,
    bot_id: &str,
    host_id: &str,
) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    actor.lock_owned(&mut tx, host_id).await?;

    let revoked_at: Option<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar!(
        "SELECT COALESCE(bhb.revoked_at, h.revoked_at)
         FROM hosts h
         JOIN bot_host_bindings bhb ON bhb.host_id = h.host_id
         WHERE h.host_id = $1 AND bhb.bot_id = $2
         FOR UPDATE OF h, bhb",
        host_id,
        bot_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    match revoked_at {
        None => return Err(AppError::NotFound),
        Some(None) => {
            return Err(AppError::BadRequest(
                "revoke the host before deleting its record".into(),
            ));
        }
        Some(Some(_)) => {}
    }

    sqlx::query!(
        "DELETE FROM bot_host_bindings
         WHERE host_id = $1 AND bot_id = $2",
        host_id,
        bot_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM hosts WHERE host_id = $1", host_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(())
}

pub(crate) async fn record_disconnect(db: &PgPool, host_id: uuid::Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE hosts SET disconnected_at = NOW(), updated_at = NOW()
             WHERE host_id = $1 AND connected_at <= NOW()
               AND (disconnected_at IS NULL OR disconnected_at < connected_at)",
        host_id.to_string()
    )
    .execute(db)
    .await?;

    Ok(())
}

pub(crate) async fn touch(db: &PgPool, host_id: uuid::Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE hosts SET last_seen_at = NOW(), updated_at = NOW()
         WHERE host_id = $1 AND revoked_at IS NULL",
        host_id.to_string()
    )
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_owners_and_admins_can_manage_the_device() {
        let actor = HostActor {
            user_id: "owner",
            is_admin: false,
        };
        assert!(actor.check_owner("owner").is_ok());
        assert!(matches!(
            actor.check_owner("other"),
            Err(AppError::Forbidden(_))
        ));
        let admin = HostActor {
            is_admin: true,
            ..actor
        };
        assert!(admin.check_owner("other").is_ok());
    }

    #[test]
    fn management_precedence_and_connection_evidence() {
        assert_eq!(HostLifecycle::derive(true, true), HostLifecycle::Revoked);
        assert_eq!(HostLifecycle::derive(true, false), HostLifecycle::Disabled);
        assert_eq!(
            ConnectionState::derive(false, false),
            ConnectionState::Unknown
        );
        assert_eq!(
            ConnectionState::derive(false, true),
            ConnectionState::Offline
        );
        assert_eq!(
            ConnectionState::derive(true, false),
            ConnectionState::Online
        );
        assert_eq!(
            PairingState::derive(true, true, true),
            PairingState::Redeemed
        );
        assert_eq!(
            PairingState::derive(false, true, true),
            PairingState::Revoked
        );
        assert_eq!(
            PairingState::derive(false, false, true),
            PairingState::Expired
        );
    }
}
