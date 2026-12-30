use super::*;
use crate::{
    domain::messages::{self, CreateMessageParams},
    gateway::{
        realtime::fanout::{Fanout, InProcessFanout},
        registry::{BotLocator, BotRegistry, InProcessBotLocator},
        stream::StreamRegistry,
    },
};
use std::sync::Arc;

fn scratch_name(root: &str) -> String {
    let url = url::Url::parse(root).unwrap();
    let prefix = url
        .path()
        .trim_start_matches('/')
        .trim_start_matches("cheers_");
    assert!(prefix
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_'));
    format!("cheers_{:.20}_{}", prefix, Uuid::new_v4().simple())
}

async fn committed_receipt(db: &PgPool, account: Uuid, channel: Uuid, id: Uuid) -> Value {
    let Lookup::Found(receipt) = lookup(db, account, channel, id).await.unwrap() else {
        panic!("expected committed receipt for {id}");
    };
    receipt
}

async fn drop_scratch_database(admin: &PgPool, name: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    // Closing a sqlx connection sends Terminate without waiting for PostgreSQL's
    // backend to exit. Wait for this test's sessions before acquiring DROP's lock.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let connected: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=$1)",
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
    sqlx::query(&format!("DROP DATABASE {name}"))
        .execute(admin)
        .await?;
    Ok(())
}

#[tokio::test]
async fn v2_receipt_database_cleanup_waits_for_backend_disconnect() -> anyhow::Result<()> {
    use sqlx::Connection;
    let root = std::env::var("DATABASE_URL")?;
    let admin = PgPool::connect(&root).await?;
    let name = scratch_name(&root);
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await?;
    let mut url = url::Url::parse(&root)?;
    url.set_path(&name);
    let mut connection = sqlx::PgConnection::connect(url.as_str()).await?;
    let cleanup = drop_scratch_database(&admin, &name);
    tokio::pin!(cleanup);
    let early = tokio::select! {
        result = &mut cleanup => Some(result),
        _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => None,
    };
    let finished_early = early.is_some();
    let drop_started: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE query=$1 AND state='active')",
    )
    .bind(format!("DROP DATABASE {name}"))
    .fetch_one(&mut connection)
    .await?;
    connection.close().await?;
    let result = if let Some(result) = early {
        // Clean this test's own database even when testing the old, racy path.
        drop_scratch_database(&admin, &name).await?;
        result
    } else {
        cleanup.await
    };
    admin.close().await;
    assert!(
        !finished_early,
        "cleanup must wait while a backend still owns a session"
    );
    assert!(
        !drop_started,
        "DROP must not start before the owned backend disconnects"
    );
    result
}

