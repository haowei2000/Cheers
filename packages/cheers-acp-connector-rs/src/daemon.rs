//! Cross-platform daemon process lifecycle and metadata management.
//!
//! Start, stop, restart, status, and log operations validate process identity
//! before signalling so stale metadata cannot target an unrelated process.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::time::sleep;

use crate::config::load_daemon_file_config;

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const DAEMON_METADATA_VERSION: u32 = 1;
const DAEMON_RUNTIME_KIND: &str = "rust-supervisor";

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct DaemonPaths {
    pub home_dir: PathBuf,
    pub service_dir: PathBuf,
    pub metadata_path: PathBuf,
    pub stdout_log_path: PathBuf,
    pub stderr_log_path: PathBuf,
}

impl DaemonPaths {
    fn with_log_dir(mut self, name: &str, log_dir: PathBuf) -> Self {
        self.stdout_log_path = log_dir.join(format!("{name}.stdout.log"));
        self.stderr_log_path = log_dir.join(format!("{name}.stderr.log"));
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonMetadata {
    #[serde(default = "default_daemon_metadata_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_kind: Option<String>,
    pub name: String,
    pub pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_group_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable_path: Option<PathBuf>,
    pub config_path: PathBuf,
    pub started_at: String,
    pub cwd: PathBuf,
    pub argv: Vec<String>,
    pub stdout_log_path: PathBuf,
    pub stderr_log_path: PathBuf,
}

/// Lightweight connection health snapshot persisted beside `daemon.json` so
/// `status` and desktop supervisors can surface disconnect causes without
/// scraping logs or introducing a second writable database.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DaemonHealthSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_heartbeat_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_disconnect_reason: Option<String>,
    #[serde(default)]
    pub reconnect_attempts: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DaemonStatus {
    pub name: String,
    pub running: bool,
    pub metadata: Option<DaemonMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<DaemonHealthSnapshot>,
    #[serde(skip)]
    pub paths: DaemonPaths,
}

/// Versioned machine-readable status for desktop supervision and other clients.
#[derive(Debug, Serialize)]
pub struct DaemonStatusReport {
    pub schema_version: u32,
    pub instances: Vec<DaemonStatus>,
}

impl DaemonStatusReport {
    pub fn new(instances: Vec<DaemonStatus>) -> Self {
        Self {
            schema_version: 1,
            instances,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StartDaemonOptions {
    pub name: String,
    pub config_path: PathBuf,
    pub home_dir: Option<PathBuf>,
}

pub fn resolve_daemon_paths(name: &str, home_dir: Option<&Path>) -> anyhow::Result<DaemonPaths> {
    let root = match home_dir {
        Some(path) => path.to_path_buf(),
        None => default_home_dir()?,
    };
    let home_dir = root.canonicalize().unwrap_or(root);
    let service_dir = home_dir.join(safe_name(name));
    Ok(DaemonPaths {
        home_dir,
        metadata_path: service_dir.join("daemon.json"),
        stdout_log_path: service_dir.join("stdout.log"),
        stderr_log_path: service_dir.join("stderr.log"),
        service_dir,
    })
}

pub async fn daemon_status(name: &str, home_dir: Option<&Path>) -> anyhow::Result<DaemonStatus> {
    let name = safe_name(name);
    let paths = resolve_daemon_paths(&name, home_dir)?;
    let metadata = read_metadata(&paths).await?;
    let running = metadata
        .as_ref()
        .map(daemon_process_is_running)
        .unwrap_or(false);
    let health = read_health_snapshot(&paths).await;
    Ok(DaemonStatus {
        name,
        running,
        metadata,
        health,
        paths,
    })
}

pub fn health_snapshot_path(paths: &DaemonPaths) -> PathBuf {
    paths.service_dir.join("health.json")
}

async fn read_health_snapshot(paths: &DaemonPaths) -> Option<DaemonHealthSnapshot> {
    let text = tokio::fs::read_to_string(health_snapshot_path(paths))
        .await
        .ok()?;
    serde_json::from_str(&text).ok()
}

/// Atomically write the connector's connection-health snapshot. Best-effort by
/// design: status reporting must never crash or block the bridge loop.
pub async fn write_health_snapshot(
    paths: &DaemonPaths,
    snapshot: &DaemonHealthSnapshot,
) -> anyhow::Result<()> {
    let path = health_snapshot_path(paths);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_vec_pretty(snapshot)?;
    tokio::fs::write(&tmp, body).await?;
    tokio::fs::rename(&tmp, &path).await?;
    Ok(())
}

/// A single writer serializes updates from all accounts. A slow disk never
/// stalls the socket loops. Foreground runs without a daemon have no writer.
#[derive(Clone, Default)]
pub(crate) struct HealthReporter(Option<tokio::sync::mpsc::UnboundedSender<HealthEvent>>);

pub(crate) enum HealthEvent {
    Connected,
    Heartbeat,
    Restarting,
    Disconnected(&'static str),
}

impl HealthReporter {
    pub(crate) fn report(&self, event: HealthEvent) {
        if let Some(tx) = &self.0 {
            let _ = tx.send(event);
        }
    }

    pub(crate) fn start(accounts: usize) -> (Self, Option<tokio::task::JoinHandle<()>>) {
        let paths = env::var("CHEERS_ACP_DAEMON_NAME")
            .ok()
            .filter(|_| env::var("CHEERS_ACP_DAEMON").as_deref() == Ok("1"))
            .and_then(|name| resolve_daemon_paths(&name, None).ok());
        match paths {
            Some(paths) => {
                let (reporter, writer) = Self::spawn(paths, accounts);
                (reporter, Some(writer))
            }
            None => (Self::default(), None),
        }
    }

    fn spawn(paths: DaemonPaths, accounts: usize) -> (Self, tokio::task::JoinHandle<()>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let writer = tokio::spawn(async move {
            let mut connected = 0usize;
            let mut snapshot = DaemonHealthSnapshot {
                state: Some("connecting".into()),
                ..Default::default()
            };
            loop {
                snapshot.updated_at = Some(Utc::now().to_rfc3339());
                if let Err(error) = write_health_snapshot(&paths, &snapshot).await {
                    tracing::warn!(%error, "could not write daemon health");
                }
                if snapshot.state.as_deref() == Some("disconnected") {
                    break;
                }
                match rx.recv().await {
                    Some(HealthEvent::Connected) => {
                        connected += 1;
                        if connected == accounts {
                            snapshot.state = Some("connected".into());
                        }
                    }
                    Some(HealthEvent::Heartbeat) => {
                        snapshot.last_heartbeat_at = Some(Utc::now().to_rfc3339());
                    }
                    Some(HealthEvent::Restarting) => {
                        connected = connected.saturating_sub(1);
                        snapshot.state = Some("reconnecting".into());
                        snapshot.reconnect_attempts += 1;
                        snapshot.last_disconnect_reason = Some("agent restart".into());
                    }
                    Some(HealthEvent::Disconnected(reason)) => {
                        snapshot.state = Some("disconnected".into());
                        snapshot.last_disconnect_reason = Some(reason.into());
                    }
                    None => break,
                }
            }
        });
        (Self(Some(tx)), writer)
    }
}

async fn record_stopped(paths: &DaemonPaths) {
    let mut snapshot = read_health_snapshot(paths).await.unwrap_or_default();
    if snapshot.state.as_deref() != Some("disconnected") {
        snapshot.state = Some("disconnected".into());
        snapshot.last_disconnect_reason = Some("daemon stopped".into());
        snapshot.updated_at = Some(Utc::now().to_rfc3339());
        let _ = write_health_snapshot(paths, &snapshot).await;
    }
}

/// Discover daemon service directories and validate their process identities with
/// the same implementation used by start/stop/restart. Errors are not converted
/// into stopped instances: supervisors must never act on an unavailable inventory.
pub async fn list_daemons(home_dir: Option<&Path>) -> anyhow::Result<Vec<DaemonStatus>> {
    let home = resolve_daemon_paths("default", home_dir)?.home_dir;
    let entries = match fs::read_dir(&home) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("read connector home {}", home.display()))
        }
    };
    let mut statuses = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        statuses.push(daemon_status(&name, home_dir).await?);
    }
    statuses.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(statuses)
}

pub async fn start_daemon(options: StartDaemonOptions) -> anyhow::Result<DaemonMetadata> {
    let name = safe_name(&options.name);
    let mut paths = resolve_daemon_paths(&name, options.home_dir.as_deref())?;
    let existing = daemon_status(&name, options.home_dir.as_deref()).await?;
    if existing.running {
        if let Some(metadata) = existing.metadata {
            return Ok(metadata);
        }
    }
    if existing.metadata.is_some() {
        remove_metadata(&paths).await?;
    }

    let config_path = fs::canonicalize(&options.config_path).with_context(|| {
        format!(
            "config file does not exist: {}",
            options.config_path.display()
        )
    })?;
    let daemon_config = load_daemon_file_config(&config_path).await?;
    if let Some(log_dir) = daemon_config.log_dir {
        paths = paths.with_log_dir(&name, log_dir);
    }
    fs::create_dir_all(&paths.service_dir)
        .with_context(|| format!("failed to create {}", paths.service_dir.display()))?;
    if let Some(parent) = paths.stdout_log_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }

    let stdout = append_log(&paths.stdout_log_path)?;
    let stderr = append_log(&paths.stderr_log_path)?;
    let executable = env::current_exe().context("failed to resolve current executable")?;
    let cwd = env::current_dir().context("failed to resolve current directory")?;
    let argv = build_supervisor_argv(&executable, &config_path, &name);

    let mut command = Command::new(&executable);
    command
        .args(argv.iter().skip(1))
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .env("CHEERS_ACP_DAEMON", "1")
        .env("CHEERS_ACP_HOME", &paths.home_dir)
        .env("CHEERS_ACP_DAEMON_NAME", &name);
    set_process_group(&mut command);
    let child = command.spawn().context("failed to start daemon process")?;
    let pid = child.id();
    drop(child);

    let metadata = DaemonMetadata {
        schema_version: DAEMON_METADATA_VERSION,
        runtime_kind: Some(DAEMON_RUNTIME_KIND.to_string()),
        name,
        pid,
        process_group_id: Some(pid),
        executable_path: Some(executable),
        config_path,
        started_at: Utc::now().to_rfc3339(),
        cwd,
        argv,
        stdout_log_path: paths.stdout_log_path.clone(),
        stderr_log_path: paths.stderr_log_path.clone(),
    };
    write_metadata(&paths, &metadata).await?;

    sleep(Duration::from_millis(1200)).await;
    if !daemon_process_is_running(&metadata) {
        let err_tail = tail_file(&paths.stderr_log_path, 80)
            .await
            .unwrap_or_default();
        remove_metadata(&paths).await?;
        return Err(anyhow!(
            "daemon exited during startup{}",
            if err_tail.is_empty() {
                String::new()
            } else {
                format!(":\n{err_tail}")
            }
        ));
    }
    Ok(metadata)
}

pub async fn stop_daemon(
    name: &str,
    home_dir: Option<&Path>,
    timeout: Option<Duration>,
) -> anyhow::Result<DaemonStatus> {
    let name = safe_name(name);
    let paths = resolve_daemon_paths(&name, home_dir)?;
    let before = daemon_status(&name, home_dir).await?;
    let Some(metadata) = before.metadata else {
        return Ok(before);
    };
    if !before.running {
        record_stopped(&paths).await;
        remove_metadata(&paths).await?;
        return daemon_status(&name, home_dir).await;
    }

    #[cfg(unix)]
    signal_daemon_process(&metadata, libc::SIGTERM);
    #[cfg(not(unix))]
    signal_daemon_process(&metadata, 15);
    let deadline = Instant::now() + timeout.unwrap_or_else(|| Duration::from_secs(10));
    while Instant::now() < deadline {
        if !daemon_process_is_running(&metadata) {
            record_stopped(&paths).await;
            remove_metadata(&paths).await?;
            return daemon_status(&name, home_dir).await;
        }
        sleep(Duration::from_millis(250)).await;
    }

    #[cfg(unix)]
    signal_daemon_process(&metadata, libc::SIGKILL);
    #[cfg(windows)]
    signal_daemon_process(&metadata, 0);
    sleep(Duration::from_millis(500)).await;
    record_stopped(&paths).await;
    remove_metadata(&paths).await?;
    daemon_status(&name, home_dir).await
}

pub async fn restart_daemon(options: StartDaemonOptions) -> anyhow::Result<DaemonMetadata> {
    stop_daemon(&options.name, options.home_dir.as_deref(), None).await?;
    start_daemon(options).await
}

pub async fn daemon_logs(
    name: &str,
    home_dir: Option<&Path>,
    lines: usize,
) -> anyhow::Result<String> {
    let status = daemon_status(name, home_dir).await?;
    let paths = status.paths;
    let (stdout_log_path, stderr_log_path) = status
        .metadata
        .map(|metadata| (metadata.stdout_log_path, metadata.stderr_log_path))
        .unwrap_or_else(|| (paths.stdout_log_path.clone(), paths.stderr_log_path.clone()));
    let lines = lines.max(1);
    let stdout = tail_file(&stdout_log_path, lines).await.unwrap_or_default();
    let stderr = tail_file(&stderr_log_path, lines).await.unwrap_or_default();
    Ok(format!(
        "==> {} <==\n{}\n\n==> {} <==\n{}",
        stdout_log_path.display(),
        if stdout.is_empty() {
            "(empty)"
        } else {
            stdout.trim_end()
        },
        stderr_log_path.display(),
        if stderr.is_empty() {
            "(empty)"
        } else {
            stderr.trim_end()
        },
    ))
}

fn append_log(path: &Path) -> anyhow::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("failed to open log {}", path.display()))
}

