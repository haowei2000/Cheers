//! Opt-in simulator/emulator → real Gateway → authenticated local Agent.
#![cfg(all(feature = "integration", unix))]
use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::StatusCode,
    response::Response,
    Router,
};
use futures_util::FutureExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::{
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    sync::watch,
};
use uuid::Uuid;
#[path = "support/browser_agent.rs"]
mod browser_agent;
#[path = "support/gateway.rs"]
mod gateway;

/// Separate cold XCTest bootstrap from the live Agent's bounded execution.
/// Retained watch values make an early readiness signal safe to observe later.
#[derive(Clone)]
struct ClientStartup {
    client_ready: watch::Sender<bool>,
    fixture_ready: watch::Sender<bool>,
}
impl Default for ClientStartup {
    fn default() -> Self {
        Self {
            client_ready: watch::channel(false).0,
            fixture_ready: watch::channel(false).0,
        }
    }
}
impl ClientStartup {
    async fn wait_for_client(&self) {
        let mut ready = self.client_ready.subscribe();
        ready
            .wait_for(|ready| *ready)
            .await
            .expect("client startup owner remains alive");
    }

    async fn announce_client_and_wait_for_fixture(&self) {
        self.client_ready.send_replace(true);
        let mut ready = self.fixture_ready.subscribe();
        ready
            .wait_for(|ready| *ready)
            .await
            .expect("fixture startup owner remains alive");
    }

    fn release_client(&self) {
        self.fixture_ready.send_replace(true);
    }
}

