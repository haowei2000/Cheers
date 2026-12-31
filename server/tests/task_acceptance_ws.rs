//! Execution grants and terminal receipts cross the real authenticated bridge and PG commit.
#![cfg(feature = "integration")]

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use server::domain::sessions::{self, RuntimeSessionStatus};
use sqlx::PgPool;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
use uuid::Uuid;

#[path = "support/gateway.rs"]
mod gateway;

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

struct Bot {
    id: Uuid,
    host: Uuid,
    credential: String,
}

struct Bridge {
    control: Socket,
    data: Socket,
}

struct Fixture {
    gateway: Option<gateway::TestGateway>,
    base: String,
    password: String,
    client: Client,
    token: String,
    user: Uuid,
    channel: Uuid,
    bot: Bot,
}

impl Fixture {
    async fn start(db: &PgPool) -> Self {
        let password = Uuid::new_v4().to_string();
        let (gateway, base) =
            gateway::TestGateway::start(db, "task-acceptance-admin", &password).await;
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        let response = client
            .post(format!("{base}/api/v1/auth/login"))
            .json(&json!({"login":"task-acceptance-admin","password":password}))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let auth: Value = response.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "admin login failed: {status} {auth}");
        let mut fixture = Self {
            gateway: Some(gateway),
            base,
            password,
            client,
            token: auth["access_token"].as_str().unwrap().to_string(),
            user: auth["user_id"].as_str().unwrap().parse().unwrap(),
            channel: Uuid::nil(),
            bot: Bot {
                id: Uuid::nil(),
                host: Uuid::nil(),
                credential: String::new(),
            },
        };
        let workspace = fixture
            .post("/workspaces", json!({"name":"Task acceptance"}))
            .await;
        let channel = fixture
            .post(
                "/channels",
                json!({"workspace_id":workspace["workspace_id"],"name":"receipts"}),
            )
            .await;
        fixture.channel = channel["channel_id"].as_str().unwrap().parse().unwrap();
        fixture.bot = fixture.seed_bot(db).await;
        fixture
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let response = self
            .client
            .post(format!("{}/api/v1{path}", self.base))
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status}: {body}");
        body
    }

    async fn mcp_post(&self, arguments: Value) -> Value {
        // Exchange the host credential against the current process's keys, so
        // the same authenticated command can be retried after a gateway restart.
        let metadata: Value = self
            .client
            .get(format!(
                "{}/.well-known/oauth-protected-resource/mcp",
                self.base
            ))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let response = self.client.post(format!("{}/oauth/token", self.base)).json(&json!({
            "grant_type":"client_credentials","client_id":self.bot.host,"client_secret":self.bot.credential,
            "resource":metadata["resource"],"scope":"cheers:read cheers:messages:write","cheers_channel":self.channel,
        })).send().await.unwrap();
        let status = response.status();
        let token: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status}: {token}");
        let response = self.client.post(format!("{}/mcp", self.base))
            .bearer_auth(token["access_token"].as_str().unwrap())
            .header("MCP-Protocol-Version", "2025-11-25").header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":Uuid::new_v4(),"method":"tools/call","params":{"name":"post_message","arguments":arguments}}))
            .send().await.unwrap();
        let status = response.status();
        let rpc: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status}: {rpc}");
        assert_eq!(rpc["result"]["isError"], false, "{rpc}");
        rpc["result"]["structuredContent"].clone()
    }

    async fn seed_bot(&self, db: &PgPool) -> Bot {
        let id = Uuid::new_v4();
        let host = Uuid::new_v4();
        let credential = server::infra::crypto::generate_host_credential();
        sqlx::query("INSERT INTO bots(bot_id,username,created_by,external_processor,binding_config) VALUES($1,$2,$3,FALSE,$4)")
            .bind(id.to_string())
            .bind(format!("acceptance-{id}"))
            .bind(self.user.to_string())
            .bind(json!({"acp_security":{"require_capability":false}}))
            .execute(db).await.unwrap();
        sqlx::query("INSERT INTO channel_memberships(channel_id,member_id,member_type,role) VALUES($1,$2,'bot','member')")
            .bind(self.channel.to_string()).bind(id.to_string()).execute(db).await.unwrap();
        sqlx::query("INSERT INTO hosts(host_id,owner_user_id,device_name,credential_hash) SELECT $1,created_by,'Receipt fixture',$3 FROM bots WHERE bot_id = $2")
            .bind(host.to_string()).bind(id.to_string())
            .bind(server::infra::crypto::hash_host_credential(&credential))
            .execute(db).await.unwrap();
        sqlx::query("INSERT INTO bot_host_bindings(binding_id,bot_id,host_id,status) VALUES($1,$2,$3,'active')")
            .bind(Uuid::new_v4().to_string()).bind(id.to_string()).bind(host.to_string())
            .execute(db).await.unwrap();
        Bot {
            id,
            host,
            credential,
        }
    }

    async fn subscribe(&self) -> Socket {
        let (mut socket, _) =
            connect_async(format!("{}/ws", self.base.replacen("http:", "ws:", 1)))
                .await
                .unwrap();
        send(&mut socket, json!({"type":"auth","token":self.token})).await;
        next_type(&mut socket, "auth_ok").await;
        send(
            &mut socket,
            json!({"type":"subscribe","channel_id":self.channel}),
        )
        .await;
        assert_eq!(
            next_type(&mut socket, "subscribed").await["channel_id"],
            self.channel.to_string()
        );
        socket
    }

    async fn socket(&self, bot: &Bot, stream: &str) -> Socket {
        let url = format!(
            "{}/ws/agent-bridge/{stream}",
            self.base.replacen("http:", "ws:", 1)
        );
        let (mut socket, _) = connect_async(url).await.unwrap();
        send(
            &mut socket,
            json!({"type":"auth","token":bot.credential,"bridge_protocol_version":1}),
        )
        .await;
        let hello = next_type(&mut socket, "hello").await;
        assert_eq!(hello["bot_id"], bot.id.to_string());
        socket
    }

    async fn bridge(&self, acceptance: bool) -> Bridge {
        let mut control = self.socket(&self.bot, "control").await;
        let data = self.socket(&self.bot, "data").await;
        ready(&mut control, acceptance).await;
        Bridge { control, data }
    }

    /// Recovery may offer immediately after Ready, before its Pong barrier.
    /// Unlike a fresh admission fixture, receiving that offer is expected here.
    async fn recovering_bridge(&self) -> Bridge {
        self.recovering_bot_bridge(&self.bot).await
    }

    async fn recovering_bot_bridge(&self, bot: &Bot) -> Bridge {
        let mut control = self.socket(bot, "control").await;
        let data = self.socket(bot, "data").await;
        send(
            &mut control,
            json!({"type":"ready","v":1,"connector_capabilities":{
            "task_acceptance":true,"terminal_replay":true}}),
        )
        .await;
        Bridge { control, data }
    }

    async fn dispatch(&self, control: &mut Socket) -> Value {
        self.post(
            &format!("/channels/{}/messages", self.channel),
            json!({"content":"A durable execution grant","mention_ids":[self.bot.id]}),
        )
        .await;
        let task = next_type(control, "task").await;
        assert_eq!(task["channel_id"], self.channel.to_string());
        assert_eq!(task["acceptance_required"], true);
        task
    }

    async fn restart(&mut self, db: &PgPool) {
        drop(self.gateway.take());
        let (gateway, base) =
            gateway::TestGateway::start(db, "task-acceptance-admin", &self.password).await;
        self.gateway = Some(gateway);
        self.base = base;
    }
}

async fn send(socket: &mut Socket, frame: Value) {
    socket.send(Message::Text(frame.to_string())).await.unwrap();
}

async fn next_type(socket: &mut Socket, expected: &str) -> Value {
    next_type_with_timeout(socket, expected, Duration::from_secs(10)).await
}

async fn next_recovered_task(socket: &mut Socket) -> Value {
    // Startup can first observe the connector offline. Recovery then combines
    // a five-second retry delay with a five-second polling loop; allow two
    // recovery windows while retaining the normal protocol deadline above.
    next_type_with_timeout(socket, "task", Duration::from_secs(20)).await
}