async fn read_metadata(paths: &DaemonPaths) -> anyhow::Result<Option<DaemonMetadata>> {
    let text = match tokio::fs::read_to_string(&paths.metadata_path).await {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("failed to read {}", paths.metadata_path.display()))
        }
    };
    let metadata: DaemonMetadata = serde_json::from_str(&text)
        .with_context(|| format!("failed to parse {}", paths.metadata_path.display()))?;
    if metadata.name.trim().is_empty() || metadata.pid == 0 {
        return Ok(None);
    }
    Ok(Some(metadata))
}

async fn write_metadata(paths: &DaemonPaths, metadata: &DaemonMetadata) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&paths.service_dir).await?;
    let text = serde_json::to_string_pretty(metadata)?;
    tokio::fs::write(&paths.metadata_path, format!("{text}\n"))
        .await
        .with_context(|| format!("failed to write {}", paths.metadata_path.display()))
}

async fn remove_metadata(paths: &DaemonPaths) -> anyhow::Result<()> {
    match tokio::fs::remove_file(&paths.metadata_path).await {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => {
            Err(err).with_context(|| format!("failed to remove {}", paths.metadata_path.display()))
        }
    }
}

async fn tail_file(path: &Path, lines: usize) -> anyhow::Result<String> {
    let text = match tokio::fs::read_to_string(path).await {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(err) => return Err(err).with_context(|| format!("failed to read {}", path.display())),
    };
    let split: Vec<&str> = text.lines().collect();
    let start = split.len().saturating_sub(lines.max(1));
    Ok(split[start..].join("\n"))
}

