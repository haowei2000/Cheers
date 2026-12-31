use sqlx::PgPool;

pub(super) async fn drop_scratch_database(admin: &PgPool, name: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    // Closing a sqlx connection sends Terminate without waiting for PostgreSQL's
    // backend to exit. Wait for this test's sessions before acquiring DROP's lock.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let connected: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=$1 AND backend_type='client backend')",
            )
            .bind(name)
            .fetch_one(admin)
            .await?;
            if !connected {
                return Ok::<(), sqlx::Error>(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .with_context(|| format!("sessions did not disconnect from scratch database {name}"))??;
    // Let PostgreSQL handle maintenance workers and the final exclusive check.
    // Deletion can wait for a checkpoint independently of client disconnects.
    sqlx::query(&format!("DROP DATABASE {name}"))
        .execute(admin)
        .await?;
    Ok(())
}
