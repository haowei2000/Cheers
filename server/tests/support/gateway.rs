use reqwest::Client;
use sqlx::{ConnectOptions, PgPool};
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

/// Own the process and temporary keys even if an assertion panics.
pub struct TestGateway {
    process: Option<Child>,
    directory: PathBuf,
    log_on_panic: bool,
    // Each real server owns its production PG pool. Bound process resources
    // while leaving the races within an individual gateway fully concurrent.
    _process_permit: OwnedSemaphorePermit,
}
impl Drop for TestGateway {
    fn drop(&mut self) {
        if let Some(process) = self.process.as_mut() {
            let _ = process.kill();
            let _ = process.wait();
        }
        if std::thread::panicking() && self.log_on_panic {
            if let Ok(log) = std::fs::read_to_string(self.directory.join("gateway.log")) {
                eprintln!("test gateway log after failure:\n{log}");
            }
        }
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
impl TestGateway {
    #[allow(dead_code)]
    pub fn log_contents(&self) -> String {
        std::fs::read_to_string(self.directory.join("gateway.log")).unwrap()
    }

    /// Only this fixture's private log; browser tests use local-dev email
    /// delivery after requesting their own registration code through the UI.
    #[allow(dead_code)]
    pub fn log_path(&self) -> PathBuf {
        self.directory.join("gateway.log")
    }

    /// Seed a real hashed email code without depending on an SMTP service.
    #[allow(dead_code)]
    pub fn email_code_hash(&self, email: &str, purpose: &str, code: &str) -> String {
        let private = std::fs::read_to_string(self.directory.join("private.pem")).unwrap();
        let secret = std::env::var("SECRET_STORE_KEY").ok();
        server::infra::crypto::hash_email_code(secret.as_deref(), &private, email, purpose, code)
    }

    /// Re-sign only the time claims of a real login token with this fixture's
    /// temporary key. Account, session, issuer and revocation version stay real.
    #[allow(dead_code)]
    pub fn access_token_with_expiry(&self, token: &str, expires_at: u64) -> String {
        use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Validation};
        use server::api::middleware::{Claims, JWT_ISSUER};

        let public = std::fs::read(self.directory.join("public.pem")).unwrap();
        let private = std::fs::read(self.directory.join("private.pem")).unwrap();
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_nbf = true;
        validation.set_issuer(&[JWT_ISSUER]);
        let original = decode::<Claims>(
            token,
            &DecodingKey::from_rsa_pem(&public).unwrap(),
            &validation,
        )
        .unwrap();
        let mut claims = original.claims;
        claims.exp = expires_at;
        claims.iat = chrono::Utc::now().timestamp() as u64;
        encode(
            &original.header,
            &claims,
            &EncodingKey::from_rsa_pem(&private).unwrap(),
        )
        .unwrap()
    }

    #[allow(dead_code)]
    pub async fn start(db: &PgPool, login: &str, password: &str) -> (Self, String) {
        Self::start_configured(db, login, password, false, None).await
    }

    #[allow(dead_code)]
    pub async fn start_with_webauthn(db: &PgPool, login: &str, password: &str) -> (Self, String) {
        Self::start_configured(db, login, password, true, None).await
    }

    /// An opt-in browser fixture runs the normal public registration flow with
    /// no mail provider or inherited production integration credentials.
    #[allow(dead_code)]
    pub async fn start_browser_e2e(
        db: &PgPool,
        login: &str,
        password: &str,
        frontend_origin: &str,
    ) -> (Self, String) {
        let origin = url::Url::parse(frontend_origin).expect("valid browser fixture origin");
        assert_eq!(origin.scheme(), "http");
        assert_eq!(origin.host_str(), Some("127.0.0.1"));
        assert_eq!(origin.path(), "/");
        assert!(origin.username().is_empty() && origin.password().is_none());
        assert!(origin.query().is_none() && origin.fragment().is_none());
        Self::start_configured(db, login, password, false, Some(frontend_origin)).await
    }

    async fn start_configured(
        db: &PgPool,
        login: &str,
        password: &str,
        webauthn: bool,
        browser_origin: Option<&str>,
    ) -> (Self, String) {
        static PROCESS_SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();
        let process_permit = PROCESS_SLOTS
            .get_or_init(|| Arc::new(Semaphore::new(4)))
            .clone()
            .acquire_owned()
            .await
            .expect("gateway process semaphore remains open");
        let directory = std::env::temp_dir().join(format!("cheers-http-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut gateway = Self {
            process: None,
            directory,
            // Browser dev-delivery logs can contain one-time email codes.
            log_on_panic: browser_origin.is_none(),
            _process_permit: process_permit,
        };
        let private = gateway.directory.join("private.pem");
        let public = gateway.directory.join("public.pem");
        for args in [
            vec![
                "genpkey",
                "-algorithm",
                "RSA",
                "-pkeyopt",
                "rsa_keygen_bits:2048",
                "-out",
                private.to_str().unwrap(),
            ],
            vec![
                "pkey",
                "-in",
                private.to_str().unwrap(),
                "-pubout",
                "-out",
                public.to_str().unwrap(),
            ],
        ] {
            let output = Command::new("openssl")
                .args(args)
                .output()
                .expect("openssl is required for temporary test keys");
            assert!(output.status.success(), "temporary key generation failed");
        }
        // The OS-assigned port is released before the gateway binds it (after
        // migrations and seeding), so a parallel test can take it in between.
        // Ready therefore means *this* process logged that it is listening, and
        // losing the port to another gateway retries on a fresh one.
        let mut attempts = 0;
        loop {
            attempts += 1;
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            drop(listener);
            let base = format!("http://127.0.0.1:{port}");
            let log = std::fs::File::create(gateway.directory.join("gateway.log")).unwrap();
            let mut command = Command::new(env!("CARGO_BIN_EXE_server"));
            if let Some(origin) = browser_origin {
                // Do not accidentally send real emails or configure OAuth, push,
                // object storage, or external agents from the developer's shell.
                command.env_clear();
                if let Some(path) = std::env::var_os("PATH") {
                    command.env("PATH", path);
                }
                let home = gateway.directory.join("home");
                std::fs::create_dir_all(&home).unwrap();
                command
                    .env("HOME", home)
                    .env("OPEN_REGISTRATION", "true")
                    .env("CORS_ALLOWED_ORIGINS", origin)
                    .env("MCP_PUBLIC_URL", format!("{origin}/mcp"))
                    .env(
                        "CHEERS_CONNECTOR_PUBLIC_BASE",
                        origin.replacen("http:", "ws:", 1),
                    )
                    .env("RUST_LOG", "server=info,cheers::email=info,sqlx=warn")
                    .env("NO_COLOR", "1");
            }
            command
                .current_dir(&gateway.directory)
                .env("DATABASE_URL", db.connect_options().to_url_lossy().as_str())
                .env("PORT", port.to_string())
                .env("BIND_ADDRESS", "127.0.0.1")
                .env(
                    "JWT_PRIVATE_KEY",
                    std::fs::read_to_string(&private).unwrap(),
                )
                .env("JWT_PUBLIC_KEY", std::fs::read_to_string(&public).unwrap())
                .env("ADMIN_USERNAME", login)
                .env("ADMIN_PASSWORD", password)
                .env(
                    "S3_ENDPOINT",
                    std::env::var("INTEGRATION_S3_ENDPOINT")
                        .unwrap_or_else(|_| "http://127.0.0.1:1".into()),
                )
                .env(
                    "S3_ACCESS_KEY",
                    std::env::var("INTEGRATION_S3_ACCESS_KEY")
                        .unwrap_or_else(|_| "integration-test".into()),
                )
                .env(
                    "S3_SECRET_KEY",
                    std::env::var("INTEGRATION_S3_SECRET_KEY")
                        .unwrap_or_else(|_| "integration-test".into()),
                )
                .stdout(Stdio::from(log.try_clone().unwrap()))
                .stderr(Stdio::from(log));
            if webauthn {
                command
                    .env("WEBAUTHN_RP_ID", "localhost")
                    .env("WEBAUTHN_RP_ORIGIN", "https://localhost");
            }
            gateway.process = Some(command.spawn().unwrap());
            match gateway.wait_until_listening(&base, port).await {
                Ok(()) => return (gateway, base),
                Err(log) if attempts < 3 && log.contains("Address already in use") => {
                    gateway.process = None;
                }
                Err(log) => panic!("test gateway did not become ready\n{log}"),
            }
        }
    }

    async fn wait_until_listening(&mut self, base: &str, port: u16) -> Result<(), String> {
        let log_path = self.directory.join("gateway.log");
        let listening = format!("127.0.0.1:{port}");
        let client = Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let log = std::fs::read_to_string(&log_path).unwrap_or_default();
            if let Some(exited) = self.process.as_mut().unwrap().try_wait().unwrap() {
                return Err(format!("test gateway exited: {exited}\n{log}"));
            }
            let bound = log
                .lines()
                .any(|line| line.contains("listening") && line.contains(&listening));
            if bound
                && client
                    .get(format!("{base}/health"))
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success())
            {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(log);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}