fn default_home_dir() -> anyhow::Result<PathBuf> {
    if let Ok(home) = env::var("CHEERS_ACP_HOME") {
        return Ok(PathBuf::from(home));
    }
    #[cfg(windows)]
    let home = env::var("USERPROFILE").map_err(|_| anyhow!("USERPROFILE is not set"))?;
    #[cfg(not(windows))]
    let home = env::var("HOME").map_err(|_| anyhow!("HOME is not set"))?;
    Ok(PathBuf::from(home).join(".cheers/acp-connector"))
}

fn safe_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut previous_dash = false;
    for ch in name.trim().chars() {
        let valid = ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-';
        if valid {
            out.push(ch);
            previous_dash = false;
        } else if !previous_dash {
            out.push('-');
            previous_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "default".to_string()
    } else {
        trimmed
    }
}

fn pid_is_running(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }

    #[cfg(unix)]
    {
        let result = unsafe { libc::kill(pid as i32, 0) };
        if result == 0 {
            return true;
        }
        let err = std::io::Error::last_os_error();
        err.raw_os_error() == Some(libc::EPERM)
    }

    #[cfg(windows)]
    {
        read_process_command(pid).is_some()
    }
}

#[cfg(unix)]
fn signal_process(pid: u32, signal: i32) {
    if pid == 0 {
        return;
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, signal);
    }
}

