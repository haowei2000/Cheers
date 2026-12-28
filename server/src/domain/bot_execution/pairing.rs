//! Single-use pairing reservations and atomic conversion to a device and binding.
use super::{
    host_bindings,
    hosts::{HostActor, PairingState},
};
use crate::{
    domain::{
        agent_catalog,
        connector_config::{self, RenderParams, TokenRef},
    },
    errors::AppError,
    infra::crypto::{
        generate_host_credential, generate_pairing_code, hash_host_credential, hash_pairing_code,
    },
};
use sqlx::PgPool;
use uuid::Uuid;

/// How long a freshly minted code stays redeemable (15 minutes). Short by
/// design: the code is an ownerless bearer secret, so TTL + single-use + its
/// scope being exactly one installation are what bound it.
pub(crate) const PAIRING_TTL_SECS: f64 = 900.0;

/// Per-bot live (un-redeemed, un-revoked, un-expired) code cap. One code per
/// target host is the norm; this stops an accidental mint loop hoarding codes.
const MAX_LIVE_PAIRINGS_PER_BOT: i64 = 5;

/// Per-owner global live-code cap. With up to 50 bots × 5/bot the per-bot cap
/// alone allows 250 outstanding secrets; this is the real abuse bound.
const MAX_LIVE_PAIRINGS_PER_OWNER: i64 = 20;

/// Normalize an agent_type input: any well-formed agent id, else generic.
pub(crate) fn normalize_agent_type(raw: Option<&str>) -> String {
    raw.map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_agent_id(s))
        .unwrap_or_else(|| agent_catalog::GENERIC_ID.into())
}

fn validate_agent_type(raw: &str) -> Result<String, AppError> {
    let value = raw.trim().to_ascii_lowercase();
    if !is_agent_id(&value) {
        return Err(AppError::BadRequest(
            "agent_type must be an ACP agent id (a lowercase letter, then a-z, 0-9, or -)".into(),
        ));
    }
    Ok(value)
}

/// ACP registry id syntax, which Cheers short names and `generic` also follow.
fn is_agent_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub(crate) struct ConnectorSetup {
    pub account_id: String,
    pub token_file: String,
    pub config_toml: String,
}

/// Preview and redemption must agree on the credential sidecar and adapter.
/// Registry-derived presets can block, so render off the async runtime.
pub(crate) async fn connector_setup(
    username: String,
    agent_type: &str,
    public_base: &str,
    binding_id: Option<String>,
) -> Result<ConnectorSetup, AppError> {
    let account_id = connector_config::sanitize_account_id(&username);
    let token_file = format!("secrets/{account_id}.token");
    let params = RenderParams {
        account_id: username,
        agent_type: agent_type.to_owned(),
        public_base: public_base.to_owned(),
        token_ref: TokenRef::HostFile(token_file.clone()),
    };
    let config_toml = tokio::task::spawn_blocking(move || {
        connector_config::render_bound_toml(&params, binding_id.as_deref())
    })
    .await
    .map_err(|e| AppError::Internal(format!("render connector config: {e}")))?;
    Ok(ConnectorSetup {
        account_id,
        token_file,
        config_toml,
    })
}

fn normalize_device_name(raw: Option<&str>, fallback: &str) -> Result<String, AppError> {
    let name = raw
        .map(str::trim)
        .filter(|v| {
            !v.is_empty()
                && !["unnamed terminal", "unnamed", "unknown"]
                    .contains(&v.to_ascii_lowercase().as_str())
        })
        .unwrap_or(fallback);
    if name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "device_name must be 1-128 printable characters".into(),
        ));
    }
    Ok(name.to_string())
}

pub(crate) struct IssuedPairing {
    pub pairing_code: String,
    pub pairing_id: String,
    pub host_id: String,
    pub binding_id: String,
    pub device_name: String,
    pub agent_type: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub live_pairings: i64,
}

pub(crate) async fn live_count<'e>(
    db: impl sqlx::PgExecutor<'e>,
    bot_id: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "value!" FROM host_pairing_codes
         WHERE bot_id = $1 AND redeemed_at IS NULL AND NOT revoked AND expires_at > NOW()"#,
        bot_id,
    )
    .fetch_one(db)
    .await
}

