//! Exercise the real upgrade boundary with data that an empty schema never has.
#![cfg(feature = "integration")]

use sqlx::PgPool;

async fn migrate_through(db: &PgPool, version: i64) {
    let migrations = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: migrations
            .iter()
            .take_while(|m| m.version <= version)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(db).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn upgrade_preserves_pairing_owner_and_quarantines_unowned_devices(db: PgPool) {
    migrate_through(&db, 124).await;
    sqlx::raw_sql(
        "INSERT INTO users(user_id, username, password_hash) VALUES ('owner','owner','x');
         INSERT INTO bot_accounts(bot_id,username) VALUES ('bot','bot'), ('lost','lost');
         INSERT INTO connector_hosts(host_id,bot_id,device_name,status,credential_hash) VALUES
           ('known-host','bot','known','active','known-hash'),
           ('lost-host','lost','lost','active','lost-hash');
         INSERT INTO enrollment_codes(code_id,bot_id,code_hash,created_by,host_id,expires_at)
           VALUES ('code','bot','code-hash','owner','known-host',NOW());
         INSERT INTO mcp_oauth_refresh_tokens
           (refresh_token_id,family_id,token_hash,host_id,credential_hash,client_id,scope,resource,expires_at)
         VALUES ('known','known','a','known-host','known-hash','client','cheers:read','url',NOW()),
                ('lost','lost','b','lost-host','lost-hash','client','cheers:read','url',NOW());"
    ).execute(&db).await.unwrap();

    server::infra::db::migrate(&db).await.unwrap();
    server::infra::db::migrate(&db).await.unwrap();
    let owner: String = sqlx::query_scalar(
        "SELECT h.owner_user_id FROM hosts h JOIN bot_host_bindings b USING(host_id)
         JOIN mcp_oauth_refresh_tokens r USING(host_id,binding_id)
         JOIN host_pairing_codes c ON c.host_id = h.host_id
         WHERE b.bot_id = 'bot' AND b.status = 'active' AND r.refresh_token_id = 'known'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(owner, "owner");
    let archived: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM unowned_legacy_hosts WHERE host_id='lost-host')
          AND NOT EXISTS(SELECT FROM mcp_oauth_refresh_tokens WHERE refresh_token_id='lost')",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(archived);
}

#[sqlx::test(migrations = false)]
async fn upgrade_never_guesses_an_oauth_binding_for_a_shared_host(db: PgPool) {
    migrate_through(&db, 138).await;
    sqlx::raw_sql(
        "INSERT INTO users(user_id, username, password_hash) VALUES ('owner','owner','x');
         INSERT INTO bots(bot_id,username) VALUES ('a','a'), ('b','b'), ('c','c');
         INSERT INTO hosts(host_id,owner_user_id,device_name,status) VALUES
           ('single','owner','one','active'), ('shared','owner','two','active');
         INSERT INTO bot_host_bindings(binding_id,host_id,bot_id,status) VALUES
           ('one','single','a','active'), ('two','shared','b','active'), ('three','shared','c','active');
         INSERT INTO mcp_oauth_authorization_codes
           (code_id,code_hash,host_id,client_id,redirect_uri,scope,resource,code_challenge,created_by,expires_at)
         SELECT host_id,host_id,host_id,'client','url','cheers:read','url','challenge','owner',NOW()
         FROM hosts;
         INSERT INTO mcp_oauth_refresh_tokens
           (refresh_token_id,family_id,token_hash,host_id,credential_hash,client_id,scope,resource,expires_at)
         SELECT host_id,host_id,host_id,host_id,'hash','client','cheers:read','url',NOW() FROM hosts;"
    ).execute(&db).await.unwrap();

    server::infra::db::migrate(&db).await.unwrap();
    for table in ["mcp_oauth_authorization_codes", "mcp_oauth_refresh_tokens"] {
        let rows: Vec<(String, String)> =
            sqlx::query_as(&format!("SELECT host_id,binding_id FROM {table}"))
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(rows, vec![("single".into(), "one".into())]);
        let mismatch = sqlx::query(&format!("UPDATE {table} SET binding_id='two'"))
            .execute(&db)
            .await
            .unwrap_err();
        assert!(mismatch
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation());
    }
}

#[sqlx::test(migrations = false)]
async fn backfill_preserves_only_the_original_recipients_receipt(db: PgPool) {
    migrate_through(&db, 138).await;
    sqlx::raw_sql(
        "INSERT INTO users(user_id,username,password_hash) VALUES ('a','a','x'),('b','b','x'),('c','c','x');
         INSERT INTO workspaces(workspace_id,name) VALUES ('ws','Workspace');
         INSERT INTO workspace_memberships(workspace_id,user_id,role,status,invited_at) VALUES
           ('ws','a','member','pending',NOW()-INTERVAL '1 day'),
           ('ws','b','member','pending',NOW()-INTERVAL '1 day'),
           ('ws','c','member','active',NOW());
         INSERT INTO channels(channel_id,workspace_id,name) VALUES ('ch','ws','Channel');
         INSERT INTO channel_invites(channel_id,user_id,invited_by) VALUES ('ch','a','c'),('ch','c','a');
         INSERT INTO notifications(notification_id,user_id,kind,target_uri,read_at)
           VALUES ('workspace:ws','a','workspace_invite','cheers:workspace/ws',NOW());"
    ).execute(&db).await.unwrap();
    server::infra::db::migrate(&db).await.unwrap();
    let deliveries: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT user_id, notification_id, read_at IS NOT NULL FROM notifications ORDER BY user_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        deliveries,
        vec![
            ("a".into(), "workspace:ws".into(), true),
            ("b".into(), "workspace:ws".into(), false),
            ("c".into(), "channel:ch".into(), false),
        ]
    );
    sqlx::query("UPDATE workspace_memberships SET invited_at = NOW() WHERE user_id = 'a'")
        .execute(&db)
        .await
        .unwrap();
    let items = server::api::notifications::load_notifications(&db, "a")
        .await
        .unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].read_at.is_none());
}