#[cfg(unix)]
fn signal_process_group(pid: u32, signal: i32) {
    if pid == 0 {
        return;
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), signal);
    }
}

fn set_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}

fn default_daemon_metadata_version() -> u32 {
    DAEMON_METADATA_VERSION
}

fn build_supervisor_argv(executable: &Path, config_path: &Path, name: &str) -> Vec<String> {
    vec![
        executable.display().to_string(),
        "run".to_string(),
        "--config".to_string(),
        config_path.display().to_string(),
        "--name".to_string(),
        name.to_string(),
    ]
}

fn daemon_process_is_running(metadata: &DaemonMetadata) -> bool {
    if !pid_is_running(metadata.pid) {
        return false;
    }
    if matches!(
        metadata.runtime_kind.as_deref(),
        Some(kind) if kind != DAEMON_RUNTIME_KIND
    ) {
        return false;
    }
    process_command_matches_metadata(metadata)
}

fn process_command_matches_metadata(metadata: &DaemonMetadata) -> bool {
    let expected = expected_daemon_argv(metadata);
    if expected.len() < 6 {
        return false;
    }

    match read_process_command(metadata.pid) {
        Some(ProcessCommandLine::Args(actual)) => argv_matches_expected(&actual, &expected),
        Some(ProcessCommandLine::Text(text)) => command_text_matches_expected(&text, &expected),
        None => false,
    }
}

