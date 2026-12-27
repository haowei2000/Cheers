//! DB-01 checks the 0144 upgrade and the gateway's actual startup migrator.
#![cfg(feature = "integration")]

use server::{
    domain::bot_execution::interactions::{
        ApprovalDecision, DeliveryState, InteractionKind, InteractionSource, InteractionState,
    },
    domain::bot_execution::turns::{RunStatus, TurnOrigin, TurnProfile, TurnState},
    domain::sessions::{ActivityState, RuntimeSessionStatus, SessionCloseReason, SessionScopeType},
    infra::db::migrate,
};
use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn fresh_session_schema_survives_two_startups(db: PgPool) {
    migrate(&db).await.unwrap();
    migrate(&db).await.unwrap();
    let applied: bool =
        sqlx::query_scalar("SELECT success FROM _sqlx_migrations WHERE version=147")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(applied);
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,username) VALUES ('fresh','fresh');
         INSERT INTO agent_sessions(session_id,bot_id,provider_account_id,provider_session_key)
         VALUES ('fresh','fresh','fresh','fresh');
         INSERT INTO agent_session_bindings(binding_id,session_id,bot_id,provider_account_id,
             scope_type,scope_id,priority)
         VALUES ('fresh','fresh','fresh','fresh','global','global',0)",
    )
    .execute(&db)
    .await
    .unwrap();
    // PostgreSQL reports 22P02 for invalid enum labels, before CHECK constraints.
    for invalid in [
        "UPDATE agent_sessions SET state='busy'",
        "UPDATE agent_sessions SET status='running'",
        "UPDATE agent_sessions SET close_reason='bad'",
        "UPDATE agent_sessions SET current_scope_type='invalid'",
        "UPDATE agent_session_bindings SET scope_type='invalid'",
    ] {
        let err = sqlx::query(invalid).execute(&db).await.unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().code().as_deref(),
            Some("22P02"),
            "{invalid}"
        );
    }
    for invalid in [
        "UPDATE agent_sessions SET closed_at=now()",
        "UPDATE agent_sessions SET close_reason='closed'",
        "UPDATE agent_sessions SET closed_at=now(), close_reason='closed', state='running'",
        "UPDATE agent_session_bindings SET priority=-1",
    ] {
        let err = sqlx::query(invalid).execute(&db).await.unwrap_err();
        assert!(
            err.as_database_error().unwrap().is_check_violation(),
            "{invalid}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn upgrade_preserves_live_routes_and_terminal_history(db: PgPool) {
    let all = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: all
            .iter()
            .take_while(|m| m.version <= 144)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(&db).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,username) VALUES ('a','a'), ('b','b');
         INSERT INTO agent_sessions(session_id,bot_id,provider_account_id,provider_session_key,
            status, last_used_at, updated_at, metadata)
         SELECT id,bot_id,bot_id,id,status,last_used,'2025-01-03',jsonb_build_object('id',id)
         FROM (VALUES
            ('idle','a','idle',TIMESTAMPTZ '2025-01-01'),
            ('busy','a','busy','2025-01-02'),
            ('active','a','active','2025-01-02'),
            ('paused','a','paused','2025-01-02'),
            ('error','a','error','2025-01-02'),
            ('terminated','a','terminated','2025-01-02'),
            ('revoked','a','revoked','2025-01-02'),
            ('expired','a','expired','2025-01-02'),
            ('second','b','idle','2025-01-01')
         ) AS fixtures(id,bot_id,status,last_used);
         INSERT INTO agent_session_bindings(binding_id,session_id,bot_id,provider_account_id,
            scope_type,scope_id,role,created_at,detached_at)
         SELECT session_id,session_id,bot_id,bot_id,'channel','shared',
             CASE WHEN status='idle' THEN 'primary' ELSE 'other' END,
             '2025-01-01', CASE WHEN status IN ('idle','busy') THEN TIMESTAMPTZ '2025-01-02' END
         FROM agent_sessions;
         INSERT INTO agent_session_bindings(binding_id,session_id,bot_id,provider_account_id,
            scope_type,scope_id,role)
         VALUES ('task','busy','a','a','task','shared','primary'),
                ('closed','expired','a','a','workspace','shared','primary')",
    )
    .execute(&db)
    .await
    .unwrap();

    let expanded = sqlx::migrate::Migrator {
        migrations: all
            .iter()
            .take_while(|m| m.version <= 145)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    expanded.run(&db).await.unwrap();
    let counts: (i64,i64,i64,i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE closed_at IS NULL),
                count(*) FILTER (WHERE metadata->>'id'=session_id AND provider_session_key=session_id),
                count(*) FILTER (WHERE closed_at=updated_at AND state='unknown'
                    AND close_reason=CASE status WHEN 'terminated' THEN 'closed' ELSE status END)
         FROM agent_sessions",
    ).fetch_one(&db).await.unwrap();
    assert_eq!(counts, (9, 6, 9, 3));
    let routes: Vec<(String, String, String, i32, String)> = sqlx::query_as(
        "SELECT b.bot_id,b.scope_type,b.session_id,b.priority,s.state
         FROM agent_session_bindings b JOIN agent_sessions s USING(session_id)
         WHERE b.detached_at IS NULL AND s.closed_at IS NULL
         ORDER BY b.bot_id,b.scope_type,b.priority,b.created_at,b.binding_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let expected = [
        ("a", "channel", "idle", 10, "idle"),
        ("a", "channel", "active", 20, "unknown"),
        ("a", "channel", "busy", 30, "running"),
        ("a", "channel", "error", 40, "unknown"),
        ("a", "channel", "paused", 50, "unknown"),
        ("a", "task", "busy", 10, "running"),
        ("b", "channel", "second", 10, "idle"),
    ];
    assert_eq!(routes.len(), expected.len());
    for ((bot, scope, session, priority, state), want) in routes.iter().zip(expected) {
        assert_eq!(
            (
                bot.as_str(),
                scope.as_str(),
                session.as_str(),
                *priority,
                state.as_str()
            ),
            want
        );
    }
    let detached: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_session_bindings WHERE detached_at IS NOT NULL AND role='other'"
    ).fetch_one(&db).await.unwrap();
    assert_eq!(detached, 4);

    // Directly replay the SQL to check DDL/data idempotence beyond SQLx's checksum gate.
    sqlx::query(
        "UPDATE agent_session_bindings SET detached_at=NOW(), priority=1 WHERE binding_id='busy'",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0145_session_lifecycle_and_binding_priority.sql"
    ))
    .execute(&db)
    .await
    .unwrap();
    let preserved: bool = sqlx::query_scalar(
        "SELECT detached_at IS NOT NULL AND priority=1 FROM agent_session_bindings WHERE binding_id='busy'"
    ).fetch_one(&db).await.unwrap();
    assert!(preserved);
    let ranked = sqlx::migrate::Migrator {
        migrations: all
            .iter()
            .take_while(|m| m.version <= 146)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    ranked.run(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0146_session_routes.sql"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "UPDATE agent_sessions SET current_scope_type='dm' WHERE session_id='second';
         UPDATE agent_session_bindings SET scope_type='dm' WHERE session_id='second';",
    )
    .execute(&db)
    .await
    .unwrap();
    migrate(&db).await.unwrap();
    migrate(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0147_session_enums.sql"))
        .execute(&db)
        .await
        .unwrap();
    let row: (RuntimeSessionStatus, ActivityState, Option<SessionCloseReason>, SessionScopeType, SessionScopeType) =
        sqlx::query_as("SELECT s.status,s.state,s.close_reason,s.current_scope_type,b.scope_type
            FROM agent_sessions s JOIN agent_session_routes b USING(session_id) WHERE s.session_id='second'")
            .fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        (
            RuntimeSessionStatus::Idle,
            ActivityState::Idle,
            None,
            SessionScopeType::Channel,
            SessionScopeType::Channel
        )
    );
    let reason: SessionCloseReason =
        sqlx::query_scalar("SELECT close_reason FROM agent_sessions WHERE session_id='terminated'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(reason, SessionCloseReason::Closed);
    let defaults: Vec<String> = sqlx::query_scalar(
        "SELECT session_id FROM agent_session_routes WHERE is_primary ORDER BY bot_id,scope_type",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(defaults, ["idle", "busy", "second"]);
}

#[sqlx::test]
async fn session_enum_labels_round_trip_through_postgres_and_json(db: PgPool) {
    // Enumerate the database labels to catch missing or differently named Rust variants.
    macro_rules! round_trip {
        ($ty:ty, $pg:literal, $count:literal) => {{
            let rows: Vec<($ty, String)> = sqlx::query_as(concat!(
                "SELECT v,v::text FROM unnest(enum_range(NULL::",
                $pg,
                ")) AS v"
            ))
            .fetch_all(&db)
            .await
            .unwrap();
            assert_eq!(rows.len(), $count);
            for (value, label) in rows {
                let wire = serde_json::to_value(value).unwrap();
                assert_eq!(wire, label);
                assert_eq!(serde_json::from_value::<$ty>(wire).unwrap(), value);
                let from_db: $ty = sqlx::query_scalar(concat!("SELECT $1::", $pg))
                    .bind(value)
                    .fetch_one(&db)
                    .await
                    .unwrap();
                assert_eq!(from_db, value);
            }
        }};
    }
    round_trip!(TurnOrigin, "turn_origin", 5);
    round_trip!(TurnProfile, "turn_profile", 4);
    round_trip!(InteractionSource, "interaction_source", 3);
    round_trip!(InteractionKind, "interaction_kind", 4);
    round_trip!(InteractionState, "interaction_state", 4);
    round_trip!(ApprovalDecision, "approval_decision", 2);
    round_trip!(DeliveryState, "delivery_state", 3);
    round_trip!(TurnState, "turn_state", 6);
    round_trip!(RunStatus, "bot_run_status", 7);
    round_trip!(ActivityState, "activity_state", 4);
    round_trip!(RuntimeSessionStatus, "runtime_session_status", 8);
    round_trip!(SessionCloseReason, "session_close_reason", 3);
    round_trip!(SessionScopeType, "session_scope_type", 5);
    assert!(RuntimeSessionStatus::try_from("running").is_err());
    assert_eq!(
        RuntimeSessionStatus::try_from("busy").unwrap().lifecycle(),
        (ActivityState::Running, None)
    );
    assert_eq!(
        RuntimeSessionStatus::Revoked.lifecycle(),
        (ActivityState::Unknown, Some(SessionCloseReason::Revoked))
    );
}

#[sqlx::test(migrations = false)]
async fn enum_migration_rejects_bad_scopes_without_losing_the_route_view(db: PgPool) {
    let all = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: all
            .iter()
            .take_while(|m| m.version <= 146)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(&db).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,username) VALUES ('qa','qa');
         INSERT INTO agent_sessions(session_id,bot_id,provider_account_id,provider_session_key)
         VALUES ('s','qa','qa','s');
         INSERT INTO agent_session_bindings(binding_id,session_id,bot_id,provider_account_id,
             scope_type,scope_id,priority)
         VALUES ('a','s','qa','qa','channel','shared',10)",
    )
    .execute(&db)
    .await
    .unwrap();

    for (scope, code) in [("invalid", "22P02"), ("dm", "23505")] {
        let mut tx = db.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO agent_session_bindings(binding_id,session_id,bot_id,provider_account_id,
             scope_type,scope_id,priority) VALUES ('b','s','qa','qa',$1,'shared',20)",
        )
        .bind(scope)
        .execute(&mut *tx)
        .await
        .unwrap();
        let err = sqlx::raw_sql(include_str!("../migrations/0147_session_enums.sql"))
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().code().as_deref(),
            Some(code)
        );
        tx.rollback().await.unwrap();
        let unchanged: bool = sqlx::query_scalar(
            "SELECT is_primary AND pg_typeof(scope_type)='varchar'::regtype
                 AND to_regtype('activity_state') IS NULL
             FROM agent_session_routes WHERE binding_id='a'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(unchanged);
    }
    migrate(&db).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn turn_upgrade_preserves_placeholder_links_and_rejects_ambiguous_grants(db: PgPool) {
    let migrations = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: migrations
            .iter()
            .take_while(|m| m.version <= 148)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO workspaces(workspace_id,name) VALUES ('w','w');
        INSERT INTO channels(channel_id,workspace_id,name) VALUES ('c','w','test');
        INSERT INTO messages(msg_id,channel_id,sender_id,sender_type,content_data)
            VALUES ('source','c','u','user',NULL),
                   ('p','c','bot','bot','{"session_id":"original"}');
        INSERT INTO bot_runs(bot_run_id,task_id,channel_id,bot_id,trigger_msg_id,placeholder_msg_id,status,execution_id)
            VALUES ('t','job','c','bot','source','p','accepted','exec'),
                   ('old','older','c','bot','missing','gone','failed','exec');
        "#).execute(&db).await.unwrap();
    // An expected failure through Migrator::run leaves the advisory lock on
    // the pooled connection. Exercise the same transactional DDL directly.
    let mut tx = db.begin().await.unwrap();
    let error = sqlx::raw_sql(include_str!("../migrations/0149_turn_lifecycle.sql"))
        .execute(&mut *tx)
        .await
        .unwrap_err();
    tx.rollback().await.unwrap();
    assert!(
        error.to_string().contains("uq_bot_runs_execution_id"),
        "{error}"
    );
    sqlx::query("UPDATE bot_runs SET execution_id='old-exec' WHERE bot_run_id='old'")
        .execute(&db)
        .await
        .unwrap();
    migrate(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0149_turn_lifecycle.sql"))
        .execute(&db)
        .await
        .unwrap();
    migrate(&db).await.unwrap();
    let row:(String,String,TurnOrigin,TurnState,String,String) = sqlx::query_as(
        "SELECT r.task_id,r.initiator_user_id,r.origin,r.turn_state,m.turn_id,m.session_id FROM bot_runs r
         JOIN messages m ON m.session_id=r.session_id AND m.turn_id=r.bot_run_id WHERE r.bot_run_id='t'").fetch_one(&db).await.unwrap();
    assert_eq!(
        row,
        (
            "job".into(),
            "u".into(),
            TurnOrigin::User,
            TurnState::Accepted,
            "t".into(),
            "original".into()
        )
    );
    let orphan: (Option<String>, Option<String>, TurnState) =
        sqlx::query_as("SELECT session_id,host_id,turn_state FROM bot_runs WHERE bot_run_id='old'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(orphan, (None, None, TurnState::Failed));
    let linked: bool =
        sqlx::query_scalar("SELECT turn_id IS NOT NULL FROM messages WHERE msg_id='source'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!linked);
    for (status, state) in [
        (RunStatus::Pending, TurnState::Queued),
        (RunStatus::Prepared, TurnState::Queued),
        (RunStatus::Cancelled, TurnState::Cancelled),
    ] {
        let projected: TurnState = sqlx::query_scalar(
            "UPDATE bot_runs SET status=$1 WHERE bot_run_id='old' RETURNING turn_state",
        )
        .bind(status)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(projected, state);
    }
}

#[sqlx::test(migrations = false)]
async fn bot_permissions_upgrade_closes_opt_out_and_validates_the_registry(db: PgPool) {
    let migrations = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: migrations
            .iter()
            .take_while(|m| m.version <= 149)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO bots(bot_id,username,mcp_narrow_to_sender) VALUES ('legacy','legacy',false)",
    )
    .execute(&db)
    .await
    .unwrap();
    migrate(&db).await.unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0150_bot_resource_permissions.sql"
    ))
    .execute(&db)
    .await
    .unwrap();
    migrate(&db).await.unwrap();
    let policy: serde_json::Value =
        sqlx::query_scalar("SELECT permissions FROM bots WHERE bot_id='legacy'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(policy, serde_json::json!({}));
    let deprecated: bool = sqlx::query_scalar(
        "SELECT to_jsonb(b) ? 'mcp_narrow_to_sender' FROM bots b WHERE bot_id='legacy'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(!deprecated);

    for key in cheers_mcp_server::registry::catalog()
        .iter()
        .filter_map(|s| s.permission())
        .collect::<std::collections::BTreeSet<_>>()
    {
        for effect in ["deny", "ask", "allow"] {
            let patch = serde_json::json!(std::collections::BTreeMap::from([(key, effect)]));
            let result = sqlx::query("UPDATE bots SET permissions=$1 WHERE bot_id='legacy'")
                .bind(&patch)
                .execute(&db)
                .await;
            assert_eq!(
                result.is_ok(),
                effect != "ask" || key.supports_approval(),
                "{patch}: {result:?}"
            );
        }
    }
    for invalid in [
        r#"{"unknown.action":"allow"}"#,
        r#"{"files.read":"always"}"#,
        r#"{"files.write":null}"#,
        "[]",
        "false",
    ] {
        let err = sqlx::query("UPDATE bots SET permissions=$1::text::jsonb WHERE bot_id='legacy'")
            .bind(invalid)
            .execute(&db)
            .await
            .unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().code().as_deref(),
            Some("23514"),
            "{invalid}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn turn_profiles_upgrade_freezes_existing_permissions_once(db: PgPool) {
    let migrations = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: migrations
            .iter()
            .take_while(|m| m.version <= 150)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO workspaces(workspace_id,name) VALUES ('w','w');
        INSERT INTO channels(channel_id,workspace_id,name) VALUES ('c','w','test');
        INSERT INTO bots(bot_id,username,permissions) VALUES ('bot','legacy','{"messages.write":"deny"}');
        INSERT INTO bot_runs(bot_run_id,task_id,channel_id,bot_id,trigger_msg_id,placeholder_msg_id,status,execution_id)
            VALUES ('t','job','c','bot','source','p','accepted','exec');
    "#).execute(&db).await.unwrap();
    migrate(&db).await.unwrap();
    sqlx::query("UPDATE bots SET permissions='{}'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0151_turn_profiles.sql"))
        .execute(&db)
        .await
        .unwrap();
    let (profile, permissions): (TurnProfile, serde_json::Value) =
        sqlx::query_as("SELECT profile,permissions FROM bot_runs WHERE bot_run_id='t'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(profile, TurnProfile::Default);
    assert_eq!(permissions["messages.write"], "deny");
    assert_eq!(permissions["files.delete"], "ask");
    assert_eq!(permissions.as_object().unwrap().len(), 9);
    for value in [
        TurnProfile::Default,
        TurnProfile::ReadOnly,
        TurnProfile::Edit,
        TurnProfile::Custom,
    ] {
        let saved: TurnProfile = sqlx::query_scalar("SELECT $1::turn_profile")
            .bind(value)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(saved, value);
        assert_eq!(
            serde_json::from_value::<TurnProfile>(serde_json::to_value(value).unwrap()).unwrap(),
            value
        );
    }
    assert!(
        sqlx::query(r#"UPDATE bot_runs SET permissions='{"files.read":"ask"}'"#)
            .execute(&db)
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = false)]
async fn interactions_upgrade_closes_pending_cards_and_preserves_history(db: PgPool) {
    let migrations = sqlx::migrate!("./migrations");
    let prefix = sqlx::migrate::Migrator {
        migrations: migrations
            .iter()
            .take_while(|m| m.version <= 151)
            .cloned()
            .collect(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    prefix.run(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO workspaces(workspace_id,name) VALUES ('w','w');
        INSERT INTO channels(channel_id,workspace_id,name) VALUES ('c','w','test');
        INSERT INTO bots(bot_id,username) VALUES ('bot','legacy');
        INSERT INTO messages(msg_id,channel_id,sender_id,sender_type,content,msg_type,content_data) VALUES
         ('a','c','bot','bot','request','permission','{"request_id":"r1","resolved":false}'),
         ('b','c','bot','bot','request','permission','{"request_id":"r2","resolved":true,"kind":"mcp_approval","chosen_kind":"allow_once","resolved_at":"bad"}');
    "#).execute(&db).await.unwrap();
    migrate(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0152_interactions.sql"))
        .execute(&db)
        .await
        .unwrap();
    type InteractionRow = (
        InteractionSource,
        InteractionKind,
        InteractionState,
        Option<ApprovalDecision>,
        Option<DeliveryState>,
        Option<String>,
        serde_json::Value,
    );
    let rows: Vec<InteractionRow> = sqlx::query_as(
        "SELECT i.source,i.kind,i.state,i.decision,i.delivery_state,i.execution_id,m.content_data FROM interactions i JOIN messages m USING(msg_id) ORDER BY msg_id"
    ).fetch_all(&db).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, InteractionSource::Acp);
    assert_eq!(rows[0].2, InteractionState::Cancelled);
    assert_eq!(rows[0].6["resolved"], true);
    assert_eq!(rows[1].1, InteractionKind::Approval);
    assert_eq!(rows[1].2, InteractionState::Resolved);
    assert_eq!(rows[1].3, Some(ApprovalDecision::Allow));
    assert!(rows[1].4.is_none() && rows[1].5.is_none());
}

#[sqlx::test(migrations = false)]
async fn execution_preflight_matches_upgrade_from_each_supported_version(db: PgPool) {
    async fn upgrade_to(db: &PgPool, version: i64) {
        let migrations = sqlx::migrate!("./migrations");
        sqlx::migrate::Migrator {
            migrations: migrations
                .iter()
                .take_while(|m| m.version <= version)
                .cloned()
                .collect(),
            ..sqlx::migrate::Migrator::DEFAULT
        }
        .run(db)
        .await
        .unwrap();
    }

    async fn inventory(db: &PgPool, version: i64) -> Vec<(String, String, i64)> {
        let mut tx = db.begin().await.unwrap();
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut *tx)
            .await
            .unwrap();
        let rows: Vec<(i64, Option<String>, String, i64)> = sqlx::query_as(include_str!(
            "../../scripts/bot-execution-0152-preflight.sql"
        ))
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows.into_iter()
            .map(|(v, bot, finding, count)| {
                assert_eq!(v, version);
                (bot.unwrap_or_default(), finding, count)
            })
            .collect()
    }

    upgrade_to(&db, 149).await;
    assert_eq!(
        inventory(&db, 149).await,
        [("".into(), "no_findings".into(), 0)]
    );
    sqlx::raw_sql(r#"
        INSERT INTO workspaces(workspace_id,name) VALUES ('w','w');
        INSERT INTO channels(channel_id,workspace_id,name) VALUES ('c','w','test');
        INSERT INTO bots(bot_id,username,mcp_narrow_to_sender) VALUES ('a','legacy',false),('b','normal',true);
        INSERT INTO bot_runs(bot_run_id,task_id,channel_id,bot_id,trigger_msg_id,placeholder_msg_id,status,execution_id,origin)
        VALUES ('t','job','c','a','src','p','accepted','exec','user'),
               ('u','auto','c','a','src2','p2','accepted','autoexec','scheduled'),
               ('v','finished','c','b','src3','p3','completed','finishedexec','user');
        INSERT INTO messages(msg_id,channel_id,sender_id,sender_type,content,msg_type,content_data) VALUES
           ('1','c','a','bot','question','permission','{"request_id":"shared","resolved":false}'),
           ('2','c','b','bot','question','elicitation','{"request_id":"shared","resolved":true}'),
           ('3','c','a','bot','question','auth_required','{}'),
           ('4','c','a','bot','bad data','permission','[]'),
           ('5','c','a','bot','approval','permission','{"request_id":"grant","kind":"mcp_approval","resolved":true,"chosen_kind":"allow_once"}'),
           ('6','c','a','bot','expired','permission','{"request_id":"past","resolved_kind":"expired","resolved":true}'),
           ('7','c','a','bot','used','permission','{"request_id":"used","kind":"mcp_approval","resolved":true,"chosen_kind":"allow_once","consumed_at":"2026-01-01"}');
    "#).execute(&db).await.unwrap();
    for version in 149..=151 {
        if version > 149 {
            upgrade_to(&db, version).await;
        }
        let mut expected = vec![
            ("a".into(), "active_turns".into(), 2),
            ("a".into(), "missing_initiator".into(), 1),
            ("a".into(), "pending_cards".into(), 2),
            ("a".into(), "skipped_cards".into(), 1),
            ("a".into(), "unlinked_request_ids".into(), 2),
            ("a".into(), "unspent_mcp_approvals".into(), 1),
            ("b".into(), "unlinked_request_ids".into(), 1),
        ];
        if version == 149 {
            expected.insert(1, ("a".into(), "delegation_opt_out".into(), 1));
        }
        assert_eq!(inventory(&db, version).await, expected);
    }
    upgrade_to(&db, 152).await;
    assert_eq!(
        inventory(&db, 152).await,
        [("".into(), "unsupported_schema".into(), 0)]
    );
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE state='cancelled'),
         count(*) FILTER (WHERE external_request_id IS NULL),
         count(*) FILTER (WHERE source='mcp' AND execution_id IS NOT NULL)
         FROM interactions",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (6, 2, 3, 0));
}