pub(crate) async fn issue(
    db: &PgPool,
    bot_id: &str,
    owner: &str,
    agent_type: &str,
    device_name: Option<&str>,
) -> Result<IssuedPairing, AppError> {
    let agent_type = validate_agent_type(agent_type)?;

    let pairing_code = generate_pairing_code();
    let code_hash = hash_pairing_code(&pairing_code);
    let pairing_id = Uuid::new_v4().to_string();
    let host_id = Uuid::new_v4().to_string();
    let binding_id = Uuid::new_v4().to_string();
    let device_name = normalize_device_name(device_name, &format!("Host {}", &host_id[..8]))?;

    // Serialize the owner's cap checks and insert, including concurrent retries.
    let mut tx = db.begin().await?;
    sqlx::Executor::execute(
        &mut *tx,
        sqlx::query!("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)", owner,),
    )
    .await?;

    let live_for_bot = live_count(&mut *tx, bot_id).await?;
    if live_for_bot >= MAX_LIVE_PAIRINGS_PER_BOT {
        return Err(AppError::Forbidden(format!(
            "too many pending pairing codes for this bot (max {MAX_LIVE_PAIRINGS_PER_BOT}); revoke one first"
        )));
    }

    // Per-owner global cap (uses the partial index ix_enrollment_codes_live).
    let live_for_owner: i64 = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "value!" FROM host_pairing_codes
         WHERE created_by = $1 AND redeemed_at IS NULL AND NOT revoked AND expires_at > NOW()"#,
        owner,
    )
    .fetch_one(&mut *tx)
    .await?;
    if live_for_owner >= MAX_LIVE_PAIRINGS_PER_OWNER {
        return Err(AppError::Forbidden(format!(
            "too many pending pairing codes (max {MAX_LIVE_PAIRINGS_PER_OWNER} per user); revoke one first"
        )));
    }

    let row = sqlx::query!(
        "INSERT INTO host_pairing_codes
            (code_id, bot_id, code_hash, created_by, agent_type, reserved_host_id, reserved_binding_id, device_name, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW() + make_interval(secs => $9))
         RETURNING expires_at",
        &pairing_id,
        bot_id,
        &code_hash,
        owner,
        &agent_type,
        &host_id,
        &binding_id,
        &device_name,
        PAIRING_TTL_SECS,
    )
    .fetch_one(&mut *tx)
    .await?;
    let expires_at: chrono::DateTime<chrono::Utc> = row.expires_at;
    tx.commit().await?;

    Ok(IssuedPairing {
        pairing_code,
        pairing_id,
        host_id,
        binding_id,
        device_name,
        agent_type,
        expires_at,
        live_pairings: live_for_bot + 1,
    })
}

pub(crate) struct RedeemedPairing {
    pub bot_id: String,
    pub host_id: String,
    pub binding_id: String,
    pub created_by: String,
    pub device_name: String,
    pub agent_type: String,
    pub account_id: String,
    pub credential: String,
    pub credential_prefix: String,
    pub token_file: String,
    pub config_toml: String,
}

/// None means an invalid, expired or spent bearer. The transport applies its
/// client rate limit without learning which predicate rejected the code.
pub(crate) async fn redeem(
    db: &PgPool,
    code: &str,
    device_name: Option<&str>,
    public_base: &str,
) -> Result<Option<RedeemedPairing>, AppError> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(None);
    }
    let code_hash = hash_pairing_code(code);
    let credential = generate_host_credential();
    let credential_hash = hash_host_credential(&credential);
    let credential_prefix = credential[..credential.len().min(13)].to_string();
    let mut tx = db.begin().await?;

    // Atomic single-redemption: the WHERE clause guarantees exactly one caller
    // can flip redeemed_at; a replay sees zero rows. Same predicate as the table
    // comment in migration 0024.
    let claimed = sqlx::query!(
        "UPDATE host_pairing_codes SET redeemed_at = NOW()
         WHERE code_hash = $1 AND redeemed_at IS NULL AND NOT revoked AND expires_at > clock_timestamp() AND host_id IS NULL
         RETURNING code_id, bot_id, agent_type, reserved_host_id, reserved_binding_id, device_name, created_by",
        &code_hash,
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = claimed else {
        return Ok(None);
    };
    let (Some(host_id), Some(binding_id), Some(label)) = (
        row.reserved_host_id,
        row.reserved_binding_id,
        row.device_name,
    ) else {
        return Ok(None);
    };
    let bot_id = row.bot_id;
    let device_name = normalize_device_name(device_name, &label)?;
    let agent_type = normalize_agent_type(row.agent_type.as_deref());
    host_bindings::lock_bot(&mut tx, &bot_id).await?;
    let Some(bot_row) = sqlx::query!("SELECT username FROM bots WHERE bot_id = $1", &bot_id,)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(None);
    };
    // A render failure also rolls back the claim.
    let ConnectorSetup {
        account_id,
        token_file,
        config_toml,
    } = connector_setup(
        bot_row.username,
        &agent_type,
        public_base,
        Some(binding_id.clone()),
    )
    .await?;

    host_bindings::demote_others(&mut tx, &bot_id, &host_id).await?;
    sqlx::query!(
        "INSERT INTO hosts (host_id, owner_user_id, device_name, credential_hash, credential_prefix)
         VALUES ($1, $2, $3, $4, $5)",
        &host_id, &row.created_by, &device_name, &credential_hash, &credential_prefix
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO bot_host_bindings (binding_id, bot_id, host_id, agent_type, status)
         VALUES ($1, $2, $3, $4, 'active')",
        &binding_id,
        &bot_id,
        &host_id,
        &agent_type
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE host_pairing_codes SET host_id = $1 WHERE code_id = $2",
        &host_id,
        &row.code_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Some(RedeemedPairing {
        bot_id,
        host_id,
        binding_id,
        created_by: row.created_by,
        device_name,
        agent_type,
        account_id,
        credential,
        credential_prefix,
        token_file,
        config_toml,
    }))
}