fn expected_daemon_argv(metadata: &DaemonMetadata) -> Vec<String> {
    if !metadata.argv.is_empty() {
        return metadata.argv.clone();
    }
    match metadata.executable_path.as_deref() {
        Some(executable_path) => {
            build_supervisor_argv(executable_path, &metadata.config_path, &metadata.name)
        }
        None => Vec::new(),
    }
}

fn argv_matches_expected(actual: &[String], expected: &[String]) -> bool {
    if actual.len() >= expected.len()
        && actual
            .iter()
            .zip(expected.iter())
            .all(|(actual, expected)| actual == expected)
    {
        return true;
    }
    command_text_matches_expected(&actual.join(" "), expected)
}

fn command_text_matches_expected(command: &str, expected: &[String]) -> bool {
    let Some(executable) = expected.first() else {
        return false;
    };
    let executable_name = Path::new(executable)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(executable);
    let executable_matches = command.contains(executable) || command.contains(executable_name);
    executable_matches && expected.iter().skip(1).all(|arg| command.contains(arg))
}

#[allow(dead_code)]
enum ProcessCommandLine {
    Args(Vec<String>),
    Text(String),
}

#[cfg(target_os = "linux")]
fn read_process_command(pid: u32) -> Option<ProcessCommandLine> {
    let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args: Vec<String> = bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).to_string())
        .collect();
    if args.is_empty() {
        None
    } else {
        Some(ProcessCommandLine::Args(args))
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn read_process_command(pid: u32) -> Option<ProcessCommandLine> {
    let output = Command::new("ps")
        .arg("-ww")
        .arg("-p")
        .arg(pid.to_string())
        .arg("-o")
        .arg("command=")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(ProcessCommandLine::Text(text))
    }
}

#[cfg(windows)]
fn read_process_command(pid: u32) -> Option<ProcessCommandLine> {
    let command = format!(
        "(Get-CimInstance Win32_Process -Filter 'ProcessId = {pid}' -ErrorAction Stop).CommandLine"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &command])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(ProcessCommandLine::Text(text))
}

