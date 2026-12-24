//! R4-2 集成测试：对真实 Postgres 跑核心数据流不变量（白盒，直接调真实函数）。
//!
//! 用 `#[sqlx::test]`：每个测试拿到一个隔离的临时数据库（自动建库 + 跑
//! `./migrations` + 测后删库）。运行需 `DATABASE_URL` 指向一个可 CREATE DATABASE
//! 的 Postgres（CLAUDE.md：URL 走环境变量，不硬编码端口），例如：
//!
//! ```bash
//! DATABASE_URL=postgres://cheers:cheers@localhost:5432/cheers \
//!   cargo test --test flows
//! ```
//!
//! 覆盖：I2（channel_seq gap-free）、流程 2（create_message 落库 + 连续 seq）、
//! 流程 8（since-seq 补齐）、流程 4（done finalize + 幂等）、R5（并发 dispatch 只派一次）。
//!
//! 用 feature `integration` 门控：默认 `cargo test`（单测 job）不跑这些、无需 DB；
//! 集成 job 跑 `cargo test --features integration --test flows`。
#![cfg(feature = "integration")]

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use async_trait::async_trait;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use server::api::{friends, notifications};
use server::domain::dms;
use server::domain::messages::{self, CreateMessageParams};
use server::domain::workspaces;
use server::domain::{auth_sessions, channel_seq};
use server::gateway::dispatch_intents;
use server::gateway::realtime::fanout::{Fanout, InProcessFanout};
use server::gateway::registry::{BotLocator, BotRegistry, InProcessBotLocator};
use server::gateway::stream::{self, StreamRegistry};
use server::resource::files;

// ── 测试夹具（最小行）──────────────────────────────────────────────────────────

async fn seed_workspace(db: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (workspace_id, name) VALUES ($1, 'test-ws')")
        .bind(id.to_string())
        .execute(db)
        .await
        .unwrap();
    id
}

async fn seed_channel(db: &PgPool, workspace_id: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO channels (channel_id, workspace_id, name) VALUES ($1, $2, 'general')")
        .bind(id.to_string())
        .bind(workspace_id.to_string())
        .execute(db)
        .await
        .unwrap();
    id
}

async fn seed_user(db: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (user_id, username, password_hash, display_name)
         VALUES ($1, $2, 'x', 'Tester')",
    )
    .bind(id.to_string())
    .bind(format!("u-{id}")) // username 唯一
    .execute(db)
    .await
    .unwrap();
    id
}

async fn add_member(db: &PgPool, channel_id: Uuid, member_id: Uuid, member_type: &str) {
    add_member_role(db, channel_id, member_id, member_type, "member").await;
}

async fn add_member_role(
    db: &PgPool,
    channel_id: Uuid,
    member_id: Uuid,
    member_type: &str,
    role: &str,
) {
    if member_type == "user" {
        sqlx::query(
            "INSERT INTO workspace_memberships (workspace_id, user_id, role, status)
             SELECT workspace_id, $2, 'member', 'active' FROM channels WHERE channel_id = $1
             ON CONFLICT (workspace_id, user_id)
             DO UPDATE SET status = 'active'",
        )
        .bind(channel_id.to_string())
        .bind(member_id.to_string())
        .execute(db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO channel_memberships (channel_id, member_id, member_type, role)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(channel_id.to_string())
    .bind(member_id.to_string())
    .bind(member_type)
    .bind(role)
    .execute(db)
    .await
    .unwrap();
}

fn fanout() -> Arc<dyn Fanout> {
    InProcessFanout::new()
}

#[sqlx::test]
async fn recent_auth_accepts_fresh_or_stepped_up_sessions_only(db: PgPool) {
    let user_id = seed_user(&db).await.to_string();
    let session_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO auth_sessions
         (session_id, user_id, client_type, token_family_id, authenticated_at,
          absolute_expires_at)
         VALUES ($1, $2, 'web', $3, NOW(), NOW() + INTERVAL '1 day')",
    )
    .bind(&session_id)
    .bind(&user_id)
    .bind(Uuid::new_v4().to_string())
    .execute(&db)
    .await
    .unwrap();

    auth_sessions::require_recent_auth(&db, &user_id, &session_id)
        .await
        .unwrap();

    sqlx::query(
        "UPDATE auth_sessions
         SET authenticated_at = NOW() - INTERVAL '16 minutes'
         WHERE session_id = $1",
    )
    .bind(&session_id)
    .execute(&db)
    .await
    .unwrap();
    assert!(matches!(
        auth_sessions::require_recent_auth(&db, &user_id, &session_id).await,
        Err(server::errors::AppError::PreconditionRequired(_))
    ));

    sqlx::query("UPDATE auth_sessions SET step_up_at = NOW() WHERE session_id = $1")
        .bind(&session_id)
        .execute(&db)
        .await
        .unwrap();
    auth_sessions::require_recent_auth(&db, &user_id, &session_id)
        .await
        .unwrap();

    sqlx::query("UPDATE auth_sessions SET revoked_at = NOW() WHERE session_id = $1")
        .bind(&session_id)
        .execute(&db)
        .await
        .unwrap();
    assert!(matches!(
        auth_sessions::require_recent_auth(&db, &user_id, &session_id).await,
        Err(server::errors::AppError::PreconditionRequired(_))
    ));
}

// ── I2：channel_seq 并发分配 gap-free ─────────────────────────────────────────

/// 多个事务并发各分配一个 seq（行锁下序列化）。结果必为 1..=N 无洞无重，
/// 即 seq 序 == 提交序。
#[sqlx::test]
async fn i2_channel_seq_is_gap_free_under_concurrency(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;

    const N: i64 = 50;
    let mut handles = Vec::new();
    for _ in 0..N {
        let db = db.clone();
        handles.push(tokio::spawn(async move {
            let mut tx = db.begin().await.unwrap();
            let seq = channel_seq::allocate(&mut tx, ch).await.unwrap();
            tx.commit().await.unwrap();
            seq
        }));
    }

    let mut seqs = Vec::new();
    for h in handles {
        seqs.push(h.await.unwrap());
    }
    seqs.sort_unstable();

    let expected: Vec<i64> = (1..=N).collect();
    assert_eq!(seqs, expected, "channel_seq 必须连续无洞无重 (1..={N})");
}

// ── 流程 2 + I1：create_message 落库并分配连续 seq ────────────────────────────

/// 顺序发 N 条用户消息，每条返回的 seq 必须 1..N 连续，且落库 is_partial=FALSE。
/// 然后流程 8：since-seq 从 0 拉，应按 seq 升序拿到全部 N 条且无洞。
#[sqlx::test]
async fn flow2_create_message_assigns_contiguous_seq_and_since_seq_backfills(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let bot_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();

    const N: i64 = 5;
    for i in 0..N {
        let dto = messages::create_message(
            &db,
            &fanout,
            &registry,
            &bot_locator,
            CreateMessageParams {
                context_bundle: None,
                user_id: user,
                channel_id: ch,
                content: format!("msg {i}"),
                msg_type: None,
                reply_to_msg_id: None,
                file_ids: vec![],
                mention_ids: vec![],
                mention_names: vec![],
                session_id: None, // 默认 = 频道 primary session（本测试不针对 other session）
                msg_id: None,
                content_data: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(dto.channel_seq, Some(i + 1), "第 {i} 条 seq 应为 {}", i + 1);
    }

    // 流程 8：断线补齐——since-seq 从 0 拉全部，gap-free 升序。
    let page = messages::list_channel_messages_since_seq(&db, &ch, 0, 200)
        .await
        .unwrap();
    let seqs: Vec<i64> = page.messages.iter().filter_map(|m| m.channel_seq).collect();
    assert_eq!(
        seqs,
        (1..=N).collect::<Vec<_>>(),
        "since-seq 应连续返回 1..={N}"
    );

    // since-seq 从中间拉只返回更大的 seq。
    let page = messages::list_channel_messages_since_seq(&db, &ch, 2, 200)
        .await
        .unwrap();
    let seqs: Vec<i64> = page.messages.iter().filter_map(|m| m.channel_seq).collect();
    assert_eq!(seqs, vec![3, 4, 5], "since-seq=2 应只返回 3,4,5");
}

// ── Reply 路由：回复 bot 的消息（无 @mention）应触发该 bot ────────────────────

/// 无 @bot、无 default_bot，但 reply_to 指向 bot 的消息 → 该 bot 被派发；
/// 回复用户消息则保持静默（不误触发）。
#[sqlx::test]
async fn reply_to_bot_message_triggers_that_bot(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let counter = Arc::new(CountingBotLocator::default());
    let bot_locator: Arc<dyn BotLocator> = counter.clone();

    // 频道里已有一条 bot 消息（模拟 bot 此前的回复）。
    let bot_msg = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO messages (msg_id, channel_id, sender_id, sender_type, content, is_partial)
         VALUES ($1, $2, $3, 'bot', 'earlier bot answer', FALSE)",
    )
    .bind(bot_msg.to_string())
    .bind(ch.to_string())
    .bind(bot.to_string())
    .execute(&db)
    .await
    .unwrap();

    // 用户回复该 bot 消息，无任何 @mention → 应派发给该 bot。
    let dto = messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "再详细一点".into(),
            msg_type: None,
            reply_to_msg_id: Some(bot_msg),
            file_ids: vec![],
            mention_ids: vec![],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        dto.reply_to_msg_id.as_deref(),
        Some(bot_msg.to_string().as_str())
    );
    assert_eq!(
        counter.dispatched.load(Ordering::SeqCst),
        1,
        "回复 bot 消息必须触发该 bot"
    );

    // 对照组：回复用户自己的消息（无 default_bot）→ 不触发任何 bot。
    let user_msg = dto.msg_id.clone();
    messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "self follow-up".into(),
            msg_type: None,
            reply_to_msg_id: Some(user_msg.parse().unwrap()),
            file_ids: vec![],
            mention_ids: vec![],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        counter.dispatched.load(Ordering::SeqCst),
        1,
        "回复用户消息不应误触发 bot"
    );
}

// ── R5：并发 dispatch 同一 (trigger, bot) 只派一次 task ───────────────────────

/// 计数用的 BotLocator 测试替身：永远“在线”，记录 dispatch_task 调用次数。
#[derive(Default)]
struct CountingBotLocator {
    dispatched: AtomicUsize,
}

#[async_trait]
impl BotLocator for CountingBotLocator {
    async fn dispatch_task(&self, _bot_id: Uuid, _task: Value) -> bool {
        self.dispatched.fetch_add(1, Ordering::SeqCst);
        true // 在线，投递成功
    }
    async fn send_data(&self, _bot_id: Uuid, _frame: Value) -> bool {
        true
    }
    async fn is_online(&self, _bot_id: Uuid) -> bool {
        true
    }
    async fn supports_task_acceptance(&self, _bot_id: Uuid) -> bool {
        true
    }
}

/// Concurrent recoverers elect one delivery from an actual human admission.
/// An accepted run remains a tombstone after its placeholder is reclaimed.
#[sqlx::test]
async fn r5_concurrent_dispatch_dispatches_task_exactly_once(db: PgPool) {
    struct AdmissionBarrier(tokio::sync::Notify);
    #[async_trait]
    impl Fanout for AdmissionBarrier {
        async fn broadcast_channel(
            &self,
            _channel: Uuid,
            frame: server::gateway::realtime::frame::WireFrame,
        ) {
            if frame.frame_type == "message" && frame.data["sender_type"] == "user" {
                self.0.notify_one();
                std::future::pending::<()>().await;
            }
        }
        async fn broadcast_user(
            &self,
            _user: Uuid,
            _frame: server::gateway::realtime::frame::WireFrame,
        ) {
        }
    }
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let author = seed_user(&db).await;
    add_member(&db, ch, author, "user").await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let registry = StreamRegistry::new();
    let counter = Arc::new(CountingBotLocator::default());
    let locator: Arc<dyn BotLocator> = counter.clone();
    let trigger = Uuid::new_v4();
    let barrier = Arc::new(AdmissionBarrier(tokio::sync::Notify::new()));
    let request = {
        let (db, registry, locator, barrier) = (
            db.clone(),
            registry.clone(),
            locator.clone(),
            barrier.clone(),
        );
        tokio::spawn(async move {
            let publisher: Arc<dyn Fanout> = barrier;
            messages::create_message(
                &db,
                &publisher,
                &registry,
                &locator,
                CreateMessageParams {
                    user_id: author,
                    channel_id: ch,
                    content: "Concurrent recovery".into(),
                    msg_type: None,
                    reply_to_msg_id: None,
                    file_ids: vec![],
                    mention_ids: vec![bot],
                    mention_names: vec![],
                    session_id: None,
                    context_bundle: None,
                    msg_id: Some(trigger),
                    content_data: None,
                },
            )
            .await
        })
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), barrier.0.notified())
        .await
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    let publisher = fanout();
    let (a, b) = tokio::join!(
        dispatch_intents::deliver_trigger(&db, &publisher, &registry, &locator, trigger),
        dispatch_intents::deliver_trigger(&db, &publisher, &registry, &locator, trigger),
    );
    assert_eq!(a.unwrap() + b.unwrap(), 1, "one DB lease wins the offer");
    assert_eq!(counter.dispatched.load(Ordering::SeqCst), 1);
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT task_id,placeholder_msg_id FROM bot_runs WHERE trigger_msg_id=$1")
            .bind(trigger.to_string())
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows.len(), 1);
    let task: Uuid = rows[0].0.parse().unwrap();
    let placeholder: Uuid = rows[0].1.parse().unwrap();
    let grant = server::gateway::task_acceptance::claim(
        &db,
        bot,
        Uuid::new_v4(),
        task,
        placeholder,
        ch,
        Uuid::new_v4(),
    )
    .await
    .unwrap();
    assert!(matches!(
        grant.status,
        cheers_bridge_protocol::TaskAcceptanceStatus::Granted
    ));
    sqlx::query("DELETE FROM messages WHERE msg_id=$1")
        .bind(placeholder.to_string())
        .execute(&db)
        .await
        .unwrap();
    registry.remove(placeholder);
    assert_eq!(
        dispatch_intents::deliver_trigger(&db, &publisher, &registry, &locator, trigger)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        dispatch_intents::recover_once(&db, &publisher, &registry, &locator)
            .await
            .unwrap(),
        0
    );
    assert_eq!(counter.dispatched.load(Ordering::SeqCst), 1);
    let retained: String =
        sqlx::query_scalar("SELECT task_id FROM bot_runs WHERE placeholder_msg_id=$1")
            .bind(placeholder.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(retained, task.to_string());
    let recreated: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE msg_id=$1")
        .bind(placeholder.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        recreated, 0,
        "accepted cleanup cannot mint another task identity"
    );
}

// ── #330：频道内并发发送的多条不同用户消息，每条都应各自落库+各自派发一次 ──────

/// 复现 #330（“频繁给 bot 发消息会吞消息”）：同一频道、同一用户几乎同时发出 N 条
/// *不同* 消息（各自独立的 trigger_msg_id），频道设了 default_bot。
/// 期望：N 条消息全部落库（seq 1..N 无洞无重复），且 dispatch_task 恰好被调用 N 次
/// （每条消息各触发一次该 bot，互不覆盖/互不丢弃）。
#[sqlx::test]
async fn issue_330_concurrent_distinct_messages_all_persist_and_dispatch_once_each(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    sqlx::query("UPDATE channels SET default_bot_id = $1 WHERE channel_id = $2")
        .bind(bot.to_string())
        .bind(ch.to_string())
        .execute(&db)
        .await
        .unwrap();

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let counter = Arc::new(CountingBotLocator::default());
    let bot_locator: Arc<dyn BotLocator> = counter.clone();

    const N: usize = 5;
    let mut handles = Vec::new();
    for i in 0..N {
        let (db, fanout, registry, bot_locator) = (
            db.clone(),
            fanout.clone(),
            registry.clone(),
            bot_locator.clone(),
        );
        handles.push(tokio::spawn(async move {
            messages::create_message(
                &db,
                &fanout,
                &registry,
                &bot_locator,
                CreateMessageParams {
                    context_bundle: None,
                    user_id: user,
                    channel_id: ch,
                    content: format!("rapid {i}"),
                    msg_type: None,
                    reply_to_msg_id: None,
                    file_ids: vec![],
                    mention_ids: vec![],
                    mention_names: vec![],
                    session_id: None,
                    msg_id: None,
                    content_data: None,
                },
            )
            .await
        }));
    }

    let mut dtos = Vec::new();
    for h in handles {
        dtos.push(h.await.unwrap().expect("create_message should not fail"));
    }

    // 全部 N 条用户消息都必须落库，seq 1..N 各不相同、连续无洞。
    let mut seqs: Vec<i64> = dtos.iter().filter_map(|d| d.channel_seq).collect();
    seqs.sort_unstable();
    assert_eq!(
        seqs,
        (1..=N as i64).collect::<Vec<_>>(),
        "并发 {N} 条不同消息的 channel_seq 必须连续无洞无重复（#330 回归）"
    );
    let user_msg_count: i64 = sqlx::query(
        "SELECT COUNT(*) AS c FROM messages WHERE channel_id = $1 AND sender_type = 'user'",
    )
    .bind(ch.to_string())
    .fetch_one(&db)
    .await
    .unwrap()
    .try_get("c")
    .unwrap();
    assert_eq!(
        user_msg_count, N as i64,
        "N 条用户消息必须全部落库，一条不少"
    );

    // 发送路径对每条 intent 只即时投递一次；负载下某次投递失败或超时会留给
    // 恢复循环（5 秒退避）重试。产品承诺的是“最终恰好一次”，所以计数前先跑恢复。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while counter.dispatched.load(Ordering::SeqCst) < N && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        dispatch_intents::recover_once(&db, &fanout, &registry, &bot_locator)
            .await
            .unwrap();
    }

    // 每条用户消息各自的 trigger 都应触发该 default bot 一次 —— 恰好 N 次，
    // 一次不多（幂等）也一次不少（#330：并发下不应互相顶掉丢派发）。
    assert_eq!(
        counter.dispatched.load(Ordering::SeqCst),
        N,
        "每条独立消息都应各自派发一次 task，共 {N} 次"
    );

    // 每条消息各自派发的占位 bot 消息也应各自落库（N 条，互不覆盖）。
    let placeholder_count: i64 = sqlx::query(
        "SELECT COUNT(*) AS c FROM messages WHERE channel_id = $1 AND sender_type = 'bot'",
    )
    .bind(ch.to_string())
    .fetch_one(&db)
    .await
    .unwrap()
    .try_get("c")
    .unwrap();
    assert_eq!(
        placeholder_count, N as i64,
        "每条消息应各有一条独立的占位回复"
    );
}