pub(crate) async fn observe(
    db: &PgPool,
    bot_id: &str,
    code_id: &str,
) -> Result<Option<PairingState>, AppError> {
    Ok(sqlx::query!(
        "SELECT redeemed_at, revoked, expires_at <= NOW() AS \"expired!\"
             FROM host_pairing_codes WHERE bot_id = $1 AND code_id = $2",
        bot_id,
        code_id
    )
    .fetch_optional(db)
    .await?
    .map(|code| PairingState::derive(code.redeemed_at.is_some(), code.revoked, code.expired)))
}

/// Lock the same row as redemption. Never revoke a device after it paired.
pub(crate) async fn cancel(
    db: &PgPool,
    actor: HostActor<'_>,
    bot_id: &str,
    host_id: &str,
) -> Result<String, AppError> {
    let mut tx = db.begin().await?;
    let code = sqlx::query!(
        "SELECT code_id, redeemed_at FROM host_pairing_codes
         WHERE reserved_host_id = $1 AND bot_id = $2 AND (created_by = $3 OR $4) FOR UPDATE",
        host_id,
        bot_id,
        actor.user_id,
        actor.is_admin
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    if code.redeemed_at.is_some() {
        return Err(AppError::Conflict(
            "Device already paired. Refresh its status.".into(),
        ));
    }
    sqlx::query!(
        "UPDATE host_pairing_codes SET revoked = TRUE WHERE code_id = $1",
        &code.code_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(code.code_id)
}

pub(crate) async fn reap(db: &PgPool, retention_secs: i64) -> Result<u64, sqlx::Error> {
    let res = sqlx::query!(
        "DELETE FROM host_pairing_codes
         WHERE (redeemed_at IS NOT NULL OR revoked OR expires_at < NOW())
           AND created_at < NOW() - make_interval(secs => $1)",
        retention_secs as f64,
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::{normalize_device_name, validate_agent_type};

    #[test]
    fn device_name_is_bounded_and_rejects_controls() {
        assert_eq!(
            normalize_device_name(Some("  build host  "), "Host 12345678").unwrap(),
            "build host"
        );
        assert_eq!(
            normalize_device_name(None, "Host 12345678").unwrap(),
            "Host 12345678"
        );
        assert_eq!(
            normalize_device_name(Some("Unknown"), "Host 12345678").unwrap(),
            "Host 12345678"
        );
        assert!(normalize_device_name(Some("bad\nname"), "Host 12345678").is_err());
        assert!(normalize_device_name(Some(&"x".repeat(129)), "Host 12345678").is_err());
    }

    #[test]
    fn agent_type_is_required_and_strictly_validated() {
        assert_eq!(validate_agent_type(" Codex ").unwrap(), "codex");
        assert_eq!(validate_agent_type("gemini-2").unwrap(), "gemini-2");
        assert!(validate_agent_type("").is_err());
        assert!(validate_agent_type("custom agent").is_err());
        assert!(validate_agent_type("custom_agent").is_err());
    }
}