fn signal_daemon_process(metadata: &DaemonMetadata, signal: i32) {
    #[cfg(windows)]
    {
        let _ = signal;
        let _ = Command::new("taskkill")
            .args(["/PID", &metadata.pid.to_string(), "/T", "/F"])
            .status();
    }
    #[cfg(unix)]
    {
        signal_process(metadata.pid, signal);
        signal_process_group(metadata.process_group_id.unwrap_or(metadata.pid), signal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn health_writer_retains_heartbeat_and_disconnect_cause_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let paths = resolve_daemon_paths("test", Some(dir.path())).unwrap();
        let (health, writer) = HealthReporter::spawn(paths.clone(), 2);
        health.report(HealthEvent::Connected);
        health.report(HealthEvent::Connected);
        health.report(HealthEvent::Heartbeat);
        health.report(HealthEvent::Restarting);
        health.report(HealthEvent::Connected);
        health.report(HealthEvent::Disconnected("control stream closed"));
        writer.await.unwrap();
        record_stopped(&paths).await;
        let snapshot = daemon_status("test", Some(dir.path()))
            .await
            .unwrap()
            .health
            .unwrap();
        assert_eq!(snapshot.state.as_deref(), Some("disconnected"));
        assert_eq!(snapshot.reconnect_attempts, 1);
        assert!(snapshot.last_heartbeat_at.is_some());
        assert!(snapshot.updated_at.is_some());
        assert_eq!(
            snapshot.last_disconnect_reason.as_deref(),
            Some("control stream closed")
        );
    }

    #[test]
    fn safe_name_removes_unsafe_segments() {
        assert_eq!(safe_name(" opencode/main "), "opencode-main");
        assert_eq!(safe_name("///"), "default");
        assert_eq!(safe_name("alpha_beta.1"), "alpha_beta.1");
    }

    #[test]
    fn metadata_defaults_missing_optional_fields() {
        let metadata: DaemonMetadata = serde_json::from_value(json!({
            "name": "opencode-main",
            "pid": 1234,
            "config_path": "/tmp/cheers-daemon.toml",
            "started_at": "2026-06-02T00:00:00Z",
            "cwd": "/tmp",
            "argv": [
                "/usr/local/bin/cce-acp-connector",
                "run",
                "--config",
                "/tmp/cheers-daemon.toml",
                "--name",
                "opencode-main"
            ],
            "stdout_log_path": "/tmp/stdout.log",
            "stderr_log_path": "/tmp/stderr.log"
        }))
        .expect("old metadata should deserialize");

        assert_eq!(metadata.schema_version, DAEMON_METADATA_VERSION);
        assert!(metadata.runtime_kind.is_none());
        assert!(metadata.process_group_id.is_none());
    }

    #[tokio::test]
    async fn status_inventory_rejects_a_live_pid_with_another_command() {
        let dir = tempfile::tempdir().unwrap();
        let paths = resolve_daemon_paths("stale", Some(dir.path())).unwrap();
        let metadata = DaemonMetadata {
            schema_version: 1,
            runtime_kind: Some(DAEMON_RUNTIME_KIND.into()),
            name: "stale".into(),
            pid: std::process::id(),
            process_group_id: None,
            executable_path: Some(PathBuf::from("/nonexistent/cce-acp-connector")),
            config_path: dir.path().join("config.toml"),
            started_at: Utc::now().to_rfc3339(),
            cwd: dir.path().into(),
            argv: vec![
                "/nonexistent/cce-acp-connector".into(),
                "run".into(),
                "--config".into(),
                "config.toml".into(),
                "--name".into(),
                "stale".into(),
            ],
            stdout_log_path: paths.stdout_log_path.clone(),
            stderr_log_path: paths.stderr_log_path.clone(),
        };
        write_metadata(&paths, &metadata).await.unwrap();
        assert!(
            pid_is_running(metadata.pid),
            "the test's own PID must be alive"
        );
        let instances = list_daemons(Some(dir.path())).await.unwrap();
        assert_eq!(instances.len(), 1);
        assert!(
            !instances[0].running,
            "an unrelated live process is not a daemon"
        );
        let json = serde_json::to_value(DaemonStatusReport::new(instances)).unwrap();
        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["instances"][0]["running"], false);
        assert!(json["instances"][0].get("paths").is_none());
    }

    #[tokio::test]
    async fn status_inventory_propagates_unreadable_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let paths = resolve_daemon_paths("broken", Some(dir.path())).unwrap();
        fs::create_dir_all(&paths.service_dir).unwrap();
        fs::write(&paths.metadata_path, "not JSON").unwrap();
        assert!(list_daemons(Some(dir.path())).await.is_err());
    }

    #[test]
    fn argv_match_requires_the_supervisor_invocation() {
        let expected = vec![
            "/usr/local/bin/cce-acp-connector".to_string(),
            "run".to_string(),
            "--config".to_string(),
            "/tmp/cheers-daemon.toml".to_string(),
            "--name".to_string(),
            "opencode-main".to_string(),
        ];
        assert!(argv_matches_expected(&expected, &expected));

        let wrong_config = vec![
            "/usr/local/bin/cce-acp-connector".to_string(),
            "run".to_string(),
            "--config".to_string(),
            "/tmp/other.toml".to_string(),
            "--name".to_string(),
            "opencode-main".to_string(),
        ];
        assert!(!argv_matches_expected(&wrong_config, &expected));
    }

    #[test]
    fn command_text_match_accepts_ps_style_output() {
        let expected = vec![
            "/Users/me/bin/cce-acp-connector".to_string(),
            "run".to_string(),
            "--config".to_string(),
            "/tmp/cheers-daemon.toml".to_string(),
            "--name".to_string(),
            "opencode-main".to_string(),
        ];
        assert!(command_text_matches_expected(
            "/Users/me/bin/cce-acp-connector run --config /tmp/cheers-daemon.toml --name opencode-main",
            &expected,
        ));
        assert!(!command_text_matches_expected(
            "/Users/me/bin/cce-acp-connector run --config /tmp/cheers-daemon.toml --name other",
            &expected,
        ));
    }
}
