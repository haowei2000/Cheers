//! Host credentials authenticate a device. Only a binding selects a bot.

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
    db: &sqlx::PgPool,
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
           AND h.status = 'active' AND h.revoked_at IS NULL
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
