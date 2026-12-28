//! Attach refuses an Agent session that a live Cheers session already holds.
#![cfg(feature = "integration")]

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use server::domain::sessions;

const NATIVE: &str = "01a1422e-d5e6-7e10-be3b-040fa49834a4";

async fn seed(db: &PgPool) -> (Uuid, Uuid) {
    let workspace = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let bot = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(workspace_id,name) VALUES($1,'Attach')")
        .bind(workspace.to_string())
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO channels(channel_id,workspace_id,name,next_seq) VALUES($1,$2,'attach',1)",
    )
    .bind(channel.to_string())
    .bind(workspace.to_string())
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO bots(bot_id,username,external_processor,binding_config) VALUES($1,$2,FALSE,$3)")
        .bind(bot.to_string())
        .bind(format!("attach-{bot}"))
        .bind(json!({}))
        .execute(db)
        .await
        .unwrap();
    (bot, channel)
}

/// What a successful attach leaves behind: an "other" session whose ack
/// recorded the Agent's own session id.
async fn attach(db: &PgPool, bot: Uuid, channel: Uuid) -> Uuid {
    let handle = sessions::create_channel_session(
        db,
        bot,
        &bot.to_string(),
        &channel.to_string(),
        Some("/work"),
        &[],
    )
    .await
    .unwrap();
    sessions::apply_runtime_session_ack(
        db,
        bot,
        &bot.to_string(),
        Some(handle.session_id),
        Some(&handle.provider_session_key),
        Some(NATIVE.to_string()),
        sessions::RuntimeSessionStatus::Active,
        None,
    )
    .await
    .unwrap();
    handle.session_id
}

#[sqlx::test]
async fn an_attached_agent_session_is_found_with_its_channel(db: PgPool) {
    let (bot, channel) = seed(&db).await;
    assert!(sessions::find_live_session_by_provider_id(&db, bot, NATIVE)
        .await
        .unwrap()
        .is_none());

    let session = attach(&db, bot, channel).await;

    assert_eq!(
        sessions::find_live_session_by_provider_id(&db, bot, NATIVE)
            .await
            .unwrap(),
        Some((session, Some(channel.to_string())))
    );
    // Another bot's Agent may reuse the id space; it is not a conflict.
    assert!(
        sessions::find_live_session_by_provider_id(&db, Uuid::new_v4(), NATIVE)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test]
async fn a_closed_session_frees_the_agent_session_for_another_attach(db: PgPool) {
    let (bot, channel) = seed(&db).await;
    let session = attach(&db, bot, channel).await;

    sessions::close_channel_session(&db, bot, &channel.to_string(), session)
        .await
        .unwrap();

    assert!(sessions::find_live_session_by_provider_id(&db, bot, NATIVE)
        .await
        .unwrap()
        .is_none());
}

#[sqlx::test]
async fn closing_checks_identity_and_rejects_late_ack(db: PgPool) {
    let (bot, channel) = seed(&db).await;
    let session = attach(&db, bot, channel).await;
    let cid = channel.to_string();
    sessions::touch_session(&db, session).await.unwrap();
    sessions::finalize_session(&db, session).await.unwrap();
    assert!(
        sessions::close_channel_session(&db, Uuid::new_v4(), &cid, session)
            .await
            .is_err()
    );
    assert!(
        sessions::close_channel_session(&db, bot, &Uuid::new_v4().to_string(), session)
            .await
            .is_err()
    );
    let live: bool = sqlx::query_scalar(
        "SELECT state='idle' AND closed_at IS NULL AND detached_at IS NULL
         FROM agent_sessions JOIN agent_session_bindings USING(session_id) WHERE session_id=$1",
    )
    .bind(session.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(live);
    sessions::close_channel_session(&db, bot, &cid, session)
        .await
        .unwrap();
    assert!(sessions::apply_runtime_session_ack(
        &db,
        bot,
        &bot.to_string(),
        Some(session),
        None,
        None,
        sessions::RuntimeSessionStatus::Busy,
        None
    )
    .await
    .is_err());
    let closed: bool = sqlx::query_scalar(
        "SELECT state='unknown' AND closed_at IS NOT NULL AND close_reason='closed'
            AND detached_at IS NOT NULL AND status='terminated'
         FROM agent_sessions JOIN agent_session_bindings USING(session_id) WHERE session_id=$1",
    )
    .bind(session.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(closed);
}

#[sqlx::test]
async fn binding_failure_rolls_back_creation(db: PgPool) {
    let (bot, _) = seed(&db).await;
    // The channel FK fails after the session insert.
    assert!(sessions::create_channel_session(
        &db,
        bot,
        &bot.to_string(),
        &Uuid::new_v4().to_string(),
        None,
        &[]
    )
    .await
    .is_err());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_sessions WHERE bot_id=$1")
        .bind(bot.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test]
async fn runtime_ack_persists_native_activity_and_terminal_reason(db: PgPool) {
    use sessions::{ActivityState, RuntimeSessionStatus as Status, SessionCloseReason as Reason};
    let (bot, channel) = seed(&db).await;
    for (status, activity, reason) in [
        (Status::Active, ActivityState::Unknown, None),
        (Status::Busy, ActivityState::Running, None),
        (Status::Idle, ActivityState::Idle, None),
        (Status::Paused, ActivityState::Unknown, None),
        (Status::Error, ActivityState::Unknown, None),
        (
            Status::Terminated,
            ActivityState::Unknown,
            Some(Reason::Closed),
        ),
        (
            Status::Expired,
            ActivityState::Unknown,
            Some(Reason::Expired),
        ),
        (
            Status::Revoked,
            ActivityState::Unknown,
            Some(Reason::Revoked),
        ),
    ] {
        let session = sessions::create_channel_session(
            &db,
            bot,
            &bot.to_string(),
            &channel.to_string(),
            None,
            &[],
        )
        .await
        .unwrap();
        let parsed = Status::try_from(status.as_str()).unwrap();
        sessions::apply_runtime_session_ack(
            &db,
            bot,
            &bot.to_string(),
            Some(session.session_id),
            None,
            None,
            parsed,
            None,
        )
        .await
        .unwrap();
        let row: (Status, ActivityState, Option<Reason>, bool, bool) = sqlx::query_as(
            "SELECT status, state, close_reason, closed_at IS NOT NULL, detached_at IS NOT NULL
             FROM agent_sessions JOIN agent_session_bindings USING(session_id) WHERE session_id=$1",
        )
        .bind(session.session_id.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            row,
            (status, activity, reason, reason.is_some(), reason.is_some())
        );
    }
}