#[sqlx::test(migrations = false)]
async fn upgrade_moves_only_pending_devices_to_pairing_reservations(db: PgPool) {
    migrate_through(&db, 147).await;
    sqlx::raw_sql(
        "INSERT INTO users(user_id, username, password_hash) VALUES ('owner','owner','x');
         INSERT INTO bots(bot_id,username) VALUES ('bot','bot');
         INSERT INTO hosts(host_id,owner_user_id,device_name,status,credential_hash) VALUES
           ('live','owner','live','active','secret'),
           ('paused','owner','paused','disabled','paused-secret'),
           ('pending','owner','build mac','pending',NULL);
         INSERT INTO bot_host_bindings(binding_id,host_id,bot_id,status) VALUES
           ('a','live','bot','active'), ('b','pending','bot','standby');
         INSERT INTO host_pairing_codes(code_id,bot_id,code_hash,created_by,host_id,expires_at)
           VALUES ('code','bot','code-hash','owner','pending',NOW()+interval '1 hour');",
    )
    .execute(&db)
    .await
    .unwrap();
    server::infra::db::migrate(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0148_host_lifecycle.sql"))
        .execute(&db)
        .await
        .unwrap();
    let intact: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM host_pairing_codes WHERE code_id='code' AND host_id IS NULL
          AND reserved_host_id='pending' AND reserved_binding_id='b' AND device_name='build mac' AND NOT revoked)
         AND NOT EXISTS(SELECT FROM hosts WHERE host_id='pending')
         AND NOT EXISTS(SELECT FROM bot_host_bindings WHERE binding_id='b')
         AND EXISTS(SELECT FROM hosts WHERE host_id='paused' AND is_disabled)
         AND EXISTS(SELECT FROM hosts JOIN bot_host_bindings USING(host_id) WHERE host_id='live'
             AND NOT is_disabled AND credential_hash='secret' AND status='active'
             AND pg_typeof(status)='bot_host_binding_status'::regtype)"
    ).fetch_one(&db).await.unwrap();
    assert!(intact);
}
