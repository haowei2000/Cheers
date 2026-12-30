//! The real authenticated v2 HTTP boundary, backed by an isolated PostgreSQL DB.
#![cfg(feature = "integration")]
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
#[path = "support/gateway.rs"]
mod gateway;

fn id_at(ms: i64) -> Uuid {
    let mut bytes = *Uuid::new_v4().as_bytes();
    bytes[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    bytes[6] = (bytes[6] & 15) | 0x70;
    Uuid::from_bytes(bytes)
}
fn body() -> Value {
    json!({"submission_id":id_at(chrono::Utc::now().timestamp_millis()),"text":{"content":"Hello v2"},"context_prompt":"Supplementary prompt"})
}
async fn post(client: &Client, url: &str, token: &str, body: &Value) -> (StatusCode, Value) {
    let response = client
        .post(url)
        .bearer_auth(token)
        .json(body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let value = response.json().await.unwrap();
    (status, value)
}
#[tokio::test]
async fn v2_http_retries_errors_and_independent_submissions() {
    let root = std::env::var("DATABASE_URL").expect("isolated PostgreSQL test connection required");
    let admin = PgPool::connect(&root).await.unwrap();
    let mut dburl = url::Url::parse(&root).unwrap();
    let prefix = dburl
        .path()
        .trim_start_matches('/')
        .trim_start_matches("cheers_");
    assert!(prefix
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_'));
    let name = format!("cheers_{:.20}_{}", prefix, Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    dburl.set_path(&name);
    let db = PgPool::connect(dburl.as_str()).await.unwrap();
    sqlx::migrate!().run(&db).await.unwrap();
    let password = Uuid::new_v4().to_string();
    let (gateway, base) = gateway::TestGateway::start(&db, "submission-admin", &password).await;
    let client = Client::new();
    let (status, auth) = post(
        &client,
        &format!("{base}/api/v1/auth/login"),
        "",
        &json!({"login":"submission-admin","password":password}),
    )
    .await;
    assert!(status.is_success(), "{auth}");
    let token = auth["access_token"].as_str().unwrap();
    let account = auth["user_id"].as_str().unwrap();
    let (_, workspace) = post(
        &client,
        &format!("{base}/api/v1/workspaces"),
        token,
        &json!({"name":"Submission contracts"}),
    )
    .await;
    let (_, channel) = post(
        &client,
        &format!("{base}/api/v1/channels"),
        token,
        &json!({"workspace_id":workspace["workspace_id"],"name":"v2"}),
    )
    .await;
    let channel = channel["channel_id"].as_str().unwrap();
    let endpoint = format!("{base}/api/v2/channels/{channel}/messages");
    let original = body();
    let (status, error) = post(&client, &endpoint, "", &original).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(error["error"]["code"], "UNAUTHENTICATED");
    let oversized = client
        .post(&endpoint)
        .bearer_auth(token)
        .header("Content-Type", "application/json")
        .body("x".repeat(256 * 1024 + 1))
        .send()
        .await
        .unwrap();
    assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        oversized.json::<Value>().await.unwrap()["error"]["code"],
        "PAYLOAD_TOO_LARGE"
    );
    for (field, value) in [
        ("context_prompt", Value::Null),
        ("unknown_field", json!(true)),
        ("turn_profile", json!("made_up")),
        (
            "context_refs",
            json!([{"read":{"verb":"fs.write","params_json":"{}"}}]),
        ),
    ] {
        let mut invalid = body();
        invalid[field] = value;
        let (status, error) = post(&client, &endpoint, token, &invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(error["error"]["code"], "INVALID_ARGUMENT");
    }
    let mut invalid_reply = body();
    invalid_reply["reply_to_msg_id"] = json!(Uuid::new_v4());
    let (status, error) = post(&client, &endpoint, token, &invalid_reply).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "REPLY_UNAVAILABLE");
    let (status, receipt) = post(&client, &endpoint, token, &original).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    assert_eq!(receipt["submission_status"], "COMMITTED");
    let projection_url = format!(
        "{base}/api/v1/channels/{channel}/messages/{}",
        receipt["message_id"].as_str().unwrap()
    );
    let projection = client
        .get(&projection_url)
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(projection.status(), StatusCode::OK);
    let projection: Value = projection.json().await.unwrap();
    assert_eq!(projection["msg_id"], receipt["message_id"]);
    assert_eq!(projection["content"], "Hello v2");
    let inaccessible = format!(
        "{base}/api/v1/channels/{}/messages/{}",
        Uuid::new_v4(),
        receipt["message_id"].as_str().unwrap()
    );
    assert!(!client
        .get(inaccessible)
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    sqlx::query("UPDATE messages SET is_secret=TRUE WHERE msg_id=$1")
        .bind(receipt["message_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        client
            .get(&projection_url)
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    sqlx::query("UPDATE messages SET is_secret=FALSE WHERE msg_id=$1")
        .bind(receipt["message_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let consent_bot = Uuid::new_v4();
    sqlx::query("INSERT INTO bots(bot_id,username,created_by,external_processor,processor_name,processor_privacy_url,processor_data_use,processor_policy_version) VALUES($1,$2,$3,TRUE,'Test provider','https://example.com/privacy','Process the prompt','1')")
        .bind(consent_bot.to_string()).bind(format!("consent-{consent_bot}")).bind(account).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO channel_memberships(channel_id,member_id,member_type,role) VALUES($1,$2,'bot','member')").bind(channel).bind(consent_bot.to_string()).execute(&db).await.unwrap();
    let mut consent_request = body();
    consent_request["mention_ids"] = json!([consent_bot]);
    let (status, error) = post(&client, &endpoint, token, &consent_request).await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{error}");
    assert_eq!(error["error"]["code"], "AI_CONSENT_REQUIRED");
    assert_eq!(
        error["error"]["ai_disclosures"][0]["bot_id"],
        consent_bot.to_string()
    );
    assert_eq!(
        error["error"]["ai_disclosures"][0]["provider_name"],
        "Test provider"
    );
    sqlx::query("UPDATE bots SET external_processor=FALSE WHERE bot_id=$1")
        .bind(consent_bot.to_string())
        .execute(&db)
        .await
        .unwrap();
    let (status, error) = post(&client, &endpoint, token, &consent_request).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["error"]["code"], "BOT_UNAVAILABLE");
    sqlx::query("DELETE FROM channel_memberships WHERE channel_id=$1 AND member_id=$2")
        .bind(channel)
        .bind(consent_bot.to_string())
        .execute(&db)
        .await
        .unwrap();
    let mut referenced = body();
    referenced["context_refs"] = json!([{"uri":"cheers:plan","label":"界".repeat(200)}]);
    let (status, value) = post(&client, &endpoint, token, &referenced).await;
    assert_eq!(status, StatusCode::CREATED, "valid URI reference: {value}");
    let mut direct = body();
    direct["context_refs"] = json!([{"read":{"verb":"channel.plan.read","params_json":json!({"channel_id":channel}).to_string()}}]);
    let (status, value) = post(&client, &endpoint, token, &direct).await;
    assert_eq!(status, StatusCode::CREATED, "valid read reference: {value}");
    let mut missing = body();
    missing["context_refs"] = json!([{"read":{"verb":"fs.read","params_json":json!({"channel_id":channel,"path":"not-present.txt"}).to_string()}}]);
    let (status, value) = post(&client, &endpoint, token, &missing).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "inaccessible reference: {value}"
    );
    assert_eq!(value["error"]["code"], "REFERENCE_UNAVAILABLE");
    let forwarded = json!({"submission_id":id_at(chrono::Utc::now().timestamp_millis()),"forward":{"source_channel_id":channel,"message_ids":[receipt["message_id"]]}});
    let (status, forward_receipt) = post(&client, &endpoint, token, &forwarded).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "forward IDs: {forward_receipt}"
    );
    let stored: Value = sqlx::query_scalar("SELECT content_data FROM messages WHERE msg_id=$1")
        .bind(forward_receipt["message_id"].as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        stored["forward"]["items"][0]["msg_id"],
        receipt["message_id"]
    );
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let client = client.clone();
        let endpoint = endpoint.clone();
        let token = token.to_string();
        let original = original.clone();
        tasks.push(tokio::spawn(async move {
            post(&client, &endpoint, &token, &original).await
        }));
    }
    for task in tasks {
        let (status, replay) = task.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay, receipt);
    }
    let lookup = format!(
        "{base}/api/v2/channels/{channel}/submissions/{}",
        original["submission_id"].as_str().unwrap()
    );
    let recovered: Value = client
        .get(&lookup)
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(recovered, receipt);
    let mut changed = original.clone();
    changed["context_prompt"] = json!("Changed");
    let (status, error) = post(&client, &endpoint, token, &changed).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "IDEMPOTENCY_CONFLICT");
    let mut old = body();
    old["submission_id"] = json!(id_at(chrono::Utc::now().timestamp_millis() - 86_401_000));
    let (status, error) = post(&client, &endpoint, token, &old).await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(error["error"]["code"], "SUBMISSION_EXPIRED");
    let mut future = body();
    future["submission_id"] = json!(id_at(chrono::Utc::now().timestamp_millis() + 301_000));
    assert_eq!(
        post(&client, &endpoint, token, &future).await.0,
        StatusCode::BAD_REQUEST
    );
    let unknown = format!(
        "{base}/api/v2/channels/{channel}/submissions/{}",
        body()["submission_id"].as_str().unwrap()
    );
    let response = client.get(unknown).bearer_auth(token).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "SUBMISSION_UNKNOWN"
    );
    // Publish a committed receipt behind the same transaction lock used by
    // admission. An expired ID must not become dismissible while this runs.
    let late = id_at(chrono::Utc::now().timestamp_millis() - 86_401_000);
    let mut admission = db.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("message-submission:{account}:{late}"))
        .execute(&mut *admission)
        .await
        .unwrap();
    let mut late_receipt = receipt.clone();
    late_receipt["submission_id"] = json!(late);
    sqlx::query("UPDATE message_submissions SET submission_id=$1, receipt=$2 WHERE message_id=$3")
        .bind(late.to_string())
        .bind(&late_receipt)
        .bind(receipt["message_id"].as_str().unwrap())
        .execute(&mut *admission)
        .await
        .unwrap();
    let read = client
        .get(format!(
            "{base}/api/v2/channels/{channel}/submissions/{late}"
        ))
        .bearer_auth(token)
        .send();
    tokio::pin!(read);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(150), &mut read)
            .await
            .is_err()
    );
    admission.commit().await.unwrap();
    let result = read.await.unwrap();
    assert_eq!(result.status(), StatusCode::OK);
    assert_eq!(result.json::<Value>().await.unwrap(), late_receipt);
    sqlx::query("UPDATE message_submissions SET submission_id=$1, receipt=$2 WHERE message_id=$3")
        .bind(receipt["submission_id"].as_str().unwrap())
        .bind(&receipt)
        .bind(receipt["message_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    // Distinct IDs must leave capacity for pre-transaction domain validation.
    let mut tasks = Vec::new();
    for _ in 0..24 {
        let client = client.clone();
        let endpoint = endpoint.clone();
        let token = token.to_string();
        tasks.push(tokio::spawn(async move {
            post(&client, &endpoint, &token, &body()).await
        }));
    }
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        for task in tasks {
            let (status, value) = task.await.unwrap();
            assert_eq!(status, StatusCode::CREATED, "{value}");
        }
    })
    .await
    .expect("independent sends must not exhaust the connection pool");
    // Scheduling is unique, and the startup worker consumes committed jobs.
    let key = format!("v2-message:{}", receipt["message_id"].as_str().unwrap());
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let status: String =
                sqlx::query_scalar("SELECT status FROM background_jobs WHERE idempotency_key=$1")
                    .bind(&key)
                    .fetch_one(&db)
                    .await
                    .unwrap();
            let drained: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM background_jobs WHERE job_type='v2_message_notifications' AND status='succeeded' AND attempts=1",
            ).fetch_one(&db).await.unwrap();
            // The 24 independent sends must drain in the same polling window.
            if status == "succeeded" && drained >= 24 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("durable notification job should run");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM background_jobs WHERE idempotency_key=$1")
            .bind(&key)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(count, 1);
    let legacy = format!("{base}/api/v1/channels/{channel}/messages");
    assert_eq!(
        post(
            &client,
            &legacy,
            token,
            &json!({"content":"Legacy still works"})
        )
        .await
        .0,
        StatusCode::CREATED
    );
    sqlx::query("UPDATE messages SET is_deleted=TRUE WHERE msg_id=$1")
        .bind(receipt["message_id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        client
            .get(&projection_url)
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let (status, replayed_forward) = post(&client, &endpoint, token, &forwarded).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "forward source deleted after commit: {replayed_forward}"
    );
    assert_eq!(replayed_forward, forward_receipt);
    let (status, error) = post(&client, &endpoint, token, &original).await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(error["error"]["code"], "SUBMISSION_DELETED");
    sqlx::query("DELETE FROM channel_memberships WHERE channel_id=$1 AND member_id=$2")
        .bind(channel)
        .bind(account)
        .execute(&db)
        .await
        .unwrap();
    let response = client.get(&lookup).bearer_auth(token).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    drop(gateway);
    db.close().await;
    sqlx::query(&format!("DROP DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}
