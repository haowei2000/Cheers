//! A deterministic external Agent protocol peer; never starts an LLM/provider.
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
use uuid::Uuid;

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

pub struct BrowserAgent(Option<tokio::task::JoinHandle<Value>>);
impl Drop for BrowserAgent {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}
impl BrowserAgent {
    pub fn start(db: PgPool, base: String, login: String, name: String) -> Self {
        Self(Some(tokio::spawn(async move {
            tokio::time::timeout(Duration::from_secs(360), run(db, base, login, name))
                .await
                .expect("browser must deliver a real message to the scripted Agent")
        })))
    }
    pub async fn finish(mut self) -> Value {
        self.0
            .take()
            .unwrap()
            .await
            .expect("scripted Agent completed")
    }
}
async fn send(socket: &mut Socket, value: Value) {
    socket.send(Message::Text(value.to_string())).await.unwrap();
}
async fn next(socket: &mut Socket, expected: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            match socket
                .next()
                .await
                .expect("Agent stream remains open")
                .unwrap()
            {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["type"] == expected {
                        return value;
                    }
                    assert_ne!(value["type"], "error", "Agent protocol error");
                }
                Message::Ping(bytes) => socket.send(Message::Pong(bytes)).await.unwrap(),
                Message::Close(_) => panic!("Agent stream closed before expected frame"),
                _ => {}
            }
        }
    })
    .await
    .expect("Agent frame deadline")
}
async fn run(db: PgPool, base: String, login: String, name: String) -> Value {
    // The browser creates the ordinary user, Personal membership and channel.
    // Only the local Agent/Host fixture is seeded; no user authority is changed.
    let (channel, owner): (String, String) = loop {
        let found = sqlx::query_as("SELECT c.channel_id,w.owner_user_id FROM channels c JOIN workspaces w ON w.workspace_id=c.workspace_id JOIN users u ON u.user_id=w.owner_user_id WHERE u.username=$1 AND c.type='private' AND w.kind='personal' LIMIT 1")
            .bind(&login).fetch_optional(&db).await.unwrap();
        if let Some(found) = found {
            break found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let bot = Uuid::new_v4().to_string();
    let host = Uuid::new_v4().to_string();
    let credential = server::infra::crypto::generate_host_credential();
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("INSERT INTO bots(bot_id,username,created_by,external_processor,binding_config) VALUES($1,$2,$3,FALSE,$4)")
        .bind(&bot).bind(&name).bind(&owner).bind(json!({"acp_security":{"require_capability":false}}))
        .execute(&mut *transaction).await.unwrap();
    sqlx::query("INSERT INTO channel_memberships(channel_id,member_id,member_type,role) VALUES($1,$2,'bot','member')")
        .bind(&channel).bind(&bot).execute(&mut *transaction).await.unwrap();
    sqlx::query("INSERT INTO hosts(host_id,owner_user_id,device_name,credential_hash) VALUES($1,$2,'Browser protocol fixture',$3)")
        .bind(&host).bind(&owner).bind(server::infra::crypto::hash_host_credential(&credential))
        .execute(&mut *transaction).await.unwrap();
    sqlx::query(
        "INSERT INTO bot_host_bindings(binding_id,bot_id,host_id,status) VALUES($1,$2,$3,'active')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&bot)
    .bind(&host)
    .execute(&mut *transaction)
    .await
    .unwrap();
    transaction.commit().await.unwrap();
    let ws = base.replacen("http:", "ws:", 1);
    let (mut control, _) = connect_async(format!("{ws}/ws/agent-bridge/control"))
        .await
        .unwrap();
    send(
        &mut control,
        json!({"type":"auth","token":credential,"bridge_protocol_version":1}),
    )
    .await;
    assert_eq!(next(&mut control, "hello").await["bot_id"], bot);
    let (mut data, _) = connect_async(format!("{ws}/ws/agent-bridge/data"))
        .await
        .unwrap();
    send(
        &mut data,
        json!({"type":"auth","token":credential,"bridge_protocol_version":1}),
    )
    .await;
    assert_eq!(next(&mut data, "hello").await["bot_id"], bot);
    send(&mut control, json!({"type":"ready","v":1,"connector_capabilities":{"task_acceptance":true,"terminal_replay":true}})).await;
    let task = next(&mut control, "task").await;
    assert_eq!(task["channel_id"], channel);
    assert_eq!(task["acceptance_required"], true);
    let execution = Uuid::new_v4();
    send(&mut control, json!({"type":"task_accept","v":1,"task_id":task["task_id"],"placeholder_msg_id":task["placeholder_msg_id"],"channel_id":channel,"execution_id":execution})).await;
    let acceptance = next(&mut control, "task_acceptance").await;
    assert_eq!(acceptance["status"], "granted");
    assert_eq!(acceptance["execution_id"], execution.to_string());
    let terminal_id = Uuid::new_v4();
    send(&mut data, json!({"type":"done","v":1,"client_msg_id":terminal_id,"msg_id":task["placeholder_msg_id"],"content":"Browser Agent result","execution":{"task_id":task["task_id"],"execution_id":execution,"channel_id":channel},"provider_session_key":task["provider_session_key"],"session_id":task["session_id"]})).await;
    let ack = next(&mut data, "terminal_ack").await;
    assert_eq!(ack["ok"], true, "terminal result must commit");
    assert_eq!(ack["client_msg_id"], terminal_id.to_string());
    json!({"bot":bot,"channel":channel,"task":task["task_id"],"placeholder":task["placeholder_msg_id"],"session":task["session_id"],"execution":execution})
}