#[tokio::test]
async fn v2_receipt_lifecycle_in_postgres() {
    let mut scratch = None;
    let url = match std::env::var("CHEERS_SUBMISSION_TEST_DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            let root = std::env::var("DATABASE_URL").expect("PostgreSQL test connection required");
            let admin = PgPool::connect(&root).await.unwrap();
            let name = scratch_name(&root);
            sqlx::query(&format!("CREATE DATABASE {name}"))
                .execute(&admin)
                .await
                .unwrap();
            let mut url = url::Url::parse(&root).unwrap();
            url.set_path(&name);
            scratch = Some((admin, name));
            url.to_string()
        }
    };
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(3)
        .connect(&url)
        .await
        .unwrap();
    sqlx::migrate!().run(&db).await.unwrap();
    let account = Uuid::new_v4();
    let workspace = Uuid::new_v4();
    let channel = Uuid::new_v4();
    sqlx::query("INSERT INTO users(user_id,username,password_hash) VALUES($1,$2,'fixture')")
        .bind(account.to_string())
        .bind(format!("submission-{account}"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO workspaces(workspace_id,name) VALUES($1,'Submission tests')")
        .bind(workspace.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO workspace_memberships(workspace_id,user_id,role,status) VALUES($1,$2,'member','active')").bind(workspace.to_string()).bind(account.to_string()).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO channels(channel_id,workspace_id,name) VALUES($1,$2,'Receipts')")
        .bind(channel.to_string())
        .bind(workspace.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO channel_memberships(channel_id,member_id,member_type,role) VALUES($1,$2,'user','member')").bind(channel.to_string()).bind(account.to_string()).execute(&db).await.unwrap();
    let fanout: Arc<dyn Fanout> = InProcessFanout::new();
    let locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let streams = StreamRegistry::new();
    let mut bytes = *Uuid::new_v4().as_bytes();
    bytes[..6].copy_from_slice(&Utc::now().timestamp_millis().to_be_bytes()[2..]);
    bytes[6] = (bytes[6] & 15) | 0x70;
    let id = Uuid::from_bytes(bytes);
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let db = db.clone();
        let fanout = fanout.clone();
        let locator = locator.clone();
        let streams = streams.clone();
        tasks.push(tokio::spawn(async move {
            match admit(&db, account, channel, id, "a".repeat(64))
                .await
                .unwrap()
            {
                Admission::Replay(receipt) => receipt,
                Admission::New(pending) => {
                    messages::create_message_with_submission(
                        &db,
                        &fanout,
                        &streams,
                        &locator,
                        CreateMessageParams {
                            user_id: account,
                            channel_id: channel,
                            content: "One durable send".into(),
                            msg_type: None,
                            reply_to_msg_id: None,
                            file_ids: vec![],
                            mention_ids: vec![],
                            mention_names: vec![],
                            session_id: None,
                            context_bundle: Some(
                                json!({"origin":"human","items":[],"prompt":"Supplementary text"}),
                            ),
                            content_data: None,
                            msg_id: None,
                        },
                        Default::default(),
                        pending,
                    )
                    .await
                    .unwrap();
                    committed_receipt(&db, account, channel, id).await
                }
                _ => panic!("unexpected admission"),
            }
        }));
    }
    let receipts = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let mut r = Vec::new();
        for task in tasks {
            r.push(task.await.unwrap());
        }
        r
    })
    .await
    .expect("duplicates must not exhaust the connection pool");
    assert!(receipts.iter().all(|r| r == &receipts[0]));
    let receipt = &receipts[0];
    let message = receipt["message_id"].as_str().unwrap();
    assert_eq!(receipt["submission_status"], "COMMITTED");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE channel_id=$1")
        .bind(channel.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let jobs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM background_jobs WHERE idempotency_key=$1")
            .bind(format!("v2-message:{message}"))
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(jobs, 1);
    assert!(matches!(
        admit(&db, account, channel, id, "b".repeat(64))
            .await
            .unwrap(),
        Admission::Conflict
    ));
    // The receipt freezes the admitted Bot/Session/Turn even after promotion
    // and disconnect; supplementary prompt text reaches the existing connector.
    let bot = Uuid::new_v4();
    sqlx::query("INSERT INTO bots(bot_id,username,created_by,external_processor,binding_config) VALUES($1,$2,$3,FALSE,$4)")
        .bind(bot.to_string()).bind(format!("receipt-bot-{bot}")).bind(account.to_string())
        .bind(json!({"acp_security":{"require_capability":false}})).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO channel_memberships(channel_id,member_id,member_type,role) VALUES($1,$2,'bot','member')")
        .bind(channel.to_string()).bind(bot.to_string()).execute(&db).await.unwrap();
    let ready = InProcessBotLocator::new();
    let (control, mut offers) = tokio::sync::mpsc::channel(8);
    let (data, _) = tokio::sync::mpsc::channel(8);
    let host = Uuid::new_v4();
    let connection = Uuid::new_v4();
    let _bound = ready.bind_control(bot, host, connection, control);
    ready.set_task_acceptance(bot, connection, true);
    ready.bind_data(bot, host, Uuid::new_v4(), data);
    let primary = crate::domain::sessions::ensure_primary_session_workspace(
        &db,
        bot,
        &bot.to_string(),
        &channel.to_string(),
        None,
        &[],
    )
    .await
    .unwrap();
    let other = crate::domain::sessions::create_channel_session(
        &db,
        bot,
        &bot.to_string(),
        &channel.to_string(),
        None,
        &[],
    )
    .await
    .unwrap();
    let mut target_bytes = *id.as_bytes();
    target_bytes[14] ^= 1;
    let targeted = Uuid::from_bytes(target_bytes);
    let Admission::New(pending) = admit(&db, account, channel, targeted, "d".repeat(64))
        .await
        .unwrap()
    else {
        panic!("targeted admission");
    };
    let locator: Arc<dyn BotLocator> = ready;
    messages::create_message_with_submission(
        &db,
        &fanout,
        &streams,
        &locator,
        CreateMessageParams {
            user_id: account,
            channel_id: channel,
            content: "Review".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![bot],
            mention_names: vec![],
            session_id: None,
            context_bundle: Some(
                json!({"origin":"human","items":[],"prompt":"Use this supplementary note"}),
            ),
            content_data: None,
            msg_id: None,
        },
        Default::default(),
        pending,
    )
    .await
    .unwrap();
    let offer = tokio::time::timeout(std::time::Duration::from_secs(3), offers.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        offer["trigger_message"]["text"],
        "Review\n\nSupplementary context:\nUse this supplementary note"
    );
    let frozen = committed_receipt(&db, account, channel, targeted).await;
    assert_eq!(frozen["accepted_targets"][0]["bot_id"], bot.to_string());
    assert_eq!(
        frozen["accepted_targets"][0]["session_id"],
        primary.session_id.to_string()
    );
    let run: String = sqlx::query_scalar("SELECT bot_run_id FROM bot_runs WHERE task_id=$1")
        .bind(offer["task_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(frozen["accepted_targets"][0]["turn_id"], run);
    crate::domain::sessions::set_primary_session(&db, bot, &channel.to_string(), other.session_id)
        .await
        .unwrap();
    drop(locator);
    let Admission::Replay(replayed) = admit(&db, account, channel, targeted, "d".repeat(64))
        .await
        .unwrap()
    else {
        panic!("frozen replay");
    };
    assert_eq!(replayed, frozen);
    assert!(offers.try_recv().is_err());
    // Simulate an existing receipt whose UUID has aged beyond the admission
    // window. Its original targets still win over current routing.
    let aged: Uuid = "01700000-0000-7000-8000-000000000003".parse().unwrap();
    sqlx::query("UPDATE message_submissions SET submission_id=$1,receipt=jsonb_set(receipt,'{submission_id}',to_jsonb($1::text)) WHERE account_id=$2 AND submission_id=$3")
        .bind(aged.to_string()).bind(account.to_string()).bind(targeted.to_string()).execute(&db).await.unwrap();
    let Admission::Replay(aged_receipt) = admit(&db, account, channel, aged, "d".repeat(64))
        .await
        .unwrap()
    else {
        panic!("old committed receipt must replay before age check");
    };
    assert_eq!(aged_receipt["accepted_targets"], frozen["accepted_targets"]);

    sqlx::query("UPDATE messages SET is_deleted=TRUE WHERE msg_id=$1")
        .bind(message)
        .execute(&db)
        .await
        .unwrap();
    assert!(matches!(
        admit(&db, account, channel, id, "a".repeat(64))
            .await
            .unwrap(),
        Admission::Deleted
    ));
    assert_eq!(
        committed_receipt(&db, account, channel, id).await,
        json!({"deleted":true})
    );
    let retained: Option<Value> =
        sqlx::query_scalar("SELECT receipt FROM message_submissions WHERE submission_id=$1")
            .bind(id.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(retained.is_none());
    assert_eq!(cleanup(&db).await.unwrap(), 0);
    sqlx::query("UPDATE message_submissions SET deleted_at=clock_timestamp()-INTERVAL '91 days' WHERE submission_id=$1").bind(id.to_string()).execute(&db).await.unwrap();
    // Use an old UUID to demonstrate that physical cleanup cannot revive it.
    let old: Uuid = "01700000-0000-7000-8000-000000000001".parse().unwrap();
    sqlx::query("UPDATE message_submissions SET submission_id=$1 WHERE submission_id=$2")
        .bind(old.to_string())
        .bind(id.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(cleanup(&db).await.unwrap(), 1);
    assert!(matches!(
        admit(&db, account, channel, old, "a".repeat(64))
            .await
            .unwrap(),
        Admission::Expired
    ));
    // An aborted admission leaves no receipt or notification intent behind.
    let mut retry_bytes = *id.as_bytes();
    retry_bytes[15] ^= 1;
    let retry = Uuid::from_bytes(retry_bytes);
    let Admission::New(mut pending) = admit(&db, account, channel, retry, "c".repeat(64))
        .await
        .unwrap()
    else {
        panic!("new ID");
    };
    let mut tx = pending.tx.take().unwrap();
    let ghost = Uuid::new_v4();
    sqlx::query("INSERT INTO messages(msg_id,channel_id,sender_id,sender_type,content) VALUES($1,$2,$3,'user','Rolled back')").bind(ghost.to_string()).bind(channel.to_string()).bind(account.to_string()).execute(&mut *tx).await.unwrap();
    complete(&mut tx, &pending, ghost).await.unwrap();
    tx.rollback().await.unwrap();
    assert!(matches!(
        lookup(&db, account, channel, retry).await.unwrap(),
        Lookup::Unknown
    ));
    let ghost_jobs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM background_jobs WHERE idempotency_key=$1")
            .bind(format!("v2-message:{ghost}"))
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(ghost_jobs, 0);
    // Hard deletion uses the same tombstone path.
    let Admission::New(mut pending) = admit(&db, account, channel, retry, "c".repeat(64))
        .await
        .unwrap()
    else {
        panic!("retry after rollback");
    };
    let mut tx = pending.tx.take().unwrap();
    sqlx::query("INSERT INTO messages(msg_id,channel_id,sender_id,sender_type,content) VALUES($1,$2,$3,'user','Hard delete')").bind(ghost.to_string()).bind(channel.to_string()).bind(account.to_string()).execute(&mut *tx).await.unwrap();
    complete(&mut tx, &pending, ghost).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("DELETE FROM messages WHERE msg_id=$1")
        .bind(ghost.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        committed_receipt(&db, account, channel, retry).await,
        json!({"deleted":true})
    );
    sqlx::query("DELETE FROM channel_memberships WHERE channel_id=$1 AND member_id=$2")
        .bind(channel.to_string())
        .bind(account.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert!(matches!(
        lookup(&db, account, channel, retry).await,
        Err(AppError::NotFound)
    ));
    db.close().await;
    if let Some((admin, name)) = scratch {
        drop_scratch_database(&admin, &name).await.unwrap();
        admin.close().await;
    }
}
