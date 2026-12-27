//! REC-01. The test owns a real gateway and connector. Hold individual frames
//! on loopback to crash at deterministic boundaries without production hooks.
//! The only ACP child is a local fixture whose journal counts prompt calls.
use super::*;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    time::{sleep, timeout},
};
use tokio_tungstenite::accept_async;

const AGENT: &str = r#"
import json, sys
for line in sys.stdin:
    call = json.loads(line)
    if "id" not in call:
        continue
    method = call.get("method")
    if method == "initialize":
        result = {"protocolVersion": 1, "agentCapabilities": {"mcpCapabilities": {"http": True}}}
    elif method == "session/new":
        result = {"sessionId": "fixture-session"}
    elif method == "session/prompt":
        with open(sys.argv[1], "a", encoding="utf-8") as journal:
            journal.write("prompt\n")
        if sys.argv[2] == "hold":
            continue
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{
            "sessionId":"fixture-session","update":{"sessionUpdate":"agent_message_chunk",
            "content":{"type":"text","text":"REC-01 result"}}}}), flush=True)
        result = {"stopReason": "end_turn"}
    else:
        print(json.dumps({"jsonrpc":"2.0","id":call["id"],"error":{"code":-32601,"message":"Unsupported"}}),flush=True)
        continue
    print(json.dumps({"jsonrpc":"2.0","id":call["id"],"result":result}),flush=True)
"#;

struct Harness {
    root: PathBuf,
    listener: TcpListener,
    fixture: Fixture,
}

struct Run {
    process: Child,
    connector: Bridge,
    gateway: Bridge,
}

impl Harness {
    async fn new(db: &PgPool) -> Self {
        let fixture = Fixture::start(db).await;
        // TestGateway owns and removes this unique directory on drop.
        let root = fixture
            .gateway
            .as_ref()
            .unwrap()
            .log_path()
            .with_file_name("connector");
        fs::create_dir_all(root.join("workspace")).unwrap();
        fs::write(root.join("agent.py"), AGENT).unwrap();
        Self {
            root,
            fixture,
            listener: TcpListener::bind("127.0.0.1:0").await.unwrap(),
        }
    }