// ── 流程 4：done 落库 finalize；迟到的第二个 done 幂等（不双写、不耗 seq）──────

/// Dispatch and accept a real execution, then finalize its result. Exact delivery
/// replay confirms the durable receipt without consuming another channel sequence.
#[sqlx::test]
async fn flow4_done_finalizes_and_second_done_is_idempotent(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let transport = InProcessBotLocator::new();
    let (mut control, _data) = ready_resource_bot(&transport, bot);
    let locator: Arc<dyn BotLocator> = transport.clone();
    let trigger = Uuid::new_v4();
    let trigger_author = seed_user(&db).await;
    add_member(&db, ch, trigger_author, "user").await;
    messages::create_message(
        &db,
        &fanout,
        &registry,
        &locator,
        CreateMessageParams {
            user_id: trigger_author,
            channel_id: ch,
            content: "trigger".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![bot],
            mention_names: vec![],
            session_id: None,
            context_bundle: None,
            msg_id: Some(trigger),
            content_data: None,
        },
    )
    .await
    .unwrap();
    let task = tokio::time::timeout(std::time::Duration::from_secs(5), control.recv())
        .await
        .unwrap()
        .unwrap();
    let placeholder: Uuid = task["placeholder_msg_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let session: Uuid = task["session_id"].as_str().unwrap().parse().unwrap();

    // Nested under trigger + session stamped before finalize.
    let pre =
        sqlx::query("SELECT in_reply_to_msg_id, content_data FROM messages WHERE msg_id = $1")
            .bind(placeholder.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    let reply_to: Option<String> = pre.try_get("in_reply_to_msg_id").unwrap();
    assert_eq!(
        reply_to.as_deref(),
        Some(trigger.to_string().as_str()),
        "bot placeholder nests under trigger"
    );
    let content_data: Option<Value> = pre.try_get("content_data").unwrap();
    assert_eq!(
        content_data
            .as_ref()
            .and_then(|v| v.get("session_id"))
            .and_then(|v| v.as_str()),
        Some(session.to_string().as_str()),
        "placeholder content_data carries session_id for reply reuse"
    );

    let task_id: String =
        sqlx::query_scalar("SELECT task_id FROM bot_runs WHERE placeholder_msg_id=$1")
            .bind(placeholder.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    let execution_id = Uuid::new_v4();
    let grant = server::gateway::task_acceptance::claim(
        &db,
        bot,
        transport.control_generation(bot).await.unwrap(),
        task_id.parse().unwrap(),
        placeholder,
        ch,
        execution_id,
    )
    .await
    .unwrap();
    assert_eq!(
        grant.status,
        cheers_bridge_protocol::TaskAcceptanceStatus::Granted
    );
    let cards = serde_json::json!([{"v":1,"kind":"resource_ref","uri":"cheers:desk/forms/report.a2ui.json"}]);
    let attach =
        serde_json::json!({"channel_id":ch,"msg_id":placeholder,"cards_json":cards.to_string()});
    let other_bot = Uuid::new_v4();
    add_member(&db, ch, other_bot, "bot").await;
    let denied =
        server::resource::messages::handle_cards_write(&db, &Principal::bot(other_bot), &attach)
            .await;
    assert!(
        denied.is_err(),
        "another bot cannot attach cards to this reply"
    );
    let staged = server::resource::messages::handle_cards_write(&db, &Principal::bot(bot), &attach)
        .await
        .unwrap();
    assert_eq!(staged["staged"], true);
    assert_eq!(staged["content_data"]["pending_cards"], cards);
    assert!(staged["content_data"].get("cards").is_none());

    // done 帧 → finalize。
    let frame = serde_json::json!({ "type":"done", "client_msg_id":Uuid::new_v4(),
        "msg_id": placeholder, "content": "hello", "execution":{
            "task_id":task_id,"execution_id":execution_id,"channel_id":ch} });
    let first = stream::handle_done(&registry, &fanout, &db, &locator, bot, &frame)
        .await
        .expect("first done should finalize");
    assert_eq!(first, stream::TerminalOutcome::Committed);

    let row = sqlx::query(
        "SELECT is_partial, channel_seq, content, in_reply_to_msg_id, content_data
         FROM messages WHERE msg_id = $1",
    )
    .bind(placeholder.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let is_partial: bool = row.try_get("is_partial").unwrap();
    let seq: Option<i64> = row.try_get("channel_seq").unwrap();
    let content: String = row.try_get("content").unwrap();
    assert!(!is_partial, "done 后占位应 finalize");
    assert_eq!(
        seq,
        Some(2),
        "the human trigger takes seq 1; finalizing the placeholder takes seq 2"
    );
    assert_eq!(content, "hello");
    let reply_to_after: Option<String> = row.try_get("in_reply_to_msg_id").unwrap();
    assert_eq!(
        reply_to_after.as_deref(),
        Some(trigger.to_string().as_str()),
        "finalize must keep in_reply_to_msg_id"
    );
    let content_data_after: Option<Value> = row.try_get("content_data").unwrap();
    assert_eq!(
        content_data_after
            .as_ref()
            .and_then(|v| v.get("session_id"))
            .and_then(|v| v.as_str()),
        Some(session.to_string().as_str()),
        "finalize must keep content_data.session_id"
    );

    let finalized = content_data_after.as_ref().unwrap();
    assert_eq!(finalized["cards"], cards);
    assert!(finalized.get("pending_cards").is_none());
    let published =
        server::resource::messages::handle_cards_write(&db, &Principal::bot(bot), &attach)
            .await
            .unwrap();
    assert_eq!(
        published["staged"], false,
        "late card writes update the finalized reply"
    );

    // An exact retransmission acknowledges its original commit, without effects.
    let second = stream::handle_done(&registry, &fanout, &db, &locator, bot, &frame).await;
    assert_eq!(second.unwrap(), stream::TerminalOutcome::Replayed);

    // I2: replay consumes no sequence, so next_seq remains 2.
    let next_seq: i64 = sqlx::query("SELECT next_seq FROM channels WHERE channel_id = $1")
        .bind(ch.to_string())
        .fetch_one(&db)
        .await
        .unwrap()
        .try_get("next_seq")
        .unwrap();
    assert_eq!(next_seq, 2, "二次 finalize 不得消费 seq（事务回滚，无洞）");
}

// ── M2 Slice 0：resource dispatch / fs.* 回归锁 ────────────────────────────────
//
// develop 上 `resource::dispatch` 与 `fs.*` 此前零测试覆盖。Slice 1（user→dispatch
// 桥）会给 dispatch 接入新的 `Principal::user` 入口；这些测试先把现有
// `Principal::bot` 行为（fs 往返、channel-role 鉴权、未知 verb fallback）锁住，
// 作为后续改 dispatch 的安全网。

use server::resource::{dispatch, dispatch_user, Principal};

async fn seed_bot(db: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO bots (bot_id, username) VALUES ($1, $2)")
        .bind(id.to_string())
        .bind(format!("b-{id}")) // username 唯一
        .execute(db)
        .await
        .unwrap();
    id
}

fn ready_resource_bot(
    locator: &Arc<InProcessBotLocator>,
    bot: Uuid,
) -> (
    tokio::sync::mpsc::Receiver<Value>,
    tokio::sync::mpsc::Receiver<Value>,
) {
    let test_host = uuid::Uuid::new_v4();
    let connection = Uuid::new_v4();
    let (control_tx, control_rx) = tokio::sync::mpsc::channel(8);
    let (data_tx, data_rx) = tokio::sync::mpsc::channel(8);
    let _supersede = locator.bind_control(bot, test_host, connection, control_tx);
    locator.bind_data(bot, test_host, Uuid::new_v4(), data_tx);
    assert!(locator.set_task_acceptance(bot, connection, true));
    (control_rx, data_rx)
}

fn req(resource: &str, params: Value) -> Value {
    serde_json::json!({ "req_id": "t", "resource": resource, "params": params })
}

/// fs.write → read → ls → edit → read → rm → read(404)，全程经 `dispatch`，
/// 用 `Principal::bot` 模拟外接 agent 的资源访问路径。
#[sqlx::test]
async fn m2_fs_roundtrip_through_dispatch(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let who = Principal::bot(bot);
    let cid = ch.to_string();

    // write（create-only：if_version=0）
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.write",
            serde_json::json!({ "channel_id": cid, "path": "notes/a.md", "content": "hello", "if_version": 0 }),
        ),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "fs.write 应成功: {r}");
    assert_eq!(r["data"]["version"], 1, "新建文件 version=1");

    // read 回来内容一致
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": cid, "path": "notes/a.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true);
    assert_eq!(r["data"]["content"], "hello");

    // ls 子树含该文件
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.ls",
            serde_json::json!({ "channel_id": cid, "path": "notes" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true);
    let paths: Vec<&str> = r["data"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["path"].as_str())
        .collect();
    assert!(
        paths.contains(&"notes/a.md"),
        "ls 应列出 notes/a.md: {paths:?}"
    );

    // edit：string-replace
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.edit",
            serde_json::json!({ "channel_id": cid, "path": "notes/a.md", "old_string": "hello", "new_string": "world" }),
        ),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "fs.edit 应成功: {r}");

    let r = dispatch(
        &db,
        who,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": cid, "path": "notes/a.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["data"]["content"], "world", "edit 后内容应更新");

    // rm
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.rm",
            serde_json::json!({ "channel_id": cid, "path": "notes/a.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "fs.rm 应成功: {r}");

    // read → NOT_FOUND
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": cid, "path": "notes/a.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "NOT_FOUND", "删后再读应 NOT_FOUND: {r}");
}

/// 非频道成员的 bot：读写都应 NOT_MEMBER（channel-role 是唯一授权事实源）。
#[sqlx::test]
async fn m2_fs_authz_non_member_rejected(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let outsider = seed_bot(&db).await; // 故意不 add_member
    let who = Principal::bot(outsider);
    let cid = ch.to_string();

    let r = dispatch(
        &db,
        who,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": cid, "path": "x.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "NOT_MEMBER",
        "非成员读应 NOT_MEMBER: {r}"
    );

    let r = dispatch(
        &db,
        who,
        &req(
            "fs.write",
            serde_json::json!({ "channel_id": cid, "path": "x.md", "content": "nope" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "NOT_MEMBER",
        "非成员写应 NOT_MEMBER: {r}"
    );
}

/// pin：`.workbench.json` 的 `pinned` 列表 + 文件内容 → load_pinned_context 格式化块。
/// 这是「提示词模板每次注入」的网关半边（连接器半边见 bridge_runtime build_prompt 测试）。
#[sqlx::test]
async fn m2_pinned_context_from_workbench_config(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    use server::gateway::dispatcher::load_pinned_context;
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let who = Principal::bot(bot);
    let cid = ch.to_string();

    // 写提示词文件 + .workbench.json 的 pin 列表（走真实 fs.* 路径）
    let _ = dispatch(
        &db,
        who,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": "prompts/sys.md", "content": "Always end with ZEBRA.", "if_version": 0 })),
     &resource_locator,)
    .await;
    let _ = dispatch(
        &db,
        who,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": ".workbench.json", "content": "{\"pinned\":[\"prompts/sys.md\"]}", "if_version": 0 })),
     &resource_locator,)
    .await;

    let pinned = load_pinned_context(&db, ch).await.unwrap();
    assert_eq!(pinned.len(), 1, "应载入 1 个 pin 块: {pinned:?}");
    assert!(
        pinned[0].contains("prompts/sys.md"),
        "块应标注路径: {pinned:?}"
    );
    assert!(
        pinned[0].contains("Always end with ZEBRA."),
        "块应含文件内容: {pinned:?}"
    );
}

/// 未知 verb → UNKNOWN_RESOURCE（dispatch fallback 行为锁定）。
#[sqlx::test]
async fn m2_dispatch_unknown_resource(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let r = dispatch(
        &db,
        Principal::bot(Uuid::new_v4()),
        &req("fs.teleport", serde_json::json!({})),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "UNKNOWN_RESOURCE",
        "未知 verb 应 UNKNOWN_RESOURCE: {r}"
    );
}

// ── M2 Slice 1：user→dispatch 桥（dispatch_user）的鉴权契约 ────────────────────
//
// 浏览器 WS 经 `resource_req` → `dispatch_user(Principal::user)`。在通用 dispatch
// 的 channel-role 鉴权之上，破坏性 `fs.rm`/`fs.mv` 收紧到 owner/admin（评审：
// 普通 member 不应能一帧 `rm -r` 掉整个工作区，含 agent 记忆）。bot 路径不受此限。

/// member 可读写，但破坏性 `fs.rm` 被拒（PERMISSION_DENIED）。
#[sqlx::test]
async fn m2_user_member_can_write_but_not_rm(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await; // role = member
    let cid = ch.to_string();

    let r = dispatch_user(
        &db,
        user,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": "a.md", "content": "hi", "if_version": 0 })),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "member 经 user 桥应可写: {r}");

    let r = dispatch_user(
        &db,
        user,
        &req(
            "fs.rm",
            serde_json::json!({ "channel_id": cid, "path": "a.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "PERMISSION_DENIED",
        "member 破坏性 rm 应被拒: {r}"
    );
}

/// owner/admin 可执行破坏性 `fs.rm`。
#[sqlx::test]
async fn m2_user_admin_can_rm(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let admin = seed_user(&db).await;
    add_member_role(&db, ch, admin, "user", "admin").await;
    let cid = ch.to_string();

    let _ = dispatch_user(
        &db,
        admin,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": "a.md", "content": "hi", "if_version": 0 })),
     &resource_locator,)
    .await;
    let r = dispatch_user(
        &db,
        admin,
        &req(
            "fs.rm",
            serde_json::json!({ "channel_id": cid, "path": "a.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "admin 应可 rm: {r}");
}

/// 非频道成员经 user 桥读 → NOT_MEMBER（与 bot 路径一致，channel-role 唯一事实源）。
#[sqlx::test]
async fn m2_user_non_member_rejected(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let outsider = seed_user(&db).await; // 故意不 add_member
    let r = dispatch_user(
        &db,
        outsider,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": ch.to_string(), "path": "x.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "NOT_MEMBER",
        "非成员经 user 桥应 NOT_MEMBER: {r}"
    );
}

// ── M2 Slice 2：fs.* 写入安全上限（DoS 防护）─────────────────────────────────
//
// user 桥让浏览器能写 context_files（TEXT 入库 + 全量 WS 广播）。单文件硬上限
// 256KB，超限回 CONTENT_TOO_LARGE；对 bot 与 user 路径同等生效（安全上限，非授权）。

/// 超 256KB 的写入被拒；append 把已有文件推过上限也被拒（覆盖 update_content 路径）；
/// 正常小写入通过。
#[sqlx::test]
async fn m2_fs_write_size_cap(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let who = Principal::bot(bot);
    let cid = ch.to_string();

    // 直接写超限内容 → CONTENT_TOO_LARGE
    let huge = "x".repeat(256 * 1024 + 1);
    let r = dispatch(
        &db,
        who,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": "big.bin", "content": huge, "if_version": 0 })),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "CONTENT_TOO_LARGE",
        "超限写入应被拒: {r}"
    );

    // 接近上限的文件 + append 推过上限 → 也被拒（enforce_file_size 在 update_content）
    let near = "y".repeat(256 * 1024 - 10);
    let r = dispatch(
        &db,
        who,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": "grow.md", "content": near, "if_version": 0 })),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "接近上限的写入应通过: {r}");
    let r = dispatch(
        &db,
        who,
        &req("fs.append", serde_json::json!({ "channel_id": cid, "path": "grow.md", "content": "zzzzzzzzzzzzzzzzzzzz" })),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(
        r["error"]["code"], "CONTENT_TOO_LARGE",
        "append 推过上限应被拒: {r}"
    );

    // 正常小写入仍通过
    let r = dispatch(
        &db,
        who,
        &req("fs.write", serde_json::json!({ "channel_id": cid, "path": "ok.md", "content": "small", "if_version": 0 })),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "正常写入应通过: {r}");
}

// 会话/工作区模型(2026-06-24):personal workspace 惰性创建,每用户至多一个(偏唯一索引)。
#[sqlx::test]
async fn personal_workspace_get_or_create_is_idempotent(db: PgPool) {
    let user = seed_user(&db).await;

    let ws1 = workspaces::get_or_create_personal_workspace(&db, user)
        .await
        .unwrap();
    let ws2 = workspaces::get_or_create_personal_workspace(&db, user)
        .await
        .unwrap();
    assert_eq!(ws1, ws2, "同一用户的 personal workspace 必须复用,不新建");

    // kind/owner 正确,且全库该用户只有一个 personal ws
    let row = sqlx::query("SELECT kind, owner_user_id FROM workspaces WHERE workspace_id = $1")
        .bind(ws1.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>("kind"), "personal");
    assert_eq!(
        row.get::<Option<String>, _>("owner_user_id"),
        Some(user.to_string())
    );

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM workspaces WHERE owner_user_id = $1 AND kind = 'personal'",
    )
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1, "每用户至多一个 personal workspace");

    // 不同用户各自独立
    let other = seed_user(&db).await;
    let ws_other = workspaces::get_or_create_personal_workspace(&db, other)
        .await
        .unwrap();
    assert_ne!(ws1, ws_other);
}

// DM = type='dm' channel,按成员对去重、与发起方无关、两人成员、锚在发起方 personal ws。
#[sqlx::test]
async fn dm_find_or_create_dedups_by_pair(db: PgPool) {
    let a = seed_user(&db).await;
    let b = seed_user(&db).await;

    let dm1 = dms::find_or_create_dm(&db, a, &b.to_string(), false)
        .await
        .unwrap();
    let dm2 = dms::find_or_create_dm(&db, a, &b.to_string(), false)
        .await
        .unwrap();
    assert_eq!(dm1, dm2, "同一对再建必复用");

    // 对称:b 发起与 a 的 DM,应是同一个(canonical key 与发起方无关)
    let dm3 = dms::find_or_create_dm(&db, b, &a.to_string(), false)
        .await
        .unwrap();
    assert_eq!(dm1, dm3, "DM 按成员对去重,不分发起方");

    // type='dm' + 恰好两人成员
    let typ: String = sqlx::query_scalar("SELECT type FROM channels WHERE channel_id = $1")
        .bind(dm1.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(typ, "dm");
    let members: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_memberships WHERE channel_id = $1")
            .bind(dm1.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(members, 2);

    // 锚在发起方(a)的 personal workspace
    let kind: String = sqlx::query_scalar(
        "SELECT w.kind FROM channels c JOIN workspaces w ON w.workspace_id = c.workspace_id WHERE c.channel_id = $1",
    )
    .bind(dm1.to_string()).fetch_one(&db).await.unwrap();
    assert_eq!(kind, "personal");

    // 不能跟自己 DM
    assert!(dms::find_or_create_dm(&db, a, &a.to_string(), false)
        .await
        .is_err());
}

#[sqlx::test]
async fn dm_user_bot_and_bot_user_share_one_canonical_channel(db: PgPool) {
    let user = seed_user(&db).await;
    let bot = seed_bot(&db).await;

    let first = dms::open_dm(
        &db,
        dms::Participant::User(user),
        dms::Participant::Bot(bot),
    )
    .await
    .unwrap();
    assert!(first.created);
    let reverse = dms::open_dm(
        &db,
        dms::Participant::Bot(bot),
        dms::Participant::User(user),
    )
    .await
    .unwrap();
    assert_eq!(first.channel_id, reverse.channel_id);
    assert!(!reverse.created);
    assert!(dms::open_dm(
        &db,
        dms::Participant::Bot(bot),
        dms::Participant::Bot(Uuid::new_v4()),
    )
    .await
    .is_err());
}

#[sqlx::test]
async fn non_dm_human_membership_requires_active_workspace_but_dm_is_exempt(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    let user = seed_user(&db).await;

    let invalid = sqlx::query(
        "INSERT INTO channel_memberships (channel_id, member_id, member_type, role)
         VALUES ($1, $2, 'user', 'member')",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await;
    assert!(
        invalid.is_err(),
        "deferred invariant must reject orphan channel membership"
    );

    let bot = seed_bot(&db).await;
    let dm = dms::open_dm(
        &db,
        dms::Participant::Bot(bot),
        dms::Participant::User(user),
    )
    .await
    .unwrap();
    let members: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_memberships WHERE channel_id = $1")
            .bind(dm.channel_id.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        members, 2,
        "DM memberships do not require the anchor workspace"
    );
}

#[sqlx::test]
async fn deferred_workspace_invariant_allows_transient_invalid_rows(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    let user = seed_user(&db).await;

    let mut tx = db.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO channel_memberships (channel_id, member_id, member_type, role)
         VALUES ($1, $2, 'user', 'member')",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "DELETE FROM channel_memberships
         WHERE channel_id = $1 AND member_id = $2",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();

    tx.commit()
        .await
        .expect("the deferred check must inspect final state, not the old row");
}

#[sqlx::test]
async fn stale_friend_decline_cannot_delete_an_accepted_friendship(db: PgPool) {
    let requester = seed_user(&db).await;
    let target = seed_user(&db).await;
    let friendship_id = Uuid::new_v4().to_string();
    let pair = if requester.to_string() <= target.to_string() {
        format!("{requester}:{target}")
    } else {
        format!("{target}:{requester}")
    };
    sqlx::query(
        "INSERT INTO friendships (friendship_id, user_id, friend_id, pair_key, status)
         VALUES ($1, $2, $3, $4, 'pending')",
    )
    .bind(&friendship_id)
    .bind(requester.to_string())
    .bind(target.to_string())
    .bind(pair)
    .execute(&db)
    .await
    .unwrap();

    sqlx::query(
        "UPDATE friendships SET status = 'accepted', responded_at = NOW()
         WHERE friendship_id = $1",
    )
    .bind(&friendship_id)
    .execute(&db)
    .await
    .unwrap();

    let removed = friends::delete_pending_friend_request(&db, &friendship_id, &target.to_string())
        .await
        .unwrap();
    assert!(removed.is_none(), "stale decline must be a harmless no-op");
    let status: String =
        sqlx::query_scalar("SELECT status FROM friendships WHERE friendship_id = $1")
            .bind(&friendship_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(status, "accepted", "accepted relationship must survive");
}

#[sqlx::test]
async fn native_push_devices_are_revoked_and_suspended_users_are_filtered(db: PgPool) {
    let user = seed_user(&db).await;
    sqlx::query(
        "INSERT INTO user_devices (user_id, push_token, platform)
         VALUES ($1, 'test-device-token', 'ios')",
    )
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        server::notify::active_device_tokens(&db, user).await.len(),
        1
    );

    sqlx::query("UPDATE users SET is_suspended = TRUE WHERE user_id = $1")
        .bind(user.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert!(
        server::notify::active_device_tokens(&db, user)
            .await
            .is_empty(),
        "suspended users must never be selected for APNs delivery"
    );

    server::notify::revoke_user_devices(&db, &user.to_string()).await;
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_devices WHERE user_id = $1")
        .bind(user.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        remaining, 0,
        "global revocation deletes native device tokens"
    );
}

#[sqlx::test]
async fn stale_workspace_decline_keeps_unlocked_channel_invites(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    let user = seed_user(&db).await;

    sqlx::query(
        "INSERT INTO workspace_memberships (workspace_id, user_id, role, status)
         VALUES ($1, $2, 'member', 'pending')",
    )
    .bind(workspace.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO channel_invites (channel_id, user_id, role)
         VALUES ($1, $2, 'member')",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();

    sqlx::query(
        "UPDATE workspace_memberships SET status = 'active'
         WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(workspace.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();
    let stale =
        workspaces::decline_pending_invite(&db, &workspace.to_string(), &user.to_string()).await;
    assert!(
        matches!(stale, Err(server::errors::AppError::NotFound)),
        "a stale decline must lose to the completed acceptance"
    );
    let remaining: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_invites WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 1, "the unlocked channel invite must survive");

    sqlx::query(
        "UPDATE workspace_memberships SET status = 'pending'
         WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(workspace.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();
    let removed =
        workspaces::decline_pending_invite(&db, &workspace.to_string(), &user.to_string())
            .await
            .unwrap();
    assert_eq!(removed, vec![channel.to_string()]);
    let remaining: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_invites WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 0, "a real decline consumes queued invites");
}

#[sqlx::test]
async fn channel_invite_activity_tracks_normal_and_two_stage_lifecycle(db: PgPool) {
    let inviter = seed_user(&db).await;
    let invitee = seed_user(&db).await;

    // Normal invitation: an active workspace member sees the channel Activity
    // DTO immediately, and deleting the durable invite resolves polling too.
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    sqlx::query(
        "INSERT INTO workspace_memberships (workspace_id, user_id, role, status)
         VALUES ($1, $2, 'member', 'active')",
    )
    .bind(workspace.to_string())
    .bind(invitee.to_string())
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO channel_invites (channel_id, user_id, role, invited_by)
         VALUES ($1, $2, 'member', $3)",
    )
    .bind(channel.to_string())
    .bind(invitee.to_string())
    .bind(inviter.to_string())
    .execute(&db)
    .await
    .unwrap();

    let visible = notifications::load_notifications(&db, &invitee.to_string())
        .await
        .unwrap();
    let item = visible
        .iter()
        .find(|item| item.id == format!("channel:{channel}"))
        .expect("active workspace member must see the channel invitation");
    assert_eq!(item.kind, "channel_invite");
    assert_eq!(
        item.workspace_id.as_deref(),
        Some(workspace.to_string().as_str())
    );
    assert_eq!(item.actor_id.as_deref(), Some(inviter.to_string().as_str()));

    sqlx::query("DELETE FROM channel_invites WHERE channel_id = $1 AND user_id = $2")
        .bind(channel.to_string())
        .bind(invitee.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert!(
        notifications::load_notifications(&db, &invitee.to_string())
            .await
            .unwrap()
            .iter()
            .all(|item| item.id != format!("channel:{channel}")),
        "accept/decline deletion must resolve the polled Activity item"
    );

    // Two-stage private invitation: only the workspace action is visible while
    // membership is pending; activating it atomically unlocks the queued channel
    // action in the same canonical Activity query used by every transport.
    let queued_workspace = seed_workspace(&db).await;
    let queued_channel = seed_channel(&db, queued_workspace).await;
    sqlx::query("UPDATE channels SET type = 'private' WHERE channel_id = $1")
        .bind(queued_channel.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships
            (workspace_id, user_id, role, status, invited_by, invited_at)
         VALUES ($1, $2, 'member', 'pending', $3, NOW())",
    )
    .bind(queued_workspace.to_string())
    .bind(invitee.to_string())
    .bind(inviter.to_string())
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO channel_invites (channel_id, user_id, role, invited_by)
         VALUES ($1, $2, 'member', $3)",
    )
    .bind(queued_channel.to_string())
    .bind(invitee.to_string())
    .bind(inviter.to_string())
    .execute(&db)
    .await
    .unwrap();

    let queued = notifications::load_notifications(&db, &invitee.to_string())
        .await
        .unwrap();
    assert!(queued.iter().any(|item| {
        item.id == format!("workspace:{queued_workspace}") && item.kind == "workspace_invite"
    }));
    assert!(queued
        .iter()
        .all(|item| item.id != format!("channel:{queued_channel}")));

    sqlx::query(
        "UPDATE workspace_memberships SET status = 'active'
         WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(queued_workspace.to_string())
    .bind(invitee.to_string())
    .execute(&db)
    .await
    .unwrap();
    let unlocked = notifications::load_notifications(&db, &invitee.to_string())
        .await
        .unwrap();
    assert!(unlocked
        .iter()
        .any(|item| item.id == format!("channel:{queued_channel}")));
    assert!(unlocked
        .iter()
        .all(|item| item.id != format!("workspace:{queued_workspace}")));
}

#[sqlx::test]
async fn workspace_detach_atomically_cleans_access_but_preserves_dm_membership(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    let user = seed_user(&db).await;
    add_member(&db, channel, user, "user").await;

    sqlx::query(
        "INSERT INTO channel_invites (channel_id, user_id, role)
         VALUES ($1, $2, 'member')",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();

    let dm = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO channels (channel_id, workspace_id, name, type)
         VALUES ($1, $2, 'Direct Message', 'dm')",
    )
    .bind(dm.to_string())
    .bind(workspace.to_string())
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO channel_memberships (channel_id, member_id, member_type, role)
         VALUES ($1, $2, 'user', 'member')",
    )
    .bind(dm.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();

    let detached = workspaces::detach_member(&db, &workspace.to_string(), &user.to_string())
        .await
        .unwrap();
    assert_eq!(detached.channel_ids, vec![channel.to_string()]);
    assert_eq!(detached.invite_channel_ids, vec![channel.to_string()]);

    let workspace_membership: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM workspace_memberships WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(workspace.to_string())
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let channel_membership: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_memberships WHERE channel_id = $1 AND member_id = $2",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let dm_membership: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_memberships WHERE channel_id = $1 AND member_id = $2",
    )
    .bind(dm.to_string())
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let pending_invites: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_invites WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(channel.to_string())
    .bind(user.to_string())
    .fetch_one(&db)
    .await
    .unwrap();

    assert_eq!(workspace_membership, 0);
    assert_eq!(channel_membership, 0);
    assert_eq!(pending_invites, 0);
    assert_eq!(dm_membership, 1, "DM membership is an explicit exception");
}

#[sqlx::test]
async fn concurrent_workspace_owner_leaves_keep_one_active_owner(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let first = seed_user(&db).await;
    let second = seed_user(&db).await;
    for owner in [first, second] {
        sqlx::query(
            "INSERT INTO workspace_memberships (workspace_id, user_id, role, status)
             VALUES ($1, $2, 'owner', 'active')",
        )
        .bind(workspace.to_string())
        .bind(owner.to_string())
        .execute(&db)
        .await
        .unwrap();
    }

    let workspace_id = workspace.to_string();
    let first_id = first.to_string();
    let second_id = second.to_string();
    let (first_result, second_result) = tokio::join!(
        workspaces::detach_member(&db, &workspace_id, &first_id),
        workspaces::detach_member(&db, &workspace_id, &second_id),
    );
    assert_eq!(
        usize::from(first_result.is_ok()) + usize::from(second_result.is_ok()),
        1,
        "exactly one concurrent owner leave must commit"
    );

    let active_owners: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM workspace_memberships
         WHERE workspace_id = $1 AND role = 'owner' AND status = 'active'",
    )
    .bind(workspace_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(active_owners, 1);
}

// M3 inbox_open(channel.files.read):按 channel_id 限定作用域(修了「永 404」+ 防跨频道猜读),
// 图片等二进制返回 kind:"binary" 不伪装文本(S3 未初始化时走该分支,无需对象存储)。
#[sqlx::test]
async fn m3_channel_files_read_scoped_and_binary(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let other = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    add_member(&db, other, user, "user").await;

    let fid = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO files
            (file_id, channel_id, uploader_id, original_path, original_filename, content_type, object_key, status)
         VALUES ($1, $2, $3, 'pic.png', 'pic.png', 'image/png', 'k/pic.png', 'uploaded')",
    )
    .bind(&fid)
    .bind(ch.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();

    let principal = Principal::user(user);

    // 正确频道 → 找得到(不再 404),content 为 null。注意:测试环境没 init_s3,
    // 所以会先命中「对象存储不可用」分支 → kind:"unavailable";text/binary 分类需真实
    // 对象存储才能走到,由 files.rs 的 is_text 单测覆盖。这里锁定的是「频道作用域 +
    // status/expiry 闸门」,以及二进制/无存储时绝不返回伪造文本。
    let r = files::handle_read(
        &db,
        &principal,
        &serde_json::json!({ "channel_id": ch, "file_id": fid }),
    )
    .await
    .expect("应能读到该频道的文件");
    assert_eq!(r["content"], serde_json::Value::Null, "不应返回文本: {r}");
    assert_eq!(r["kind"], "unavailable");
    assert_eq!(r["file_id"], fid);

    // 错误频道 → not_found(作用域/安全:不能凭 file_id 猜读别的频道)
    let r2 = files::handle_read(
        &db,
        &principal,
        &serde_json::json!({ "channel_id": other, "file_id": fid }),
    )
    .await;
    assert!(r2.is_err(), "跨频道读应被拒");

    // status 非终态(pending)→ not_found:和 REST 下载、inbox_list 口径一致,不能读未确认的字节
    let pending = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO files
            (file_id, channel_id, uploader_id, original_path, original_filename, content_type, object_key, status)
         VALUES ($1, $2, $3, 'p.txt', 'p.txt', 'text/plain', 'k/p.txt', 'pending')",
    )
    .bind(&pending).bind(ch.to_string()).bind(user.to_string())
    .execute(&db).await.unwrap();
    let rp = files::handle_read(
        &db,
        &principal,
        &serde_json::json!({ "channel_id": ch, "file_id": pending }),
    )
    .await;
    assert!(rp.is_err(), "未上传完成(pending)的文件不应可读");

    // 已过期(expires_at 过去)→ not_found:agent 这道门不能绕过保留策略读到过期文件
    let expired = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO files
            (file_id, channel_id, uploader_id, original_path, original_filename, content_type, object_key, status, expires_at)
         VALUES ($1, $2, $3, 'e.txt', 'e.txt', 'text/plain', 'k/e.txt', 'uploaded', NOW() - INTERVAL '1 day')",
    )
    .bind(&expired).bind(ch.to_string()).bind(user.to_string())
    .execute(&db).await.unwrap();
    let re = files::handle_read(
        &db,
        &principal,
        &serde_json::json!({ "channel_id": ch, "file_id": expired }),
    )
    .await;
    assert!(re.is_err(), "过期文件不应可读");
}

// M3 inbox_deliver(channel.files.create):校验 + 鉴权,且绝不再伪造 file_id。
// 真正的 S3 往返需要 init_s3(测试环境没有),所以这里锁定的是「坏输入早失败」「无存储时
// 显式报错而非假成功」——后者正是评审里那条 HIGH(撒谎 stub)的回归护栏。
#[sqlx::test]
async fn m3_inbox_deliver_validates_and_requires_storage(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let writer = seed_user(&db).await;
    add_member(&db, ch, writer, "user").await; // role 'member' → 可写
    let outsider = seed_user(&db).await;

    let p = Principal::user(writer);

    // 非成员 → 鉴权失败(不是 storage 错误)
    let po = Principal::user(outsider);
    let denied = files::handle_create(
        &db,
        &po,
        &serde_json::json!({
            "channel_id": ch, "filename": "r.txt", "data_b64": "aGVsbG8="
        }),
    )
    .await;
    assert!(denied.is_err(), "非成员不能投递");

    // 非法 base64 → INVALID_PARAMS(在落地到存储之前就拒)
    let bad = files::handle_create(
        &db,
        &p,
        &serde_json::json!({
            "channel_id": ch, "filename": "r.txt", "data_b64": "!!! not base64 !!!"
        }),
    )
    .await;
    assert_eq!(bad.unwrap_err().0, "INVALID_PARAMS");

    // 合法 base64,但测试无 init_s3 → 显式 E_STORAGE_UNAVAILABLE,绝不返回伪造的 file_id
    let nostore = files::handle_create(
        &db,
        &p,
        &serde_json::json!({
            "channel_id": ch, "filename": "r.txt", "data_b64": "aGVsbG8=" // "hello"
        }),
    )
    .await;
    assert_eq!(nostore.unwrap_err().0, "E_STORAGE_UNAVAILABLE");

    // 合法 base64 但内容与源文件 sha256 不符 → 存储之前就拒,不会落下损坏文件
    let damaged = files::handle_create(
        &db,
        &p,
        &serde_json::json!({
            "channel_id": ch, "filename": "r.txt", "data_b64": "aGVsbA==", // "hell"
            "sha256": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            "idempotency_key": "damaged-copy"
        }),
    )
    .await;
    assert_eq!(damaged.unwrap_err().0, "E_CONTENT_MISMATCH");

    // 同一 idempotency_key 重发正确内容 → 不被上次的拒绝占用,继续走到存储
    let resent = files::handle_create(
        &db,
        &p,
        &serde_json::json!({
            "channel_id": ch, "filename": "r.txt", "data_b64": "aGVsbG8=",
            "sha256": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            "idempotency_key": "damaged-copy"
        }),
    )
    .await;
    assert_eq!(resent.unwrap_err().0, "E_STORAGE_UNAVAILABLE");
}

// ── Phase A：promoted session/update artifacts（plan / usage / commands）─────────
//
// 验证 domain::{plan_store,usage_store,commands_store}::record（写）→ resource verb
// handle_read（读）整链在真实 Postgres 上的行为（M2 门：每个功能一条集成测试）。
// 重点钉死 usage 的 SUM::bigint：Postgres SUM(bigint) 返回 NUMERIC，若不 cast 回
// bigint，sqlx 无 i64 Decode → 静默解码失败被吞成 null（token 总计永远显示 —）。
use server::domain::acp_session_updates::{
    AvailableCommand, AvailableCommands, Plan, PlanEntry, Usage,
};
use server::domain::{commands_store, plan_store, usage_store};

#[sqlx::test]
async fn phasea_usage_read_sums_tokens_as_i64(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let cid = ch.to_string();
    let bid = bot.to_string();

    usage_store::record(
        &db,
        Some(&cid),
        &bid,
        Some("s1"),
        &Usage {
            input_tokens: Some(100),
            output_tokens: Some(40),
            total_tokens: Some(140),
            context_window: Some(200_000),
            cost_usd: Some(0.5),
        },
    )
    .await;
    usage_store::record(
        &db,
        Some(&cid),
        &bid,
        Some("s1"),
        &Usage {
            input_tokens: Some(200),
            output_tokens: Some(60),
            total_tokens: Some(260),
            context_window: Some(190_000),
            cost_usd: Some(1.0),
        },
    )
    .await;

    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.usage.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "usage.read 应成功: {r}");
    let bots = r["data"]["bots"].as_array().unwrap();
    assert_eq!(bots.len(), 1, "一个 bot 一行");
    let b = &bots[0];
    assert_eq!(b["bot_id"].as_str(), Some(bid.as_str()));
    // 关键回归：SUM 必须解码为 i64（非 null）。修复前（无 ::bigint）这里全是 null。
    assert_eq!(
        b["input_tokens"].as_i64(),
        Some(300),
        "input SUM 必须是 i64 300: {b}"
    );
    assert_eq!(b["output_tokens"].as_i64(), Some(100));
    assert_eq!(b["total_tokens"].as_i64(), Some(400));
    // cost_usd 是同一 session 的累计快照 → 聚合取 MAX 而非 SUM（见 resource/usage.rs）。
    assert_eq!(b["cost_usd"].as_f64(), Some(1.0));
    let cw = b["context_window"].as_i64().expect("context_window 非空");
    assert!(
        cw == 200_000 || cw == 190_000,
        "context_window = 最新一行: {cw}"
    );

    // Session scope: a 2nd session's usage must NOT bleed into a per-session read.
    usage_store::record(
        &db,
        Some(&cid),
        &bid,
        Some("s2"),
        &Usage {
            input_tokens: Some(1000),
            output_tokens: None,
            total_tokens: Some(1000),
            context_window: Some(50_000),
            cost_usd: Some(9.0),
        },
    )
    .await;
    let s1 = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.usage.read",
            serde_json::json!({ "channel_id": cid, "session_id": "s1" }),
        ),
        &resource_locator,
    )
    .await;
    let b1 = &s1["data"]["bots"].as_array().unwrap()[0];
    assert_eq!(
        b1["input_tokens"].as_i64(),
        Some(300),
        "session=s1 只累计 s1 的两条快照"
    );
    // 同 session 的 cost 累计快照取 MAX。
    assert_eq!(b1["cost_usd"].as_f64(), Some(1.0));
    let s2 = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.usage.read",
            serde_json::json!({ "channel_id": cid, "session_id": "s2" }),
        ),
        &resource_locator,
    )
    .await;
    let b2 = &s2["data"]["bots"].as_array().unwrap()[0];
    assert_eq!(b2["input_tokens"].as_i64(), Some(1000));
    assert_eq!(b2["cost_usd"].as_f64(), Some(9.0));
}

#[sqlx::test]
async fn phasea_usage_read_requires_membership(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let outsider = seed_bot(&db).await; // 不加入频道
    let r = dispatch(
        &db,
        Principal::bot(outsider),
        &req(
            "channel.usage.read",
            serde_json::json!({ "channel_id": ch.to_string() }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false, "非成员应被拒: {r}");
    assert_eq!(r["error"]["code"].as_str(), Some("NOT_MEMBER"));
}

#[sqlx::test]
async fn phasea_plan_read_returns_progress_and_upserts(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let cid = ch.to_string();
    let bid = bot.to_string();

    plan_store::record(
        &db,
        Some(&cid),
        &bid,
        Some("sess-1"),
        &Plan {
            entries: vec![
                PlanEntry {
                    content: "read".into(),
                    priority: None,
                    status: Some("completed".into()),
                },
                PlanEntry {
                    content: "write".into(),
                    priority: Some("high".into()),
                    status: Some("pending".into()),
                },
            ],
        },
    )
    .await;
    // 再次 record 同 (channel,bot,session) → latest-wins，仍一行、进度更新。
    plan_store::record(
        &db,
        Some(&cid),
        &bid,
        Some("sess-1"),
        &Plan {
            entries: vec![
                PlanEntry {
                    content: "read".into(),
                    priority: None,
                    status: Some("completed".into()),
                },
                PlanEntry {
                    content: "write".into(),
                    priority: None,
                    status: Some("completed".into()),
                },
                PlanEntry {
                    content: "test".into(),
                    priority: None,
                    status: Some("pending".into()),
                },
            ],
        },
    )
    .await;

    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.plan.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "plan.read 应成功: {r}");
    let plans = r["data"]["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 1, "upsert 应只有一行");
    let p = &plans[0];
    assert_eq!(p["session_id"].as_str(), Some("sess-1"));
    assert_eq!(p["total"].as_i64(), Some(3));
    assert_eq!(p["completed"].as_i64(), Some(2));
    assert_eq!(p["entries"].as_array().unwrap().len(), 3);

    // Session scope (ViewBoard follows the selected session): a 2nd session, then filter.
    plan_store::record(
        &db,
        Some(&cid),
        &bid,
        Some("sess-2"),
        &Plan {
            entries: vec![PlanEntry {
                content: "other".into(),
                priority: None,
                status: Some("pending".into()),
            }],
        },
    )
    .await;
    let all = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.plan.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(
        all["data"]["plans"].as_array().unwrap().len(),
        2,
        "无 session_id 返回两会话"
    );
    let one = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.plan.read",
            serde_json::json!({ "channel_id": cid, "session_id": "sess-2" }),
        ),
        &resource_locator,
    )
    .await;
    let scoped = one["data"]["plans"].as_array().unwrap();
    assert_eq!(scoped.len(), 1, "session_id=sess-2 只返回该会话");
    assert_eq!(scoped[0]["session_id"].as_str(), Some("sess-2"));
}

#[sqlx::test]
async fn phasea_commands_read_projects_name_and_description(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let cid = ch.to_string();

    commands_store::record(
        &db,
        Some(&cid),
        &bot.to_string(),
        None,
        &AvailableCommands {
            commands: vec![
                AvailableCommand {
                    name: "review".into(),
                    description: Some("Review the diff".into()),
                    input: None,
                },
                AvailableCommand {
                    name: "test".into(),
                    description: None,
                    input: None,
                },
            ],
        },
    )
    .await;

    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.commands.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "commands.read 应成功: {r}");
    let bots = r["data"]["bots"].as_array().unwrap();
    assert_eq!(bots.len(), 1);
    let cmds = bots[0]["commands"].as_array().unwrap();
    assert_eq!(cmds.len(), 2);
    assert_eq!(cmds[0]["name"].as_str(), Some("review"));
    assert_eq!(cmds[0]["description"].as_str(), Some("Review the diff"));
    assert_eq!(cmds[1]["name"].as_str(), Some("test"));
}

#[sqlx::test]
async fn phasea_sessions_read_lists_channel_sessions(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let cid = ch.to_string();

    // Create an "other" session bound to the channel (status = idle).
    let handle = server::domain::sessions::create_channel_session(
        &db,
        bot,
        "acct1",
        &cid,
        "other",
        None,
        &[],
    )
    .await
    .expect("create channel session");

    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.sessions.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "sessions.read 应成功: {r}");
    let sessions = r["data"]["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1, "应列出该频道的一个会话");
    let s = &sessions[0];
    assert_eq!(
        s["session_id"].as_str(),
        Some(handle.session_id.to_string().as_str())
    );
    assert_eq!(s["bot_id"].as_str(), Some(bot.to_string().as_str()));
    assert_eq!(s["role"].as_str(), Some("other"));
    assert_eq!(s["is_primary"].as_bool(), Some(false));
    assert_eq!(s["status"].as_str(), Some("idle"));
    // 会话卡片字段：bot_name（display_name→username 回落）+ created_at。
    assert!(
        s["bot_name"].as_str().is_some_and(|n| n.starts_with("b-")),
        "bot_name 应回落到 username: {s}"
    );
    assert!(
        s["created_at"].as_str().is_some_and(|t| !t.is_empty()),
        "created_at 应为 RFC3339 时间: {s}"
    );

    // Non-members can't read it.
    let outsider = seed_bot(&db).await;
    let denied = dispatch(
        &db,
        Principal::bot(outsider),
        &req(
            "channel.sessions.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(denied["ok"], false);
    assert_eq!(denied["error"]["code"].as_str(), Some("NOT_MEMBER"));
}

// Regression: promote an "other" session to primary, then close it. The
// deterministic session (demoted to role='other' by the promotion) must be
// re-acquirable as primary again — before the fix, `upsert_session_binding`'s
// ON CONFLICT target (bot+scope, role='primary') didn't match the demoted row,
// so the fallback re-insert hit `uq_cheers_session_binding_session_scope` and
// the channel was left with no primary at all.
#[sqlx::test]
async fn phasea_sessions_primary_falls_back_after_promoted_session_closes(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let cid = ch.to_string();

    let deterministic = server::domain::sessions::acquire_scope_session(
        &db,
        bot,
        "acct1",
        &server::domain::sessions::primary_provider_session_key(&cid, bot),
        server::domain::sessions::SESSION_SCOPE_CHANNEL,
        &cid,
        None,
        "primary",
    )
    .await
    .expect("acquire deterministic primary");

    let other = server::domain::sessions::create_channel_session(
        &db,
        bot,
        "acct1",
        &cid,
        "other",
        None,
        &[],
    )
    .await
    .expect("create other session");

    server::domain::sessions::set_primary_session(&db, bot, &cid, other.session_id)
        .await
        .expect("promote other session to primary");
    let (primary_id, _) = server::domain::sessions::resolve_primary_session(&db, bot, &cid)
        .await
        .expect("resolve primary")
        .expect("a primary is bound");
    assert_eq!(
        primary_id, other.session_id,
        "promoted session should be primary"
    );

    // The promoted primary handles a turn before it's closed — finalize_session
    // detaches its binding (COALESCE'd, idempotent) while it stays live/addressable.
    // close_channel_session's demotion must not be gated on detached_at IS NULL,
    // or this (the common case: a primary that has done any work) never demotes.
    server::domain::sessions::finalize_session(&db, other.session_id)
        .await
        .expect("finalize promoted session after a turn");

    server::domain::sessions::close_channel_session(&db, &cid, other.session_id)
        .await
        .expect("close promoted session");
    // The closed session's own binding must be demoted off 'primary' even though
    // it was already detached by finalize_session — `uq_cheers_session_binding_primary`
    // only cares about role, so a stale 'primary' row here would block any future
    // promotion for this bot+scope forever.
    let closed_role: String =
        sqlx::query_scalar("SELECT role FROM agent_session_bindings WHERE session_id = $1")
            .bind(other.session_id.to_string())
            .fetch_one(&db)
            .await
            .expect("closed session still has a binding row");
    assert_eq!(
        closed_role, "other",
        "closed session's binding must be demoted off 'primary' even when already detached"
    );
    assert!(
        server::domain::sessions::resolve_primary_session(&db, bot, &cid)
            .await
            .expect("resolve primary after close")
            .is_none(),
        "no live primary once the promoted session is closed"
    );

    // The Auto-dispatch fallback path: re-acquire the deterministic session as
    // primary. Must succeed (not hit a unique-constraint DB error) and must
    // actually re-bind the deterministic session as primary.
    let reacquired = server::domain::sessions::acquire_scope_session(
        &db,
        bot,
        "acct1",
        &server::domain::sessions::primary_provider_session_key(&cid, bot),
        server::domain::sessions::SESSION_SCOPE_CHANNEL,
        &cid,
        None,
        "primary",
    )
    .await
    .expect("re-acquiring the deterministic session as primary must not error");
    assert_eq!(reacquired.session_id, deterministic.session_id);

    let (primary_id, _) = server::domain::sessions::resolve_primary_session(&db, bot, &cid)
        .await
        .expect("resolve primary")
        .expect("deterministic session should be primary again");
    assert_eq!(primary_id, deterministic.session_id);
}

#[sqlx::test]
async fn phasea_activity_read_desc_returns_latest_first(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let fanout = fanout();
    let registry = StreamRegistry::new();
    let bot_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    for i in 0..3 {
        messages::create_message(
            &db,
            &fanout,
            &registry,
            &bot_locator,
            CreateMessageParams {
                context_bundle: None,
                user_id: user,
                channel_id: ch,
                content: format!("m{i}"),
                msg_type: None,
                reply_to_msg_id: None,
                file_ids: vec![],
                mention_ids: vec![],
                mention_names: vec![],
                session_id: None,
                msg_id: None,
                content_data: None,
            },
        )
        .await
        .unwrap();
    }
    let cid = ch.to_string();

    // desc=true → newest-first (the Activity board feed): seq 3,2,1.
    let r = dispatch(
        &db,
        Principal::user(user),
        &req(
            "channel.activity.read",
            serde_json::json!({ "channel_id": cid, "desc": true }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "activity.read 应成功: {r}");
    let seqs: Vec<i64> = r["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["channel_seq"].as_i64())
        .collect();
    assert_eq!(seqs, vec![3, 2, 1], "desc 最新在前");

    // default (asc) preserves the bot's forward-cursor read: seq 1,2,3.
    let r2 = dispatch(
        &db,
        Principal::user(user),
        &req(
            "channel.activity.read",
            serde_json::json!({ "channel_id": cid }),
        ),
        &resource_locator,
    )
    .await;
    let seqs2: Vec<i64> = r2["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["channel_seq"].as_i64())
        .collect();
    assert_eq!(seqs2, vec![1, 2, 3], "默认 asc 最旧在前");
}

// ── channel.messages.search：ILIKE 子串搜索经 dispatch ────────────────────────

/// 搜索消息：大小写不敏感子串命中、通配符按字面转义、before 翻页、
/// 非成员拒绝、空 query 报 INVALID_PARAMS。
#[sqlx::test]
async fn messages_search_matches_escapes_and_paginates(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let bot_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    for content in [
        "Deploy went fine",
        "50% off",
        "In 2024 we shipped",
        "deploy FAILED at step 3",
        "another DEPLOY note",
    ] {
        messages::create_message(
            &db,
            &fanout,
            &registry,
            &bot_locator,
            CreateMessageParams {
                context_bundle: None,
                user_id: user,
                channel_id: ch,
                content: content.to_string(),
                msg_type: None,
                reply_to_msg_id: None,
                file_ids: vec![],
                mention_ids: vec![],
                mention_names: vec![],
                session_id: None,
                msg_id: None,
                content_data: None,
            },
        )
        .await
        .unwrap();
    }
    let who = Principal::bot(bot);
    let cid = ch.to_string();

    // 大小写不敏感：三条 deploy 全中，页内按时间升序。
    let r = dispatch(
        &db,
        who,
        &req(
            "channel.messages.search",
            serde_json::json!({ "channel_id": cid, "query": "deploy" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "search 应成功: {r}");
    let contents: Vec<&str> = r["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["content"].as_str())
        .collect();
    assert_eq!(
        contents,
        vec![
            "Deploy went fine",
            "deploy FAILED at step 3",
            "another DEPLOY note"
        ],
        "deploy 应命中三条且升序"
    );
    assert_eq!(r["data"]["meta"]["has_more_before"], false);

    // 通配符转义：query "0%" 只按字面命中 "50% off"，不把 % 当通配符
    // （未转义时 %0%% 会连 "In 2024 we shipped" 一起命中）。
    let r = dispatch(
        &db,
        who,
        &req(
            "channel.messages.search",
            serde_json::json!({ "channel_id": cid, "query": "0%" }),
        ),
        &resource_locator,
    )
    .await;
    let contents: Vec<&str> = r["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["content"].as_str())
        .collect();
    assert_eq!(contents, vec!["50% off"], "0% 应按字面只命中 50% off");

    // 翻页：limit=2 返回最新两条命中，has_more_before=true；
    // before=本页最旧命中 → 拿到最早那条。
    let r = dispatch(
        &db,
        who,
        &req(
            "channel.messages.search",
            serde_json::json!({ "channel_id": cid, "query": "deploy", "limit": 2 }),
        ),
        &resource_locator,
    )
    .await;
    let page = r["data"]["messages"].as_array().unwrap();
    assert_eq!(page.len(), 2);
    assert_eq!(page[0]["content"], "deploy FAILED at step 3");
    assert_eq!(page[1]["content"], "another DEPLOY note");
    assert_eq!(r["data"]["meta"]["has_more_before"], true);
    let oldest_id = page[0]["msg_id"].as_str().unwrap();
    let r = dispatch(
        &db,
        who,
        &req(
            "channel.messages.search",
            serde_json::json!({ "channel_id": cid, "query": "deploy", "limit": 2, "before": oldest_id }),
        ),
     &resource_locator,)
    .await;
    let contents: Vec<&str> = r["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["content"].as_str())
        .collect();
    assert_eq!(contents, vec!["Deploy went fine"], "before 应翻到更早命中");
    assert_eq!(r["data"]["meta"]["has_more_before"], false);

    // 非成员拒绝。
    let outsider = seed_bot(&db).await;
    let r = dispatch(
        &db,
        Principal::bot(outsider),
        &req(
            "channel.messages.search",
            serde_json::json!({ "channel_id": cid, "query": "deploy" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "NOT_MEMBER");

    // 空 query 报参数错误。
    let r = dispatch(
        &db,
        who,
        &req(
            "channel.messages.search",
            serde_json::json!({ "channel_id": cid, "query": "  " }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "INVALID_PARAMS");
}

// ── bots-as-members：邀请候选搜索 / readonly 不派发 / bot 自退频道 ─────────────

use server::domain::invitable::{search_invitable, InvitableCaller};

/// 带命名/归属的用户与 bot 种子（invitable 搜索需要按名字匹配、按归属过滤）。
async fn seed_named_user(db: &PgPool, username: &str, display: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (user_id, username, password_hash, display_name)
         VALUES ($1, $2, 'x', $3)",
    )
    .bind(id.to_string())
    .bind(format!("{username}-{id}"))
    .bind(display)
    .execute(db)
    .await
    .unwrap();
    id
}

async fn seed_named_bot(db: &PgPool, username: &str, display: &str, owner: Option<Uuid>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO bots (bot_id, username, display_name, created_by)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id.to_string())
    .bind(format!("{username}-{id}"))
    .bind(display)
    .bind(owner.map(|o| o.to_string()))
    .execute(db)
    .await
    .unwrap();
    id
}

/// invitable 搜索的可见范围：
/// - 用户候选 = 频道 workspace 的 active 成员（workspace-first：非成员即使是好友也不可见）。
/// - bot 候选 = 调用者 own 的 ∪ 有 session_create INITIATE 授权的；他人 bot、禁用 bot 不可见。
/// - 已在频道内的候选带 already_member 标记。
#[sqlx::test]
async fn invitable_search_scopes_users_and_bots(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let caller = seed_user(&db).await;
    add_member_role(&db, ch, caller, "user", "owner").await;

    // 用户候选：workspace 成员 wanda；好友但非成员 fred（workspace-first 下不可见）；无关 randy。
    let wanda = seed_named_user(&db, "wanda", "Wanda Findable").await;
    sqlx::query(
        "INSERT INTO workspace_memberships (workspace_id, user_id, role) VALUES ($1, $2, 'member')",
    )
    .bind(ws.to_string())
    .bind(wanda.to_string())
    .execute(&db)
    .await
    .unwrap();
    let fred = seed_named_user(&db, "fred", "Fred Findable").await;
    let (a, b) = if caller.to_string() <= fred.to_string() {
        (caller, fred)
    } else {
        (fred, caller)
    };
    sqlx::query(
        "INSERT INTO friendships (friendship_id, user_id, friend_id, pair_key, status)
         VALUES ($1, $2, $3, $4, 'accepted')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(caller.to_string())
    .bind(fred.to_string())
    .bind(format!("{a}:{b}"))
    .execute(&db)
    .await
    .unwrap();
    let _randy = seed_named_user(&db, "randy", "Randy Findable").await;

    // bot 候选：own 的 alpha；他人的 beta（无授权）；他人的 gamma（有 session_create 授权）；
    // own 但禁用的 delta。
    let other = seed_user(&db).await;
    let alpha = seed_named_bot(&db, "alpha", "Findable Alpha", Some(caller)).await;
    let _beta = seed_named_bot(&db, "beta", "Findable Beta", Some(other)).await;
    let gamma = seed_named_bot(&db, "gamma", "Findable Gamma", Some(other)).await;
    sqlx::query(
        "INSERT INTO bot_event_access (bot_id, channel_id, subject_kind, subject_id, event_class, capability, decision)
         VALUES ($1, $2, 'user', $3, 'session_create', 'initiate', 'allow')",
    )
    .bind(gamma.to_string())
    .bind(ch.to_string())
    .bind(caller.to_string())
    .execute(&db)
    .await
    .unwrap();
    let delta = seed_named_bot(&db, "delta", "Findable Delta", Some(caller)).await;
    sqlx::query("UPDATE bots SET is_disabled = TRUE WHERE bot_id = $1")
        .bind(delta.to_string())
        .execute(&db)
        .await
        .unwrap();
    // alpha 已在频道内 → already_member。
    add_member(&db, ch, alpha, "bot").await;

    let locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let who = InvitableCaller {
        user_id: &caller.to_string(),
        global_role: "member",
        channel_role: "owner",
    };
    let items = search_invitable(&db, &locator, &who, &ch.to_string(), "Findable")
        .await
        .unwrap();

    let ids: Vec<&str> = items.iter().map(|i| i.member_id.as_str()).collect();
    assert!(
        ids.contains(&wanda.to_string().as_str()),
        "workspace 成员应可见"
    );
    assert!(
        !ids.contains(&fred.to_string().as_str()),
        "好友但非 workspace 成员：workspace-first 下不可见"
    );
    assert!(
        !items
            .iter()
            .any(|i| i.display_name.as_deref() == Some("Randy Findable")),
        "无关用户不可见"
    );
    assert!(
        ids.contains(&alpha.to_string().as_str()),
        "own 的 bot 应可见"
    );
    assert!(
        !items
            .iter()
            .any(|i| i.display_name.as_deref() == Some("Findable Beta")),
        "他人 bot（无授权）不可见"
    );
    assert!(
        ids.contains(&gamma.to_string().as_str()),
        "有 session_create 授权的 bot 应可见"
    );
    assert!(
        !items
            .iter()
            .any(|i| i.display_name.as_deref() == Some("Findable Delta")),
        "禁用 bot 不可见"
    );
    let alpha_item = items
        .iter()
        .find(|i| i.member_id == alpha.to_string())
        .unwrap();
    assert!(
        alpha_item.already_member,
        "已在频道的 bot 应标 already_member"
    );
    assert_eq!(alpha_item.member_type, "bot");
    assert_eq!(
        alpha_item.is_online,
        Some(false),
        "未连 bridge 的 bot 应离线"
    );
    // 平台管理员对 bot 侧直通。
    let admin_caller = InvitableCaller {
        user_id: &other.to_string(),
        global_role: "admin",
        channel_role: "member",
    };
    let admin_items = search_invitable(&db, &locator, &admin_caller, &ch.to_string(), "Findable")
        .await
        .unwrap();
    assert!(
        admin_items.iter().any(|i| i.member_id == alpha.to_string()),
        "平台管理员应看到所有未禁用 bot"
    );
}

/// readonly 角色的 bot：被 @ 也不派发（消息照常入库）；改回 member 后恢复派发。
#[sqlx::test]
async fn readonly_bot_is_not_dispatched(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot = seed_bot(&db).await;
    add_member_role(&db, ch, bot, "bot", "readonly").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let counter = Arc::new(CountingBotLocator::default());
    let bot_locator: Arc<dyn BotLocator> = counter.clone();

    messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "@bot do something".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![bot],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        counter.dispatched.load(Ordering::SeqCst),
        0,
        "readonly bot 不应被派发"
    );

    sqlx::query(
        "UPDATE channel_memberships SET role = 'member'
         WHERE channel_id = $1 AND member_id = $2 AND member_type = 'bot'",
    )
    .bind(ch.to_string())
    .bind(bot.to_string())
    .execute(&db)
    .await
    .unwrap();

    messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "@bot again".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![bot],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        counter.dispatched.load(Ordering::SeqCst),
        1,
        "member 角色恢复派发"
    );
}

/// bot 自退频道：resource channel.leave 只对 bot principal 开放；DM 拒绝；
/// 退出后 membership 行删除、再退报 NOT_MEMBER。
#[sqlx::test]
async fn bot_leaves_channel_via_resource(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let cid = ch.to_string();

    // 用户 principal 不允许走 resource leave（REST 侧才有 last-owner 等守护）。
    let r = dispatch(
        &db,
        Principal::user(user),
        &req("channel.leave", serde_json::json!({ "channel_id": cid })),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "PERMISSION_DENIED");

    // bot 正常退出。
    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req("channel.leave", serde_json::json!({ "channel_id": cid })),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "bot leave 应成功: {r}");
    let gone: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(
            SELECT 1 FROM channel_memberships
            WHERE channel_id = $1 AND member_id = $2 AND member_type = 'bot'
        )",
    )
    .bind(&cid)
    .bind(bot.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(gone, "membership 行应被删除");

    // 再退 → 已非成员。
    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req("channel.leave", serde_json::json!({ "channel_id": cid })),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "NOT_MEMBER");

    // DM 不可退出。
    let dm = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO channels (channel_id, workspace_id, name, type) VALUES ($1, $2, 'dm', 'dm')",
    )
    .bind(dm.to_string())
    .bind(ws.to_string())
    .execute(&db)
    .await
    .unwrap();
    add_member(&db, dm, bot, "bot").await;
    let r = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "channel.leave",
            serde_json::json!({ "channel_id": dm.to_string() }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], false, "DM 不可退出: {r}");
    assert_eq!(r["error"]["code"], "INVALID_PARAMS");
}

// ── 多 agent 协作：is_self / 群体 @ 展开 / @me 反查 ────────────────────────────
//
// Locks the SQL paths added for multi-agent collaboration (findings 1/3a/3b):
//  - `channel.members` tags the caller's own row `is_self`
//  - `resolve_mention_names` expands group tokens (@all/@bots/@humans/@here)
//  - a bot's group `@bots` post triggers every OTHER bot (author self-excluded)
//  - the @me `mention_count` reverse-lookup on `message_mentions`, gated on
//    `last_read_at` — mirrors the `api::channels::list_channels` subquery, which
//    can't be called directly here without a full `AppState`.

/// `channel.members` marks exactly the caller's own row with `is_self`, for both
/// a bot and a user principal (regression against the connector/agent being
/// unable to recognise itself in the roster).
#[sqlx::test]
async fn members_marks_caller_is_self(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot_a = seed_bot(&db).await;
    add_member(&db, ch, bot_a, "bot").await;
    let bot_b = seed_bot(&db).await;
    add_member(&db, ch, bot_b, "bot").await;
    let cid = ch.to_string();

    // Bot A's own row is is_self; everyone else is not.
    let r = dispatch(
        &db,
        Principal::bot(bot_a),
        &req("channel.members", serde_json::json!({ "channel_id": cid })),
        &resource_locator,
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let members = r["data"]["members"].as_array().expect("members array");
    assert_eq!(members.len(), 3);
    for m in members {
        let id = m["member_id"].as_str().unwrap();
        let is_self = m["is_self"]
            .as_bool()
            .expect("is_self present on every row");
        assert_eq!(
            is_self,
            id == bot_a.to_string(),
            "only bot_a is is_self for bot_a's call (row {id})"
        );
    }

    // Same channel, user principal → the user's row is the one flagged is_self.
    let r2 = dispatch(
        &db,
        Principal::user(user),
        &req("channel.members", serde_json::json!({ "channel_id": cid })),
        &resource_locator,
    )
    .await;
    let members2 = r2["data"]["members"].as_array().unwrap();
    for m in members2 {
        let id = m["member_id"].as_str().unwrap();
        let is_self = m["is_self"].as_bool().unwrap();
        assert_eq!(
            is_self,
            id == user.to_string(),
            "only the user is is_self for the user's call (row {id})"
        );
    }
}

/// Group tokens expand to the right member set: `@all`/`@everyone`/`@here` =
/// whole channel, `@bots` = bots, `@humans`/`@users` = people — case-insensitive
/// and tolerating a leading `@`. A real member name still resolves to that one
/// member, and an explicit name already covered by `@all` is not double-counted.
#[sqlx::test]
async fn resolve_group_mention_tokens_expand_by_scope(db: PgPool) {
    use server::domain::mentions::{resolve_mention_names, MemberType, Mention};

    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_named_user(&db, "alice", "Alice").await;
    add_member(&db, ch, user, "user").await;
    let bot_a = seed_named_bot(&db, "scout", "Scout", None).await;
    add_member(&db, ch, bot_a, "bot").await;
    let bot_b = seed_named_bot(&db, "helper", "Helper", None).await;
    add_member(&db, ch, bot_b, "bot").await;

    let ids = |ms: &[Mention]| {
        let mut v: Vec<String> = ms.iter().map(|m| m.member_id.to_string()).collect();
        v.sort();
        v
    };
    let sorted = |v: Vec<Uuid>| {
        let mut s: Vec<String> = v.into_iter().map(|u| u.to_string()).collect();
        s.sort();
        s
    };

    // @all / @everyone / @here (case-insensitive, leading @ ok) = all three.
    for tok in ["all", "everyone", "@ALL", " @here "] {
        let ms = resolve_mention_names(&db, ch, &[tok.to_string()])
            .await
            .unwrap();
        assert_eq!(
            ids(&ms),
            sorted(vec![user, bot_a, bot_b]),
            "token {tok:?} = whole channel"
        );
    }
    // @bots = only bots.
    let bots = resolve_mention_names(&db, ch, &["bots".to_string()])
        .await
        .unwrap();
    assert_eq!(ids(&bots), sorted(vec![bot_a, bot_b]));
    assert!(bots.iter().all(|m| m.member_type == MemberType::Bot));
    // @humans / @users = only people.
    for tok in ["humans", "users"] {
        let people = resolve_mention_names(&db, ch, &[tok.to_string()])
            .await
            .unwrap();
        assert_eq!(
            ids(&people),
            sorted(vec![user]),
            "token {tok:?} = people only"
        );
    }
    // A real member name is not a group token → resolves to that one member.
    let one = resolve_mention_names(&db, ch, &["Helper".to_string()])
        .await
        .unwrap();
    assert_eq!(ids(&one), sorted(vec![bot_b]));
    // @all + an explicit name already in it dedups (push_unique). Use the exact
    // display_name — seed_named_bot suffixes the username with a unique id.
    let mixed = resolve_mention_names(&db, ch, &["all".to_string(), "Scout".to_string()])
        .await
        .unwrap();
    assert_eq!(
        ids(&mixed),
        sorted(vec![user, bot_a, bot_b]),
        "a name already covered by @all is not double-counted"
    );
}

/// A bot posting `@bots` triggers every OTHER bot in the channel (the author is
/// self-excluded), proving the group token flows through the real create path
/// (`channel.messages.create`) and the WS-boundary trigger
/// (`broadcast_created_message`) — bounded by the per-channel
/// dispatch budget (well under its cap for this burst).
#[sqlx::test]
async fn group_bots_mention_triggers_all_other_bots(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let author = seed_bot(&db).await;
    add_member(&db, ch, author, "bot").await;
    let bot_b = seed_bot(&db).await;
    add_member(&db, ch, bot_b, "bot").await;
    let bot_c = seed_bot(&db).await;
    add_member(&db, ch, bot_c, "bot").await;
    let transport = InProcessBotLocator::new();
    let (mut b_control, _b_data) = ready_resource_bot(&transport, bot_b);
    let (mut c_control, _c_data) = ready_resource_bot(&transport, bot_c);
    let locator: Arc<dyn BotLocator> = transport;
    let created = dispatch(
        &db,
        Principal::bot(author),
        &req(
            "channel.messages.create",
            serde_json::json!({"channel_id":ch,"content":"team, sync up","mention_names":["bots"]}),
        ),
        &locator,
    )
    .await;
    assert_eq!(created["ok"], true, "{created}");
    assert_eq!(created["data"]["mentions"].as_array().unwrap().len(), 3);
    let admitted: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1 AND dispatch_input IS NOT NULL",
    )
    .bind(created["data"]["msg_id"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        admitted, 2,
        "the actual creator admits every ready target except the author"
    );
    let publisher = fanout();
    let registry = StreamRegistry::new();
    if let Some(delivery) =
        stream::broadcast_created_message(&registry, &publisher, &db, &locator, &created["data"])
            .await
    {
        delivery.await.unwrap();
    }
    assert_eq!(b_control.recv().await.unwrap()["type"], "task");
    assert_eq!(c_control.recv().await.unwrap()["type"], "task");
}

/// The @me `mention_count` reverse-lookup counts unread messages that mention me
/// and were not sent by me, and resets once `last_read_at` advances. Mirrors the
/// subquery in `api::channels::list_channels` (which needs a full `AppState` to
/// invoke directly), locking the same semantics against regressions.
#[sqlx::test]
async fn mention_count_reverse_lookup_counts_unread_mentions(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let me = seed_user(&db).await;
    add_member(&db, ch, me, "user").await;
    let bob = seed_user(&db).await;
    add_member(&db, ch, bob, "user").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let locator: Arc<dyn BotLocator> = Arc::new(CountingBotLocator::default());

    // Bob posts one message that @mentions me, then one plain message.
    messages::create_message(
        &db,
        &fanout,
        &registry,
        &locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: bob,
            channel_id: ch,
            content: "hey look at this".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![me],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();
    messages::create_message(
        &db,
        &fanout,
        &registry,
        &locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: bob,
            channel_id: ch,
            content: "plain follow-up".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();

    // Reverse-lookup mirroring api::channels::list_channels' mention_count
    // subquery: message_mentions by member, unread (created_at > last_read_at,
    // NULL → epoch), not self-sent.
    let mention_count_sql = "
        SELECT count(*) FROM messages m
        JOIN message_mentions mm ON mm.msg_id = m.msg_id
             AND mm.member_id = $2 AND mm.member_type = 'user'
        JOIN channel_memberships cm ON cm.channel_id = m.channel_id
             AND cm.member_id = $2 AND cm.member_type = 'user'
        WHERE m.channel_id = $1 AND m.is_partial = FALSE AND m.sender_id <> $2
          AND m.created_at > COALESCE(cm.last_read_at, 'epoch'::timestamptz)";
    let count: i64 = sqlx::query_scalar(mention_count_sql)
        .bind(ch.to_string())
        .bind(me.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        count, 1,
        "exactly the @me message is counted (the plain one is not)"
    );

    // Advance to the latest persisted message: application timestamps and the
    // PostgreSQL container clock need not be perfectly synchronized.
    sqlx::query(
        "UPDATE channel_memberships SET last_read_at =
             (SELECT MAX(created_at) FROM messages WHERE channel_id = $1)
         WHERE channel_id = $1 AND member_id = $2 AND member_type = 'user'",
    )
    .bind(ch.to_string())
    .bind(me.to_string())
    .execute(&db)
    .await
    .unwrap();
    let after: i64 = sqlx::query_scalar(mention_count_sql)
        .bind(ch.to_string())
        .bind(me.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(after, 0, "advancing last_read_at clears the @me count");
}

/// A human posting `@bots` (a group token via `mention_names` on the human
/// `create_message` path) triggers every bot in the channel — group tokens
/// resolve server-side on the human path too, so people and bots share one
/// group-mention protocol (P3).
#[sqlx::test]
async fn human_group_bots_mention_triggers_all_bots(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot_a = seed_bot(&db).await;
    add_member(&db, ch, bot_a, "bot").await;
    let bot_b = seed_bot(&db).await;
    add_member(&db, ch, bot_b, "bot").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let counter = Arc::new(CountingBotLocator::default());
    let bot_locator: Arc<dyn BotLocator> = counter.clone();

    let dto = messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "@bots standup please".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![],
            mention_names: vec!["bots".to_string()],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();

    // Both bots are recorded as mentions and both are triggered — a human author
    // is not a bot, so there is no self-exclusion.
    assert_eq!(dto.mentions.len(), 2, "@bots expands to both bot members");
    assert_eq!(
        counter.dispatched.load(Ordering::SeqCst),
        2,
        "human @bots triggers every bot"
    );
}

// ── P4: bot@bot chain tracking + cancel (DECENTRALIZED_MESH §8) ────────────────

use server::domain::task_chains;

/// A user @mention that triggers a bot starts an ACTIVE chain rooted at the user
/// message, and the bot's placeholder is tagged with that chain_id — the link a
/// whole-cascade ⏹ and the dispatch gate hang off.
#[sqlx::test]
async fn user_trigger_starts_chain_and_tags_placeholder(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;

    let fanout = fanout();
    let registry = StreamRegistry::new();
    let locator: Arc<dyn BotLocator> = Arc::new(CountingBotLocator::default());

    messages::create_message(
        &db,
        &fanout,
        &registry,
        &locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "@bot please help".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![bot],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();

    // The bot's in-flight placeholder carries a chain_id…
    let chain_id: Option<String> = sqlx::query_scalar(
        "SELECT chain_id FROM messages
         WHERE channel_id = $1 AND sender_type = 'bot' AND is_partial = TRUE",
    )
    .bind(ch.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let chain_id = chain_id.expect("bot placeholder should carry a chain_id");

    // …and that chain exists and is active.
    let status: String = sqlx::query_scalar("SELECT status FROM task_chains WHERE chain_id = $1")
        .bind(&chain_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(status, "active");
    assert!(task_chains::is_active(&db, &chain_id).await);
}

/// A cancelled chain rejects an already-granted result before it can admit a
/// downstream bot. Repeating cancellation does not repeat cancellation effects.
#[sqlx::test]
async fn cancel_chain_blocks_downstream_and_is_idempotent(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let bot_a = seed_bot(&db).await;
    add_member(&db, ch, bot_a, "bot").await;
    let bot_b = seed_bot(&db).await;
    add_member(&db, ch, bot_b, "bot").await;
    let transport = InProcessBotLocator::new();
    let (mut a_control, _a_data) = ready_resource_bot(&transport, bot_a);
    let (mut b_control, _b_data) = ready_resource_bot(&transport, bot_b);
    let locator: Arc<dyn BotLocator> = transport.clone();
    let registry = StreamRegistry::new();
    let publisher = fanout();
    messages::create_message(
        &db,
        &publisher,
        &registry,
        &locator,
        CreateMessageParams {
            context_bundle: None,
            user_id: user,
            channel_id: ch,
            content: "start A".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![bot_a],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();
    // The command commits admission; an inline offer may defer to the common
    // worker. This in-process fixture owns no main loop, so drive that worker
    // while preferring a task that has already arrived on the real transport.
    let offered = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let mut retry = tokio::time::interval(std::time::Duration::from_millis(100));
        loop {
            tokio::select! {
                biased;
                task = a_control.recv() => break task.expect("A's control transport must remain open"),
                _ = retry.tick() => {
                    dispatch_intents::recover_once(&db, &publisher, &registry, &locator)
                        .await.expect("the common worker must be able to scan admitted work");
                }
            }
        }
    }).await;
    let task = match offered {
        Ok(task) => task,
        Err(_) => {
            let runs: Vec<Value> = sqlx::query_scalar(
                "SELECT to_jsonb(r) FROM bot_runs r WHERE channel_id=$1 ORDER BY bot_id",
            )
            .bind(ch.to_string())
            .fetch_all(&db)
            .await
            .unwrap();
            panic!("the common worker did not offer A's admitted task: {runs:#?}");
        }
    };
    let task_id: Uuid = task["task_id"].as_str().unwrap().parse().unwrap();
    let a_placeholder: Uuid = task["placeholder_msg_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let execution = Uuid::new_v4();
    let grant = server::gateway::task_acceptance::claim(
        &db,
        bot_a,
        transport.control_generation(bot_a).await.unwrap(),
        task_id,
        a_placeholder,
        ch,
        execution,
    )
    .await
    .unwrap();
    assert!(matches!(
        grant.status,
        cheers_bridge_protocol::TaskAcceptanceStatus::Granted
    ));
    let chain: String = sqlx::query_scalar("SELECT chain_id FROM messages WHERE msg_id=$1")
        .bind(a_placeholder.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        task_chains::cancel_chain(&db, &chain, user).await.unwrap(),
        vec![(a_placeholder, bot_a)],
        "cancel returns the actually granted in-flight turn"
    );
    assert!(!task_chains::is_active(&db, &chain).await);

    let frame = serde_json::json!({
        "type":"done", "v":1, "client_msg_id":Uuid::new_v4(), "msg_id":a_placeholder,
        "content":"ask B next", "mention_ids":[bot_b],
        "execution":{"task_id":task_id,"execution_id":execution,"channel_id":ch}
    });
    let error = stream::handle_done(&registry, &publisher, &db, &locator, bot_a, &frame)
        .await
        .unwrap_err();
    assert_eq!(error.code, "TERMINAL_FORBIDDEN");
    assert!(!error.retryable);
    let state: (bool, Option<i64>) =
        sqlx::query_as("SELECT is_partial,channel_seq FROM messages WHERE msg_id=$1")
            .bind(a_placeholder.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state, (true, None));
    let receipt: (String, Option<chrono::DateTime<chrono::Utc>>) =
        sqlx::query_as("SELECT status,terminal_committed_at FROM bot_runs WHERE task_id=$1")
            .bind(task_id.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(receipt, ("accepted".into(), None));
    let next_seq: i64 = sqlx::query_scalar("SELECT next_seq FROM channels WHERE channel_id=$1")
        .bind(ch.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(next_seq, 1, "the rejected result cannot consume a sequence");
    let child_runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE bot_id=$1")
        .bind(bot_b.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(child_runs, 0);
    assert!(
        b_control.try_recv().is_err(),
        "no downstream task was offered"
    );
    assert!(
        task_chains::cancel_chain(&db, &chain, user)
            .await
            .unwrap()
            .is_empty(),
        "second cancellation is a no-op"
    );
}

/// A bot's proactive post_message inherits the chain of the bot's in-flight task,
/// so a multi-hop post_message cascade stays on ONE cancelable chain instead of
/// starting a fresh chain per hop.
#[sqlx::test]
async fn proactive_post_inherits_active_bot_chain(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let author = seed_bot(&db).await;
    add_member(&db, ch, author, "bot").await;
    let target = seed_bot(&db).await;
    add_member(&db, ch, target, "bot").await;
    let root = Uuid::new_v4();
    let chain = task_chains::start_chain(&db, ch, root, root)
        .await
        .unwrap()
        .to_string();
    sqlx::query("INSERT INTO messages(msg_id,channel_id,sender_type,sender_id,content,is_partial,depth,chain_id) VALUES($1,$2,'bot',$3,'',TRUE,0,$4)")
        .bind(root.to_string()).bind(ch.to_string()).bind(author.to_string()).bind(&chain).execute(&db).await.unwrap();
    let transport = InProcessBotLocator::new();
    let (mut control, _data) = ready_resource_bot(&transport, target);
    let locator: Arc<dyn BotLocator> = transport;
    let created = dispatch(
        &db,
        Principal::bot(author),
        &req(
            "channel.messages.create",
            serde_json::json!({"channel_id":ch,"content":"follow up","mention_ids":[target]}),
        ),
        &locator,
    )
    .await;
    assert_eq!(created["ok"], true, "{created}");
    let child_chain: String =
        sqlx::query_scalar("SELECT chain_id FROM bot_runs WHERE trigger_msg_id=$1")
            .bind(created["data"]["msg_id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        child_chain, chain,
        "the creator inherits the running cascade in its own transaction"
    );
    let publisher = fanout();
    let registry = StreamRegistry::new();
    if let Some(delivery) =
        stream::broadcast_created_message(&registry, &publisher, &db, &locator, &created["data"])
            .await
    {
        delivery.await.unwrap();
    }
    assert_eq!(control.recv().await.unwrap()["type"], "task");
    let source_chain: String = sqlx::query_scalar("SELECT chain_id FROM messages WHERE msg_id=$1")
        .bind(created["data"]["msg_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(source_chain, chain);
}

// ── Invite links(0044):token_is_live 生命周期 + 原子占用 ───────────────────

async fn seed_invite_link(
    db: &PgPool,
    ws: Uuid,
    creator: Uuid,
    token: &str,
    max_uses: Option<i32>,
    expires_in: Option<chrono::Duration>,
) -> String {
    let link_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO invite_links (link_id, token, workspace_id, created_by, expires_at, max_uses)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&link_id)
    .bind(token)
    .bind(ws.to_string())
    .bind(creator.to_string())
    .bind(expires_in.map(|d| chrono::Utc::now() + d))
    .bind(max_uses)
    .execute(db)
    .await
    .unwrap();
    link_id
}

/// 一条链接在 撤销 / 过期 / 用尽 任一条件下都不再 live —— 这是注册旁路
/// (`ensure_may_register`)和落地页的共用判定,必须与消费口径一致。
#[sqlx::test(migrations = "./migrations")]
async fn invite_link_liveness_lifecycle(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let creator = seed_user(&db).await;

    // Live:无过期、无次数上限。
    seed_invite_link(&db, ws, creator, "cinv_live", None, None).await;
    assert!(server::api::invite_links::token_is_live(&db, "cinv_live")
        .await
        .unwrap());

    // 未知 token → not live。
    assert!(
        !server::api::invite_links::token_is_live(&db, "cinv_missing")
            .await
            .unwrap()
    );

    // 已过期 → not live。
    seed_invite_link(
        &db,
        ws,
        creator,
        "cinv_expired",
        None,
        Some(chrono::Duration::hours(-1)),
    )
    .await;
    assert!(
        !server::api::invite_links::token_is_live(&db, "cinv_expired")
            .await
            .unwrap()
    );

    // 用尽(use_count == max_uses)→ not live。
    seed_invite_link(&db, ws, creator, "cinv_spent", Some(1), None).await;
    sqlx::query("UPDATE invite_links SET use_count = 1 WHERE token = 'cinv_spent'")
        .execute(&db)
        .await
        .unwrap();
    assert!(!server::api::invite_links::token_is_live(&db, "cinv_spent")
        .await
        .unwrap());

    // 撤销 → not live。
    seed_invite_link(&db, ws, creator, "cinv_revoked", None, None).await;
    sqlx::query("UPDATE invite_links SET revoked = TRUE WHERE token = 'cinv_revoked'")
        .execute(&db)
        .await
        .unwrap();
    assert!(
        !server::api::invite_links::token_is_live(&db, "cinv_revoked")
            .await
            .unwrap()
    );
}

/// accept 的「占用一次使用」是条件 UPDATE:max_uses=1 时第二次占用必须 0 行 ——
/// 并发抢最后一个名额只能有一人成功(与 handler 内的语句逐字一致)。
#[sqlx::test(migrations = "./migrations")]
async fn invite_link_use_reservation_is_atomic(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let creator = seed_user(&db).await;
    let link_id = seed_invite_link(&db, ws, creator, "cinv_one", Some(1), None).await;

    let reserve = "UPDATE invite_links SET use_count = use_count + 1
         WHERE link_id = $1 AND NOT revoked
           AND (expires_at IS NULL OR expires_at > NOW())
           AND (max_uses IS NULL OR use_count < max_uses)";

    let first = sqlx::query(reserve)
        .bind(&link_id)
        .execute(&db)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(first, 1, "first taker reserves the only use");

    let second = sqlx::query(reserve)
        .bind(&link_id)
        .execute(&db)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(second, 0, "budget exhausted — second taker must be refused");
}

/// F4 — a bot attaches a context bundle to a message it posts via
/// `channel.messages.create` (the post_message path). The gateway must keep only
/// read verbs, stamp origin="bot", and persist it; an all-write/garbage bundle
/// stores nothing. Regression for docs/design/RESOURCE_CONTEXT.md "Bot / Manual pick".
#[sqlx::test]
async fn f4_bot_post_message_context_bundle_sanitized(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let who = Principal::bot(bot);
    let cid = ch.to_string();

    // Post with a mixed bundle: one read verb (kept) + one write verb (dropped).
    let r = dispatch(
        &db,
        who,
        &req(
            "channel.messages.create",
            serde_json::json!({
                "channel_id": cid,
                "content": "handing this over",
                "context_bundle": {
                    "origin": "handoff", // must be overwritten to "bot"
                    "items": [
                        { "verb": "channel.plan.read", "params": {"channel_id": cid}, "label": "Plan", "kind": "plan" },
                        { "verb": "channel.messages.create", "params": {} } // write → dropped
                    ]
                }
            }),
        ),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "post should succeed: {r}");
    let bundle = &r["data"]["context_bundle"];
    assert_eq!(
        bundle["origin"], "bot",
        "origin must be stamped bot: {bundle}"
    );
    let items = bundle["items"].as_array().expect("items array");
    assert_eq!(items.len(), 1, "write verb must be dropped: {bundle}");
    assert_eq!(items[0]["verb"], "channel.plan.read");

    // Persisted to the column too.
    let msg_id = r["data"]["msg_id"].as_str().unwrap();
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT context_bundle FROM messages WHERE msg_id = $1")
            .bind(msg_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(stored.unwrap()["origin"], "bot");

    // A bundle with only non-read verbs persists nothing (column stays NULL).
    let r2 = dispatch(
        &db,
        who,
        &req(
            "channel.messages.create",
            serde_json::json!({
                "channel_id": cid,
                "content": "no real context",
                "context_bundle": { "items": [ { "verb": "fs.write" } ] }
            }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r2["ok"], true);
    assert!(
        r2["data"]["context_bundle"].is_null(),
        "all-dropped bundle must yield no context_bundle: {}",
        r2["data"]
    );
}

/// Fleet access requires an *active* workspace membership: a pending invite
/// (not yet accepted) must not see the bot roster / pending approvals, and the
/// personal-workspace owner path still passes. Regression for the codex review
/// on #196.
#[sqlx::test]
async fn fleet_membership_requires_active_status(db: PgPool) {
    use server::domain::fleet::is_workspace_member;
    let ws = seed_workspace(&db).await;
    let user = seed_user(&db).await;

    // Pending invite → not a member yet.
    sqlx::query(
        "INSERT INTO workspace_memberships (workspace_id, user_id, role, status)
         VALUES ($1, $2, 'member', 'pending')",
    )
    .bind(ws.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();
    assert!(
        !is_workspace_member(&db, ws, user).await.unwrap(),
        "pending invite must not grant Fleet access"
    );

    // Accept → active → member.
    sqlx::query(
        "UPDATE workspace_memberships SET status = 'active'
         WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(ws.to_string())
    .bind(user.to_string())
    .execute(&db)
    .await
    .unwrap();
    assert!(
        is_workspace_member(&db, ws, user).await.unwrap(),
        "active membership must grant Fleet access"
    );

    // Personal-workspace owner path (no membership row) still passes.
    let owner = seed_user(&db).await;
    let personal = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspaces (workspace_id, name, owner_user_id) VALUES ($1, 'personal', $2)",
    )
    .bind(personal.to_string())
    .bind(owner.to_string())
    .execute(&db)
    .await
    .unwrap();
    assert!(
        is_workspace_member(&db, personal, owner).await.unwrap(),
        "personal-workspace owner must have access without a membership row"
    );
}

/// fs.read with start_line/end_line returns just that 1-indexed inclusive slice
/// plus the clamped range (passage picking — docs/design/RESOURCE_CONTEXT.md).
#[sqlx::test]
async fn fs_read_line_range_slice(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let who = Principal::bot(bot);
    let cid = ch.to_string();

    let r = dispatch(
        &db,
        who,
        &req(
            "fs.write",
            serde_json::json!({ "channel_id": cid, "path": "notes/p.md", "content": "a\nb\nc\nd\ne", "if_version": 0 }),
        ),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "write: {r}");

    // ranged read → only lines 2..=4, with the range echoed
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": cid, "path": "notes/p.md", "start_line": 2, "end_line": 4 }),
        ),
     &resource_locator,)
    .await;
    assert_eq!(r["ok"], true, "read: {r}");
    assert_eq!(r["data"]["content"], "b\nc\nd");
    assert_eq!(r["data"]["start_line"], 2);
    assert_eq!(r["data"]["end_line"], 4);

    // no range → whole file, and no range fields
    let r = dispatch(
        &db,
        who,
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": cid, "path": "notes/p.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(r["data"]["content"], "a\nb\nc\nd\ne");
    assert!(
        r["data"]["start_line"].is_null(),
        "no range → no start_line: {}",
        r["data"]
    );
}

/// AUTHZ: a human-attached bundle with an inline snapshot is persisted PREVIEW-
/// Human context carries references, never inline snapshots. Every producer
/// normalizes the same current contract before persistence and dispatch.
#[sqlx::test]
async fn human_bundle_persists_without_preview(db: PgPool) {
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    add_member(&db, ch, user, "user").await;
    let fanout = fanout();
    let registry = StreamRegistry::new();
    let bot_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();

    // Untrusted input: keep the supported read reference and its label, strip
    // inline content, and reject the retired snapshot and write-resource forms.
    let bundle = serde_json::json!({
        "origin": "bot",
        "items": [{
            "verb": "workspace.read", "kind": "file", "label": "m.rs",
            "params": { "bot_id": Uuid::new_v4().to_string(), "path": "m.rs" },
            "preview": { "text": "SECRET CONTENT" }
        }, { "verb": "workspace.file", "preview": { "text": "SECRET CONTENT" } },
           { "verb": "fs.write", "params": { "path": "m.rs" } }]
    });
    let dto = messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        CreateMessageParams {
            context_bundle: Some(bundle),
            user_id: user,
            channel_id: ch,
            content: "look".into(),
            msg_type: None,
            reply_to_msg_id: None,
            file_ids: vec![],
            mention_ids: vec![],
            mention_names: vec![],
            session_id: None,
            msg_id: None,
            content_data: None,
        },
    )
    .await
    .unwrap();

    // Persisted row + returned DTO must NOT contain the snapshot text.
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT context_bundle FROM messages WHERE msg_id = $1")
            .bind(&dto.msg_id)
            .fetch_one(&db)
            .await
            .unwrap();
    let stored = stored.expect("bundle stored");
    assert_eq!(stored["origin"], "human");
    assert_eq!(stored["items"].as_array().unwrap().len(), 1);
    assert!(
        stored["items"][0].get("preview").is_none(),
        "row strips preview: {stored}"
    );
    assert_eq!(stored["items"][0]["label"], "m.rs", "keeps label/locator");
    assert!(
        dto.context_bundle.unwrap()["items"][0]
            .get("preview")
            .is_none(),
        "dto strips preview"
    );
}

/// AUTHZ: the shared deliver-time finalizer re-authorizes a bundle against the
/// TARGET bot — a ref to a channel the target isn't a member of is dropped, and
/// duplicate (verb,params) collapse. One step for both pickup and handoff (P2).
#[sqlx::test]
async fn finalize_drops_refs_target_cannot_read_and_dedups(db: PgPool) {
    use server::domain::context_bundle::finalize_bundle_for_target;
    use server::resource::Principal;
    let ws = seed_workspace(&db).await;
    let ch_a = seed_channel(&db, ws).await; // target IS a member here
    let ch_b = seed_channel(&db, ws).await; // target is NOT a member here
    let target = seed_bot(&db).await;
    add_member(&db, ch_a, target, "bot").await;

    let bundle = serde_json::json!({
        "origin": "handoff",
        "items": [
            { "verb": "channel.plan.read", "params": { "channel_id": ch_a.to_string() }, "label": "A" },
            { "verb": "channel.plan.read", "params": { "channel_id": ch_a.to_string() }, "label": "A-dup" },
            { "verb": "channel.plan.read", "params": { "channel_id": ch_b.to_string() }, "label": "B" }
        ]
    });
    let filtered = finalize_bundle_for_target(&db, &bundle, Principal::bot(target), ch_a).await;
    let items = filtered["items"].as_array().unwrap();
    assert_eq!(
        items.len(),
        1,
        "cross-channel dropped + dup collapsed: {filtered}"
    );
    assert_eq!(items[0]["label"], "A", "first (in-channel) kept");
}

/// P3-2: the `workspace.read` broker's authorization boundary. A reader bot may
/// resolve another bot's workspace reference ONLY when both share the channel and the
/// owner grants it `workspace_read` (member-allow default, deny-override). This tests
/// the DB-only auth gate (`authorize_bot_workspace_read`); the actual file fetch needs
/// a live connector (covered by the kind live check), which is why the broker splits
/// the security boundary out. Mirrors the bot-subject dispatch-gate posture.
#[sqlx::test]
async fn workspace_read_broker_authz_member_grant_and_deny(db: PgPool) {
    use server::api::workspace::authorize_bot_workspace_read;
    use server::domain::bot_event_policy::{
        upsert_rule, Capability, EV_WORKSPACE_READ, SUBJECT_BOT,
    };

    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let owner = seed_bot(&db).await; // owns the workspace file
    let reader = seed_bot(&db).await; // wants to resolve the reference
    let outsider = seed_bot(&db).await; // shares no channel with the owner
    add_member(&db, ch, owner, "bot").await;
    add_member(&db, ch, reader, "bot").await;

    // Both members, no rule → member-allow default lets the reader through.
    authorize_bot_workspace_read(&db, owner, reader, ch)
        .await
        .expect("granted by member-allow default");

    // A non-member reader is denied (never reaches the grant check).
    let err = authorize_bot_workspace_read(&db, owner, outsider, ch)
        .await
        .expect_err("non-member reader denied");
    assert!(
        matches!(err, server::errors::AppError::Forbidden(_)),
        "{err:?}"
    );

    // Owner posts a deny rule targeting the reader → denied despite membership.
    upsert_rule(
        &db,
        &owner.to_string(),
        &ch.to_string(),
        SUBJECT_BOT,
        &reader.to_string(),
        EV_WORKSPACE_READ,
        Capability::Initiate,
        false, // deny
        "test",
        None,
    )
    .await
    .unwrap();
    let err = authorize_bot_workspace_read(&db, owner, reader, ch)
        .await
        .expect_err("deny rule overrides default");
    assert!(
        matches!(err, server::errors::AppError::Forbidden(_)),
        "{err:?}"
    );
}

/// P4: the bot-grants management lifecycle. An owner authors a `workspace_read` deny
/// for a specific reader bot (the same domain write the `/bot-grants` PUT performs),
/// the broker denies, and removing the rule (the DELETE) restores the member-allow
/// default. Proves the owner-facing grant management actually gates the read — the
/// deny-override is no longer only reachable by hand-editing the DB.
#[sqlx::test]
async fn bot_grants_workspace_read_deny_then_delete_restores_default(db: PgPool) {
    use server::api::workspace::authorize_bot_workspace_read;
    use server::domain::bot_event_policy::{
        delete_rule, upsert_rule, Capability, EV_WORKSPACE_READ, SUBJECT_BOT,
    };

    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let owner = seed_bot(&db).await;
    let reader = seed_bot(&db).await;
    add_member(&db, ch, owner, "bot").await;
    add_member(&db, ch, reader, "bot").await;

    // Default (no rule): allowed.
    authorize_bot_workspace_read(&db, owner, reader, ch)
        .await
        .expect("member-allow default");

    // Owner authors a deny (what `upsert_bot_grant` writes for grant=workspace_read).
    upsert_rule(
        &db,
        &owner.to_string(),
        &ch.to_string(),
        SUBJECT_BOT,
        &reader.to_string(),
        EV_WORKSPACE_READ,
        Capability::Initiate,
        false,
        "owner",
        None,
    )
    .await
    .unwrap();
    assert!(
        authorize_bot_workspace_read(&db, owner, reader, ch)
            .await
            .is_err(),
        "authored deny gates the read"
    );

    // Owner removes it (what `delete_bot_grant` does) → back to member-allow.
    let removed = delete_rule(
        &db,
        &owner.to_string(),
        &ch.to_string(),
        SUBJECT_BOT,
        &reader.to_string(),
        EV_WORKSPACE_READ,
        Capability::Initiate,
    )
    .await
    .unwrap();
    assert!(removed, "delete removed the rule");
    authorize_bot_workspace_read(&db, owner, reader, ch)
        .await
        .expect("default restored after delete");
}

#[sqlx::test(migrations = "./migrations")]
async fn hosts_enforce_one_active_and_independent_credentials(db: PgPool) {
    let owner = seed_user(&db).await;
    let bot = seed_named_bot(&db, "host-bot", "Host bot", Some(owner)).await;
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO hosts
         (host_id, owner_user_id, device_name, credential_hash, credential_prefix, status)
         SELECT $1, created_by, 'host-a', $3, 'agbi_first', 'active'
         FROM bots WHERE bot_id = $2",
    )
    .bind(first.to_string())
    .bind(bot.to_string())
    .bind("a".repeat(64))
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bot_host_bindings (binding_id, bot_id, host_id, status)
         VALUES ($1, $2, $3, 'active')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(bot.to_string())
    .bind(first.to_string())
    .execute(&db)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO hosts
         (host_id, owner_user_id, device_name, credential_hash, credential_prefix, status)
         SELECT $1, created_by, 'host-b', $3, 'agbi_second', 'active'
         FROM bots WHERE bot_id = $2",
    )
    .bind(second.to_string())
    .bind(bot.to_string())
    .bind("b".repeat(64))
    .execute(&db)
    .await
    .unwrap();

    let duplicate_active = sqlx::query(
        "INSERT INTO bot_host_bindings (binding_id, bot_id, host_id, status)
         VALUES ($1, $2, $3, 'active')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(bot.to_string())
    .bind(second.to_string())
    .execute(&db)
    .await;
    assert!(
        duplicate_active.is_err(),
        "database must reject two active bindings for one bot"
    );

    sqlx::query(
        "INSERT INTO bot_host_bindings (binding_id, bot_id, host_id, status)
         VALUES ($1, $2, $3, 'standby')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(bot.to_string())
    .bind(second.to_string())
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE bot_host_bindings SET revoked_at = NOW()
         WHERE host_id = $1 AND bot_id = $2",
    )
    .bind(second.to_string())
    .bind(bot.to_string())
    .execute(&db)
    .await
    .unwrap();
    let first_still_active: bool = sqlx::query_scalar(
        "SELECT status = 'active' AND revoked_at IS NULL
         FROM bot_host_bindings WHERE host_id = $1 AND bot_id = $2",
    )
    .bind(first.to_string())
    .bind(bot.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(
        first_still_active,
        "revoking standby must not alter active binding"
    );
}

// ── Idempotency keys: post_message / inbox_deliver / desk_append ──────────────
//
// MCP 2026-07-28 clients must re-issue a call whose response stream broke. A retry
// that reuses `idempotency_key` gets the first result back instead of a second write.

use server::resource::idempotency::{self, IdempotencyKey};

async fn channel_message_count(db: &PgPool, channel_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE channel_id = $1")
        .bind(channel_id.to_string())
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test]
async fn interactive_files_validate_writes_and_renames(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let contract = dispatch(
        &db,
        Principal::bot(bot),
        &req("ui.contract.read", serde_json::json!({})),
        &resource_locator,
    )
    .await;
    assert_eq!(contract["ok"], true, "{contract}");
    let prepare = contract["data"]["request_example"]["messages"][0]["createSurface"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "prepare")
        .unwrap();
    assert_eq!(
        prepare["action"]["event"]["context"]["botId"],
        bot.to_string()
    );
    let example = &contract["data"]["example"];
    let write = |path: &str, content: String| {
        req(
            "fs.write",
            serde_json::json!({"channel_id":ch,"path":path,"content":content,"if_version":0}),
        )
    };
    let good = dispatch(
        &db,
        Principal::bot(bot),
        &write("forms/report.a2ui.json", example.to_string()),
        &resource_locator,
    )
    .await;
    assert_eq!(good["ok"], true, "{good}");
    let mut bad = example.clone();
    bad["messages"][0]["createSurface"]["components"][0]["children"] = serde_json::json!(["root"]);
    let rejected = dispatch(
        &db,
        Principal::bot(bot),
        &write("forms/bad.a2ui.json", bad.to_string()),
        &resource_locator,
    )
    .await;
    assert_eq!(rejected["error"]["code"], "INVALID_UI", "{rejected}");
    let plain = dispatch(
        &db,
        Principal::bot(bot),
        &write("untyped.txt", "invalid JSON".into()),
        &resource_locator,
    )
    .await;
    assert_eq!(plain["ok"], true, "{plain}");
    let renamed = dispatch(&db, Principal::bot(bot), &req("fs.mv", serde_json::json!({"channel_id":ch,"from":"untyped.txt","to":"forms/renamed.a2ui.json"})), &resource_locator,).await;
    assert_eq!(renamed["error"]["code"], "INVALID_UI", "{renamed}");
}

#[sqlx::test]
async fn interactive_request_retries_dispatch_once_and_keep_structured_context(db: PgPool) {
    let test_host = uuid::Uuid::new_v4();
    use server::gateway::registry::BotRegistry;
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let user = seed_user(&db).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, user, "user").await;
    add_member(&db, ch, bot, "bot").await;
    let locator = InProcessBotLocator::new();
    let (control_tx, mut control_rx) = tokio::sync::mpsc::channel(16);
    let (data_tx, _data_rx) = tokio::sync::mpsc::channel(16);
    let control_connection = Uuid::new_v4();
    let _connection = locator.bind_control(bot, test_host, control_connection, control_tx);
    assert!(locator.set_task_acceptance(bot, control_connection, true));
    locator.bind_data(bot, test_host, Uuid::new_v4(), data_tx);
    let bot_locator: Arc<dyn BotLocator> = locator.clone();
    let fanout = fanout();
    let registry = StreamRegistry::new();
    let document = cheers_mcp_server::interactive::contract_for_bot(&bot.to_string())
        ["request_example"]
        .clone();
    server::resource::fs::handle_write(
        &db, &Principal::bot(bot),
        &serde_json::json!({"channel_id":ch,"path":"forms/report.a2ui.json","content":document.to_string(),"if_version":0}),
    ).await.unwrap();
    let event = serde_json::json!({"v":1,"sourceUri":"cheers:desk/forms/report.a2ui.json","sourceVersion":1,
        "surfaceId":"report","componentId":"prepare","actionId":"report.prepare","botId":bot,
        "invocationId":Uuid::new_v4(),"input":{"topic":"UI","includeSources":true}});
    let bundle = server::domain::context_bundle::sanitize_human_bundle(
        &serde_json::json!({"items":[],"interaction":event}),
    )
    .unwrap();
    let params = |content: &str| CreateMessageParams {
        user_id: user,
        channel_id: ch,
        content: content.into(),
        context_bundle: Some(bundle.clone()),
        msg_type: None,
        reply_to_msg_id: None,
        file_ids: vec![],
        mention_ids: vec![bot],
        mention_names: vec![],
        session_id: None,
        msg_id: None,
        content_data: None,
    };
    let receipts = futures_util::future::join_all((0..4).map(|_| {
        messages::create_message(
            &db,
            &fanout,
            &registry,
            &bot_locator,
            params("Resource request"),
        )
    }))
    .await
    .into_iter()
    .map(Result::unwrap)
    .collect::<Vec<_>>();
    let first = &receipts[0];
    assert!(
        receipts
            .iter()
            .all(|receipt| receipt.msg_id == first.msg_id),
        "concurrent duplicate invocations share one receipt"
    );
    let task = control_rx.recv().await.unwrap();
    assert_eq!(
        task["context_bundle"]["interaction"], event,
        "the existing ACP task must carry the typed event"
    );
    // An accepted request remains retriable after the bot disconnects.
    locator.unbind(bot);
    let retry = messages::create_message(
        &db,
        &fanout,
        &registry,
        &bot_locator,
        params("Resource request"),
    )
    .await
    .unwrap();
    assert_eq!(first.msg_id, retry.msg_id);
    assert!(
        control_rx.try_recv().is_err(),
        "a replay must not dispatch another task"
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE channel_id=$1 AND sender_type='user'",
    )
    .bind(ch.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert!(
        messages::create_message(
            &db,
            &fanout,
            &registry,
            &bot_locator,
            params("Changed input")
        )
        .await
        .is_err(),
        "an invocation id cannot be reused for different input"
    );
}

#[sqlx::test]
async fn inactive_authors_cannot_post_through_background_message_producers(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    let user = seed_user(&db).await;
    add_member(&db, channel, user, "user").await;
    let fanout = fanout();
    let registry = StreamRegistry::new();
    let locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    for (suspended, deleted) in [(true, false), (false, true)] {
        sqlx::query("UPDATE users SET is_suspended=$2,is_deleted=$3 WHERE user_id=$1")
            .bind(user.to_string())
            .bind(suspended)
            .bind(deleted)
            .execute(&db)
            .await
            .unwrap();
        let result = messages::create_message(
            &db,
            &fanout,
            &registry,
            &locator,
            CreateMessageParams {
                user_id: user,
                channel_id: channel,
                content: "background send".into(),
                msg_type: None,
                reply_to_msg_id: None,
                file_ids: vec![],
                mention_ids: vec![],
                mention_names: vec![],
                session_id: None,
                context_bundle: None,
                msg_id: None,
                content_data: None,
            },
        )
        .await;
        assert!(
            matches!(result, Err(server::errors::AppError::Forbidden(_))),
            "background producers must recheck the author's current account state"
        );
    }
    assert_eq!(channel_message_count(&db, channel).await, 0);
}

#[sqlx::test]
async fn idempotent_post_message_retry_replays_the_first_message(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let post = |content: &str| {
        req(
            "channel.messages.create",
            serde_json::json!({ "channel_id": ch.to_string(), "content": content, "idempotency_key": "post-1" }),
        )
    };

    let first = dispatch(
        &db,
        Principal::bot(bot),
        &post("ship it"),
        &resource_locator,
    )
    .await;
    assert_eq!(first["ok"], true, "{first}");
    assert!(first["data"].get("idempotent_replay").is_none());

    let retry = dispatch(
        &db,
        Principal::bot(bot),
        &post("ship it"),
        &resource_locator,
    )
    .await;
    assert_eq!(retry["ok"], true, "{retry}");
    assert_eq!(retry["data"]["idempotent_replay"], true);
    assert_eq!(retry["data"]["msg_id"], first["data"]["msg_id"]);
    assert_eq!(retry["data"]["channel_seq"], first["data"]["channel_seq"]);
    assert_eq!(
        channel_message_count(&db, ch).await,
        1,
        "a replay must not write"
    );

    let reused = dispatch(
        &db,
        Principal::bot(bot),
        &post("ship it now"),
        &resource_locator,
    )
    .await;
    assert_eq!(reused["ok"], false, "{reused}");
    assert_eq!(reused["error"]["code"], "E_IDEMPOTENCY_KEY_REUSED");

    // Keys are scoped to the caller: another bot's identical key is its own write.
    let other = seed_bot(&db).await;
    add_member(&db, ch, other, "bot").await;
    let theirs = dispatch(
        &db,
        Principal::bot(other),
        &post("ship it"),
        &resource_locator,
    )
    .await;
    assert_eq!(theirs["ok"], true, "{theirs}");
    assert!(theirs["data"].get("idempotent_replay").is_none());
    assert_eq!(channel_message_count(&db, ch).await, 2);

    // Past retention a key starts a new write, and the sweep drops expired keys.
    sqlx::query("UPDATE resource_idempotency_keys SET created_at = NOW() - INTERVAL '25 hours'")
        .execute(&db)
        .await
        .unwrap();
    let after_expiry = dispatch(
        &db,
        Principal::bot(bot),
        &post("ship it again"),
        &resource_locator,
    )
    .await;
    assert_eq!(after_expiry["ok"], true, "{after_expiry}");
    assert!(after_expiry["data"].get("idempotent_replay").is_none());
    assert_eq!(channel_message_count(&db, ch).await, 3);
    assert_eq!(
        idempotency::sweep_expired(&db).await.unwrap(),
        1,
        "only the other bot's key is still expired"
    );
}

#[sqlx::test]
async fn concurrent_duplicate_desk_appends_land_once(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let append = req(
        "fs.append",
        serde_json::json!({ "channel_id": ch.to_string(), "path": "log.md", "content": "line\n", "idempotency_key": "append-1" }),
    );

    // The duplicates race to create the file; all but one wait on the key and replay.
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let db = db.clone();
            let resource_locator = resource_locator.clone();
            let append = append.clone();
            tokio::spawn(async move {
                dispatch(&db, Principal::bot(bot), &append, &resource_locator).await
            })
        })
        .collect();
    let mut results = Vec::new();
    for handle in handles {
        results.push(handle.await.unwrap());
    }
    assert!(results.iter().all(|r| r["ok"] == true), "{results:?}");
    let writes = results
        .iter()
        .filter(|r| r["data"].get("idempotent_replay").is_none())
        .count();
    assert_eq!(writes, 1, "exactly one duplicate may write: {results:?}");
    assert!(results
        .iter()
        .all(|r| r["data"]["channel_seq"] == results[0]["data"]["channel_seq"]));

    let read = dispatch(
        &db,
        Principal::bot(bot),
        &req(
            "fs.read",
            serde_json::json!({ "channel_id": ch.to_string(), "path": "log.md" }),
        ),
        &resource_locator,
    )
    .await;
    assert_eq!(read["data"]["content"], "line\n", "{read}");
    assert_eq!(read["data"]["version"], 1);
}

#[sqlx::test]
async fn idempotent_inbox_deliver_retry_replays_before_touching_storage(db: PgPool) {
    let resource_locator: Arc<dyn BotLocator> = InProcessBotLocator::new();
    let ws = seed_workspace(&db).await;
    let ch = seed_channel(&db, ws).await;
    let bot = seed_bot(&db).await;
    add_member(&db, ch, bot, "bot").await;
    let params = serde_json::json!({
        "channel_id": ch.to_string(), "filename": "a.txt", "data_b64": "aGk=", "idempotency_key": "deliver-1"
    });

    // Record the delivery the way a first successful call commits it.
    let key = IdempotencyKey::from_params(&Principal::bot(bot), "channel.files.create", &params)
        .unwrap()
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    assert!(key.claim(&mut tx).await.unwrap());
    key.complete(
        &mut tx,
        &serde_json::json!({ "file_id": "f1", "status": "uploaded" }),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // Tests configure no object storage, so only a replay can succeed here.
    let retry = dispatch(
        &db,
        Principal::bot(bot),
        &req("channel.files.create", params),
        &resource_locator,
    )
    .await;
    assert_eq!(retry["ok"], true, "{retry}");
    assert_eq!(retry["data"]["file_id"], "f1");
    assert_eq!(retry["data"]["idempotent_replay"], true);
}

/// Shared typed projections must preserve persisted values across paging paths,
/// including a bot sender with no matching row in the users outer join.
#[sqlx::test]
async fn typed_message_reads_preserve_depth_and_nullable_sender(db: PgPool) {
    let workspace = seed_workspace(&db).await;
    let channel = seed_channel(&db, workspace).await;
    let message_id = Uuid::new_v4().to_string();
    let bot_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO messages
         (msg_id, channel_id, sender_type, sender_id, content, depth, channel_seq)
         VALUES ($1, $2, 'bot', $3, 'nested response', 3, 1)",
    )
    .bind(&message_id)
    .bind(channel.to_string())
    .bind(&bot_id)
    .execute(&db)
    .await
    .unwrap();

    let latest = messages::list_channel_messages(&db, &channel, None, None, 20)
        .await
        .unwrap();
    let catch_up = messages::list_channel_messages_since_seq(&db, &channel, 0, 20)
        .await
        .unwrap();
    let by_seq = messages::list_channel_messages_by_seq(&db, &channel, 1, None, 20)
        .await
        .unwrap();
    for page in [latest, catch_up, by_seq] {
        assert_eq!(page.messages.len(), 1);
        let message = &page.messages[0];
        assert_eq!(message.msg_id, message_id);
        assert_eq!(message.depth, 3);
        assert_eq!(message.sender_id.as_deref(), Some(bot_id.as_str()));
        assert!(message.sender_name.is_none());
        assert!(message.file_ids.is_empty());
    }
}

#[sqlx::test]
async fn forward_snapshot_uses_only_visible_moderated_source_rows(db: PgPool) {
    use serde_json::json;
    use server::api::messages::resolve_forward;
    let ws = seed_workspace(&db).await;
    let channel = seed_channel(&db, ws).await;
    let sender = seed_user(&db).await;
    let reader = seed_user(&db).await;
    add_member(&db, channel, reader, "user").await;
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO messages(msg_id,channel_id,sender_id,sender_type,content,channel_seq)
                 VALUES ($1,$3,$4,'user','First',1),($2,$3,$4,'user','Second <#file:private>',2)",
    )
    .bind(first.to_string())
    .bind(second.to_string())
    .bind(channel.to_string())
    .bind(sender.to_string())
    .execute(&db)
    .await
    .unwrap();
    let request = json!({"forward": {
        "source_channel_id": channel, "source_workspace_id": ws, "source_channel_name": "forged",
        "items": [{"msg_id":second, "content":"forged", "sender_name":"forged"}, {"msg_id":first}]
    }});
    let (text, data) = resolve_forward(&db, reader, &request).await.unwrap();
    assert_eq!(data["forward"]["items"][0]["content"], "Second");
    assert_eq!(data["forward"]["items"][0]["sender_id"], sender.to_string());
    assert_eq!(data["forward"]["source_channel_name"], "general");
    assert!(!text.contains("forged") && !text.contains("private"));
    assert!(text.find("Second").unwrap() < text.find("First").unwrap());
    assert!(resolve_forward(&db, sender, &request).await.is_err());
    let mut invalid = request.clone();
    invalid["forward"]["source_workspace_id"] = json!(Uuid::new_v4());
    assert!(resolve_forward(&db, reader, &invalid).await.is_err());
    for statement in [
        "UPDATE messages SET is_secret=true WHERE msg_id=$1",
        "UPDATE messages SET is_secret=false, is_deleted=true WHERE msg_id=$1",
        "UPDATE messages SET is_deleted=false, is_partial=true WHERE msg_id=$1",
        "UPDATE messages SET is_partial=false, content='kill yourself' WHERE msg_id=$1",
    ] {
        sqlx::query(statement)
            .bind(first.to_string())
            .execute(&db)
            .await
            .unwrap();
        assert!(resolve_forward(&db, reader, &request).await.is_err());
    }
}