#[derive(Clone)]
struct FaultProxy {
    base: String,
    http: reqwest::Client,
    release: Arc<AtomicBool>,
    posts: Arc<AtomicUsize>,
    startup: ClientStartup,
}
async fn proxy(State(state): State<FaultProxy>, request: Request) -> Response {
    let path = request.uri().path().to_string();
    if path == "/__native_test/probe" && request.method() == "GET" {
        return Response::new(Body::from("cheers-native-probe"));
    }
    if path == "/__native_test/client_ready" && request.method() == "POST" {
        state.startup.announce_client_and_wait_for_fixture().await;
        return Response::new(Body::from("ready"));
    }
    if path == "/__native_test/release_receipt" && request.method() == "POST" {
        state.release.store(true, Ordering::SeqCst);
        return Response::new(Body::from("released"));
    }
    if !path.starts_with("/api/v1/") && !path.starts_with("/api/v2/") {
        return Response::builder().status(404).body(Body::empty()).unwrap();
    }
    if path.contains("/submissions/") && !state.release.load(Ordering::SeqCst) {
        return Response::builder()
            .status(503)
            .body(Body::from("fixture connection unavailable"))
            .unwrap();
    }
    let is_send =
        request.method() == "POST" && path.starts_with("/api/v2/") && path.ends_with("/messages");
    let url = format!("{}{}", state.base, request.uri());
    let method = request.method().clone();
    let mut headers = request.headers().clone();
    for name in ["host", "connection", "content-length"] {
        headers.remove(name);
    }
    let bytes = to_bytes(request.into_body(), 1024 * 1024).await.unwrap();
    let response = state
        .http
        .request(method, url)
        .headers(headers)
        .body(bytes)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let content_type = response.headers().get("content-type").cloned();
    let body = response.bytes().await.unwrap();
    if is_send {
        state.posts.fetch_add(1, Ordering::SeqCst);
        assert_eq!(
            status,
            StatusCode::CREATED,
            "the real Gateway must commit before fault injection"
        );
        return Response::builder()
            .status(503)
            .body(Body::from("fixture discarded the committed response"))
            .unwrap();
    }
    let mut result = Response::builder().status(status);
    if let Some(value) = content_type {
        result = result.header("content-type", value);
    }
    result.body(Body::from(body)).unwrap()
}
struct OwnedClient {
    child: Child,
    group: u32,
}
impl Drop for OwnedClient {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", self.group)])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[tokio::test]
async fn fault_proxy_forwards_once_and_never_fabricates_receipt_proof() {
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let received = calls.clone();
    let upstream = Router::new().fallback(move |request: Request| {
        let received = received.clone();
        async move {
            assert_eq!(
                request.headers()["authorization"],
                "Bearer synthetic-fixture"
            );
            let send = request.method() == "POST";
            let bytes = to_bytes(request.into_body(), 1024).await.unwrap();
            received.lock().unwrap().push(bytes);
            Response::builder()
                .status(if send { 201 } else { 200 })
                .body(Body::from("proof-from-upstream"))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let backend = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let fault = FaultProxy {
        base,
        http: reqwest::Client::new(),
        release: Arc::new(AtomicBool::new(false)),
        posts: Arc::new(AtomicUsize::new(0)),
        startup: ClientStartup::default(),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(proxy).with_state(fault.clone());
    let forwarding = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let probe = client
        .get(format!("{address}/__native_test/probe"))
        .send()
        .await
        .unwrap();
    assert_eq!(probe.status(), StatusCode::OK);
    assert_eq!(probe.text().await.unwrap(), "cheers-native-probe");
    assert!(calls.lock().unwrap().is_empty());
    let response = client
        .post(format!("{address}/api/v2/channels/c/messages"))
        .bearer_auth("synthetic-fixture")
        .body("immutable-payload")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["immutable-payload".as_bytes()]
    );
    let lookup = format!("{address}/api/v2/channels/c/submissions/original");
    assert_eq!(
        client
            .get(&lookup)
            .bearer_auth("synthetic-fixture")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(calls.lock().unwrap().len(), 1);
    client
        .post(format!("{address}/__native_test/release_receipt"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let proof = client
        .get(lookup)
        .bearer_auth("synthetic-fixture")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(proof, "proof-from-upstream");
    assert_eq!(calls.lock().unwrap().len(), 2);
    assert_eq!(fault.posts.load(Ordering::SeqCst), 1);
    // The control handshake waits for fixture setup, never forwards upstream,
    // and cannot manufacture receipt or dispatch proof.
    let readiness_client = client.clone();
    let readiness_url = format!("{address}/__native_test/client_ready");
    let readiness =
        tokio::spawn(async move { readiness_client.post(readiness_url).send().await.unwrap() });
    tokio::time::timeout(Duration::from_secs(5), fault.startup.wait_for_client())
        .await
        .unwrap();
    assert!(!readiness.is_finished());
    assert_eq!(calls.lock().unwrap().len(), 2);
    assert_eq!(fault.posts.load(Ordering::SeqCst), 1);
    fault.startup.release_client();
    assert_eq!(readiness.await.unwrap().status(), StatusCode::OK);
    forwarding.abort();
    backend.abort();
}

#[tokio::test]
#[ignore = "requires CHEERS_NATIVE_CLIENT=android|ios and an available CI emulator/simulator"]
async fn native_ui_recovers_a_real_committed_submission() {
    let platform = std::env::var("CHEERS_NATIVE_CLIENT").expect("explicit native test platform");
    assert!(["android", "ios"].contains(&platform.as_str()));
    let root = std::env::var("DATABASE_URL").expect("isolated PostgreSQL connection");
    let admin = PgPool::connect(&root).await.unwrap();
    let mut url = url::Url::parse(&root).unwrap();
    let prefix = url.path().trim_start_matches('/');
    assert!(prefix
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_'));
    let name = format!(
        "cheers_{:.20}_{}",
        prefix.trim_start_matches("cheers_"),
        Uuid::new_v4().simple()
    );
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    url.set_path(&name);
    let db = PgPool::connect(url.as_str()).await.unwrap();
    let outcome=std::panic::AssertUnwindSafe(async {
        sqlx::migrate!().run(&db).await.unwrap();
        let password=Uuid::new_v4().to_string();
        let (gateway,base)=gateway::TestGateway::start(&db,"native-fixture-admin",&password).await;
        let account=Uuid::new_v4().to_string();let login=format!("native-{}",Uuid::new_v4().simple());
        sqlx::query("INSERT INTO users(user_id,username,password_hash,role) SELECT $1,$2,password_hash,'member' FROM users WHERE username='native-fixture-admin'")
            .bind(&account).bind(&login).execute(&db).await.unwrap();
        let http=reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let auth:Value=http.post(format!("{base}/api/v1/auth/login")).json(&json!({"login":login,"password":password,"client":platform}))
            .send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
        assert_eq!(auth["role"],"member");
        let token=auth["access_token"].as_str().unwrap();
        let workspace:Value=http.get(format!("{base}/api/v1/workspaces/personal")).bearer_auth(token)
            .send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
        let channel:Value=http.post(format!("{base}/api/v1/channels")).bearer_auth(token)
            .json(&json!({"workspace_id":workspace["workspace_id"],"name":"Native recovery","type":"private"}))
            .send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
        let channel=channel["channel_id"].as_str().unwrap();
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port=listener.local_addr().unwrap().port();
        let fault=FaultProxy {base:base.clone(),http: http.clone(),release:Arc::new(AtomicBool::new(false)),posts:Arc::new(AtomicUsize::new(0)),startup:ClientStartup::default()};
        let app=Router::new().fallback(proxy).with_state(fault.clone());
        let proxy_task=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        struct AbortTask(tokio::task::JoinHandle<()>);
        impl Drop for AbortTask {fn drop(&mut self){self.0.abort();}}
        let _proxy=AbortTask(proxy_task);
        let host=if platform=="android" {"10.0.2.2"}else{"127.0.0.1"};
        let refresh=auth["refresh_token"].as_str().filter(|s| !s.is_empty()).expect("native login must supply a refresh token");
        let config=json!({"gateway":format!("http://{host}:{port}"),"token":token,"refresh":refresh,"user":account,"channel":channel});
        let config_path=gateway.log_path().with_file_name("native-client.json");
        std::fs::write(&config_path,config.to_string()).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&config_path,std::fs::Permissions::from_mode(0o600)).unwrap();
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let spawn_client = || {
            let mut command = Command::new("python3");
            command.arg(root.join("tools/run-native-submission-client.py")).arg(&platform).arg(&config_path)
                .current_dir(root).stdin(Stdio::null()).kill_on_drop(true);
            use std::os::unix::process::CommandExt;
            command.as_std_mut().process_group(0);
            let child = command.spawn().unwrap();
            let group = child.id().unwrap();
            OwnedClient { child, group }
        };
        // Cold installation must not consume the live Agent's idle deadline.
        let mut client = spawn_client();
        let startup_began = std::time::Instant::now();
        tokio::time::timeout(Duration::from_secs(480), async {
            tokio::select! {
                _ = fault.startup.wait_for_client() => {},
                status = client.child.wait() => panic!("native client exited before readiness: {status:?}"),
            }
        }).await.expect("bounded native client startup");
        eprintln!("Native {platform} startup readiness: {:.1}s", startup_began.elapsed().as_secs_f64());
        let agent_name=format!("native-agent-{}",Uuid::new_v4().simple());
        let agent=browser_agent::BrowserAgent::start(db.clone(),base.clone(),login,agent_name.clone());
        let bot=tokio::time::timeout(Duration::from_secs(30),async {
            loop {
                let members:Vec<Value>=http.get(format!("{base}/api/v1/channels/{channel}/members")).bearer_auth(token)
                    .send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
                if let Some(bot)=members.iter().find(|m|m["username"]==agent_name && m["is_online"]==true) {
                    break bot["member_id"].as_str().unwrap().to_string();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.expect("authenticated local Agent ready");
        sqlx::query("UPDATE channels SET default_bot_id=$2,auto_assist=TRUE WHERE channel_id=$1")
            .bind(channel).bind(&bot).execute(&db).await.unwrap();
        fault.startup.release_client();
        let status=tokio::time::timeout(Duration::from_secs(480),client.child.wait()).await.expect("bounded native UI acceptance").unwrap();
        assert!(status.success(),"native UI runner must pass");
        drop(client);
        let agent=agent.finish().await;
        assert_eq!(fault.posts.load(Ordering::SeqCst),1,"native recovery must not issue another POST");
        let receipts:Vec<Value>=sqlx::query_scalar("SELECT receipt FROM message_submissions WHERE account_id=$1")
            .bind(&account).fetch_all(&db).await.unwrap();
        assert_eq!(receipts.len(),1);
        assert_eq!(receipts[0]["accepted_targets"].as_array().unwrap().len(),1);
        assert_eq!(receipts[0]["accepted_targets"][0]["bot_id"],agent["bot"]);
        let runs:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(r) FROM bot_runs r WHERE trigger_msg_id=$1")
            .bind(receipts[0]["message_id"].as_str().unwrap()).fetch_all(&db).await.unwrap();
        assert_eq!(runs.len(),1);assert_eq!(runs[0]["status"],"completed");
        assert_eq!(runs[0]["execution_id"],agent["execution"]);
        assert_eq!(runs[0]["bot_run_id"],receipts[0]["accepted_targets"][0]["turn_id"]);
        let reply:(String,bool)=sqlx::query_as("SELECT content,is_partial FROM messages WHERE msg_id=$1")
            .bind(agent["placeholder"].as_str().unwrap()).fetch_one(&db).await.unwrap();
        assert_eq!(reply,("Browser Agent result".into(),false));
        eprintln!("Fixture submission={} message={} turn={} execution={}",
            receipts[0]["submission_id"], receipts[0]["message_id"], runs[0]["bot_run_id"], agent["execution"]);
        eprintln!("Native {platform} acceptance: one real message, receipt, completed Turn and POST after lost-response recovery");
        drop(gateway);
    }).catch_unwind().await;
    db.close().await;
    sqlx::query(&format!("DROP DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}