    fn prompts(&self) -> usize {
        fs::read_to_string(self.root.join("calls"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn pending(&self) -> Vec<Value> {
        let root = self.root.join("state.json.terminal-outbox");
        if !root.exists() {
            return vec![];
        }
        fs::read_dir(root)
            .unwrap()
            .flat_map(|scope| fs::read_dir(scope.unwrap().path()).unwrap())
            .map(|file| file.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter_map(|path| match fs::read(path) {
                // Receipt processing may unlink a record after read_dir.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                contents => Some(
                    serde_json::from_slice::<Value>(&contents.unwrap()).unwrap()["frame"].clone(),
                ),
            })
            .collect()
    }

    async fn handshake(&self, stream: &str, host: Uuid) -> (Socket, Socket) {
        let (tcp, peer) = self.listener.accept().await.unwrap();
        assert!(peer.ip().is_loopback());
        let mut connector = accept_async(MaybeTlsStream::Plain(tcp)).await.unwrap();
        let auth = next_type(&mut connector, "auth").await;
        let origin = self.fixture.base.replacen("http:", "ws:", 1);
        let (mut gateway, _) = connect_async(format!("{origin}/ws/agent-bridge/{stream}"))
            .await
            .unwrap();
        send(&mut gateway, auth).await;
        let mut hello = next_type(&mut gateway, "hello").await;
        assert_eq!(hello["bot_id"], self.fixture.bot.id.to_string());
        assert_eq!(hello["host_id"], host.to_string());
        if stream == "control" {
            // Keep every possible MCP request inside the test gateway.
            hello["mcp_url"] = json!(format!("{}/mcp", self.fixture.base));
        }
        send(&mut connector, hello).await;
        (connector, gateway)
    }

    async fn start(&self, account: &str, host: Uuid, credential: &str, hold: bool) -> Run {
        let binary = Path::new(
            &env::var_os("CHEERS_CONNECTOR_SMOKE_BINARY").expect("build cce-acp-connector first"),
        )
        .canonicalize()
        .unwrap();
        let python = env::split_paths(&env::var_os("PATH").unwrap())
            .map(|p| p.join("python3"))
            .find(|p| p.is_file())
            .expect("Python 3")
            .canonicalize()
            .unwrap();
        let address = self.listener.local_addr().unwrap();
        let mode = if hold { "hold" } else { "finish" };
        let root = &self.root;
        let args = json!(["-I", "-u", root.join("agent.py"), root.join("calls"), mode]);
        fs::write(
            root.join("test.toml"),
            format!(
                r#"
version = 1
[daemon]
state_path = "state.json"
[accounts.{account}.bridge]
control_url = "ws://{address}/ws/agent-bridge/control"
data_url = "ws://{address}/ws/agent-bridge/data"
host_credential_env = "TEST_HOST_CREDENTIAL"
heartbeat_interval_ms = 1000
[accounts.{account}.adapter]
type = "stdio"
command = {python}
args = {args}
[accounts.{account}.policy.workspace]
default_cwd = "workspace"
allowed_roots = ["workspace"]
"#,
                python = json!(python)
            ),
        )
        .unwrap();
        let log = fs::File::create(root.join("connector.log")).unwrap();
        let mut process = Command::new(binary)
            .args(["--config", "test.toml", "run"])
            .env_clear()
            .env("HOME", root)
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", root)
            .env("CHEERS_ACP_HOME", root)
            .env("CHEERS_ACP_DAEMON", "1")
            .env("CHEERS_ACP_NO_SELF_UPDATE", "1")
            .env("TEST_HOST_CREDENTIAL", credential)
            .current_dir(root)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        let connect = async {
            let (mut control, mut upstream) = self.handshake("control", host).await;
            let ready = next_type(&mut control, "ready").await;
            send(&mut upstream, ready).await;
            assert_no_task_before_pong(&mut upstream).await;
            let (data, upstream_data) = self.handshake("data", host).await;
            (
                Bridge { control, data },
                Bridge {
                    control: upstream,
                    data: upstream_data,
                },
            )
        };
        let (connector, gateway) = tokio::select! {
            result = timeout(Duration::from_secs(20), connect) => result.expect("connector handshake timeout"),
            status = process.wait() => panic!("connector exited {status:?}: {}",
                fs::read_to_string(root.join("connector.log")).unwrap().replace(credential, "[redacted]")) ,
        };
        Run {
            process,
            connector,
            gateway,
        }
    }

    async fn original(&self, hold: bool) -> Run {
        self.start(
            "original",
            self.fixture.bot.host,
            &self.fixture.bot.credential,
            hold,
        )
        .await
    }
}

impl Run {
    async fn offer(&mut self, task: &Value, expected: &str) -> Value {
        send(&mut self.connector.control, task.clone()).await;
        let request = next_type(&mut self.connector.control, "task_accept").await;
        let reply = accept(&mut self.gateway.control, request, expected).await;
        send(&mut self.connector.control, reply.clone()).await;
        reply
    }

    async fn crash(mut self) {
        // Kill without shutdown hooks. The Python fixture exits on stdin EOF.
        self.process.kill().await.unwrap();
        assert!(!self.process.wait().await.unwrap().success());
    }
}

pub(super) async fn after_acceptance(db: &PgPool) {
    let mut h = Harness::new(db).await;
    let mut first = h.original(true).await;
    let task = h.fixture.dispatch(&mut first.gateway.control).await;
    let grant = first.offer(&task, "granted").await;
    timeout(Duration::from_secs(10), async {
        while h.prompts() == 0 {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the first prompt must have begun");
    first.crash().await;
    assert!(h.pending().is_empty());
    let mut restarted = h.original(true).await;
    // Even an explicit repetition of the frozen offer must consult the server.
    let denied = restarted.offer(&task, "owned").await;
    assert_ne!(denied["execution_id"], grant["execution_id"]);
    assert_no_task_for(&mut restarted.gateway.control, Duration::from_secs(1)).await;
    restarted.crash().await;
    let run = ledger(db, &task).await;
    assert_eq!(run["execution_id"], grant["execution_id"]);
    assert_eq!(run["status"], "accepted");
    assert!(run["terminal_committed_at"].is_null());
    assert_eq!(h.prompts(), 1);
    assert!(h.pending().is_empty());

    // Advance only this placeholder beyond the recovery grace period. A
    // gateway startup must reclaim it without creating a result or new grant.
    sqlx::query("UPDATE messages SET created_at=NOW()-INTERVAL '1 day' WHERE msg_id=$1")
        .bind(task["placeholder_msg_id"].as_str().unwrap())
        .execute(db)
        .await
        .unwrap();
    h.fixture.restart(db).await;
    timeout(Duration::from_secs(10), async {
        loop {
            let run = ledger(db, &task).await;
            if run["status"] == "failed" {
                assert_eq!(run["last_event_type"], "reclaimed");
                assert_eq!(run["execution_id"], grant["execution_id"]);
                assert!(run["terminal_committed_at"].is_null());
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("abandoned execution should be reclaimed");
}

pub(super) async fn terminal_recovery(db: &PgPool) {
    let h = Harness::new(db).await;
    let mut first = h.original(false).await;
    let task = h.fixture.dispatch(&mut first.gateway.control).await;
    let grant = first.offer(&task, "granted").await;
    let frame = next_type(&mut first.connector.data, "done").await;
    assert_eq!(frame["execution"]["execution_id"], grant["execution_id"]);
    assert_eq!(frame["content"], "REC-01 result");
    // Crash after publication, before the gateway receives the terminal frame.
    first.crash().await;
    assert!(ledger(db, &task).await["terminal_committed_at"].is_null());
    assert_eq!(h.pending().as_slice(), std::slice::from_ref(&frame));

    let f = &h.fixture;
    let account = h.start("other", f.bot.host, &f.bot.credential, false).await;
    no_replay(account).await;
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
    let host = h
        .start(
            "original",
            paired["host_id"].as_str().unwrap().parse().unwrap(),
            paired["credential"].as_str().unwrap(),
            false,
        )
        .await;
    no_replay(host).await;
    f.post(
        &format!("/me/hosts/{}/bindings", f.bot.host),
        json!({"bot_id":f.bot.id}),
    )
    .await;
    assert_eq!(h.pending().as_slice(), std::slice::from_ref(&frame));

    let mut replay = h.original(false).await;
    let resent = next_type(&mut replay.connector.data, "done").await;
    assert_eq!(resent, frame);
    let ack = terminal_ack(&mut replay.gateway.data, &resent).await;
    assert_eq!(ack["ok"], true, "{ack}");
    // Drop the committed ACK, then crash and restart once more.
    replay.crash().await;
    let receipt = ledger(db, &task).await;
    assert_eq!(receipt["terminal_client_msg_id"], frame["client_msg_id"]);
    assert!(receipt["terminal_committed_at"].is_string());
    assert_eq!(h.pending().as_slice(), std::slice::from_ref(&frame));

    let mut final_run = h.original(false).await;
    let duplicate = next_type(&mut final_run.connector.data, "done").await;
    assert_eq!(duplicate, frame);
    let ack = terminal_ack(&mut final_run.gateway.data, &duplicate).await;
    assert_eq!(ack["ok"], true, "{ack}");
    send(&mut final_run.connector.data, ack).await;
    timeout(Duration::from_secs(5), async {
        while !h.pending().is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("committed ACK must remove the record");
    final_run.crash().await;
    assert_eq!(ledger(db, &task).await, receipt);
    let messages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM messages WHERE channel_id=$1 AND sender_id=$2
          AND content='REC-01 result' AND NOT is_partial",
    )
    .bind(f.channel.to_string())
    .bind(f.bot.id.to_string())
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(messages, 1);
    assert_eq!(h.prompts(), 1);
}

async fn no_replay(mut run: Run) {
    // Longer than one full outbox rescan. A disconnected peer must not count
    // as a successful negative assertion.
    assert!(timeout(
        Duration::from_secs(6),
        next_type(&mut run.connector.data, "done")
    )
    .await
    .is_err());
    run.crash().await;
}
