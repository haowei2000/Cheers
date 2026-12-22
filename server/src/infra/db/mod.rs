pub mod models;
pub(crate) mod query_rows;

use sqlx::{postgres::PgPoolOptions, PgPool};

pub async fn create_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(20)
        .connect(database_url)
        .await
}

/// 0131 repoints FKs before dropping connector_hosts. Run the same forward
/// repair while the old rows are still available, even on multi-version jumps.
/// Never rewrite a published migration or its sqlx checksum.
pub async fn migrate(db: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let migrations = sqlx::migrate!("./migrations");
    let legacy = sqlx::query_scalar!(
        r#"SELECT (to_regclass('public.connector_hosts') IS NOT NULL
                  OR to_regclass('public.terminal_installations') IS NOT NULL) AS "legacy!""#
    )
    .fetch_one(db)
    .await?;
    if legacy {
        let mut before_cutover = sqlx::migrate::Migrator {
            migrations: migrations
                .iter()
                .take_while(|m| m.version < 131)
                .cloned()
                .collect(),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        // Another gateway may have finished the cutover while we waited on
        // the advisory lock. The full run below still verifies every version.
        before_cutover.set_ignore_missing(true);
        before_cutover.run(db).await?;
        sqlx::query_file!("migrations/0139_legacy_host_ownership.sql")
            .execute(db)
            .await?;
    }
    migrations.run(db).await
}
