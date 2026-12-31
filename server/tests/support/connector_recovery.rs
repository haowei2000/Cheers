//! REC-01. The test owns a real gateway and connector. Hold individual frames
//! on loopback to crash at deterministic boundaries without production hooks.
//! The ACP child is a local fixture whose journal counts prompt calls.
//! The default fixture never calls an external model. Explicit provider
//! acceptance may select a reviewed local ACP script through the opt-in below.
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
    process_group: u32,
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
        let agent = match env::var_os("CHEERS_CONNECTOR_RECOVERY_AGENT_SCRIPT") {
            Some(path) => {
                fs::read_to_string(path).expect("explicit recovery acceptance ACP script")
            }
            None => AGENT.to_owned(),
        };
        fs::write(root.join("agent.py"), agent).unwrap();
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
        self.start_mode(account, host, credential, hold, false)
            .await
    }

    async fn start_mode(
        &self,
        account: &str,
        host: Uuid,
        credential: &str,
        hold: bool,
        recovering: bool,
    ) -> Run {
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
        let mut command = Command::new(binary);
        command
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
            .stderr(log);
        use std::os::unix::process::CommandExt;
        command.as_std_mut().process_group(0);
        let mut process = command.spawn().unwrap();
        let process_group = process.id().unwrap();
        let connect = async {
            let (mut control, mut upstream) = self.handshake("control", host).await;
            let ready = next_type(&mut control, "ready").await;
            send(&mut upstream, ready).await;
            if !recovering {
                assert_no_task_before_pong(&mut upstream).await;
            }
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
            process_group,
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

    async fn recovering_original(&self) -> Run {
        // A pending offer may arrive immediately after Ready. Leave it queued
        // for the recovery assertion instead of requiring a fresh-send barrier.
        self.start_mode(
            "original",
            self.fixture.bot.host,
            &self.fixture.bot.credential,
            false,
            true,
        )
        .await
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // Only this fixture's owned group, including its ACP children.
        let _ = std::process::Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", self.process_group)])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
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

/// D-043.5 at the actual Connector boundary. Each caller has its own sqlx DB.
/// CHEERS_D043_AUTO_REQUEST replays a fresh synthetic client capture through
/// both boundaries. UI tests separately verify selection and reading position.
pub(super) async fn auto_target_after_primary_promotion(accepted: bool) {
    use futures_util::FutureExt;
    let root = env::var("DATABASE_URL").expect("isolated PostgreSQL connection");
    let prefix =
        env::var("CHEERS_TEST_DB_PREFIX").unwrap_or_else(|_| "cheers_connector_recovery".into());
    assert!(!prefix.is_empty() && prefix.len() <= 40);
    assert!(prefix
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
    let suffix = Uuid::new_v4().simple().to_string();
    let name = format!("{prefix}_{}", &suffix[..16]);
    let admin = PgPool::connect(&root).await.unwrap();
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    let mut url = url::Url::parse(&root).unwrap();
    url.set_path(&name);
    let db = PgPool::connect(url.as_str()).await.unwrap();
    let result = std::panic::AssertUnwindSafe(async {
        sqlx::migrate!().run(&db).await.unwrap();
        check_auto_target_after_primary_promotion(&db, accepted).await;
    })
    .catch_unwind()
    .await;
    db.close().await;
    // pg_stat_activity also includes maintenance workers. Use PostgreSQL's
    // own exclusive check, like the v2 replay fixture. A live client still
    // fails the test, and no other connection is forcibly terminated.
    timeout(
        Duration::from_secs(5),
        sqlx::query(&format!("DROP DATABASE {name}")).execute(&admin),
    )
    .await
    .expect("timed out dropping the owned Connector database")
    .expect("could not drop the owned Connector database");
    admin.close().await;
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

async fn check_auto_target_after_primary_promotion(db: &PgPool, accepted: bool) {
    let h = Harness::new(db).await;
    let f = &h.fixture;
    if env::var_os("CHEERS_CONNECTOR_RECOVERY_AGENT_SCRIPT").is_some() {
        let provider = env::var("CHEERS_CONNECTOR_RECOVERY_PROVIDER_NAME")
            .expect("explicit provider acceptance requires its disclosure name");
        assert!(!provider.trim().is_empty());
        sqlx::query("UPDATE bots SET external_processor=TRUE,processor_name=$2,processor_data_use='Synthetic coding acceptance prompt',processor_policy_version='1' WHERE bot_id=$1")
            .bind(f.bot.id.to_string()).bind(provider).execute(db).await.unwrap();
        f.post(
            &format!("/channels/{}/bots/{}/ai-consent", f.channel, f.bot.id),
            json!({"policy_version":"1"}),
        )
        .await;
    }
    let workspace = h.root.join("workspace");
    let original = sessions::ensure_primary_session_workspace(
        db,
        f.bot.id,
        &f.bot.id.to_string(),
        &f.channel.to_string(),
        workspace.to_str(),
        &[],
    )
    .await
    .unwrap();
    let promoted = sessions::create_channel_session(
        db,
        f.bot.id,
        &f.bot.id.to_string(),
        &f.channel.to_string(),
        workspace.to_str(),
        &[],
    )
    .await
    .unwrap();
    let mut first = h.original(false).await;
    let mut bytes = Uuid::new_v4().into_bytes();
    bytes[..6].copy_from_slice(&chrono::Utc::now().timestamp_millis().to_be_bytes()[2..]);
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    // Omit session_id: admission must select the then-primary B in Auto.
    let input = json!({"submission_id":Uuid::from_bytes(bytes),
        "text":{"content":"D-043.5 admitted Auto target B"},"mention_ids":[f.bot.id]});
    let endpoint = format!("{}/api/v2/channels/{}/messages", f.base, f.channel);
    let payload = if let Some(path) = env::var_os("CHEERS_D043_AUTO_REQUEST") {
        assert!(env::var_os("CHEERS_CONNECTOR_RECOVERY_AGENT_SCRIPT").is_none());
        let bytes = fs::read(path).expect("read the synthetic UI submission");
        let captured: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(captured["text"]["content"], input["text"]["content"]);
        assert!(captured.get("session_id").is_none());
        assert!(captured.get("mention_ids").is_none());
        sqlx::query("UPDATE channels SET default_bot_id=$1 WHERE channel_id=$2")
            .bind(f.bot.id.to_string())
            .bind(f.channel.to_string())
            .execute(db)
            .await
            .unwrap();
        bytes
    } else {
        serde_json::to_vec(&input).unwrap()
    };
    let response = f
        .client
        .post(&endpoint)
        .bearer_auth(&f.token)
        .header("content-type", "application/json")
        .body(payload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let receipt: Value = response.json().await.unwrap();
    let task = next_type(&mut first.gateway.control, "task").await;
    assert_eq!(receipt["accepted_targets"].as_array().unwrap().len(), 1);
    assert_eq!(
        receipt["accepted_targets"][0]["session_id"],
        original.session_id.to_string()
    );
    assert_eq!(task["session_id"], original.session_id.to_string());
    assert_eq!(task["provider_session_key"], original.provider_session_key);
    let completed = if accepted {
        let grant = first.offer(&task, "granted").await;
        let terminal =
            next_type_with_timeout(&mut first.connector.data, "done", Duration::from_secs(120))
                .await;
        assert_eq!(terminal["execution"]["execution_id"], grant["execution_id"]);
        Some((grant, terminal))
    } else {
        assert!(ledger(db, &task).await["execution_id"].is_null());
        assert_eq!(h.prompts(), 0);
        None
    };
    first.crash().await;
    // Promote from a second authenticated client, through the same endpoint as the UI.
    let other = Client::new();
    let login = other
        .post(format!("{}/api/v1/auth/login", f.base))
        .json(&json!({"login":"task-acceptance-admin","password":f.password}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let promotion = other
        .post(format!(
            "{}/api/v1/channels/{}/bots/{}/sessions/{}/primary",
            f.base, f.channel, f.bot.id, promoted.session_id
        ))
        .bearer_auth(login["access_token"].as_str().unwrap())
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(promotion.status(), StatusCode::OK);
    if !accepted {
        // Age only this owned intent so production recovery becomes eligible.
        age_unaccepted_intent(db, &task).await;
    }
    let mut recovered = h.recovering_original().await;
    let (grant, terminal) = if let Some((grant, terminal)) = completed {
        let replay = next_type(&mut recovered.connector.data, "done").await;
        assert_eq!(
            replay, terminal,
            "accepted work replays its exact terminal frame"
        );
        (grant, replay)
    } else {
        let offer = next_recovered_task(&mut recovered.gateway.control).await;
        assert_eq!(
            offer, task,
            "the production recovery worker must keep the frozen target"
        );
        let grant = recovered.offer(&offer, "granted").await;
        let terminal = next_type_with_timeout(
            &mut recovered.connector.data,
            "done",
            Duration::from_secs(120),
        )
        .await;
        (grant, terminal)
    };
    assert_eq!(terminal["execution"]["execution_id"], grant["execution_id"]);
    let ack = terminal_ack(&mut recovered.gateway.data, &terminal).await;
    assert_eq!(ack["ok"], true);
    send(&mut recovered.connector.data, ack).await;
    timeout(Duration::from_secs(5), async {
        while !h.pending().is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let response = f
        .client
        .post(&endpoint)
        .bearer_auth(&f.token)
        .header("content-type", "application/json")
        .body(payload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap(), receipt);
    assert_no_task_for(&mut recovered.gateway.control, Duration::from_secs(1)).await;
    let run = ledger(db, &task).await;
    assert_eq!(run["status"], "completed");
    assert_eq!(run["session_id"], original.session_id.to_string());
    assert_eq!(run["execution_id"], grant["execution_id"]);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_runs WHERE trigger_msg_id=$1")
        .bind(receipt["message_id"].as_str().unwrap())
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(
        h.prompts(),
        1,
        "Primary promotion and replay cannot start a second ACP prompt"
    );
    assert_eq!(
        sessions::resolve_primary_session(db, f.bot.id, &f.channel.to_string())
            .await
            .unwrap()
            .unwrap()
            .0,
        promoted.session_id
    );
    recovered.crash().await;
    eprintln!("D-043.5 Connector accepted={accepted}: frozen Session B, current Primary A, one Turn/execution/prompt");
}

pub(super) async fn submission_replay(db: &PgPool) {
    let h = Harness::new(db).await;
    let f = &h.fixture;
    sqlx::query("UPDATE bots SET external_processor=TRUE,processor_name='Local ACP fixture',processor_privacy_url='https://example.test/privacy',processor_data_use='Synthetic local acceptance prompt',processor_policy_version='1' WHERE bot_id=$1")
        .bind(f.bot.id.to_string()).execute(db).await.unwrap();
    f.post(
        &format!("/channels/{}/bots/{}/ai-consent", f.channel, f.bot.id),
        json!({"policy_version":"1"}),
    )
    .await;
    let recipient = Uuid::new_v4();
    let login = format!("retry-recipient-{recipient}");
    sqlx::query("INSERT INTO users(user_id,username,password_hash,role) SELECT $1,$2,password_hash,'member' FROM users WHERE user_id=$3")
        .bind(recipient.to_string()).bind(&login).bind(f.user.to_string()).execute(db).await.unwrap();
    sqlx::query("INSERT INTO workspace_memberships(workspace_id,user_id,role,status) SELECT workspace_id,$2,'member','active' FROM channels WHERE channel_id=$1")
        .bind(f.channel.to_string()).bind(recipient.to_string()).execute(db).await.unwrap();
    sqlx::query("INSERT INTO channel_memberships(channel_id,member_id,member_type,role) VALUES($1,$2,'user','member')")
        .bind(f.channel.to_string()).bind(recipient.to_string()).execute(db).await.unwrap();
    let auth: Value = f
        .client
        .post(format!("{}/api/v1/auth/login", f.base))
        .json(&json!({"login":login,"password":f.password}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let (mut viewer, _) = connect_async(format!("{}/ws", f.base.replacen("http:", "ws:", 1)))
        .await
        .unwrap();
    send(
        &mut viewer,
        json!({"type":"auth","token":auth["access_token"]}),
    )
    .await;
    next_type(&mut viewer, "auth_ok").await;
    send(
        &mut viewer,
        json!({"type":"subscribe","channel_id":f.channel}),
    )
    .await;
    next_type(&mut viewer, "subscribed").await;
    let mut first = h.original(false).await;
    let endpoint = format!("{}/api/v2/channels/{}/messages", f.base, f.channel);
    let mut bytes = Uuid::new_v4().into_bytes();
    bytes[..6].copy_from_slice(&chrono::Utc::now().timestamp_millis().to_be_bytes()[2..]);
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let input = json!({"submission_id":Uuid::from_bytes(bytes),"text":{"content":"V2 connector recovery acceptance"},"mention_ids":[f.bot.id,recipient]});
    let response = f
        .client
        .post(&endpoint)
        .bearer_auth(&f.token)
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let receipt: Value = response.json().await.unwrap();
    assert_eq!(receipt["accepted_targets"].as_array().unwrap().len(), 1);
    let task = next_type(&mut first.gateway.control, "task").await;
    let grant = first.offer(&task, "granted").await;
    let replayed = futures_util::future::join_all((0..8).map(|_| async {
        let response = f
            .client
            .post(&endpoint)
            .bearer_auth(&f.token)
            .json(&input)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        response.json::<Value>().await.unwrap()
    }))
    .await;
    assert!(replayed.iter().all(|value| value == &receipt));
    for (field, value) in [
        ("session_id", json!(Uuid::new_v4())),
        ("turn_permissions", json!({"entries":{"filesystem":"read"}})),
    ] {
        let mut changed = input.clone();
        changed[field] = value;
        let response = f
            .client
            .post(&endpoint)
            .bearer_auth(&f.token)
            .json(&changed)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"]["code"],
            "IDEMPOTENCY_CONFLICT"
        );
    }
    let notice = next_type(&mut viewer, "notification").await;
    assert_eq!(notice["data"]["msg_id"], receipt["message_id"]);
    assert_eq!(notice["data"]["kind"], "mention");
    let terminal =
        next_type_with_timeout(&mut first.connector.data, "done", Duration::from_secs(120)).await;
    assert_eq!(terminal["content"], "REC-01 result");
    assert_eq!(terminal["execution"]["execution_id"], grant["execution_id"]);
    first.crash().await; // Provider finished; result is durable but not yet committed upstream.
    assert_eq!(h.prompts(), 1);
    assert_eq!(h.pending().as_slice(), std::slice::from_ref(&terminal));
    let mut replay = h.original(false).await;
    let resent = next_type(&mut replay.connector.data, "done").await;
    assert_eq!(resent, terminal);
    let ack = terminal_ack(&mut replay.gateway.data, &resent).await;
    assert_eq!(ack["ok"], true);
    send(&mut replay.connector.data, ack).await;
    timeout(Duration::from_secs(5), async {
        while !h.pending().is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let response = f
        .client
        .post(&endpoint)
        .bearer_auth(&f.token)
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap(), receipt);
    assert_no_task_for(&mut replay.gateway.control, Duration::from_secs(1)).await;
    assert!(
        timeout(
            Duration::from_millis(500),
            next_type(&mut viewer, "notification")
        )
        .await
        .is_err(),
        "retry must not produce another recipient notification"
    );
    let run = ledger(db, &task).await;
    assert_eq!(run["status"], "completed");
    assert_eq!(run["execution_id"], grant["execution_id"]);
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM message_submissions WHERE account_id=$1 AND submission_id=$2),(SELECT count(*) FROM bot_runs WHERE trigger_msg_id=$3),(SELECT count(*) FROM background_jobs WHERE idempotency_key=$4)")
        .bind(f.user.to_string()).bind(input["submission_id"].as_str().unwrap()).bind(receipt["message_id"].as_str().unwrap())
        .bind(format!("v2-message:{}",receipt["message_id"].as_str().unwrap())).fetch_one(db).await.unwrap();
    assert_eq!(counts, (1, 1, 1));
    assert_eq!(
        h.prompts(),
        1,
        "connector restart and submission replay cannot prompt the ACP fixture twice"
    );
    replay.crash().await;
    sqlx::query("DELETE FROM channel_memberships WHERE channel_id=$1 AND member_id=$2 AND member_type='user'")
        .bind(f.channel.to_string()).bind(f.user.to_string()).execute(db).await.unwrap();
    let lookup = format!(
        "{}/api/v2/channels/{}/submissions/{}",
        f.base,
        f.channel,
        input["submission_id"].as_str().unwrap()
    );
    assert_eq!(
        f.client
            .get(lookup)
            .bearer_auth(&f.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert!(!f
        .client
        .post(&endpoint)
        .bearer_auth(&f.token)
        .json(&input)
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    eprintln!("V2 connector acceptance: one local ACP prompt, receipt, Turn, notification job and recipient notice; terminal replay and revoked access verified");
}