async fn next_type_with_timeout(socket: &mut Socket, expected: &str, timeout: Duration) -> Value {
    tokio::time::timeout(timeout, async {
        loop {
            match socket
                .next()
                .await
                .expect("bridge must remain open")
                .unwrap()
            {
                Message::Text(text) => {
                    let frame: Value = serde_json::from_str(&text).unwrap();
                    if frame["type"] == expected {
                        return frame;
                    }
                }
                Message::Ping(bytes) => socket.send(Message::Pong(bytes)).await.unwrap(),
                Message::Close(reason) => panic!("bridge closed: {reason:?}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected bridge frame {expected}"))
}

/// Ready and subsequent dispatch are ordered by the control loop, rather than a sleep.
async fn ready(control: &mut Socket, acceptance: bool) {
    ready_capabilities(control, acceptance, true).await;
}

async fn ready_capabilities(control: &mut Socket, acceptance: bool, replay: bool) {
    send(
        control,
        json!({"type":"ready","v":1,"connector_capabilities":{"task_acceptance":acceptance,"terminal_replay":replay}}),
    )
    .await;
    assert_no_task_before_pong(control).await;
}

async fn assert_no_task_before_pong(control: &mut Socket) {
    let barrier = Uuid::new_v4().as_bytes().to_vec();
    control.send(Message::Ping(barrier.clone())).await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match control.next().await.expect("control remains open").unwrap() {
                Message::Text(text) => {
                    let frame: Value = serde_json::from_str(&text).unwrap();
                    assert_ne!(frame["type"], "task", "unexpected task delivery: {frame}");
                }
                Message::Ping(bytes) => control.send(Message::Pong(bytes)).await.unwrap(),
                Message::Pong(bytes) if bytes == barrier => return,
                Message::Close(reason) => panic!("control closed: {reason:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("control ping must confirm the preceding operation completed");
}

async fn assert_no_task_for(control: &mut Socket, duration: Duration) {
    let result = tokio::time::timeout(duration, async {
        loop {
            match control.next().await.expect("control remains open").unwrap() {
                Message::Text(text) => {
                    let frame: Value = serde_json::from_str(&text).unwrap();
                    assert_ne!(
                        frame["type"], "task",
                        "an accepted task was offered again: {frame}"
                    );
                }
                Message::Ping(bytes) => control.send(Message::Pong(bytes)).await.unwrap(),
                Message::Close(reason) => panic!("control closed: {reason:?}"),
                _ => {}
            }
        }
    })
    .await;
    assert!(result.is_err(), "the observation interval must complete");
}

async fn age_unaccepted_intent(db: &PgPool, task: &Value) {
    sqlx::query("UPDATE bot_runs SET created_at=NOW()-INTERVAL '1 day',updated_at=NOW()-INTERVAL '1 day',next_offer_at=NOW()-INTERVAL '1 second',dispatch_lease_id=NULL,dispatch_lease_until=NULL WHERE task_id=$1")
        .bind(task["task_id"].as_str().unwrap()).execute(db).await.unwrap();
    sqlx::query("UPDATE messages SET created_at=NOW()-INTERVAL '1 day' WHERE msg_id=$1")
        .bind(task["placeholder_msg_id"].as_str().unwrap())
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test]
async fn real_startup_preserves_old_unaccepted_work_and_reoffers_the_exact_frozen_task(db: PgPool) {
    let mut fixture = Fixture::start(&db).await;
    let session = server::domain::sessions::ensure_primary_session_workspace(
        &db,
        fixture.bot.id,
        &fixture.bot.id.to_string(),
        &fixture.channel.to_string(),
        Some("/original-workspace"),
        &[],
    )
    .await
    .unwrap();
    sqlx::query("UPDATE agent_sessions SET metadata=metadata || $2 WHERE session_id=$1")
        .bind(session.session_id.to_string())
        .bind(json!({"session_config":{"config_options":{"model":"original-model"}}}))
        .execute(&db)
        .await
        .unwrap();
    let mut bridge = fixture.bridge(true).await;
    let reference = json!({"verb":"channel.info","params":{"channel_id":fixture.channel},
        "label":"Original reference","preview":{"text":"Never persist this inline body"}});
    fixture
        .post(
            &format!("/channels/{}/messages", fixture.channel),
            json!({
        "content":"The frozen human instruction","mention_ids":[fixture.bot.id],
        "context_bundle":{"origin":"spoofed","items":[reference]}}),
        )
        .await;
    let original = next_type(&mut bridge.control, "task").await;
    assert_eq!(
        original["trigger_message"]["text"],
        "The frozen human instruction"
    );
    assert_eq!(original["cwd"], "/original-workspace");
    assert_eq!(
        original["session_config"]["config_options"]["model"],
        "original-model"
    );
    assert_eq!(original["context_bundle"]["origin"], "human");
    assert!(original["context_bundle"]["items"][0]
        .get("preview")
        .is_none());
    assert!(!ledger(&db, &original)
        .await
        .to_string()
        .contains("Never persist this inline body"));
    assert_eq!(ledger(&db, &original).await["task_frame"], original);

    drop(fixture.gateway.take());
    drop(bridge);
    age_unaccepted_intent(&db, &original).await;
    sqlx::query("UPDATE messages SET content='A later edit must not replace admitted work',context_bundle=NULL WHERE msg_id=$1")
        .bind(original["trigger_msg_id"].as_str().unwrap()).execute(&db).await.unwrap();
    sqlx::query("UPDATE agent_sessions SET metadata=$2 WHERE session_id=$1")
        .bind(session.session_id.to_string())
        .bind(json!({"workspace":{"cwd":"/later-workspace"},"session_config":{"config_options":{"model":"later-model"}}}))
        .execute(&db).await.unwrap();
    fixture.restart(&db).await;
    let mut restarted = fixture.recovering_bridge().await;
    let recovered = next_recovered_task(&mut restarted.control).await;
    // This goes through main's actual startup worker and orphan reclaimer. No
    // test calls recover_once, so missing production wiring cannot pass.
    assert_eq!(recovered, original);
    let partial: bool = sqlx::query_scalar("SELECT is_partial FROM messages WHERE msg_id=$1")
        .bind(original["placeholder_msg_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(
        partial,
        "the startup orphan scan must preserve recoverable work regardless of age"
    );

    let execution = Uuid::new_v4();
    accept(
        &mut restarted.control,
        acceptance(&recovered, execution),
        "granted",
    )
    .await;
    let accepted = ledger(&db, &recovered).await;
    assert!(
        accepted["dispatch_input"].is_null(),
        "acceptance releases retained input"
    );
    assert!(
        accepted["task_frame"].is_null(),
        "acceptance releases the frozen payload"
    );
    // Make recovery immediately eligible by time alone; accepted ownership must
    // still exclude it on every worker pass after a real process restart.
    drop(fixture.gateway.take());
    drop(restarted);
    sqlx::query("UPDATE bot_runs SET next_offer_at=NOW()-INTERVAL '1 day' WHERE task_id=$1")
        .bind(original["task_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    // Keep accepted work within the normal orphan grace. It is not a recoverable
    // offer and retains the existing terminal-result/reclamation contract.
    sqlx::query("UPDATE messages SET created_at=NOW() WHERE msg_id=$1")
        .bind(original["placeholder_msg_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    fixture.restart(&db).await;
    let mut accepted_restart = fixture.recovering_bridge().await;
    assert_no_task_for(&mut accepted_restart.control, Duration::from_secs(7)).await;
    accept(
        &mut accepted_restart.control,
        acceptance(&original, execution),
        "owned",
    )
    .await;
    accept(
        &mut accepted_restart.control,
        acceptance(&original, Uuid::new_v4()),
        "owned",
    )
    .await;
}

#[sqlx::test]
async fn a_process_crash_after_human_commit_recovers_the_pending_input_without_a_second_message(
    db: PgPool,
) {
    let mut fixture = Fixture::start(&db).await;
    let bridge = fixture.bridge(true).await;
    // Stop the first preparation at an actual database await after admission.
    // Killing the gateway here tests its production recovery startup rather
    // than relying on client disconnect to cancel an HTTP handler.
    let lock_key: i64 = 6_742_019;
    let mut blocker = db.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(lock_key)
        .execute(&mut *blocker)
        .await
        .unwrap();
    sqlx::query(&format!("CREATE FUNCTION pause_preparation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF OLD.task_frame IS NULL AND NEW.task_frame IS NOT NULL THEN PERFORM pg_advisory_xact_lock({lock_key}::bigint); END IF; RETURN NEW; END $$"))
        .execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER pause_preparation BEFORE UPDATE ON bot_runs FOR EACH ROW EXECUTE FUNCTION pause_preparation()")
        .execute(&db).await.unwrap();
    let request = {
        let client = fixture.client.clone();
        let endpoint = format!(
            "{}/api/v1/channels/{}/messages",
            fixture.base, fixture.channel
        );
        let token = fixture.token.clone();
        let bot = fixture.bot.id;
        tokio::spawn(async move {
            client
                .post(endpoint)
                .bearer_auth(token)
                .json(&json!({
                "content":"Committed before the process disappeared","mention_ids":[bot]}))
                .send()
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE locktype='advisory' AND database=(SELECT oid FROM pg_database WHERE datname=current_database()) AND NOT granted AND objid=$1::bigint::oid)")
                .bind(lock_key).fetch_one(&db).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("preparation must reach the injected postcommit barrier");
    let before: Value =
        sqlx::query_scalar("SELECT to_jsonb(r) FROM bot_runs r WHERE channel_id=$1")
            .bind(fixture.channel.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(before["status"], "pending");
    assert!(before["task_frame"].is_null());
    assert!(before["dispatch_input"].is_object());
    assert_eq!(
        before["dispatch_input"]["trigger_message"]["text"],
        "Committed before the process disappeared"
    );
    drop(fixture.gateway.take());
    drop(bridge);
    let _ = request.await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(lock_key)
        .execute(&mut *blocker)
        .await
        .unwrap();
    drop(blocker);
    sqlx::query("DROP TRIGGER pause_preparation ON bot_runs")
        .execute(&db)
        .await
        .unwrap();
    let identity =
        json!({"task_id":before["task_id"],"placeholder_msg_id":before["placeholder_msg_id"]});
    age_unaccepted_intent(&db, &identity).await;
    fixture.restart(&db).await;
    let mut recovered = fixture.recovering_bridge().await;
    let task = next_recovered_task(&mut recovered.control).await;
    assert_eq!(task["task_id"], before["task_id"]);
    assert_eq!(task["placeholder_msg_id"], before["placeholder_msg_id"]);
    assert_eq!(
        task["trigger_message"]["text"],
        "Committed before the process disappeared"
    );
    let humans: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE channel_id=$1 AND sender_type='user'",
    )
    .bind(fixture.channel.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        humans, 1,
        "recovery delivers the committed message's offer without posting the human twice"
    );
    accept(
        &mut recovered.control,
        acceptance(&task, Uuid::new_v4()),
        "granted",
    )
    .await;
}

fn acceptance(task: &Value, execution: Uuid) -> Value {
    json!({"type":"task_accept","v":1,"task_id":task["task_id"],
        "placeholder_msg_id":task["placeholder_msg_id"],"channel_id":task["channel_id"],
        "execution_id":execution})
}

async fn accept(control: &mut Socket, request: Value, expected: &str) -> Value {
    send(control, request.clone()).await;
    let response = next_type(control, "task_acceptance").await;
    assert_eq!(response["v"], 1);
    for id in [
        "task_id",
        "placeholder_msg_id",
        "channel_id",
        "execution_id",
    ] {
        assert_eq!(response[id], request[id], "mismatched acceptance {id}");
    }
    assert_eq!(response["status"], expected, "{response}");
    response
}

async fn ledger(db: &PgPool, task: &Value) -> Value {
    sqlx::query_scalar("SELECT to_jsonb(run) FROM bot_runs AS run WHERE task_id=$1")
        .bind(task["task_id"].as_str().unwrap())
        .fetch_one(db)
        .await
        .unwrap()
}

fn terminal(task: &Value, execution: Uuid, client_msg_id: Uuid, content: &str) -> Value {
    json!({"type":"done","v":1,"client_msg_id":client_msg_id,
        "msg_id":task["placeholder_msg_id"],"content":content,
        "execution":{"task_id":task["task_id"],"execution_id":execution,
            "channel_id":task["channel_id"]},
        "provider_session_key":task["provider_session_key"],"session_id":task["session_id"]})
}

async fn terminal_ack(data: &mut Socket, frame: &Value) -> Value {
    send(data, frame.clone()).await;
    let ack = next_type(data, "terminal_ack").await;
    assert_eq!(ack["client_msg_id"], frame["client_msg_id"]);
    if ack["ok"] == true {
        assert_eq!(ack["msg_id"], frame["msg_id"]);
    }
    ack
}

fn assert_terminal_rejection(ack: &Value, code: &str, retryable: bool) {
    assert_eq!(ack["ok"], false, "{ack}");
    assert_eq!(ack["code"], code, "{ack}");
    assert_eq!(ack["retryable"], retryable, "{ack}");
}

async fn partial_and_clock(db: &PgPool, task: &Value) -> (bool, i64) {
    sqlx::query_as("SELECT m.is_partial,c.next_seq FROM messages m JOIN channels c ON c.channel_id=m.channel_id WHERE m.msg_id=$1")
        .bind(task["placeholder_msg_id"].as_str().unwrap())
        .fetch_one(db).await.unwrap()
}

async fn wait_for_terminal_commit(db: &PgPool, task: &Value) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if !partial_and_clock(db, task).await.0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the result must commit even when its ACK is not read");
}

#[sqlx::test]
async fn dispatched_task_requires_one_durable_execution_owner_before_completion(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    assert!(ledger(&db, &task).await["execution_id"].is_null());
    let execution = Uuid::new_v4();
    let request = acceptance(&task, execution);
    accept(&mut bridge.control, request.clone(), "granted").await;
    let row = ledger(&db, &task).await;
    assert_eq!(row["execution_id"], execution.to_string());
    assert!(row["execution_connection_id"].is_string());
    assert!(row["accepted_at"].is_string());
    // A lost response can be confirmed by the same execution, while a new
    // connector attempt must not gain a second permission to prompt ACP.
    accept(&mut bridge.control, request.clone(), "granted").await;
    accept(
        &mut bridge.control,
        acceptance(&task, Uuid::new_v4()),
        "owned",
    )
    .await;
    assert_eq!(
        ledger(&db, &task).await["execution_id"],
        row["execution_id"]
    );

    let client_msg_id = Uuid::new_v4();
    let ack = terminal_ack(
        &mut bridge.data,
        &terminal(&task, execution, client_msg_id, "Completed once"),
    )
    .await;
    assert_eq!(ack["client_msg_id"], client_msg_id.to_string());
    assert_eq!(ack["ok"], true, "{ack}");
    accept(&mut bridge.control, request, "rejected").await;
    let completed: (bool, String) =
        sqlx::query_as("SELECT is_partial,content FROM messages WHERE msg_id=$1")
            .bind(task["placeholder_msg_id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(completed, (false, "Completed once".into()));
}

#[sqlx::test]
async fn forged_task_identity_and_other_bots_cannot_consume_an_execution_grant(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    for field in ["task_id", "placeholder_msg_id", "channel_id"] {
        let mut forged = acceptance(&task, Uuid::new_v4());
        forged[field] = json!(Uuid::new_v4());
        accept(&mut bridge.control, forged, "rejected").await;
    }
    let peer = fixture.seed_bot(&db).await;
    let mut peer_control = fixture.socket(&peer, "control").await;
    ready(&mut peer_control, true).await;
    accept(
        &mut peer_control,
        acceptance(&task, Uuid::new_v4()),
        "rejected",
    )
    .await;
    assert!(ledger(&db, &task).await["execution_id"].is_null());
    accept(
        &mut bridge.control,
        acceptance(&task, Uuid::new_v4()),
        "granted",
    )
    .await;
}

#[sqlx::test]
async fn a_failed_claim_commit_never_returns_a_grant_and_can_be_retried(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    sqlx::raw_sql("CREATE FUNCTION reject_task_acceptance() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected acceptance commit failure'; END $$; CREATE CONSTRAINT TRIGGER reject_task_acceptance AFTER UPDATE ON bot_runs DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (OLD.execution_id IS NULL AND NEW.execution_id IS NOT NULL) EXECUTE FUNCTION reject_task_acceptance()")
        .execute(&db).await.unwrap();
    let request = acceptance(&task, Uuid::new_v4());
    accept(&mut bridge.control, request.clone(), "rejected").await;
    assert!(ledger(&db, &task).await["execution_id"].is_null());
    sqlx::raw_sql(
        "DROP TRIGGER reject_task_acceptance ON bot_runs; DROP FUNCTION reject_task_acceptance()",
    )
    .execute(&db)
    .await
    .unwrap();
    accept(&mut bridge.control, request.clone(), "granted").await;
    assert_eq!(
        ledger(&db, &task).await["execution_id"],
        request["execution_id"]
    );
}

#[sqlx::test]
async fn reconnect_and_gateway_restart_cannot_reuse_a_previous_connections_grant(db: PgPool) {
    let mut fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    drop(bridge);
    let mut reconnected = fixture.bridge(true).await;
    for attempt in [execution, Uuid::new_v4()] {
        accept(
            &mut reconnected.control,
            acceptance(&task, attempt),
            "owned",
        )
        .await;
    }
    drop(reconnected);
    fixture.restart(&db).await;
    let mut restarted = fixture.bridge(true).await;
    // A persisted owner remains fenced even when the process registry is empty.
    for attempt in [execution, Uuid::new_v4()] {
        accept(&mut restarted.control, acceptance(&task, attempt), "owned").await;
    }
    assert_eq!(
        ledger(&db, &task).await["execution_id"],
        execution.to_string()
    );
}

#[sqlx::test]
async fn a_connector_without_acceptance_capability_is_not_sent_standard_tasks(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(false).await;
    const CHANNEL_STATE: &str = "SELECT next_seq,(SELECT COUNT(*) FROM messages WHERE channel_id=$1 AND sender_type='user') FROM channels WHERE channel_id=$1";
    let before: (i64, i64) = sqlx::query_as(CHANNEL_STATE)
        .bind(fixture.channel.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    for (acceptance, replay) in [(false, true), (true, false)] {
        ready_capabilities(&mut bridge.control, acceptance, replay).await;
        let response = fixture.client
            .post(format!("{}/api/v1/channels/{}/messages", fixture.base, fixture.channel))
            .bearer_auth(&fixture.token)
            .json(&json!({"content":"This connector cannot obtain a grant","mention_ids":[fixture.bot.id]}))
            .send()
            .await.unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let error: Value = response.json().await.unwrap();
        assert!(
            error.to_string().contains("not ready to accept tasks"),
            "{error}"
        );
        let after: (i64, i64) = sqlx::query_as(CHANNEL_STATE)
            .bind(fixture.channel.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(
            after, before,
            "rejected requests cannot persist or consume a sequence"
        );
    }
    assert_no_task_before_pong(&mut bridge.control).await;
    let partials: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE sender_id=$1 AND is_partial=TRUE")
            .bind(fixture.bot.id.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        partials, 0,
        "an unsupported connector must not gain a live turn"
    );
    ready(&mut bridge.control, true).await;
    fixture.dispatch(&mut bridge.control).await;
}

#[sqlx::test]
async fn lost_terminal_ack_can_be_replayed_after_reconnect_and_gateway_restart(db: PgPool) {
    let mut fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(&task, execution, Uuid::new_v4(), "Durable result");
    // Deliberately discard the ACK after observing the real database commit.
    send(&mut bridge.data, result.clone()).await;
    wait_for_terminal_commit(&db, &task).await;
    let committed = partial_and_clock(&db, &task).await;
    drop(bridge);

    let mut reconnected = fixture.bridge(true).await;
    assert_eq!(
        terminal_ack(&mut reconnected.data, &result).await["ok"],
        true
    );
    assert_eq!(partial_and_clock(&db, &task).await, committed);
    drop(reconnected);
    fixture.restart(&db).await;
    let mut restarted = fixture.bridge(true).await;
    assert_eq!(terminal_ack(&mut restarted.data, &result).await["ok"], true);
    assert_eq!(partial_and_clock(&db, &task).await, committed);
}

#[sqlx::test]
async fn a_live_accepted_execution_can_finish_after_its_control_connection_is_replaced(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut original = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut original.control).await;
    let execution = Uuid::new_v4();
    accept(
        &mut original.control,
        acceptance(&task, execution),
        "granted",
    )
    .await;
    drop(original);

    let mut reconnected = fixture.bridge(true).await;
    accept(
        &mut reconnected.control,
        acceptance(&task, execution),
        "owned",
    )
    .await;
    // Completion carries the original grant, although no new execution is allowed.
    let result = terminal(&task, execution, Uuid::new_v4(), "Finished after reconnect");
    let ack = terminal_ack(&mut reconnected.data, &result).await;
    assert_eq!(ack["ok"], true, "{ack}");
    assert!(!partial_and_clock(&db, &task).await.0);
    assert_eq!(
        ledger(&db, &task).await["execution_id"],
        execution.to_string()
    );
}

#[sqlx::test]
async fn committed_terminal_receipt_rejects_changed_content_kind_and_client_identity(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(&task, execution, Uuid::new_v4(), "Immutable result");
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
    let committed = partial_and_clock(&db, &task).await;
    let mut content = result.clone();
    content["content"] = json!("Changed result");
    let mut kind = result.clone();
    kind["type"] = json!("error");
    kind["message"] = kind["content"].take();
    kind.as_object_mut().unwrap().remove("content");
    let mut client = result.clone();
    client["client_msg_id"] = json!(Uuid::new_v4());
    let mut mentions = result.clone();
    mentions["mention_ids"] = json!([fixture.user]);
    for changed in [content, kind, client, mentions] {
        let ack = terminal_ack(&mut bridge.data, &changed).await;
        assert_terminal_rejection(&ack, "TERMINAL_CONFLICT", false);
        assert_eq!(partial_and_clock(&db, &task).await, committed);
    }
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
}

#[sqlx::test]
async fn wrong_execution_tuple_or_authenticated_bot_cannot_commit_another_result(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(
        &task,
        execution,
        Uuid::new_v4(),
        "Only this owner can finish",
    );
    let before = partial_and_clock(&db, &task).await;
    for field in ["task_id", "execution_id", "channel_id"] {
        let mut forged = result.clone();
        forged["execution"][field] = json!(Uuid::new_v4());
        let ack = terminal_ack(&mut bridge.data, &forged).await;
        assert_terminal_rejection(&ack, "TERMINAL_FORBIDDEN", false);
    }
    let mut missing = result.clone();
    missing.as_object_mut().unwrap().remove("execution");
    let ack = terminal_ack(&mut bridge.data, &missing).await;
    assert_terminal_rejection(&ack, "INVALID_FRAME", false);
    let peer = fixture.seed_bot(&db).await;
    let mut peer_data = fixture.socket(&peer, "data").await;
    let ack = terminal_ack(&mut peer_data, &result).await;
    assert_terminal_rejection(&ack, "TERMINAL_FORBIDDEN", false);
    assert_eq!(partial_and_clock(&db, &task).await, before);
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
}

#[sqlx::test]
async fn terminal_results_require_execution_but_protocol_errors_are_not_results(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(&task, execution, Uuid::new_v4(), "Granted completion");
    let before = partial_and_clock(&db, &task).await;

    // An unscoped connector diagnostic has no result/receipt identity. The Pong
    // confirms it was handled without accidentally answering with a terminal ACK.
    send(
        &mut bridge.data,
        json!({"type":"error","v":1,"client_msg_id":Uuid::new_v4(),
            "message":"connector protocol diagnostic"}),
    )
    .await;
    let barrier = Uuid::new_v4().as_bytes().to_vec();
    bridge
        .data
        .send(Message::Ping(barrier.clone()))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match bridge
                .data
                .next()
                .await
                .expect("data remains open")
                .unwrap()
            {
                Message::Text(text) => panic!("unexpected diagnostic response: {text}"),
                Message::Ping(bytes) => bridge.data.send(Message::Pong(bytes)).await.unwrap(),
                Message::Pong(bytes) if bytes == barrier => break,
                Message::Close(reason) => panic!("data closed: {reason:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("data ping must confirm the preceding diagnostic completed");

    for kind in ["done", "error"] {
        for execution_value in [None, Some(Value::Null)] {
            let mut unscoped = result.clone();
            unscoped["type"] = json!(kind);
            if kind == "error" {
                unscoped["message"] = unscoped["content"].take();
                unscoped.as_object_mut().unwrap().remove("content");
            }
            match execution_value {
                Some(value) => unscoped["execution"] = value,
                None => {
                    unscoped.as_object_mut().unwrap().remove("execution");
                }
            }
            let ack = terminal_ack(&mut bridge.data, &unscoped).await;
            assert_terminal_rejection(&ack, "INVALID_FRAME", false);
            assert_eq!(partial_and_clock(&db, &task).await, before);
            assert!(ledger(&db, &task).await["terminal_client_msg_id"].is_null());
        }
    }
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
}

#[sqlx::test]
async fn a_reclaimed_placeholder_cannot_be_recreated_by_terminal_delivery(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(
        &task,
        execution,
        Uuid::new_v4(),
        "Too late to restore the turn",
    );
    let clock = partial_and_clock(&db, &task).await.1;
    sqlx::query("DELETE FROM messages WHERE msg_id=$1")
        .bind(task["placeholder_msg_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let ack = terminal_ack(&mut bridge.data, &result).await;
    assert_terminal_rejection(&ack, "TERMINAL_GONE", false);
    let mut unknown = result.clone();
    unknown["msg_id"] = json!(Uuid::new_v4());
    let ack = terminal_ack(&mut bridge.data, &unknown).await;
    assert_terminal_rejection(&ack, "TERMINAL_GONE", false);
    let after: (i64, bool) = sqlx::query_as("SELECT next_seq,EXISTS(SELECT 1 FROM messages WHERE msg_id=$2) FROM channels WHERE channel_id=$1")
        .bind(fixture.channel.to_string()).bind(task["placeholder_msg_id"].as_str().unwrap())
        .fetch_one(&db).await.unwrap();
    assert_eq!(after, (clock, false));
    assert_eq!(
        ledger(&db, &task).await["execution_id"],
        execution.to_string()
    );
}

#[sqlx::test]
async fn first_terminal_result_rechecks_role_but_replay_does_not_touch_a_new_busy_session(
    db: PgPool,
) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(&task, execution, Uuid::new_v4(), "Authorized completion");
    let before = partial_and_clock(&db, &task).await;
    sqlx::query(
        "UPDATE channel_memberships SET role='readonly' WHERE channel_id=$1 AND member_id=$2",
    )
    .bind(fixture.channel.to_string())
    .bind(fixture.bot.id.to_string())
    .execute(&db)
    .await
    .unwrap();
    let ack = terminal_ack(&mut bridge.data, &result).await;
    assert_terminal_rejection(&ack, "TERMINAL_FORBIDDEN", false);
    assert_eq!(partial_and_clock(&db, &task).await, before);

    sqlx::query(
        "UPDATE channel_memberships SET role='member' WHERE channel_id=$1 AND member_id=$2",
    )
    .bind(fixture.channel.to_string())
    .bind(fixture.bot.id.to_string())
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);

    let session = task["session_id"]
        .as_str()
        .expect("HTTP dispatch binds a primary session");
    // A newer task could now own this session. An old receipt must be ACK-only.
    sessions::touch_session(&db, session.parse().unwrap())
        .await
        .unwrap();
    sqlx::query("DELETE FROM channel_memberships WHERE channel_id=$1 AND member_id=$2")
        .bind(fixture.channel.to_string())
        .bind(fixture.bot.id.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
    let status: RuntimeSessionStatus =
        sqlx::query_scalar("SELECT status FROM agent_sessions WHERE session_id=$1")
            .bind(session)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        status,
        RuntimeSessionStatus::Busy,
        "receipt replay must not idle a newer turn"
    );
}

#[sqlx::test]
async fn terminal_receipt_commit_failure_returns_retryable_ack_and_rolls_back_the_message(
    db: PgPool,
) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let result = terminal(
        &task,
        execution,
        Uuid::new_v4(),
        "Commit result and receipt together",
    );
    let before = partial_and_clock(&db, &task).await;
    sqlx::raw_sql("CREATE FUNCTION reject_terminal_receipt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected terminal receipt commit failure'; END $$; CREATE CONSTRAINT TRIGGER reject_terminal_receipt AFTER UPDATE ON bot_runs DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (OLD.terminal_client_msg_id IS NULL AND NEW.terminal_client_msg_id IS NOT NULL) EXECUTE FUNCTION reject_terminal_receipt()")
        .execute(&db).await.unwrap();
    let ack = terminal_ack(&mut bridge.data, &result).await;
    assert_terminal_rejection(&ack, "INTERNAL_ERROR", true);
    assert_eq!(partial_and_clock(&db, &task).await, before);
    assert!(ledger(&db, &task).await["terminal_client_msg_id"].is_null());
    sqlx::raw_sql(
        "DROP TRIGGER reject_terminal_receipt ON bot_runs; DROP FUNCTION reject_terminal_receipt()",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
    let committed = partial_and_clock(&db, &task).await;
    assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
    assert_eq!(partial_and_clock(&db, &task).await, committed);
}

#[sqlx::test]
async fn error_results_require_capability_authorization_and_keep_their_kind_during_replay(
    db: PgPool,
) {
    let fixture = Fixture::start(&db).await;
    sqlx::query("UPDATE bots SET binding_config=jsonb_set(binding_config,'{acp_security,require_capability}','true') WHERE bot_id=$1")
        .bind(fixture.bot.id.to_string()).execute(&db).await.unwrap();
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let mut result = terminal(&task, execution, Uuid::new_v4(), "Agent failed safely");
    result["type"] = json!("error");
    result["message"] = result["content"].take();
    result.as_object_mut().unwrap().remove("content");
    let before = partial_and_clock(&db, &task).await;
    let ack = terminal_ack(&mut bridge.data, &result).await;
    assert_terminal_rejection(&ack, "TERMINAL_FORBIDDEN", false);
    assert_eq!(partial_and_clock(&db, &task).await, before);

    // The retired alias is rejected independently of execution/capability fields.
    let mut reply = result.clone();
    reply["type"] = json!("reply");
    reply["text"] = reply["message"].take();
    reply.as_object_mut().unwrap().remove("message");
    send(&mut bridge.data, reply.clone()).await;
    let rejected = next_type(&mut bridge.data, "send_ack").await;
    assert_eq!(rejected["client_msg_id"], reply["client_msg_id"]);
    assert_eq!(rejected["ok"], false);
    assert_eq!(rejected["code"], "INVALID_FRAME");
    reply.as_object_mut().unwrap().remove("execution");
    send(&mut bridge.data, reply.clone()).await;
    let rejected = next_type(&mut bridge.data, "send_ack").await;
    assert_eq!(rejected["ok"], false);
    assert_eq!(rejected["code"], "INVALID_FRAME");
    reply.as_object_mut().unwrap().remove("client_msg_id");
    send(&mut bridge.data, reply).await;
    let rejected = next_type(&mut bridge.data, "error").await;
    assert_eq!(rejected["code"], "INVALID_FRAME");
    assert_eq!(partial_and_clock(&db, &task).await, before);

    // Disabling the opt-in capability requirement takes effect on a newly
    // authenticated connection; the original granted execution stays the owner.
    sqlx::query("UPDATE bots SET binding_config=jsonb_set(binding_config,'{acp_security,require_capability}','false') WHERE bot_id=$1")
        .bind(fixture.bot.id.to_string()).execute(&db).await.unwrap();
    drop(bridge);
    let mut reconnected = fixture.bridge(true).await;
    assert_eq!(
        terminal_ack(&mut reconnected.data, &result).await["ok"],
        true
    );
    assert_eq!(
        terminal_ack(&mut reconnected.data, &result).await["ok"],
        true
    );
    let mut kind = result.clone();
    kind["type"] = json!("done");
    kind["content"] = kind["message"].take();
    kind.as_object_mut().unwrap().remove("message");
    let ack = terminal_ack(&mut reconnected.data, &kind).await;
    assert_terminal_rejection(&ack, "TERMINAL_CONFLICT", false);
}

#[sqlx::test]
async fn committed_parent_and_pending_child_recover_together_after_a_real_gateway_crash(
    db: PgPool,
) {
    let mut fixture = Fixture::start(&db).await;
    let child = fixture.seed_bot(&db).await;
    let child_session = server::domain::sessions::ensure_primary_session_workspace(
        &db,
        child.id,
        &child.id.to_string(),
        &fixture.channel.to_string(),
        Some("/original-child"),
        &[],
    )
    .await
    .unwrap();
    let mut parent_bridge = fixture.bridge(true).await;
    let mut child_control = fixture.socket(&child, "control").await;
    let child_data = fixture.socket(&child, "data").await;
    ready(&mut child_control, true).await;
    let parent = fixture.dispatch(&mut parent_bridge.control).await;
    let execution = Uuid::new_v4();
    accept(
        &mut parent_bridge.control,
        acceptance(&parent, execution),
        "granted",
    )
    .await;
    let mut result = terminal(
        &parent,
        execution,
        Uuid::new_v4(),
        "Committed parent handoff",
    );
    result["mention_ids"] = json!([child.id]);
    let mut blocker = db.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(104731,84)")
        .execute(&mut *blocker)
        .await
        .unwrap();
    sqlx::query(&format!("CREATE FUNCTION pause_child_preparation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.bot_id='{}' AND OLD.task_frame IS NULL AND NEW.task_frame IS NOT NULL THEN PERFORM pg_advisory_xact_lock(104731,84); END IF; RETURN NEW; END $$",child.id))
        .execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER pause_child_preparation BEFORE UPDATE ON bot_runs FOR EACH ROW EXECUTE FUNCTION pause_child_preparation()")
        .execute(&db).await.unwrap();
    send(&mut parent_bridge.data, result.clone()).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let blocked:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE locktype='advisory' AND classid=104731 AND objid=84 AND NOT granted AND database=(SELECT oid FROM pg_database WHERE datname=current_database()))")
                .fetch_one(&db).await.unwrap();
            if blocked { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("parent commit must reach the child's first preparation");
    let receipt = ledger(&db, &parent).await;
    assert!(!receipt["terminal_committed_at"].is_null());
    let before: Value =
        sqlx::query_scalar("SELECT to_jsonb(r) FROM bot_runs r WHERE trigger_msg_id=$1")
            .bind(parent["placeholder_msg_id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(before["status"], "pending");
    assert!(before["task_frame"].is_null());
    assert_eq!(before["dispatch_input"]["actor"]["type"], "bot");
    drop(fixture.gateway.take());
    drop(parent_bridge);
    drop(child_control);
    drop(child_data);
    // A killed PG client can remain blocked until the advisory lock is granted.
    // Release it before waiting for the trigger's relation lock to disappear.
    blocker.rollback().await.unwrap();
    tokio::time::timeout(
        Duration::from_secs(10),
        sqlx::query("DROP TRIGGER pause_child_preparation ON bot_runs").execute(&db),
    )
    .await
    .unwrap()
    .unwrap();
    let identity =
        json!({"task_id":before["task_id"],"placeholder_msg_id":before["placeholder_msg_id"]});
    age_unaccepted_intent(&db, &identity).await;
    let later = server::domain::sessions::create_channel_session(
        &db,
        child.id,
        &child.id.to_string(),
        &fixture.channel.to_string(),
        Some("/later-child"),
        &[],
    )
    .await
    .unwrap();
    server::domain::sessions::set_primary_session(
        &db,
        child.id,
        &fixture.channel.to_string(),
        later.session_id,
    )
    .await
    .unwrap();
    fixture.restart(&db).await;
    let mut recovered = fixture.recovering_bot_bridge(&child).await;
    let task = next_recovered_task(&mut recovered.control).await;
    assert_eq!(task["task_id"], before["task_id"]);
    assert_eq!(task["placeholder_msg_id"], before["placeholder_msg_id"]);
    assert_eq!(task["trigger_message"]["text"], "Committed parent handoff");
    assert_eq!(task["session_id"], child_session.session_id.to_string());
    assert_eq!(
        task["provider_session_key"],
        child_session.provider_session_key
    );
    assert_eq!(task["depth"], 1);
    assert_eq!(
        task["context_bundle"],
        before["dispatch_input"]["params"]["context_bundle"]
    );
    accept(
        &mut recovered.control,
        acceptance(&task, Uuid::new_v4()),
        "granted",
    )
    .await;
    let mut parent_reconnected = fixture.recovering_bridge().await;
    assert_eq!(
        terminal_ack(&mut parent_reconnected.data, &result).await["ok"],
        true
    );
    accept(
        &mut parent_reconnected.control,
        acceptance(&parent, execution),
        "rejected",
    )
    .await;
    assert_no_task_for(&mut recovered.control, Duration::from_secs(7)).await;
    let children: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1")
        .bind(parent["placeholder_msg_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(children, 1);
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM acp_event_logs WHERE channel_id=$1 AND name='dispatch'",
    )
    .bind(fixture.channel.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

/// Independent wire fixture: lexical object keys are part of the documented
/// capability signature, including the original Error kind and execution IDs.
fn canonical_frame(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let sorted = fields.iter().collect::<std::collections::BTreeMap<_, _>>();
            format!(
                "{{{}}}",
                sorted
                    .into_iter()
                    .map(|(key, value)| format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap(),
                        canonical_frame(value)
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(canonical_frame)
                .collect::<Vec<_>>()
                .join(",")
        ),
        _ => value.to_string(),
    }
}

#[sqlx::test]
async fn mcp_and_bridge_sends_share_one_idempotent_command_and_child(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let child = fixture.seed_bot(&db).await;
    let mut author = fixture.bridge(true).await;
    let mut control = fixture.socket(&child, "control").await;
    let _data = fixture.socket(&child, "data").await;
    ready(&mut control, true).await;
    let created = fixture
        .mcp_post(
            json!({"channel_id":fixture.channel,"text":"One command across transports",
        "mention_ids":[child.id],"idempotency_key":"bridge.send:shared-mcp-send"}),
        )
        .await;
    let task = next_type(&mut control, "task").await;
    assert_eq!(task["trigger_msg_id"], created["msg_id"]);
    send(&mut author.data, json!({"type":"send","v":1,"client_msg_id":"shared-mcp-send",
        "channel_id":fixture.channel,"content":"One command across transports","mention_ids":[child.id]})).await;
    let replay = next_type(&mut author.data, "send_ack").await;
    assert_eq!(replay["ok"], true, "{replay}");
    assert_eq!(replay["message_id"], created["msg_id"]);
    accept(&mut control, acceptance(&task, Uuid::new_v4()), "granted").await;
    let parents: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE channel_id=$1 AND sender_id=$2 AND is_partial=FALSE",
    )
    .bind(fixture.channel.to_string())
    .bind(fixture.bot.id.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(parents, 1);
    let children: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1")
        .bind(created["msg_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(children, 1);
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM acp_event_logs WHERE channel_id=$1 AND name='dispatch'",
    )
    .bind(fixture.channel.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

async fn proactive_child_crash(db: PgPool, resource_post: bool) {
    let mut fixture = Fixture::start(&db).await;
    let child = fixture.seed_bot(&db).await;
    let mut author = fixture.bridge(true).await;
    let mut control = fixture.socket(&child, "control").await;
    let data = fixture.socket(&child, "data").await;
    ready(&mut control, true).await;
    let mut blocker = db.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(104733,86)")
        .execute(&mut *blocker)
        .await
        .unwrap();
    sqlx::query(&format!("CREATE FUNCTION pause_proactive_preparation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.bot_id='{}' AND OLD.task_frame IS NULL AND NEW.task_frame IS NOT NULL THEN PERFORM pg_advisory_xact_lock(104733,86); END IF; RETURN NEW; END $$", child.id))
        .execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER pause_proactive_preparation BEFORE UPDATE ON bot_runs FOR EACH ROW EXECUTE FUNCTION pause_proactive_preparation()")
        .execute(&db).await.unwrap();
    let arguments = json!({"channel_id":fixture.channel,"text":"Durable proactive handoff","mention_ids":[child.id],"idempotency_key":"proactive-resource-key"});
    let frame = json!({"type":"send","v":1,"client_msg_id":"proactive-send-key","channel_id":fixture.channel,"content":"Durable proactive handoff","mention_ids":[child.id]});
    if resource_post {
        fixture.mcp_post(arguments.clone()).await;
    } else {
        send(&mut author.data, frame.clone()).await;
    }
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE locktype='advisory' AND classid=104733 AND objid=86 AND NOT granted AND database=(SELECT oid FROM pg_database WHERE datname=current_database()))")
                .fetch_one(&db).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("the real producer must commit its child before preparation");
    let before: Value =
        sqlx::query_scalar("SELECT to_jsonb(r) FROM bot_runs r WHERE channel_id=$1 AND bot_id=$2")
            .bind(fixture.channel.to_string())
            .bind(child.id.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(before["dispatch_input"]["actor"]["type"], "bot_message");
    assert!(before["dispatch_input"]["actor"]
        .get("parent_execution_id")
        .is_none());
    let source = before["trigger_msg_id"].as_str().unwrap().to_string();
    let proof: (Option<String>, i64) = sqlx::query_as("SELECT task_id,(SELECT COUNT(*) FROM bot_runs WHERE placeholder_msg_id=m.msg_id) FROM messages m WHERE msg_id=$1")
        .bind(&source).fetch_one(&db).await.unwrap();
    assert_eq!(proof, (None, 0));
    drop(fixture.gateway.take());
    drop(author);
    drop(control);
    drop(data);
    blocker.rollback().await.unwrap();
    tokio::time::timeout(
        Duration::from_secs(10),
        sqlx::query("DROP TRIGGER pause_proactive_preparation ON bot_runs").execute(&db),
    )
    .await
    .unwrap()
    .unwrap();
    sqlx::query("DROP FUNCTION pause_proactive_preparation()")
        .execute(&db)
        .await
        .unwrap();
    age_unaccepted_intent(
        &db,
        &json!({"task_id":before["task_id"],"placeholder_msg_id":before["placeholder_msg_id"]}),
    )
    .await;
    fixture.restart(&db).await;
    let mut recovered = fixture.recovering_bot_bridge(&child).await;
    let task = next_recovered_task(&mut recovered.control).await;
    assert_eq!(task["task_id"], before["task_id"]);
    assert_eq!(task["placeholder_msg_id"], before["placeholder_msg_id"]);
    assert_eq!(task["trigger_message"]["text"], "Durable proactive handoff");
    accept(
        &mut recovered.control,
        acceptance(&task, Uuid::new_v4()),
        "granted",
    )
    .await;
    if resource_post {
        let replay = fixture.mcp_post(arguments).await;
        assert_eq!(replay["idempotent_replay"], true);
        assert_eq!(replay["msg_id"], source);
    } else {
        let mut reconnected = fixture.recovering_bridge().await;
        send(&mut reconnected.data, frame).await;
        let replay = next_type(&mut reconnected.data, "send_ack").await;
        assert_eq!(replay["ok"], true, "{replay}");
        assert_eq!(replay["message_id"], source);
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1")
        .bind(&source)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        count, 1,
        "replaying the producer cannot admit another child"
    );
}

#[sqlx::test]
async fn a_proactive_send_child_recovers_after_real_process_loss(db: PgPool) {
    proactive_child_crash(db, false).await;
}

#[sqlx::test]
async fn a_resource_post_child_recovers_after_real_process_loss(db: PgPool) {
    proactive_child_crash(db, true).await;
}

#[sqlx::test]
async fn a_valid_signed_error_with_mentions_commits_without_admitting_child_work(db: PgPool) {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use ed25519_dalek::{Keypair, PublicKey, SecretKey, Signer};
    let fixture = Fixture::start(&db).await;
    sqlx::query("UPDATE bots SET binding_config=jsonb_set(binding_config,'{acp_security,require_capability}','true') WHERE bot_id=$1")
        .bind(fixture.bot.id.to_string()).execute(&db).await.unwrap();
    let child = fixture.seed_bot(&db).await;
    let mut child_control = fixture.socket(&child, "control").await;
    let _child_data = fixture.socket(&child, "data").await;
    ready(&mut child_control, true).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let secret = SecretKey::from_bytes(&[42; 32]).unwrap();
    let public = PublicKey::from(&secret);
    let key = Keypair { secret, public };
    let delegation = Uuid::new_v4();
    sqlx::query("INSERT INTO acp_capability_delegations(delegation_id,bot_id,scope_type,allowed_actions,allowed_resources,public_key,granted_by,expires_at) VALUES($1,$2,'global',$3,ARRAY['*']::text[],$4,$5,NOW()+INTERVAL '1 hour')")
        .bind(delegation.to_string()).bind(fixture.bot.id.to_string()).bind(vec!["stream"])
        .bind(STANDARD.encode(key.public.to_bytes())).bind(fixture.user.to_string()).execute(&db).await.unwrap();
    let mut result = terminal(
        &task,
        execution,
        Uuid::new_v4(),
        "A signed Error is a result, not a new instruction",
    );
    result["type"] = json!("error");
    result["message"] = result["content"].take();
    result.as_object_mut().unwrap().remove("content");
    result["mention_ids"] = json!([child.id]);
    let timestamp = chrono::Utc::now().timestamp();
    let nonce = Uuid::new_v4().to_string();
    let request = Uuid::new_v4().to_string();
    let signable=format!("anx-cap|v1|type=error|kid={delegation}|ts={timestamp}|nonce={nonce}|request={request}|payload={}",canonical_frame(&result));
    result["acp_capability"] = json!({"delegation_id":delegation,"ts":timestamp,"nonce":nonce,
        "request_id":request,"signature":STANDARD.encode(key.sign(signable.as_bytes()).to_bytes())});
    let signed_ack = terminal_ack(&mut bridge.data, &result).await;
    assert_eq!(signed_ack["ok"], true, "{signed_ack}");
    let receipt = ledger(&db, &task).await;
    assert_eq!(receipt["last_event_type"], "error");
    assert!(!receipt["terminal_committed_at"].is_null());
    let uses: i32 = sqlx::query_scalar(
        "SELECT use_count FROM acp_capability_delegations WHERE delegation_id=$1",
    )
    .bind(delegation.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        uses, 1,
        "the gateway verified the real capability rather than taking the opt-out path"
    );
    let children: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1")
        .bind(task["placeholder_msg_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(children, 0);
    assert_no_task_before_pong(&mut child_control).await;
}

impl Fixture {
    /// Keep the real human source, but seed the scheduler reservation so tests
    /// do not need to wait for debounce or run an ACP process.
    async fn dispatched_claim_evaluation(&self, db: &PgPool) -> Uuid {
        let source = self
            .post(
                &format!("/channels/{}/messages", self.channel),
                json!({"content":"Please perform this approved claim"}),
            )
            .await;
        let seq = source["channel_seq"].as_i64().unwrap();
        sqlx::query("INSERT INTO channel_bot_monitoring(channel_id,bot_id,mode,next_eligible_at) VALUES($1,$2,'text',NOW()+INTERVAL '1 day') ON CONFLICT(channel_id,bot_id) DO UPDATE SET mode='text',next_eligible_at=EXCLUDED.next_eligible_at")
            .bind(self.channel.to_string()).bind(self.bot.id.to_string()).execute(db).await.unwrap();
        let evaluation = Uuid::new_v4();
        sqlx::query("INSERT INTO task_claim_evaluations(evaluation_id,channel_id,bot_id,source_seq_from,source_seq_to,status,dispatched_at) VALUES($1,$2,$3,$4,$4,'dispatched',NOW())")
            .bind(evaluation.to_string()).bind(self.channel.to_string()).bind(self.bot.id.to_string()).bind(seq).execute(db).await.unwrap();
        evaluation
    }

    /// Derive requester, source and confirmation through the production writer.
    async fn pending_claim(&self, db: &PgPool) -> Value {
        let evaluation = self.dispatched_claim_evaluation(db).await;
        server::domain::sessions::ensure_primary_session_workspace(
            db,
            self.bot.id,
            &self.bot.id.to_string(),
            &self.channel.to_string(),
            Some("/approved-workspace"),
            &[],
        )
        .await
        .unwrap();
        server::resource::task_claims::handle_evaluate(db,&server::resource::Principal::bot(self.bot.id),
            &json!({"channel_id":self.channel,"evaluation_id":evaluation,"decision":"claim","confidence":1.0})).await.unwrap()
    }
    async fn claim_status(&self, db: &PgPool, claim: &Value) -> Value {
        sqlx::query_scalar("SELECT to_jsonb(r) FROM task_claim_requests r WHERE claim_id=$1")
            .bind(claim["claim_id"].as_str().unwrap())
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn evaluation_state(&self, db: &PgPool, evaluation: Uuid) -> Value {
        sqlx::query_scalar(
            "SELECT to_jsonb(e) FROM task_claim_evaluations e WHERE evaluation_id=$1",
        )
        .bind(evaluation.to_string())
        .fetch_one(db)
        .await
        .unwrap()
    }

    async fn evaluation_publication_counts(
        &self,
        db: &PgPool,
        evaluation: Uuid,
    ) -> (i64, i64, i64, i64) {
        sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM task_claim_requests WHERE evaluation_id=$1),
                    (SELECT COUNT(*) FROM messages WHERE channel_id=$2 AND msg_type='task_claim_confirmation'),
                    (SELECT COUNT(*) FROM message_mentions mm JOIN messages m ON m.msg_id=mm.msg_id
                     WHERE m.channel_id=$2 AND m.msg_type='task_claim_confirmation'),
                    next_seq FROM channels WHERE channel_id=$2",
        )
        .bind(evaluation.to_string())
        .bind(self.channel.to_string())
        .fetch_one(db)
        .await
        .unwrap()
    }
}

async fn evaluation_ack(data: &mut Socket, frame: &Value) -> Value {
    send(data, frame.clone()).await;
    let ack = next_type(data, "task_claim_ack").await;
    assert_eq!(ack["v"], 1);
    assert_eq!(ack["evaluation_id"], frame["evaluation_id"]);
    ack
}

#[sqlx::test]
async fn claim_evaluation_ws_rejects_foreign_bots_and_preserves_the_owners_committed_decision(
    db: PgPool,
) {
    let fixture = Fixture::start(&db).await;
    let evaluation = fixture.dispatched_claim_evaluation(&db).await;
    let peer = fixture.seed_bot(&db).await;
    let mut foreign_data = fixture.socket(&peer, "data").await;
    let mut owner_data = fixture.socket(&fixture.bot, "data").await;
    let decision = json!({"type":"claim_evaluation_result","v":1,"evaluation_id":evaluation,
        "content":json!({"decision":"claim","confidence":1.0}).to_string()});
    let failure = json!({"type":"claim_evaluation_result","v":1,"evaluation_id":evaluation,
        "error":"late ACP runtime failure"});
    let dispatched = fixture.evaluation_state(&db, evaluation).await;
    let before = fixture.evaluation_publication_counts(&db, evaluation).await;
    assert_eq!(dispatched["status"], "dispatched");
    assert_eq!((before.0, before.1, before.2), (0, 0, 0));
    for forged in [&decision, &failure] {
        let ack = evaluation_ack(&mut foreign_data, forged).await;
        assert_eq!(ack["ok"], false, "{ack}");
        assert!(ack["error"].is_string(), "{ack}");
        assert_eq!(fixture.evaluation_state(&db, evaluation).await, dispatched);
        assert_eq!(
            fixture.evaluation_publication_counts(&db, evaluation).await,
            before,
            "the WS error boundary cannot fail another bot's evaluation"
        );
    }

    let ack = evaluation_ack(&mut owner_data, &decision).await;
    assert_eq!(ack["ok"], true, "{ack}");
    assert_eq!(ack["data"]["status"], "pending");
    let committed = fixture.evaluation_state(&db, evaluation).await;
    assert_eq!(committed["status"], "completed");
    let claim = fixture.claim_status(&db, &ack["data"]).await;
    assert_eq!(claim["bot_id"], fixture.bot.id.to_string());
    let counts = fixture.evaluation_publication_counts(&db, evaluation).await;
    assert_eq!(counts, (1, 1, 1, before.3 + 1));

    let late = evaluation_ack(&mut owner_data, &failure).await;
    assert_eq!(late["ok"], true, "{late}");
    assert_eq!(late["data"]["duplicate"], true);
    assert_eq!(fixture.evaluation_state(&db, evaluation).await, committed);
    assert_eq!(fixture.claim_status(&db, &ack["data"]).await, claim);
    assert_eq!(
        fixture.evaluation_publication_counts(&db, evaluation).await,
        counts,
        "a late runtime error cannot downgrade the decision or publish another confirmation"
    );
}

#[sqlx::test]
async fn claim_evaluation_ws_commit_failure_nacks_without_consuming_the_evaluation(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let evaluation = fixture.dispatched_claim_evaluation(&db).await;
    let mut data = fixture.socket(&fixture.bot, "data").await;
    let decision = json!({"type":"claim_evaluation_result","v":1,"evaluation_id":evaluation,
        "content":json!({"decision":"claim","confidence":1.0}).to_string()});
    let dispatched = fixture.evaluation_state(&db, evaluation).await;
    let before = fixture.evaluation_publication_counts(&db, evaluation).await;
    sqlx::raw_sql("CREATE FUNCTION reject_claim_confirmation_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected claim confirmation commit failure'; END $$; CREATE CONSTRAINT TRIGGER reject_claim_confirmation_commit AFTER INSERT ON messages DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.msg_type='task_claim_confirmation') EXECUTE FUNCTION reject_claim_confirmation_commit()")
        .execute(&db).await.unwrap();
    let ack = evaluation_ack(&mut data, &decision).await;
    assert_eq!(ack["ok"], false, "{ack}");
    assert!(ack["error"].is_string(), "{ack}");
    assert_eq!(
        fixture.evaluation_state(&db, evaluation).await,
        dispatched,
        "the WS NACK must not convert a rolled-back write into a failed evaluation"
    );
    assert_eq!(
        fixture.evaluation_publication_counts(&db, evaluation).await,
        before,
        "claim, confirmation, mentions and channel sequence must all roll back"
    );
    sqlx::raw_sql("DROP TRIGGER reject_claim_confirmation_commit ON messages; DROP FUNCTION reject_claim_confirmation_commit()")
        .execute(&db).await.unwrap();
    let retried = evaluation_ack(&mut data, &decision).await;
    assert_eq!(retried["ok"], true, "{retried}");
    assert_eq!(retried["data"]["status"], "pending");
    assert_eq!(
        fixture.evaluation_state(&db, evaluation).await["status"],
        "completed"
    );
    let counts = fixture.evaluation_publication_counts(&db, evaluation).await;
    assert_eq!(counts, (1, 1, 1, before.3 + 1));
    let repeated = evaluation_ack(&mut data, &decision).await;
    assert_eq!(repeated["ok"], true, "{repeated}");
    assert_eq!(repeated["data"]["duplicate"], true);
    assert_eq!(
        fixture.evaluation_publication_counts(&db, evaluation).await,
        counts
    );
}

#[sqlx::test]
async fn an_approved_claim_recovers_after_process_loss_with_its_original_private_trigger_and_session(
    db: PgPool,
) {
    let mut fixture = Fixture::start(&db).await;
    let pending = fixture.pending_claim(&db).await;
    let bridge = fixture.bridge(true).await;
    let key: i64 = 6_742_029;
    let mut blocker = db.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(key)
        .execute(&mut *blocker)
        .await
        .unwrap();
    sqlx::query(&format!("CREATE FUNCTION pause_claim_preparation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF OLD.task_frame IS NULL AND NEW.task_frame IS NOT NULL THEN PERFORM pg_advisory_xact_lock({key}::bigint); END IF; RETURN NEW; END $$"))
        .execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER pause_claim_preparation BEFORE UPDATE ON bot_runs FOR EACH ROW EXECUTE FUNCTION pause_claim_preparation()")
        .execute(&db).await.unwrap();
    let approval = {
        let client = fixture.client.clone();
        let token = fixture.token.clone();
        let endpoint = format!(
            "{}/api/v1/channels/{}/task-claims/{}/resolve",
            fixture.base,
            fixture.channel,
            pending["claim_id"].as_str().unwrap()
        );
        tokio::spawn(async move {
            client
                .post(endpoint)
                .bearer_auth(token)
                .json(&json!({"decision":"accept"}))
                .send()
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(10),async {
        loop {
            let waiting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE locktype='advisory' AND database=(SELECT oid FROM pg_database WHERE datname=current_database()) AND NOT granted AND objid=$1::bigint::oid)")
                .bind(key).fetch_one(&db).await.unwrap();
            if waiting {break;} tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("claim preparation must wait after approval commit");
    let committed = fixture.claim_status(&db, &pending).await;
    assert_eq!(committed["status"], "executing");
    let before: Value =
        sqlx::query_scalar("SELECT to_jsonb(r) FROM bot_runs r WHERE placeholder_msg_id=$1")
            .bind(committed["execution_msg_id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(before["status"], "pending");
    assert!(before["task_frame"].is_null());
    let params = &before["dispatch_input"]["params"];
    let original_session = params["session_id"].clone();
    let original_key = params["provider_session_key"].clone();
    let original_text = before["dispatch_input"]["trigger_message"]["text"].clone();
    let private: (bool, Option<i64>, String) =
        sqlx::query_as("SELECT is_secret,channel_seq,msg_type FROM messages WHERE msg_id=$1")
            .bind(before["trigger_msg_id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(private, (true, None, "task_claim".into()));
    drop(fixture.gateway.take());
    drop(bridge);
    let _ = approval.await;
    // A killed backend may still wait on its advisory lock; release before DDL.
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(key)
        .execute(&mut *blocker)
        .await
        .unwrap();
    drop(blocker);
    sqlx::raw_sql(
        "DROP TRIGGER pause_claim_preparation ON bot_runs; DROP FUNCTION pause_claim_preparation()",
    )
    .execute(&db)
    .await
    .unwrap();
    let identity =
        json!({"task_id":before["task_id"],"placeholder_msg_id":before["placeholder_msg_id"]});
    age_unaccepted_intent(&db, &identity).await;
    let later = server::domain::sessions::create_channel_session(
        &db,
        fixture.bot.id,
        &fixture.bot.id.to_string(),
        &fixture.channel.to_string(),
        Some("/later-primary"),
        &[],
    )
    .await
    .unwrap();
    server::domain::sessions::set_primary_session(
        &db,
        fixture.bot.id,
        &fixture.channel.to_string(),
        later.session_id,
    )
    .await
    .unwrap();
    fixture.restart(&db).await;
    let mut recovered = fixture.recovering_bridge().await;
    let task = next_recovered_task(&mut recovered.control).await;
    assert_eq!(task["task_id"], before["task_id"]);
    assert_eq!(task["placeholder_msg_id"], before["placeholder_msg_id"]);
    assert_eq!(task["session_id"], original_session);
    assert_eq!(task["provider_session_key"], original_key);
    assert_eq!(task["trigger_message"]["text"], original_text);
    assert_eq!(task["cwd"], "/approved-workspace");
    assert_eq!(
        task["trigger_seq"], 0,
        "the private approval trigger never pretends to be a published human sequence"
    );
    let execution = Uuid::new_v4();
    accept(
        &mut recovered.control,
        acceptance(&task, execution),
        "granted",
    )
    .await;
    let result = terminal(&task, execution, Uuid::new_v4(), "Recovered approved work");
    assert_eq!(terminal_ack(&mut recovered.data, &result).await["ok"], true);
    assert_eq!(
        fixture.claim_status(&db, &pending).await["status"],
        "completed"
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1")
        .bind(task["trigger_msg_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 1);
    drop(fixture.gateway.take());
    drop(recovered);
    fixture.restart(&db).await;
    let mut replay = fixture.recovering_bridge().await;
    assert_eq!(terminal_ack(&mut replay.data, &result).await["ok"], true);
    assert_no_task_for(&mut replay.control, Duration::from_secs(7)).await;
    assert_eq!(
        fixture.claim_status(&db, &pending).await["status"],
        "completed"
    );
}

#[sqlx::test]
async fn task_claim_http_errors_match_persisted_state_and_fast_results_are_not_overwritten(
    db: PgPool,
) {
    let fixture = Fixture::start(&db).await;
    let mut pending = fixture.pending_claim(&db).await;
    let endpoint = |claim: &Value| {
        format!(
            "{}/api/v1/channels/{}/task-claims/{}/resolve",
            fixture.base,
            fixture.channel,
            claim["claim_id"].as_str().unwrap()
        )
    };
    let response = fixture
        .client
        .post(endpoint(&pending))
        .bearer_auth(&fixture.token)
        .json(&json!({"decision":"accept"}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::CONFLICT,
        "offline approval remains retryable"
    );
    assert_eq!(
        fixture.claim_status(&db, &pending).await["status"],
        "pending"
    );
    let mut bridge = fixture.bridge(true).await;
    for kind in ["done", "error"] {
        if kind == "error" {
            pending = fixture.pending_claim(&db).await;
        }
        let approval = {
            let client = fixture.client.clone();
            let token = fixture.token.clone();
            let url = endpoint(&pending);
            tokio::spawn(async move {
                client
                    .post(url)
                    .bearer_auth(token)
                    .json(&json!({"decision":"accept"}))
                    .send()
                    .await
                    .unwrap()
            })
        };
        let task = next_type(&mut bridge.control, "task").await;
        let execution = Uuid::new_v4();
        accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
        let mut result = terminal(&task, execution, Uuid::new_v4(), "Immediate claim result");
        if kind == "error" {
            result["type"] = json!("error");
            result["message"] = json!("Immediate claim failure");
            result.as_object_mut().unwrap().remove("content");
        }
        assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
        let response = approval.await.unwrap();
        let status = response.status();
        let body: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status}: {body}");
        assert_eq!(body["execution_msg_id"], task["placeholder_msg_id"]);
        let expected = if kind == "done" {
            "completed"
        } else {
            "failed"
        };
        assert_eq!(
            fixture.claim_status(&db, &pending).await["status"],
            expected,
            "late approval work cannot overwrite a terminal result"
        );
        let list: Value = fixture
            .client
            .get(format!(
                "{}/api/v1/channels/{}/task-claims",
                fixture.base, fixture.channel
            ))
            .bearer_auth(&fixture.token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let row = list["claims"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["claim_id"] == pending["claim_id"])
            .unwrap();
        assert_eq!(row["status"], expected);
        assert_eq!(terminal_ack(&mut bridge.data, &result).await["ok"], true);
        assert_eq!(
            fixture.claim_status(&db, &pending).await["status"],
            expected
        );
    }
    let failed = fixture.pending_claim(&db).await;
    sqlx::raw_sql("CREATE FUNCTION reject_approved_claim() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected approval DB failure'; END $$; CREATE CONSTRAINT TRIGGER reject_approved_claim AFTER INSERT ON bot_runs DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION reject_approved_claim()")
        .execute(&db).await.unwrap();
    let response = fixture
        .client
        .post(endpoint(&failed))
        .bearer_auth(&fixture.token)
        .json(&json!({"decision":"accept"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = response.json().await.unwrap();
    assert!(
        !body.to_string().to_lowercase().contains("offline"),
        "a DB failure cannot be reported as a connector outage: {body}"
    );
    let state = fixture.claim_status(&db, &failed).await;
    assert_eq!(state["status"], "pending");
    assert!(state["execution_msg_id"].is_null());
    assert!(state["resolution_note"].is_null());
    assert_no_task_before_pong(&mut bridge.control).await;
}

/// A capability-enforced stream whose execution is granted, plus the delegation
/// key that signs its frames. `max_uses` of None means unlimited.
async fn signed_stream(
    db: &PgPool,
    max_uses: Option<i32>,
) -> (Fixture, Bridge, Value, Uuid, Uuid, ed25519_dalek::Keypair) {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use ed25519_dalek::{Keypair, PublicKey, SecretKey};
    let fixture = Fixture::start(db).await;
    sqlx::query("UPDATE bots SET binding_config=jsonb_set(binding_config,'{acp_security,require_capability}','true') WHERE bot_id=$1")
        .bind(fixture.bot.id.to_string()).execute(db).await.unwrap();
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let secret = SecretKey::from_bytes(&[42; 32]).unwrap();
    let public = PublicKey::from(&secret);
    let key = Keypair { secret, public };
    let delegation = Uuid::new_v4();
    sqlx::query("INSERT INTO acp_capability_delegations(delegation_id,bot_id,scope_type,allowed_actions,allowed_resources,public_key,granted_by,expires_at,max_uses) VALUES($1,$2,'global',$3,ARRAY['*']::text[],$4,$5,NOW()+INTERVAL '1 hour',$6)")
        .bind(delegation.to_string()).bind(fixture.bot.id.to_string()).bind(vec!["stream"])
        .bind(STANDARD.encode(key.public.to_bytes())).bind(fixture.user.to_string()).bind(max_uses)
        .execute(db).await.unwrap();
    (fixture, bridge, task, execution, delegation, key)
}

fn sign_frame(frame: &mut Value, delegation: Uuid, key: &ed25519_dalek::Keypair) {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use ed25519_dalek::Signer;
    let frame_type = frame["type"].as_str().unwrap().to_string();
    let timestamp = chrono::Utc::now().timestamp();
    let nonce = Uuid::new_v4().to_string();
    let request = Uuid::new_v4().to_string();
    let signable = format!("anx-cap|v1|type={frame_type}|kid={delegation}|ts={timestamp}|nonce={nonce}|request={request}|payload={}", canonical_frame(frame));
    frame["acp_capability"] = json!({"delegation_id":delegation,"ts":timestamp,"nonce":nonce,
        "request_id":request,"signature":STANDARD.encode(key.sign(signable.as_bytes()).to_bytes())});
}

fn stream_delta(task: &Value, seq: u64) -> Value {
    json!({"type":"delta","v":1,"msg_id":task["placeholder_msg_id"],"seq":seq,"delta":"x",
        "provider_session_key":task["provider_session_key"],"session_id":task["session_id"]})
}

/// Send frames, then a ping; return every error the gateway sent before the pong.
/// Delta are processed in order on the data loop, so the pong fences them.
async fn delta_errors(data: &mut Socket, frames: Vec<Value>) -> Vec<Value> {
    for frame in frames {
        send(data, frame).await;
    }
    send(data, json!({"type":"ping","v":1})).await;
    let mut errors = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match data.next().await.expect("bridge must remain open").unwrap() {
                Message::Text(text) => {
                    let frame: Value = serde_json::from_str(&text).unwrap();
                    match frame["type"].as_str() {
                        Some("pong") => return,
                        Some("error") => errors.push(frame),
                        _ => {}
                    }
                }
                Message::Ping(bytes) => data.send(Message::Pong(bytes)).await.unwrap(),
                Message::Close(reason) => panic!("bridge closed: {reason:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("pong");
    errors
}

async fn delegation_uses(db: &PgPool, delegation: Uuid) -> i32 {
    sqlx::query_scalar("SELECT use_count FROM acp_capability_delegations WHERE delegation_id=$1")
        .bind(delegation.to_string())
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test]
async fn unsigned_delta_ride_the_streams_verified_signature_within_max_uses(db: PgPool) {
    let (_fixture, mut bridge, task, _execution, delegation, key) =
        signed_stream(&db, Some(4)).await;
    let msg_id = task["placeholder_msg_id"].clone();

    let errors = delta_errors(&mut bridge.data, vec![stream_delta(&task, 1)]).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "DELTA_CAPABILITY_REQUIRED");
    assert_eq!(
        errors[0]["msg_id"], msg_id,
        "the rejection names the stream so the connector re-signs it"
    );

    let mut first = stream_delta(&task, 2);
    sign_frame(&mut first, delegation, &key);
    let frames = vec![
        first,
        stream_delta(&task, 3),
        stream_delta(&task, 4),
        stream_delta(&task, 5),
    ];
    let errors = delta_errors(&mut bridge.data, frames).await;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        delegation_uses(&db, delegation).await,
        4,
        "one signed Delta plus three prepaid unsigned Delta"
    );

    let errors = delta_errors(&mut bridge.data, vec![stream_delta(&task, 6)]).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "DELTA_CAPABILITY_REQUIRED");
    assert_eq!(errors[0]["msg_id"], msg_id);
    assert_eq!(
        delegation_uses(&db, delegation).await,
        4,
        "max_uses is exact"
    );
}

#[sqlx::test]
async fn revoking_the_delegation_stops_a_bound_stream_within_the_recheck_window(db: PgPool) {
    let (_fixture, mut bridge, task, _execution, delegation, key) = signed_stream(&db, None).await;
    let mut first = stream_delta(&task, 1);
    sign_frame(&mut first, delegation, &key);
    let errors = delta_errors(&mut bridge.data, vec![first, stream_delta(&task, 2)]).await;
    assert!(errors.is_empty(), "{errors:?}");

    sqlx::query("UPDATE acp_capability_delegations SET revoked=TRUE,status='revoked',revoked_at=NOW() WHERE delegation_id=$1")
        .bind(delegation.to_string()).execute(&db).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;

    let in_flight = vec![
        stream_delta(&task, 3),
        stream_delta(&task, 4),
        stream_delta(&task, 5),
    ];
    let errors = delta_errors(&mut bridge.data, in_flight).await;
    assert_eq!(
        errors.len(),
        1,
        "the lapse names the stream once, not once per in-flight Delta: {errors:?}"
    );
    assert_eq!(errors[0]["code"], "DELTA_CAPABILITY_REQUIRED");
    assert_eq!(errors[0]["msg_id"], task["placeholder_msg_id"]);
}

#[sqlx::test]
async fn an_unsigned_delta_cannot_change_the_signed_scope_fields(db: PgPool) {
    let (_fixture, mut bridge, task, _execution, delegation, key) = signed_stream(&db, None).await;
    let mut first = stream_delta(&task, 1);
    sign_frame(&mut first, delegation, &key);
    let errors = delta_errors(&mut bridge.data, vec![first, stream_delta(&task, 2)]).await;
    assert!(errors.is_empty(), "{errors:?}");

    let mut moved = stream_delta(&task, 3);
    moved["session_id"] = json!(Uuid::new_v4());
    let errors = delta_errors(&mut bridge.data, vec![moved]).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "DELTA_CAPABILITY_REQUIRED");
    assert_eq!(errors[0]["msg_id"], task["placeholder_msg_id"]);
}

#[sqlx::test]
async fn a_finished_stream_refunds_prepaid_delta_uses(db: PgPool) {
    let (_fixture, mut bridge, task, execution, delegation, key) = signed_stream(&db, None).await;
    let mut first = stream_delta(&task, 1);
    sign_frame(&mut first, delegation, &key);
    let errors = delta_errors(&mut bridge.data, vec![first, stream_delta(&task, 2)]).await;
    assert!(errors.is_empty(), "{errors:?}");

    let mut done = terminal(&task, execution, Uuid::new_v4(), "finished");
    sign_frame(&mut done, delegation, &key);
    let ack = terminal_ack(&mut bridge.data, &done).await;
    assert_eq!(ack["ok"], true, "{ack}");

    // Signed Delta + unsigned Delta + signed Done; the unspent prepaid batch is
    // refunded asynchronously after the stream ends.
    tokio::time::timeout(Duration::from_secs(5), async {
        while delegation_uses(&db, delegation).await != 3 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("use_count settles at frames actually sent"));
}

impl Fixture {
    /// `client_credentials` for this fixture's channel, optionally bound to a
    /// task execution.
    async fn mint(&self, execution: Option<Uuid>) -> (StatusCode, Value) {
        self.mint_scoped(
            execution,
            "cheers:read cheers:messages:write cheers:workspace:write",
        )
        .await
    }

    async fn mint_scoped(&self, execution: Option<Uuid>, scope: &str) -> (StatusCode, Value) {
        let metadata: Value = self
            .client
            .get(format!(
                "{}/.well-known/oauth-protected-resource/mcp",
                self.base
            ))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let mut form = json!({
            "grant_type":"client_credentials","client_id":self.bot.host,
            "client_secret":self.bot.credential,"resource":metadata["resource"],
            "scope":scope,"cheers_channel":self.channel,
        });
        if let Some(execution) = execution {
            form["cheers_execution"] = json!(execution);
        }
        let response = self
            .client
            .post(format!("{}/oauth/token", self.base))
            .json(&form)
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }

    async fn post_message_with(&self, token: &str, key: &str) -> Value {
        let response = self
            .client
            .post(format!("{}/mcp", self.base))
            .bearer_auth(token)
            .header("MCP-Protocol-Version", "2025-11-25")
            .header("Accept", "application/json, text/event-stream")
            .json(
                &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"post_message",
                "arguments":{"channel_id":self.channel,"text":"narrowed?","idempotency_key":key}}}),
            )
            .send()
            .await
            .unwrap();
        let status = response.status();
        let rpc: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status}: {rpc}");
        rpc["result"].clone()
    }

    async fn tools_list_status(&self, token: &str) -> StatusCode {
        self.client
            .post(format!("{}/mcp", self.base))
            .bearer_auth(token)
            .header("MCP-Protocol-Version", "2025-11-25")
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .send()
            .await
            .unwrap()
            .status()
    }
}

async fn dispatch_second_session(fixture: &Fixture, db: &PgPool, control: &mut Socket) -> Value {
    let second = sessions::create_channel_session(
        db,
        fixture.bot.id,
        &fixture.bot.id.to_string(),
        &fixture.channel.to_string(),
        Some("/second"),
        &[],
    )
    .await
    .unwrap();
    fixture.post(&format!("/channels/{}/messages", fixture.channel),
        json!({"content":"Independent turn","mention_ids":[fixture.bot.id],"session_id":second.session_id})).await;
    let task = next_type(control, "task").await;
    assert_eq!(task["session_id"], second.session_id.to_string());
    task
}

#[sqlx::test]
async fn parallel_sessions_keep_turns_tools_approvals_and_tokens_separate(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let a = fixture.dispatch(&mut bridge.control).await;
    let b = dispatch_second_session(&fixture, &db, &mut bridge.control).await;
    assert_ne!(a["session_id"], b["session_id"]);
    assert_eq!(a["channel_id"], b["channel_id"]);
    let (ea, eb) = (Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(ledger(&db, &a).await["turn_state"], "queued");
    accept(&mut bridge.control, acceptance(&a, ea), "granted").await;
    accept(&mut bridge.control, acceptance(&b, ea), "rejected").await;
    accept(&mut bridge.control, acceptance(&b, eb), "granted").await;
    let (_, ta) = fixture.mint(Some(ea)).await;
    let (_, tb) = fixture.mint(Some(eb)).await;
    let ta = ta["access_token"].as_str().unwrap();
    let tb = tb["access_token"].as_str().unwrap();
    let row = ledger(&db, &a).await;
    assert_ne!(row["bot_run_id"], row["task_id"]);
    assert_eq!(row["origin"], "user");
    assert_eq!(row["initiator_user_id"], fixture.user.to_string());
    assert_eq!(row["host_id"], fixture.bot.host.to_string());
    assert_eq!(row["turn_state"], "accepted");
    assert!(row["started_at"].is_null() && row["terminal_committed_at"].is_null());
    let mut crossed = stream_delta(&a, 1);
    crossed["session_id"] = b["session_id"].clone();
    assert_eq!(delta_errors(&mut bridge.data, vec![crossed]).await.len(), 1);
    assert_eq!(ledger(&db, &a).await["turn_state"], "accepted");
    assert!(delta_errors(
        &mut bridge.data,
        vec![stream_delta(&b, 1), stream_delta(&a, 1)]
    )
    .await
    .is_empty());
    let trace = |t: &Value, e: Uuid| {
        json!({"v":1,"type":"trace","phase":"tool_call","stream":"acp",
        "msg_id":t["placeholder_msg_id"],"channel_id":t["channel_id"],"task_id":t["task_id"],
        "execution_id":e,"run_id":"provider-session","status":"running","title":"read",
        "data":{"tool_call_id":"same-local-id"}})
    };
    send(&mut bridge.data, trace(&a, eb)).await;
    send(&mut bridge.data, trace(&b, eb)).await;
    // Current Bridge traces and permission requests also work without
    // an explicit execution ID, anchored by the immutable placeholder.
    let mut legacy = trace(&a, ea);
    legacy.as_object_mut().unwrap().remove("execution_id");
    send(&mut bridge.data, legacy).await;
    let card = |t: &Value, e: Uuid| {
        json!({"v":1,"type":"permission_request","client_msg_id":Uuid::new_v4(),
        "request_id":Uuid::new_v4(),"channel_id":t["channel_id"],"msg_id":t["placeholder_msg_id"],
        "task_id":t["task_id"],"execution_id":e,"title":"Read","body":"Allow read?","options":[]})
    };
    send(&mut bridge.data, card(&b, ea)).await;
    assert_eq!(next_type(&mut bridge.data, "send_ack").await["ok"], false);
    for (task, execution) in [(&a, ea), (&b, eb)] {
        let run = ledger(&db, task).await;
        assert_eq!(run["turn_state"], "running");
        assert!(run["started_at"].is_string());
        let turn_id = run["bot_run_id"].as_str().unwrap();
        let turn: Value = fixture
            .client
            .get(format!(
                "{}/api/v1/bots/{}/turns/{turn_id}",
                fixture.base, fixture.bot.id
            ))
            .bearer_auth(&fixture.token)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(turn["state"], "running");
        assert_eq!(turn["session_id"], task["session_id"]);
        assert_eq!(turn["execution_id"], execution.to_string());
        let mut valid = card(task, execution);
        if execution == ea {
            valid.as_object_mut().unwrap().remove("execution_id");
        }
        send(&mut bridge.data, valid).await;
        let ack = next_type(&mut bridge.data, "send_ack").await;
        assert_eq!(ack["ok"], true, "{ack}");
        let data: Value = sqlx::query_scalar(
            "SELECT content_data FROM messages WHERE msg_id=$1 AND turn_id=$2 AND session_id=$3",
        )
        .bind(ack["message_id"].as_str().unwrap())
        .bind(turn_id)
        .bind(task["session_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(data["execution_id"], execution.to_string());
        let traces = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let rows = server::domain::trace::list_for_message(
                    &db,
                    &fixture.channel.to_string(),
                    task["placeholder_msg_id"].as_str().unwrap(),
                    20,
                )
                .await
                .unwrap();
                if rows.iter().any(|r| r["phase"] == "tool_call") {
                    break rows;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        let tools: Vec<_> = traces
            .iter()
            .filter(|r| r["phase"] == "tool_call")
            .collect();
        assert_eq!(tools.len(), 1, "{traces:?}");
        assert_eq!(tools[0]["execution_id"], execution.to_string());
        assert_eq!(tools[0]["turn_id"], turn_id);
        assert_eq!(tools[0]["session_id"], task["session_id"]);
        assert_eq!(tools[0]["run_id"], "provider-session");
    }
    let mut viewer = fixture.subscribe().await;
    let done = terminal(&b, eb, Uuid::new_v4(), "result B");
    let mut wrong = done.clone();
    wrong["session_id"] = a["session_id"].clone();
    assert_terminal_rejection(
        &terminal_ack(&mut bridge.data, &wrong).await,
        "TERMINAL_FORBIDDEN",
        false,
    );
    assert_eq!(terminal_ack(&mut bridge.data, &done).await["ok"], true);
    let state: String =
        sqlx::query_scalar("SELECT state::text FROM interactions WHERE execution_id=$1")
            .bind(eb.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state, "cancelled");
    let cancelled = next_type(&mut viewer, "message").await;
    let card = &cancelled["data"]["content_data"];
    assert_eq!(card["execution_id"], eb.to_string());
    assert_eq!(card["interaction_state"], "cancelled");
    assert_eq!(card["resolved_reason"], "turn_ended");
    let receipt = ledger(&db, &b).await;
    assert_eq!(receipt["turn_state"], "completed");
    assert_eq!(terminal_ack(&mut bridge.data, &done).await["ok"], true);
    assert_eq!(ledger(&db, &b).await, receipt);
    assert_eq!(fixture.tools_list_status(tb).await, StatusCode::FORBIDDEN);
    assert_eq!(fixture.tools_list_status(ta).await, StatusCode::OK);
    let mut late = trace(&b, eb);
    late["phase"] = json!("prompt_finished");
    late["message"] = json!("end_turn");
    assert!(delta_errors(&mut bridge.data, vec![late]).await.is_empty());
    let after = ledger(&db, &b).await;
    assert_eq!(after["stop_reason"], "end_turn");
    assert_eq!(
        after["terminal_committed_at"],
        receipt["terminal_committed_at"]
    );
    assert_eq!(
        terminal_ack(
            &mut bridge.data,
            &terminal(&a, ea, Uuid::new_v4(), "result A")
        )
        .await["ok"],
        true
    );
    for (task, execution, text) in [(&a, ea, "result A"), (&b, eb, "result B")] {
        let content: String = sqlx::query_scalar(
            "SELECT m.content FROM messages m JOIN bot_runs r ON r.bot_run_id=m.turn_id
            AND r.session_id=m.session_id WHERE m.msg_id=$1 AND r.execution_id=$2",
        )
        .bind(task["placeholder_msg_id"].as_str().unwrap())
        .bind(execution.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(content, text);
    }
}

#[sqlx::test]
async fn switching_hosts_cannot_transfer_an_accepted_turn_token(db: PgPool) {
    let mut f = Fixture::start(&db).await;
    let mut bridge = f.bridge(true).await;
    let task = f.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    assert!(f.mint(Some(execution)).await.0.is_success());
    let original = f.bot.host;
    let code = f
        .post(
            &format!("/bots/{}/hosts", f.bot.id),
            json!({"agent_type":"codex"}),
        )
        .await;
    let paired = f
        .post(
            "/hosts/redeem",
            json!({"pairing_code":code["pairing_code"]}),
        )
        .await;
    f.bot.host = paired["host_id"].as_str().unwrap().parse().unwrap();
    f.bot.credential = paired["credential"].as_str().unwrap().to_owned();
    assert!(f.mint(None).await.0.is_success());
    let (status, error) = f.mint(Some(execution)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], "invalid_grant");
    assert_eq!(ledger(&db, &task).await["host_id"], original.to_string());
}

#[sqlx::test]
async fn turn_profile_follows_the_exact_mcp_parent_to_child(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let child = fixture.seed_bot(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let mut control = fixture.socket(&child, "control").await;
    let _data = fixture.socket(&child, "data").await;
    ready(&mut control, true).await;
    fixture
        .post(
            &format!("/channels/{}/messages", fixture.channel),
            json!({
                "content":"handoff","mention_ids":[fixture.bot.id],
                "turn_profile":"custom","turn_permissions":{"messages.write":"allow"}
            }),
        )
        .await;
    let parent = next_type(&mut bridge.control, "task").await;
    let execution = Uuid::new_v4();
    accept(
        &mut bridge.control,
        acceptance(&parent, execution),
        "granted",
    )
    .await;
    let (_, issued) = fixture.mint(Some(execution)).await;
    assert_eq!(issued["scope"], "cheers:messages:write");
    let token = issued["access_token"].as_str().unwrap();
    assert_eq!(fixture.tools_list_status(token).await, StatusCode::OK);
    let sibling = dispatch_second_session(&fixture, &db, &mut bridge.control).await;
    assert_ne!(sibling["session_id"], parent["session_id"]);
    let posted=fixture.tool(token,"post_message",json!({
        "channel_id":fixture.channel,"text":"child","mention_ids":[child.id],"idempotency_key":"child-policy"
    })).await;
    assert_eq!(posted["isError"], false, "{posted}");
    let task = next_type(&mut control, "task").await;
    let row = ledger(&db, &task).await;
    assert_eq!(row["profile"], "custom");
    assert_eq!(row["initiator_user_id"], fixture.user.to_string());
    assert_eq!(row["chain_id"], ledger(&db, &parent).await["chain_id"]);
    assert_eq!(row["permissions"]["files.read"], "deny");
    assert_eq!(row["permissions"]["messages.write"], "allow");
}

#[sqlx::test]
async fn turn_profiles_isolate_consecutive_prompts_in_one_session(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let path = format!("/channels/{}/messages", fixture.channel);
    let send_turn = |profile: &str| json!({"content":"test turn policy","mention_ids":[fixture.bot.id],"turn_profile":profile});
    fixture.post(&path, send_turn("read_only")).await;
    let a = next_type(&mut bridge.control, "task").await;
    let ea = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&a, ea), "granted").await;
    let row = ledger(&db, &a).await;
    assert_eq!(row["profile"], "read_only");
    assert_eq!(row["permissions"]["files.write"], "deny");
    let (_, ta) = fixture.mint(Some(ea)).await;
    assert_eq!(ta["scope"], "cheers:read");
    let old = ta["access_token"].as_str().unwrap();
    let list: Value = fixture
        .client
        .post(format!("{}/mcp", fixture.base))
        .bearer_auth(old)
        .header("MCP-Protocol-Version", "2026-07-28")
        .header("Mcp-Method", "tools/list")
        .header("Accept", "application/json, text/event-stream")
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{
              "io.modelcontextprotocol/protocolVersion":"2026-07-28",
              "io.modelcontextprotocol/clientCapabilities":{}
            }}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list["result"]["ttlMs"], 0, "{list}");
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "artifact_read"));
    assert!(!tools
        .iter()
        .any(|t| t["name"] == "artifact_create" || t["name"] == "request_approval"));
    let denied = fixture.post_message_with(old, "cannot-write").await;
    assert!(
        result_text(&denied).starts_with("[SCOPE_REQUIRED]"),
        "{denied}"
    );
    let (_, none) = fixture.mint_scoped(Some(ea), "cheers:messages:write").await;
    assert_eq!(none["error"], "invalid_scope");
    let ack = terminal_ack(
        &mut bridge.data,
        &terminal(&a, ea, Uuid::new_v4(), "reply remains available"),
    )
    .await;
    assert_eq!(ack["ok"], true, "{ack}");

    fixture.policy("files.write", "deny").await;
    fixture.post(&path, send_turn("edit")).await;
    let b = next_type(&mut bridge.control, "task").await;
    assert_eq!(a["session_id"], b["session_id"]);
    let eb = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&b, eb), "granted").await;
    assert_eq!(fixture.tools_list_status(old).await, StatusCode::FORBIDDEN);
    fixture.policy("files.write", "allow").await;
    let (_, tb) = fixture.mint(Some(eb)).await;
    assert!(
        tb["scope"]
            .as_str()
            .unwrap()
            .contains("cheers:messages:write"),
        "{tb}"
    );
    let token = tb["access_token"].as_str().unwrap();
    assert_eq!(ledger(&db, &b).await["permissions"]["files.write"], "deny");
    assert_eq!(
        fixture.post_message_with(token, "can-write").await["isError"],
        false
    );
    fixture.policy("messages.write", "deny").await;
    let denied = fixture.post_message_with(token, "revoked").await;
    assert!(
        result_text(&denied).starts_with("[PERMISSION_DENIED]"),
        "{denied}"
    );
    let (_, fresh) = fixture.mint(Some(eb)).await;
    assert!(!fresh["scope"]
        .as_str()
        .unwrap()
        .contains("cheers:messages:write"));
    let ack = terminal_ack(&mut bridge.data, &terminal(&b, eb, Uuid::new_v4(), "done")).await;
    assert_eq!(ack["ok"], true, "{ack}");

    let mut custom = send_turn("custom");
    custom["turn_permissions"] = json!({"channel.read":"allow"});
    fixture.post(&path, custom).await;
    let c = next_type(&mut bridge.control, "task").await;
    let ec = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&c, ec), "granted").await;
    let (_, tc) = fixture.mint(Some(ec)).await;
    assert_eq!(tc["scope"], "cheers:read");
    let denied = fixture
        .tool(
            tc["access_token"].as_str().unwrap(),
            "desk_read",
            json!({"channel_id":fixture.channel,"path":"notes/private.md"}),
        )
        .await;
    assert!(
        result_text(&denied).starts_with("[PERMISSION_DENIED]"),
        "{denied}"
    );
    assert_eq!(
        fixture.tools_list_status(token).await,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test]
async fn a_task_bound_mcp_token_works_only_while_its_execution_runs(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;

    // Not accepted yet: there is no running execution to bind to.
    let execution = Uuid::new_v4();
    let (status, body) = fixture.mint(Some(execution)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "invalid_grant", "{body}");

    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let (status, token) = fixture.mint(Some(execution)).await;
    assert!(status.is_success(), "{status}: {token}");
    let token = token["access_token"].as_str().unwrap().to_string();
    assert_eq!(fixture.tools_list_status(&token).await, StatusCode::OK);

    let ack = terminal_ack(
        &mut bridge.data,
        &terminal(&task, execution, Uuid::new_v4(), "done"),
    )
    .await;
    assert_eq!(ack["ok"], true, "{ack}");

    // The task ended: its token is refused (403, not a re-mint invitation),
    // and no new token can be bound to it.
    assert_eq!(
        fixture.tools_list_status(&token).await,
        StatusCode::FORBIDDEN
    );
    let (status, body) = fixture.mint(Some(execution)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "invalid_grant", "{body}");

    // A channel-only token is unaffected.
    let (status, plain) = fixture.mint(None).await;
    assert!(status.is_success(), "{status}: {plain}");
    assert_eq!(
        fixture
            .tools_list_status(plain["access_token"].as_str().unwrap())
            .await,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn a_read_only_senders_task_cannot_be_widened_or_lose_its_delegation(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    // The human whose message started the task is read-only in the channel.
    sqlx::query(
        "UPDATE channel_memberships SET role='readonly'
         WHERE channel_id=$1 AND member_id=$2 AND member_type='user'",
    )
    .bind(fixture.channel.to_string())
    .bind(fixture.user.to_string())
    .execute(&db)
    .await
    .unwrap();

    let (status, token) = fixture.mint(Some(execution)).await;
    assert!(status.is_success(), "{status}: {token}");
    let narrowed = fixture
        .post_message_with(token["access_token"].as_str().unwrap(), "narrow-1")
        .await;
    assert_eq!(narrowed["isError"], true, "{narrowed}");
    let text = narrowed["content"][0]["text"].as_str().unwrap();
    assert_eq!(token["scope"], "cheers:read");
    assert!(text.starts_with("[SCOPE_REQUIRED]"), "{text}");

    // The host cannot substitute a channel-only token for a user grant.
    let (_, plain) = fixture.mint(None).await;
    let own_role = fixture
        .post_message_with(plain["access_token"].as_str().unwrap(), "narrow-2")
        .await;
    assert_eq!(own_role["isError"], true, "{own_role}");

    // Owners cannot opt out of mandatory narrowing.
    let response = fixture
        .client
        .put(format!(
            "{}/api/v1/bots/{}/mcp-policy",
            fixture.base, fixture.bot.id
        ))
        .bearer_auth(&fixture.token)
        .json(&json!({"narrow_to_sender": false}))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_client_error());
    let token = token["access_token"].as_str().unwrap();
    sqlx::query("UPDATE bot_runs SET initiator_user_id=NULL WHERE execution_id=$1")
        .bind(execution.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        fixture.tools_list_status(token).await,
        StatusCode::FORBIDDEN
    );
    let (status, body) = fixture.mint(Some(execution)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_grant");
    let posted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE content='narrowed?'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(posted, 0);
}

impl Fixture {
    async fn policy(&self, permission: &str, effect: &str) -> Value {
        let response = self
            .client
            .put(format!(
                "{}/api/v1/bots/{}/mcp-policy",
                self.base, self.bot.id
            ))
            .bearer_auth(&self.token)
            .json(&json!({"permission":permission,"effect":effect}))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let result: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status} {result}");
        assert_eq!(result["permissions"][permission], effect);
        result
    }

    async fn tool(&self, token: &str, name: &str, arguments: Value) -> Value {
        let response = self
            .client
            .post(format!("{}/mcp", self.base))
            .bearer_auth(token)
            .header("MCP-Protocol-Version", "2025-11-25")
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":name,"arguments":arguments}}))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let rpc: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{status}: {rpc}");
        rpc["result"].clone()
    }
}

fn result_text(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

async fn approve_call(
    fixture: &Fixture,
    db: &PgPool,
    token: &str,
    tool: &str,
    args: &Value,
) -> String {
    answer_call(fixture, db, token, tool, args, true).await
}

async fn answer_call(
    fixture: &Fixture,
    db: &PgPool,
    token: &str,
    tool: &str,
    args: &Value,
    allow: bool,
) -> String {
    // request_approval waits for the person; answer the card it posts.
    let channel = fixture.channel.to_string();
    let asked = fixture.tool(
        token,
        "request_approval",
        json!({
            "channel_id":channel, "tool":tool, "arguments_json":args.to_string(),
            "reason":"Confirm this operation",
        }),
    );
    let answer = async {
        let approval_id: String = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let found: Option<String> = sqlx::query_scalar(
                    "SELECT content_data->>'request_id' FROM messages
                     WHERE channel_id=$1 AND msg_type='permission'
                       AND content_data->>'kind'='mcp_approval' AND content_data->>'resolved'='false'",
                )
                .bind(&channel)
                .fetch_optional(db)
                .await
                .unwrap();
                if let Some(found) = found {
                    return found;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("request_approval posts a card");
        let option = if allow { "allow_once" } else { "reject_once" };
        let result = fixture
            .post(
                &format!("/channels/{channel}/permissions/{approval_id}/resolve"),
                json!({"option_id":option}),
            )
            .await;
        assert!(result["delivery_state"].is_null());
    };
    let (asked, ()) = tokio::join!(asked, answer);
    assert_eq!(asked["isError"], false, "{asked}");
    let approved = &asked["structuredContent"];
    assert_eq!(
        approved["decision"],
        if allow { "approved" } else { "denied" },
        "{asked}"
    );
    approved["approval_id"].as_str().unwrap().to_string()
}

#[sqlx::test]
#[ignore = "needs object storage: set INTEGRATION_S3_ENDPOINT"]
async fn bridge_images_use_the_exact_delegated_grant(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let task_id = task["task_id"].as_str().unwrap();
    let upload = |id: &str| {
        json!({
            "type":"file_upload","v":1,"client_file_id":format!("{id}:0123456789abcdef"),
            "channel_id":fixture.channel,"filename":"task.png","content_type":"image/png",
            "data_b64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
        })
    };
    send(&mut bridge.data, upload(&Uuid::new_v4().to_string())).await;
    let refused = next_type(&mut bridge.data, "file_upload_ack").await;
    assert_eq!(refused["code"], "PERMISSION_DENIED", "{refused}");
    send(&mut bridge.data, upload(task_id)).await;
    let stored = next_type(&mut bridge.data, "file_upload_ack").await;
    assert_eq!(stored["ok"], true, "{stored}");
    fixture.policy("files.write", "deny").await;
    send(&mut bridge.data, upload(task_id)).await;
    let refused = next_type(&mut bridge.data, "file_upload_ack").await;
    assert_eq!(refused["code"], "PERMISSION_DENIED", "{refused}");
    fixture.policy("files.write", "allow").await;
    sqlx::query(
        "UPDATE channel_memberships SET role='readonly' WHERE channel_id=$1 AND member_id=$2",
    )
    .bind(fixture.channel.to_string())
    .bind(fixture.user.to_string())
    .execute(&db)
    .await
    .unwrap();
    send(&mut bridge.data, upload(task_id)).await;
    let refused = next_type(&mut bridge.data, "file_upload_ack").await;
    assert_eq!(refused["code"], "PERMISSION_DENIED", "{refused}");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE channel_id=$1")
        .bind(fixture.channel.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test]
async fn bot_resource_policy_applies_to_running_tasks_and_bridge_sends(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let (_, plain) = fixture.mint(None).await;
    let policy = fixture.policy("messages.write", "deny").await;
    assert_eq!(policy["defaults"]["files.delete"], "ask");
    assert_eq!(policy["defaults"]["files.write"], "allow");
    let denied = fixture
        .post_message_with(plain["access_token"].as_str().unwrap(), "blocked")
        .await;
    assert!(
        result_text(&denied).starts_with("[PERMISSION_DENIED]"),
        "{denied}"
    );
    send(
        &mut bridge.data,
        json!({
            "type":"send","v":1,"client_msg_id":"blocked",
            "channel_id":fixture.channel,"content":"bridge blocked"
        }),
    )
    .await;
    let ack = next_type(&mut bridge.data, "send_ack").await;
    assert_eq!(ack["ok"], false, "{ack}");
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let (_, token) = fixture.mint(Some(execution)).await;
    let token = token["access_token"].as_str().unwrap();
    let policy = fixture.policy("files.write", "ask").await;
    assert_eq!(policy["permissions"]["messages.write"], "deny");
    let args = json!({"channel_id":fixture.channel,"path":"notes/new.md","content":"permitted"});
    let refused = fixture.tool(token, "desk_write", args.clone()).await;
    assert!(
        result_text(&refused).starts_with("[APPROVAL_REQUIRED]"),
        "{refused}"
    );
    let ask_to_post = json!({
        "channel_id":fixture.channel, "tool":"post_message",
        "arguments_json":json!({"channel_id":fixture.channel,"text":"blocked"}).to_string()
    });
    let forbidden = fixture
        .tool(token, "request_approval", ask_to_post.clone())
        .await;
    assert!(
        result_text(&forbidden).starts_with("[SCOPE_REQUIRED]"),
        "{forbidden}"
    );

    // The approval tool's own scope cannot replace the target's scope.
    fixture.policy("messages.write", "ask").await;
    let (_, limited) = fixture
        .mint_scoped(Some(execution), "cheers:read cheers:workspace:write")
        .await;
    let forbidden = fixture
        .tool(
            limited["access_token"].as_str().unwrap(),
            "request_approval",
            ask_to_post,
        )
        .await;
    assert!(
        result_text(&forbidden).starts_with("[SCOPE_REQUIRED]"),
        "{forbidden}"
    );
    let side_effects: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE content IN ('narrowed?','bridge blocked') OR msg_type='permission'"
    ).fetch_one(&db).await.unwrap();
    assert_eq!(side_effects, 0);
    let approval_id = approve_call(&fixture, &db, token, "desk_write", &args).await;
    let mut approved = args;
    approved["approval_id"] = json!(approval_id);
    let written = fixture.tool(token, "desk_write", approved).await;
    assert_eq!(written["isError"], false, "{written}");
    fixture.policy("files.read", "deny").await;
    let read = fixture
        .tool(
            token,
            "desk_read",
            json!({"channel_id":fixture.channel,"path":"notes/new.md"}),
        )
        .await;
    assert!(
        result_text(&read).starts_with("[PERMISSION_DENIED]"),
        "{read}"
    );
    let locator = fixture
        .tool(
            token,
            "read_locator",
            json!({"channel_id":fixture.channel,"uri":"cheers:desk/notes/new.md"}),
        )
        .await;
    assert!(
        result_text(&locator).starts_with("[PERMISSION_DENIED]"),
        "{locator}"
    );
}

#[sqlx::test]
async fn a_destructive_call_on_a_persons_task_runs_once_per_approval(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let channel = fixture.channel.to_string();
    // Both roles must permit destructive actions at admission and at use.
    sqlx::query("UPDATE channel_memberships SET role='admin' WHERE channel_id=$1 AND member_id=$2")
        .bind(&channel)
        .bind(fixture.bot.id.to_string())
        .execute(&db)
        .await
        .unwrap();

    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let (_, token) = fixture.mint(Some(execution)).await;
    let token = token["access_token"].as_str().unwrap().to_string();
    let written = fixture
        .tool(
            &token,
            "desk_write",
            json!({"channel_id":channel,"path":"notes/old.md","content":"x"}),
        )
        .await;
    assert_eq!(written["isError"], false, "{written}");

    assert_eq!(ledger(&db, &task).await["turn_state"], "running");
    let rm = json!({"channel_id":channel,"path":"notes/old.md"});
    let refused = fixture.tool(&token, "desk_rm", rm.clone()).await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(
        result_text(&refused).starts_with("[APPROVAL_REQUIRED]"),
        "{refused}"
    );

    for allow in [false, true] {
        let id = answer_call(&fixture, &db, &token, "desk_rm", &rm, allow).await;
        if allow {
            sqlx::query("UPDATE interactions SET expires_at=now()-interval '1 second' WHERE external_request_id=$1")
                .bind(&id).execute(&db).await.unwrap();
        }
        // A forged chat projection cannot grant permission.
        sqlx::query("UPDATE messages SET content_data=content_data || jsonb_build_object('chosen_kind','allow_once') WHERE content_data->>'request_id'=$1")
            .bind(&id).execute(&db).await.unwrap();
        let mut attempt = rm.clone();
        attempt["approval_id"] = json!(id);
        let refused = fixture.tool(&token, "desk_rm", attempt).await;
        assert!(
            result_text(&refused).starts_with("[APPROVAL_REQUIRED]"),
            "{refused}"
        );
    }
    let approval_id = approve_call(&fixture, &db, &token, "desk_rm", &rm).await;

    // A changed chat projection cannot change what was approved.
    sqlx::query("UPDATE messages SET content_data='{}' WHERE content_data->>'request_id'=$1")
        .bind(&approval_id)
        .execute(&db)
        .await
        .unwrap();
    // Different arguments are not what was approved.
    let other = fixture
        .tool(
            &token,
            "desk_rm",
            json!({"channel_id":channel,"path":"notes/other.md","approval_id":approval_id}),
        )
        .await;
    assert!(
        result_text(&other).starts_with("[APPROVAL_REQUIRED]"),
        "{other}"
    );

    let mut approved_rm = rm.clone();
    approved_rm["approval_id"] = json!(approval_id);
    // A second session for the very same bot, channel, user and arguments
    // must not be able to consume the first execution's grant.
    let second = dispatch_second_session(&fixture, &db, &mut bridge.control).await;
    let other_execution = Uuid::new_v4();
    accept(
        &mut bridge.control,
        acceptance(&second, other_execution),
        "granted",
    )
    .await;
    let (_, other_token) = fixture.mint(Some(other_execution)).await;
    let crossed = fixture
        .tool(
            other_token["access_token"].as_str().unwrap(),
            "desk_rm",
            approved_rm.clone(),
        )
        .await;
    assert!(
        result_text(&crossed).starts_with("[APPROVAL_REQUIRED]"),
        "{crossed}"
    );
    // A decision cannot replace any live authorization check. Restore each
    // grant independently and verify that the exact card remains usable.
    fixture.policy("files.delete", "deny").await;
    let blocked = fixture.tool(&token, "desk_rm", approved_rm.clone()).await;
    assert!(
        result_text(&blocked).starts_with("[PERMISSION_DENIED]"),
        "{blocked}"
    );
    fixture.policy("files.delete", "allow").await;
    for member in [fixture.user, fixture.bot.id] {
        let original: String = sqlx::query_scalar(
            "SELECT role FROM channel_memberships WHERE channel_id=$1 AND member_id=$2",
        )
        .bind(&channel)
        .bind(member.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE channel_memberships SET role='member' WHERE channel_id=$1 AND member_id=$2",
        )
        .bind(&channel)
        .bind(member.to_string())
        .execute(&db)
        .await
        .unwrap();
        let blocked = fixture.tool(&token, "desk_rm", approved_rm.clone()).await;
        assert!(
            result_text(&blocked).starts_with("[PERMISSION_DENIED]"),
            "{blocked}"
        );
        sqlx::query("UPDATE channel_memberships SET role=$3 WHERE channel_id=$1 AND member_id=$2")
            .bind(&channel)
            .bind(member.to_string())
            .bind(original)
            .execute(&db)
            .await
            .unwrap();
    }
    let intact = fixture.tool(&token, "desk_read", rm.clone()).await;
    assert_eq!(intact["isError"], false, "{intact}");
    let (status, limited) = fixture.mint_scoped(Some(execution), "cheers:read").await;
    assert!(status.is_success());
    let refused = fixture
        .tool(
            limited["access_token"].as_str().unwrap(),
            "desk_rm",
            approved_rm.clone(),
        )
        .await;
    assert!(
        result_text(&refused).starts_with("[SCOPE_REQUIRED]"),
        "{refused}"
    );
    let removed = fixture.tool(&token, "desk_rm", approved_rm.clone()).await;
    assert_eq!(removed["isError"], false, "{removed}");

    // One approval, one call.
    let again = fixture.tool(&token, "desk_rm", approved_rm).await;
    assert!(
        result_text(&again).starts_with("[APPROVAL_REQUIRED]"),
        "{again}"
    );
    assert!(result_text(&again).contains("already used"), "{again}");
}

/// A `client_credentials` token cannot step up, so a missing scope reaches the
/// model as a tool error it can act on, not a 403 the client hides from it.
#[sqlx::test]
async fn a_connector_token_missing_a_scope_gets_an_actionable_tool_error(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let metadata: Value = fixture
        .client
        .get(format!(
            "{}/.well-known/oauth-protected-resource/mcp",
            fixture.base
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token: Value = fixture.client.post(format!("{}/oauth/token", fixture.base)).json(&json!({
        "grant_type":"client_credentials","client_id":fixture.bot.host,"client_secret":fixture.bot.credential,
        "resource":metadata["resource"],"scope":"cheers:read","cheers_channel":fixture.channel,
    })).send().await.unwrap().json().await.unwrap();
    let response = fixture
        .client
        .post(format!("{}/mcp", fixture.base))
        .bearer_auth(token["access_token"].as_str().unwrap())
        .header("MCP-Protocol-Version", "2025-11-25")
        .header("Accept", "application/json, text/event-stream")
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"post_message",
            "arguments":{"channel_id":fixture.channel,"text":"needs write"}}}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let rpc: Value = response.json().await.unwrap();
    let result = &rpc["result"];
    assert_eq!(result["isError"], true, "{rpc}");
    assert_eq!(result["structuredContent"]["code"], "SCOPE_REQUIRED");
    assert_eq!(result["structuredContent"]["retryable"], false);
    assert_eq!(
        result["structuredContent"]["requiredScopes"],
        json!(["cheers:messages:write"])
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("Next:") && text.contains("restart the Cheers connector"),
        "{text}"
    );
    let posted: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE content='needs write'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(posted, 0);
}

#[sqlx::test]
async fn pairing_tracks_the_new_host_and_cancel_cannot_revoke_a_live_host(db: PgPool) {
    let f = Fixture::start(&db).await;
    let _old = f.bridge(true).await;
    let path = format!("/bots/{}/hosts", f.bot.id);
    let url = format!("{}/api/v1{path}", f.base);
    let create = || f.post(&path, json!({"agent_type":"codex"}));
    let cancel = |id: Uuid| {
        f.client
            .delete(format!("{url}/{id}/pairing"))
            .bearer_auth(&f.token)
    };
    let list = || async {
        let response: Value = f
            .client
            .get(&url)
            .bearer_auth(&f.token)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        response["hosts"].as_array().unwrap().clone()
    };
    let observe = |code: &Value| {
        f.client
            .get(&url)
            .query(&[("pairing_id", code["pairing_id"].as_str().unwrap())])
            .bearer_auth(&f.token)
            .send()
    };
    let redeem = |code: &Value| {
        f.client
            .post(format!("{}/api/v1/hosts/redeem", f.base))
            .json(&json!({"pairing_code":code["pairing_code"]}))
            .send()
    };
    let abandoned = create().await;
    let id = abandoned["host_id"].as_str().unwrap().parse().unwrap();
    assert!(cancel(id).send().await.unwrap().status().is_success());
    assert_eq!(redeem(&abandoned).await.unwrap().status(), 400);
    assert_eq!(
        observe(&abandoned)
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["pairing_state"],
        "revoked"
    );
    let expired = create().await;
    sqlx::query("UPDATE host_pairing_codes SET expires_at = NOW() WHERE code_id = $1")
        .bind(expired["pairing_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(redeem(&expired).await.unwrap().status(), 400);
    assert_eq!(
        observe(&expired)
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["pairing_state"],
        "expired"
    );

    let pending = create().await;
    let before = list().await;
    assert_eq!(before.len(), 1);
    assert_eq!(before[0]["host_id"], f.bot.host.to_string());
    assert_eq!(before[0]["online"], true);
    assert_eq!(
        observe(&pending)
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["pairing_state"],
        "pending"
    );
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM hosts WHERE owner_user_id = $1),
                (SELECT count(*) FROM bot_host_bindings WHERE bot_id = $2),
                (SELECT count(*) FROM host_pairing_codes WHERE bot_id = $2 AND host_id IS NULL)",
    )
    .bind(f.user.to_string())
    .bind(f.bot.id.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(counts, (1, 1, 3));

    // Fail after creating the host and demoting its predecessor. The entire
    // transaction must roll back, including the claim on the code.
    let set_binding = |binding: String| {
        let db = db.clone();
        let code = pending["pairing_id"].as_str().unwrap().to_owned();
        async move {
            sqlx::query(
                "UPDATE host_pairing_codes SET reserved_binding_id = $1 WHERE code_id = $2",
            )
            .bind(binding)
            .bind(code)
            .execute(&db)
            .await
            .unwrap();
        }
    };
    set_binding(before[0]["binding_id"].as_str().unwrap().to_owned()).await;
    assert!(!redeem(&pending).await.unwrap().status().is_success());
    let rolled_back: Value = observe(&pending).await.unwrap().json().await.unwrap();
    assert_eq!(rolled_back["pairing_state"], "pending");
    assert_eq!(rolled_back["hosts"][0]["online"], true);
    assert!(
        !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM hosts WHERE host_id = $1)")
            .bind(pending["host_id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap()
    );
    set_binding(pending["binding_id"].as_str().unwrap().to_owned()).await;

    let (a, b) = tokio::join!(redeem(&pending), redeem(&pending));
    let (a, b) = (a.unwrap(), b.unwrap());
    let (ok, rejected) = if a.status().is_success() {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(rejected.status(), 400);
    let redeemed: Value = ok.error_for_status().unwrap().json().await.unwrap();
    assert_eq!(redeemed["host_id"], pending["host_id"]);
    assert_eq!(redeemed["binding_id"], pending["binding_id"]);
    assert_eq!(
        observe(&pending)
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["pairing_state"],
        "redeemed"
    );
    assert_eq!(list().await.len(), 2);
    let new = Bot {
        id: f.bot.id,
        host: pending["host_id"].as_str().unwrap().parse().unwrap(),
        credential: redeemed["credential"].as_str().unwrap().into(),
    };
    assert_eq!(cancel(new.host).send().await.unwrap().status(), 409);
    let _control = f.socket(&new, "control").await;
    let partial = list().await;
    assert!(partial.iter().all(|h| h["online"] == false));
    assert!(partial.iter().any(|h| h["host_id"] == pending["host_id"]
        && h["connection_state"] == "online"
        && h["lifecycle"] == "active"));
    let _data = f.socket(&new, "data").await;
    let after = list().await;
    assert!(after
        .iter()
        .any(|h| h["host_id"] == pending["host_id"] && h["online"] == true));
    assert!(after.iter().any(|h| h["host_id"] == f.bot.host.to_string()
        && h["status"] == "standby"
        && h["online"] == false));
}

#[sqlx::test]
async fn host_binding_switch_and_rotation_preserve_the_device_identity(db: PgPool) {
    let f = Fixture::start(&db).await;
    let bot = f.bot.id;
    let preview: Value = f
        .client
        .get(format!(
            "{}/api/v1/bots/{bot}/connector-config?agent_type=codex",
            f.base
        ))
        .bearer_auth(&f.token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = f
        .post(&format!("/bots/{bot}/hosts"), json!({"agent_type":"codex"}))
        .await;
    let paired = f
        .post(
            "/hosts/redeem",
            json!({"pairing_code":code["pairing_code"]}),
        )
        .await;
    assert_eq!(paired["account_id"], preview["account_id"]);
    assert_eq!(paired["credential_file"], preview["credential_file"]);
    assert!(paired["config_toml"]
        .as_str()
        .unwrap()
        .contains(paired["binding_id"].as_str().unwrap()));

    // Rebinding must reuse the original binding and demote the paired device.
    let original = f.bot.host;
    let rebind = format!("/me/hosts/{original}/bindings");
    let binding = f.post(&rebind, json!({"bot_id":bot})).await;
    let again = f.post(&rebind, json!({"bot_id":bot})).await;
    assert_eq!(binding["binding_id"], again["binding_id"]);
    assert_eq!(binding["status"], "active");
    let standby: bool = sqlx::query_scalar(
        "SELECT status = 'standby' FROM bot_host_bindings WHERE binding_id = $1",
    )
    .bind(paired["binding_id"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(standby);
    let _before = f.bridge(true).await;

    let rotated = f
        .post(
            &format!("/bots/{bot}/hosts/{original}/credential"),
            json!({}),
        )
        .await;
    let url = format!(
        "{}/ws/agent-bridge/control",
        f.base.replacen("http:", "ws:", 1)
    );
    let (mut rejected, _) = connect_async(url).await.unwrap();
    send(
        &mut rejected,
        json!({"type":"auth","token":f.bot.credential}),
    )
    .await;
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), rejected.next())
            .await
            .unwrap(),
        Some(Ok(Message::Close(_)))
    ));
    let updated = Bot {
        id: bot,
        host: original,
        credential: rotated["credential"].as_str().unwrap().to_owned(),
    };
    let mut control = f.socket(&updated, "control").await;
    let _data = f.socket(&updated, "data").await;
    assert_no_task_before_pong(&mut control).await;
}

#[sqlx::test]
async fn the_host_list_shows_how_the_agent_reaches_cheers_mcp(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut control = fixture.socket(&fixture.bot, "control").await;
    let _data = fixture.socket(&fixture.bot, "data").await;
    let reason = "Agent keeps old MCP tokens; using the loopback gateway";
    send(
        &mut control,
        json!({"type":"ready","v":1,"connector_capabilities":{
            "task_acceptance":true,"terminal_replay":true,
            "mcp_delivery":{"modes":["direct","gateway"],"mode":"gateway","reason":reason}}}),
    )
    .await;
    assert_no_task_before_pong(&mut control).await;
    sqlx::query(
        "UPDATE hosts SET mcp_header_refresh = FALSE,
             mcp_header_refresh_agent = 'codex-acp@2.2.2', mcp_header_refresh_at = NOW()
         WHERE host_id = $1",
    )
    .bind(fixture.bot.host.to_string())
    .execute(&db)
    .await
    .unwrap();

    let listed: Value = fixture
        .client
        .get(format!(
            "{}/api/v1/bots/{}/hosts",
            fixture.base, fixture.bot.id
        ))
        .bearer_auth(&fixture.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let host = listed["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|host| host["host_id"] == fixture.bot.host.to_string())
        .unwrap();
    assert_eq!(host["mcp_delivery"]["mode"], "gateway");
    assert_eq!(host["mcp_delivery"]["reason"], reason);
    assert_eq!(host["mcp_header_refresh"], false);
    assert_eq!(host["mcp_header_refresh_agent"], "codex-acp@2.2.2");
    assert!(host["mcp_header_refresh_at"].is_string());
}

#[sqlx::test]
async fn shared_host_selects_one_bot_across_both_streams_and_oauth_grants(db: PgPool) {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::{Digest, Sha256};

    let f = Fixture::start(&db).await;
    let sibling = f.seed_bot(&db).await;
    let binding: String = sqlx::query_scalar(
        "UPDATE bot_host_bindings SET host_id = $1 WHERE bot_id = $2 RETURNING binding_id",
    )
    .bind(f.bot.host.to_string())
    .bind(sibling.id.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let ws = f.base.replacen("http:", "ws:", 1);
    let mut sockets = Vec::new();
    for stream in ["control", "data"] {
        let url = format!("{ws}/ws/agent-bridge/{stream}?binding_id={binding}");
        let (mut socket, _) = connect_async(url).await.unwrap();
        send(&mut socket, json!({"type":"auth","token":f.bot.credential})).await;
        let hello = next_type(&mut socket, "hello").await;
        assert_eq!(hello["binding_id"], binding);
        assert_eq!(hello["bot_id"], sibling.id.to_string());
        sockets.push(socket);
    }
    let (mut ambiguous, _) = connect_async(format!("{ws}/ws/agent-bridge/control"))
        .await
        .unwrap();
    send(
        &mut ambiguous,
        json!({"type":"auth","token":f.bot.credential}),
    )
    .await;
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), ambiguous.next())
            .await
            .unwrap(),
        Some(Ok(Message::Close(_)))
    ));

    let meta: Value = f
        .client
        .get(format!(
            "{}/.well-known/oauth-protected-resource/mcp",
            f.base
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token_url = format!("{}/oauth/token", f.base);
    let mut client_grant = json!({
        "grant_type":"client_credentials","client_id":f.bot.host,"client_secret":f.bot.credential,
        "resource":meta["resource"],"scope":"cheers:read","cheers_channel":f.channel
    });
    let assert_identity = |token: &Value| {
        let jwt = token["access_token"]
            .as_str()
            .expect("expected an access token");
        let body = URL_SAFE_NO_PAD
            .decode(jwt.split('.').nth(1).unwrap())
            .unwrap();
        let claims: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(claims["sub"], sibling.id.to_string());
        assert_eq!(claims["binding_id"], binding);
    };
    assert_eq!(
        f.client
            .post(&token_url)
            .json(&client_grant)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    client_grant["binding_id"] = json!(binding);
    let access = f
        .client
        .post(&token_url)
        .json(&client_grant)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_identity(&access);

    let verifier = "v".repeat(64);
    let code = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO mcp_oauth_authorization_codes
         (code_id,code_hash,host_id,client_id,redirect_uri,scope,resource,code_challenge,created_by,expires_at,channel_id,binding_id)
         VALUES ($1,$2,$3,'client','https://example.test/return','cheers:read',$4,$5,$6,NOW()+INTERVAL '1 minute',$7,$8)"
    ).bind(Uuid::new_v4().to_string()).bind(server::infra::crypto::sha256_hex(&code))
        .bind(f.bot.host.to_string()).bind(meta["resource"].as_str().unwrap())
        .bind(URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())))
        .bind(f.user.to_string()).bind(f.channel.to_string()).bind(&binding).execute(&db).await.unwrap();
    let exchange = json!({"grant_type":"authorization_code","code":code,"code_verifier":verifier,
        "client_id":"client","redirect_uri":"https://example.test/return","resource":meta["resource"]});
    let issued: Value = f
        .client
        .post(&token_url)
        .json(&exchange)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_identity(&issued);
    let mut refresh = json!({"grant_type":"refresh_token","client_id":"client","resource":meta["resource"],
                              "refresh_token":issued["refresh_token"]});
    let rotated: Value = f
        .client
        .post(&token_url)
        .json(&refresh)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_identity(&rotated);
    let main_binding: String =
        sqlx::query_scalar("SELECT binding_id FROM bot_host_bindings WHERE bot_id = $1")
            .bind(f.bot.id.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    let mut main = Vec::new();
    for stream in ["control", "data"] {
        let (mut socket, _) = connect_async(format!(
            "{ws}/ws/agent-bridge/{stream}?binding_id={main_binding}"
        ))
        .await
        .unwrap();
        send(&mut socket, json!({"type":"auth","token":f.bot.credential})).await;
        assert_eq!(
            next_type(&mut socket, "hello").await["bot_id"],
            f.bot.id.to_string()
        );
        main.push(socket);
    }
    let disabled = f
        .post(
            &format!("/bots/{}/hosts/{}/disable", sibling.id, f.bot.host),
            json!({}),
        )
        .await;
    assert_eq!(disabled["status"], "disabled");
    assert_no_task_before_pong(&mut main[0]).await;
    assert_no_task_before_pong(&mut main[1]).await;
    let listed: Value = f
        .client
        .get(format!("{}/api/v1/bots/{}/hosts", f.base, sibling.id))
        .bearer_auth(&f.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed["hosts"][0]["status"], "disabled");
    assert_eq!(listed["hosts"][0]["online"], false);
    assert_eq!(listed["hosts"][0]["connection_state"], "online");
    assert_eq!(listed["hosts"][0]["lifecycle"], "active");
    refresh["refresh_token"] = rotated["refresh_token"].clone();
    let rejected: Value = f
        .client
        .post(&token_url)
        .json(&refresh)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rejected["error"], "invalid_grant");
    assert_eq!(
        f.client
            .post(&token_url)
            .json(&client_grant)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let reactivated = f
        .post(
            &format!("/bots/{}/hosts/{}/activate", sibling.id, f.bot.host),
            json!({}),
        )
        .await;
    assert_eq!(reactivated["status"], "active");
    assert_no_task_before_pong(&mut main[0]).await;
    // A standby route must also reject the grant even with a valid host credential.
    sqlx::query("UPDATE bot_host_bindings SET status = 'standby' WHERE binding_id=$1")
        .bind(&binding)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        f.client
            .post(&token_url)
            .json(&client_grant)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let set_disabled = |disabled: bool| {
        f.client
            .patch(format!("{}/api/v1/me/hosts/{}", f.base, f.bot.host))
            .bearer_auth(&f.token)
            .json(&json!({"is_disabled":disabled}))
            .send()
    };
    let rejected_socket = || async {
        let (mut socket, _) = connect_async(format!(
            "{ws}/ws/agent-bridge/control?binding_id={main_binding}"
        ))
        .await
        .unwrap();
        send(&mut socket, json!({"type":"auth","token":f.bot.credential})).await;
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), socket.next())
                .await
                .unwrap(),
            Some(Ok(Message::Close(_)))
        ));
    };
    set_disabled(true)
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    rejected_socket().await;
    set_disabled(false)
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let _restored = f.bridge(true).await;
    f.client
        .delete(format!(
            "{}/api/v1/bots/{}/hosts/{}",
            f.base, f.bot.id, f.bot.host
        ))
        .bearer_auth(&f.token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    rejected_socket().await;
    assert_eq!(set_disabled(false).await.unwrap().status(), 404);
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT credential_hash IS NULL AND revoked_at IS NOT NULL FROM hosts WHERE host_id=$1"
    )
    .bind(f.bot.host.to_string())
    .fetch_one(&db)
    .await
    .unwrap());
}

#[sqlx::test]
async fn turn_ending_between_activity_and_card_insert_leaves_no_pending_card(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    // Block sequence allocation until the Bridge has accepted the activity.
    // Model the recovery transaction winning the run lock before insertion.
    let mut tx = db.begin().await.unwrap();
    let seq: i64 =
        sqlx::query_scalar("SELECT next_seq FROM channels WHERE channel_id=$1 FOR NO KEY UPDATE")
            .bind(fixture.channel.to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(ledger(&db, &task).await["started_at"].is_null());
    let id = Uuid::new_v4();
    send(&mut bridge.data, json!({"v":1,"type":"permission_request","client_msg_id":Uuid::new_v4(),
        "request_id":id,"channel_id":task["channel_id"],"msg_id":task["placeholder_msg_id"],
        "execution_id":execution,"task_id":task["task_id"],"title":"Read","body":"Allow read?","options":[]})).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while ledger(&db, &task).await["started_at"].is_null() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    sqlx::query(
        "UPDATE bot_runs SET status='failed',last_event_type='reclaimed' WHERE execution_id=$1",
    )
    .bind(execution.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next_type(&mut bridge.data, "send_ack").await["ok"], false);
    let after: (i64, bool, bool) = sqlx::query_as(
        "SELECT next_seq, EXISTS(SELECT FROM messages WHERE content_data->>'request_id'=$2),
         EXISTS(SELECT FROM interactions WHERE external_request_id=$2) FROM channels WHERE channel_id=$1")
        .bind(fixture.channel.to_string()).bind(id.to_string()).fetch_one(&db).await.unwrap();
    assert_eq!(after, (seq, false, false));
}

#[sqlx::test]
async fn interactions_have_one_winner_and_never_follow_a_new_connection(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let frame = |id: Uuid| {
        json!({"v":1,"type":"permission_request","client_msg_id":Uuid::new_v4(),
        "request_id":id,"channel_id":task["channel_id"],"msg_id":task["placeholder_msg_id"],
        "execution_id":execution,"task_id":task["task_id"],"title":"Read","body":"Allow read?",
        "options":[{"optionId":"opaque-id","kind":"allow_once","name":"Allow"},{"optionId":"no","kind":"reject_once","name":"Reject"}]})
    };
    let resolve = |rid: Uuid, option: &str| {
        fixture
            .client
            .post(format!(
                "{}/api/v1/channels/{}/permissions/{rid}/resolve",
                fixture.base, fixture.channel
            ))
            .bearer_auth(&fixture.token)
            .json(&json!({"option_id":option}))
            .send()
    };
    let (rid, expired, offline) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let race = Uuid::new_v4();
    for id in [rid, expired, offline, race] {
        send(&mut bridge.data, frame(id)).await;
        let ack = next_type(&mut bridge.data, "send_ack").await;
        assert_eq!(ack["ok"], true, "{ack}");
    }
    let (a, b) = tokio::join!(resolve(rid, "opaque-id"), resolve(rid, "no"));
    let (a, b) = (a.unwrap(), b.unwrap());
    let (won, lost, option) = if a.status().is_success() {
        (a, b, "opaque-id")
    } else {
        (b, a, "no")
    };
    assert_eq!(lost.status(), StatusCode::CONFLICT);
    assert_eq!(
        won.json::<Value>().await.unwrap()["delivery_state"],
        "delivered"
    );
    let response = next_type(&mut bridge.control, "permission_resolution").await;
    assert_eq!(response["option_id"], option);
    let events:Vec<String>=sqlx::query_scalar("SELECT event_type FROM audit_approvals WHERE request_id=$1 AND interaction_id IS NOT NULL ORDER BY event_type")
        .bind(rid.to_string()).fetch_all(&db).await.unwrap();
    assert_eq!(events, ["delivery_delivered", "requested", "resolved"]);
    let mut viewer = fixture.subscribe().await;
    sqlx::query(
        "UPDATE interactions SET expires_at=now()-interval '1 second' WHERE external_request_id=$1",
    )
    .bind(expired.to_string())
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        resolve(expired, "opaque-id").await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let expired_state: String =
        sqlx::query_scalar("SELECT state::text FROM interactions WHERE external_request_id=$1")
            .bind(expired.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(expired_state, "expired");
    let live_trace = next_type(&mut viewer, "bot_trace").await;
    assert_eq!(live_trace["data"]["request_id"], expired.to_string());
    let live_card = next_type(&mut viewer, "message").await;
    let stored: Value =
        sqlx::query_scalar("SELECT card FROM interaction_cards WHERE external_request_id=$1")
            .bind(expired.to_string())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(live_card["data"]["content_data"], stored);
    assert_eq!(stored["resolved_kind"], "expired");
    assert_eq!(
        resolve(expired, "opaque-id").await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let traces: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM message_traces WHERE request_id=$1 AND decision='expired'",
    )
    .bind(expired.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(traces, 1);
    // Race a Bridge timeout against an HTTP decision, then drain the data
    // stream through a ping before inspecting the resulting audit.
    let timeout = async {
        send(
            &mut bridge.data,
            json!({"v":1,"type":"permission_cancel","request_id":race,"reason":"timeout"}),
        )
        .await;
        send(&mut bridge.data, json!({"type":"ping"})).await;
        next_type(&mut bridge.data, "pong").await;
    };
    let ((), response) = tokio::join!(timeout, resolve(race, "opaque-id"));
    let events:Vec<String>=sqlx::query_scalar("SELECT event_type FROM audit_approvals WHERE request_id=$1 AND event_type IN ('timeout','resolved')")
        .bind(race.to_string()).fetch_all(&db).await.unwrap();
    match response.unwrap().status() {
        StatusCode::CONFLICT => assert_eq!(events, ["timeout"]),
        StatusCode::OK => assert_eq!(events, ["resolved"]),
        status => panic!("unexpected resolution status {status}"),
    }
    let mut replacement = fixture.bridge(true).await;
    let failed = resolve(offline, "no")
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(failed["delivery_state"], "failed", "{failed}");
    let card:Value=sqlx::query_scalar("SELECT m.content_data FROM messages m JOIN interactions i USING(msg_id) WHERE external_request_id=$1")
        .bind(offline.to_string()).fetch_one(&db).await.unwrap();
    assert_eq!(card["delivery_state"], "failed");
    assert_eq!(card["chosen_kind"], "reject_once");
    send(&mut replacement.data, frame(offline)).await;
    assert_eq!(
        next_type(&mut replacement.data, "send_ack").await["ok"],
        false
    );
}

#[sqlx::test]
async fn interactive_forms_forward_answers_without_persisting_them(db: PgPool) {
    let fixture = Fixture::start(&db).await;
    let mut bridge = fixture.bridge(true).await;
    let task = fixture.dispatch(&mut bridge.control).await;
    let execution = Uuid::new_v4();
    accept(&mut bridge.control, acceptance(&task, execution), "granted").await;
    let request = Uuid::new_v4();
    let mut form = json!({"v":1,"type":"elicitation_request","client_msg_id":Uuid::new_v4(),
        "request_id":request,"channel_id":task["channel_id"],"msg_id":task["placeholder_msg_id"],
        "execution_id":execution,"task_id":task["task_id"],
        "params":{"mode":"form","message":"Choose a label","requestedSchema":{"type":"object","properties":{"label":{"type":"string"}}}}});
    send(&mut bridge.data, form.clone()).await;
    let ack = next_type(&mut bridge.data, "send_ack").await;
    assert_eq!(ack["ok"], true, "{ack}");
    let result = fixture
        .post(
            &format!(
                "/channels/{}/elicitations/{request}/resolve",
                fixture.channel
            ),
            json!({"action":"accept","content":{"label":"private-answer"}}),
        )
        .await;
    assert_eq!(result["delivery_state"], "delivered");
    let reply = next_type(&mut bridge.control, "elicitation_resolution").await;
    assert_eq!(reply["content"]["label"], "private-answer");
    let saved:bool=sqlx::query_scalar("SELECT concat(i.response,m.content_data,a.detail) LIKE '%private-answer%' FROM interactions i JOIN messages m USING(msg_id) JOIN audit_approvals a USING(interaction_id) WHERE i.external_request_id=$1 AND a.event_type='resolved'")
        .bind(request.to_string()).fetch_one(&db).await.unwrap();
    assert!(!saved);
    let url = Uuid::new_v4();
    let mut link = form.clone();
    link["client_msg_id"] = json!(Uuid::new_v4());
    link["request_id"] = json!(url);
    link["params"] = json!({"mode":"url","message":"Continue","url":"https://example.test/continue","elicitationId":"external"});
    send(&mut bridge.data, link).await;
    assert_eq!(next_type(&mut bridge.data, "send_ack").await["ok"], true);
    fixture
        .post(
            &format!("/channels/{}/elicitations/{url}/resolve", fixture.channel),
            json!({"action":"accept"}),
        )
        .await;
    next_type(&mut bridge.control, "elicitation_resolution").await;
    send(
        &mut bridge.data,
        json!({"v":1,"type":"elicitation_complete","elicitation_id":"external"}),
    )
    .await;
    send(&mut bridge.data, json!({"type":"ping"})).await;
    next_type(&mut bridge.data, "pong").await;
    let status: String = sqlx::query_scalar(
        "SELECT card->>'status' FROM interaction_cards WHERE external_request_id=$1",
    )
    .bind(url.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(status, "completed");
    let mut late_form = form.clone();
    let auth = Uuid::new_v4();
    form["type"] = json!("auth_required");
    form["client_msg_id"] = json!(Uuid::new_v4());
    form["request_id"] = json!(auth);
    form["methods"] = json!([{"method_id":"device","name":"Device"}]);
    form["method_id"] = json!("device");
    send(&mut bridge.data, form.clone()).await;
    let ack = next_type(&mut bridge.data, "send_ack").await;
    assert_eq!(ack["ok"], true, "{ack}");
    let result = fixture
        .post(
            &format!("/channels/{}/auth-required/{auth}/ack", fixture.channel),
            json!({"action":"retry","method_id":"device"}),
        )
        .await;
    assert_eq!(result["delivery_state"], "delivered");
    let reply = next_type(&mut bridge.control, "auth_acknowledged").await;
    assert_eq!(reply["method_id"], "device");

    // Both non-permission endpoints publish the stored expiry even though
    // the HTTP response is a conflict. No submitted value reaches the card.
    for (frame, route, action, answer) in [
        (
            &mut late_form,
            "elicitations",
            "resolve",
            json!({"action":"accept","content":{"label":"late-private-answer"}}),
        ),
        (
            &mut form,
            "auth-required",
            "ack",
            json!({"action":"retry","method_id":"device"}),
        ),
    ] {
        let id = Uuid::new_v4();
        frame["request_id"] = json!(id);
        frame["client_msg_id"] = json!(Uuid::new_v4());
        send(&mut bridge.data, frame.clone()).await;
        assert_eq!(next_type(&mut bridge.data, "send_ack").await["ok"], true);
        let mut viewer = fixture.subscribe().await;
        sqlx::query("UPDATE interactions SET expires_at=now()-interval '1 second' WHERE external_request_id=$1")
            .bind(id.to_string()).execute(&db).await.unwrap();
        let response = fixture
            .client
            .post(format!(
                "{}/api/v1/channels/{}/{route}/{id}/{action}",
                fixture.base, fixture.channel
            ))
            .bearer_auth(&fixture.token)
            .json(&answer)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let wire = next_type(&mut viewer, "message").await;
        let card = &wire["data"]["content_data"];
        assert_eq!(card["request_id"], id.to_string());
        assert_eq!(card["interaction_state"], "expired");
        assert!(!card.to_string().contains("late-private-answer"));
    }
}

#[cfg(unix)]
#[path = "support/scratch_database.rs"]
mod scratch_database;

#[cfg(unix)]
#[path = "support/connector_recovery.rs"]
mod connector_recovery;

#[cfg(unix)]
#[tokio::test]
#[ignore = "set CHEERS_CONNECTOR_SMOKE_BINARY and provide Python 3; no external provider"]
async fn connector_crash_before_acceptance_keeps_auto_target_after_primary_promotion() {
    connector_recovery::auto_target_after_primary_promotion(false).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "set CHEERS_CONNECTOR_SMOKE_BINARY and provide Python 3; no external provider"]
async fn connector_crash_after_acceptance_keeps_auto_target_after_primary_promotion() {
    connector_recovery::auto_target_after_primary_promotion(true).await;
}

#[cfg(unix)]
#[sqlx::test]
#[ignore = "set CHEERS_CONNECTOR_SMOKE_BINARY and provide Python 3"]
async fn connector_crash_after_acceptance_never_reexecutes(db: PgPool) {
    connector_recovery::after_acceptance(&db).await;
}

#[cfg(unix)]
#[sqlx::test]
#[ignore = "set CHEERS_CONNECTOR_SMOKE_BINARY and provide Python 3"]
async fn connector_crash_replays_only_unacknowledged_results_in_scope(db: PgPool) {
    connector_recovery::terminal_recovery(&db).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "set CHEERS_CONNECTOR_SMOKE_BINARY and provide Python 3; no external provider"]
async fn v2_submission_replay_preserves_one_connector_execution() {
    use futures_util::FutureExt;
    let root = std::env::var("DATABASE_URL").expect("isolated local PostgreSQL connection");
    let admin = PgPool::connect(&root).await.unwrap();
    let name = format!("cheers_feat_session_replay_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    let mut url = url::Url::parse(&root).unwrap();
    url.set_path(&name);
    let db = PgPool::connect(url.as_str()).await.unwrap();
    let result = std::panic::AssertUnwindSafe(async {
        sqlx::migrate!().run(&db).await.unwrap();
        connector_recovery::submission_replay(&db).await;
    })
    .catch_unwind()
    .await;
    db.close().await;
    scratch_database::drop_scratch_database(&admin, &name)
        .await
        .unwrap();
    admin.close().await;
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}
