//! Host-local connector inventory and folder grants for all installation modes.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use toml_edit::{Array, DocumentMut, Item};

use crate::daemon::{list_daemons, restart_daemon, DaemonStatus, StartDaemonOptions};

#[derive(Serialize)]
pub struct LocalInstanceReport {
    schema_version: u32,
    pub instances: Vec<LocalInstance>,
}

#[derive(Serialize)]
pub struct LocalInstance {
    pub name: String,
    pub binding_id: String,
    pub config_path: String,
    pub runtime: &'static str,
}

fn config_dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("CHEERS_CONFIG_DIR") {
        return Ok(PathBuf::from(path));
    }
    Ok(user_home()?.join(".cheers"))
}

fn user_home() -> Result<PathBuf> {
    #[cfg(windows)]
    const HOME_VAR: &str = "USERPROFILE";
    #[cfg(not(windows))]
    const HOME_VAR: &str = "HOME";
    Ok(PathBuf::from(
        std::env::var_os(HOME_VAR).ok_or_else(|| anyhow!("{HOME_VAR} is not set"))?,
    ))
}

fn installed_configs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(paths),
        Err(error) => return Err(error).with_context(|| format!("cannot read {}", dir.display())),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("cheers-daemon.")
            && name.ends_with(".toml")
            && entry.file_type()?.is_file()
        {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

fn config_bindings(doc: &DocumentMut) -> Vec<(String, String)> {
    let Some(accounts) = doc.get("accounts").and_then(Item::as_table_like) else {
        return Vec::new();
    };
    accounts
        .iter()
        .filter_map(|(id, account)| {
            let url = account.get("bridge")?.get("control_url")?.as_str()?;
            let url = reqwest::Url::parse(url).ok()?;
            url.query_pairs()
                .find(|(key, value)| key == "binding_id" && !value.is_empty())
                .map(|(_, value)| (id.to_owned(), value.into_owned()))
        })
        .collect()
}

fn matching_account(doc: &DocumentMut, binding_id: &str) -> Option<String> {
    let mut matches = config_bindings(doc)
        .into_iter()
        .filter(|(_, binding)| binding == binding_id)
        .map(|(account, _)| account);
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

#[cfg(test)]
fn find_config(dir: &Path, binding_id: &str) -> Result<(PathBuf, String)> {
    find_config_paths(&installed_configs(dir)?, binding_id)
}

fn find_config_paths(paths: &[PathBuf], binding_id: &str) -> Result<(PathBuf, String)> {
    let mut match_found = None;
    for path in paths {
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let doc = text
            .parse::<DocumentMut>()
            .with_context(|| format!("invalid TOML in {}", path.display()))?;
        if let Some(account) = matching_account(&doc, binding_id) {
            if match_found.is_some() {
                bail!("multiple connector configs match this binding; edit them manually");
            }
            match_found = Some((path.clone(), account));
        } else if config_bindings(&doc)
            .iter()
            .any(|(_, binding)| binding == binding_id)
        {
            bail!("multiple accounts match this binding; edit them manually");
        }
    }
    match_found.ok_or_else(|| anyhow!("no local connector config matches this binding"))
}

fn candidate_configs(dir: &Path, daemons: &[DaemonStatus]) -> Result<Vec<PathBuf>> {
    let mut configs = installed_configs(dir)?;
    let mut known: HashSet<PathBuf> = configs
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .collect();
    for status in daemons {
        if let Some(path) = status
            .metadata
            .as_ref()
            .map(|metadata| &metadata.config_path)
        {
            if let Ok(canonical) = path.canonicalize() {
                if known.insert(canonical.clone()) {
                    configs.push(canonical);
                }
            }
        }
    }
    configs.sort();
    Ok(configs)
}

fn service_unit(config: &Path, account_id: &str) -> Option<PathBuf> {
    if config.parent()?.canonicalize().ok()? != config_dir().ok()?.canonicalize().ok()? {
        return None;
    }
    if config.file_name()?.to_str()? != format!("cheers-daemon.{account_id}.toml")
        || !account_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let home = user_home().ok()?;
    #[cfg(target_os = "macos")]
    return Some(home.join(format!(
        "Library/LaunchAgents/com.cheers.connector.{account_id}.plist"
    )));
    #[cfg(target_os = "linux")]
    return Some(home.join(format!(
        ".config/systemd/user/cheers-connector-{account_id}.service"
    )));
    #[cfg(windows)]
    return Some(
        config
            .parent()?
            .join(format!("cheers-connector-{account_id}.task")),
    );
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        None
    }
}

pub async fn list_local(daemon_home: Option<&Path>) -> Result<LocalInstanceReport> {
    list_local_in(&config_dir()?, daemon_home).await
}

async fn list_local_in(dir: &Path, daemon_home: Option<&Path>) -> Result<LocalInstanceReport> {
    let daemons = list_daemons(daemon_home).await?;
    let mut bindings = HashSet::new();
    let mut instances = Vec::new();
    for config in candidate_configs(dir, &daemons)? {
        let text = fs::read_to_string(&config)?;
        let doc = text.parse::<DocumentMut>()?;
        let canonical = config.canonicalize()?;
        let matches: Vec<_> = daemons
            .iter()
            .filter(|status| {
                status
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.config_path.canonicalize().ok())
                    .as_ref()
                    == Some(&canonical)
            })
            .collect();
        if matches.len() > 1 {
            bail!(
                "multiple desktop daemons use connector config {}",
                canonical.display()
            );
        }
        let daemon = matches.first().copied();
        let name = daemon
            .map(|status| status.name.as_str())
            .or_else(|| {
                config
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(|stem| stem.strip_prefix("cheers-daemon."))
            })
            .ok_or_else(|| anyhow!("invalid connector config name"))?;
        for (account, binding_id) in config_bindings(&doc) {
            if !bindings.insert(binding_id.clone()) {
                bail!("multiple local connector accounts match binding {binding_id}");
            }
            let service = service_unit(&config, &account).is_some_and(|unit| unit.is_file());
            if service && daemon.is_some() {
                bail!("connector {name} has both a system service and a desktop daemon");
            }
            instances.push(LocalInstance {
                name: name.to_owned(),
                binding_id,
                config_path: canonical.to_string_lossy().into_owned(),
                runtime: if service {
                    "service"
                } else if daemon.is_some() {
                    "daemon"
                } else {
                    "configuration"
                },
            });
        }
    }
    Ok(LocalInstanceReport {
        schema_version: 1,
        instances,
    })
}

fn append_roots(
    config: &Path,
    account_id: &str,
    binding_id: &str,
    paths: &[PathBuf],
) -> Result<bool> {
    let mut canonical = Vec::new();
    for root in paths {
        let path = root
            .canonicalize()
            .with_context(|| format!("folder does not exist: {}", root.display()))?;
        if !path.is_dir() {
            bail!("folder is not a directory: {}", root.display());
        }
        canonical.push(path.to_string_lossy().into_owned());
    }
    let text = fs::read_to_string(config)?;
    let mut doc = text.parse::<DocumentMut>()?;
    if matching_account(&doc, binding_id).as_deref() != Some(account_id) {
        bail!("connector binding changed; no folder access was granted");
    }
    let roots = doc
        .get_mut("accounts")
        .and_then(Item::as_table_like_mut)
        .and_then(|accounts| accounts.get_mut(account_id))
        .and_then(Item::as_table_like_mut)
        .and_then(|account| account.get_mut("policy"))
        .and_then(Item::as_table_like_mut)
        .and_then(|policy| policy.get_mut("workspace"))
        .and_then(Item::as_table_like_mut)
        .and_then(|workspace| workspace.get_mut("allowed_roots"))
        .and_then(Item::as_array_mut)
        .ok_or_else(|| anyhow!("connector config has no allowed_roots array for {account_id}"))?;
    let additions: Vec<_> = canonical
        .into_iter()
        .filter(|path| {
            !roots
                .iter()
                .any(|entry| entry.as_str() == Some(path.as_str()))
        })
        .collect();
    if additions.is_empty() {
        return Ok(false);
    }
    let mut updated = Array::new();
    for entry in roots.iter() {
        updated.push(
            entry
                .as_str()
                .ok_or_else(|| anyhow!("allowed_roots contains a non-string value"))?,
        );
    }
    for path in additions {
        if !updated
            .iter()
            .any(|entry| entry.as_str() == Some(path.as_str()))
        {
            updated.push(path);
        }
    }
    *roots = updated;

    let temporary = config.with_extension(format!("toml.{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.set_permissions(fs::metadata(config)?.permissions())?;
        file.write_all(doc.to_string().as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, config)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    Ok(true)
}

fn restart_installed_service(config: &Path, account_id: &str) -> Result<bool> {
    let Some(unit) = service_unit(config, account_id) else {
        return Ok(false);
    };
    if !unit.is_file() {
        return Ok(false);
    }
    #[cfg(target_os = "macos")]
    let (program, args) = {
        let label = format!("com.cheers.connector.{account_id}");
        (
            "launchctl",
            vec![
                "kickstart".to_owned(),
                "-k".to_owned(),
                format!("gui/{}/{label}", unsafe { libc::geteuid() }),
            ],
        )
    };
    #[cfg(target_os = "linux")]
    let (program, args) = {
        let name = format!("cheers-connector-{account_id}.service");
        (
            "systemctl",
            vec!["--user".to_owned(), "restart".to_owned(), name],
        )
    };
    #[cfg(windows)]
    {
        let task = format!("CheersConnector-{account_id}");
        let registered = Command::new("schtasks")
            .args(["/Query", "/TN", &task])
            .status()
            .context("could not find Windows connector task")?;
        if !registered.success() {
            bail!("connector config was updated, but its Windows task is missing");
        }
        let _ = Command::new("schtasks")
            .args(["/End", "/TN", &task])
            .status();
        let start = Command::new("schtasks")
            .args(["/Run", "/TN", &task])
            .status()
            .context("could not start Windows connector task")?;
        if !start.success() {
            bail!("connector config was updated, but its Windows task did not start");
        }
        return Ok(true);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    return Ok(false);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let status = Command::new(program).args(args).status().with_context(|| {
            format!(
                "could not restart connector service; config was updated at {}",
                config.display()
            )
        })?;
        if !status.success() {
            bail!("connector config was updated, but its service did not restart; restart it manually");
        }
        Ok(true)
    }
}

pub async fn allow_roots(
    binding_id: &str,
    roots: &[PathBuf],
    daemon_home: Option<&Path>,
) -> Result<()> {
    let dir = config_dir()?;
    let daemons = list_daemons(daemon_home).await?;
    let (config, account_id) = find_config_paths(&candidate_configs(&dir, &daemons)?, binding_id)?;
    let canonical = config.canonicalize()?;
    let mut matches = daemons.into_iter().filter(|status| {
        status
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.config_path.canonicalize().ok())
            .as_ref()
            == Some(&canonical)
    });
    let daemon = matches.next();
    if matches.next().is_some() {
        bail!("multiple desktop daemons use this connector config");
    }
    let service = service_unit(&config, &account_id).is_some_and(|unit| unit.is_file());
    if service && daemon.is_some() {
        bail!("this connector has both a system service and a desktop daemon");
    }
    if !append_roots(&config, &account_id, binding_id, roots)? {
        println!("folder is already allowed");
        return Ok(());
    }
    if service {
        restart_installed_service(&config, &account_id)?;
        println!("allowed folder and restarted connector");
    } else if let Some(daemon) = daemon {
        if daemon.running {
            restart_daemon(StartDaemonOptions {
                name: daemon.name,
                config_path: canonical,
                home_dir: daemon_home.map(Path::to_path_buf),
            })
            .await
            .context("connector config was updated, but its daemon did not restart")?;
            println!("allowed folder and restarted connector");
        } else {
            println!("allowed folder; the connector will use it when started");
        }
    } else {
        println!(
            "allowed folder in {}; restart this connector to apply the change",
            config.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_changes_only_matching_binding_and_keeps_other_config_content() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".cheers");
        fs::create_dir(&dir).unwrap();
        let first = dir.join("cheers-daemon.first.toml");
        let second = dir.join("cheers-daemon.second.toml");
        let template = |binding: &str, account: &str| {
            format!("# keep this comment\n[accounts.{account}.bridge]\ncontrol_url = 'https://example.test/control?binding_id={binding}'\n[accounts.{account}.policy.workspace]\nallowed_roots = ['/existing']\n")
        };
        fs::write(&first, template("first-binding", "first")).unwrap();
        fs::write(&second, template("second-binding", "second")).unwrap();
        let root = home.path().join("Project with spaces");
        fs::create_dir(&root).unwrap();

        let (found, account) = find_config(&dir, "second-binding").unwrap();
        assert_eq!(found, second);
        assert!(append_roots(
            &found,
            &account,
            "first-binding",
            std::slice::from_ref(&root)
        )
        .is_err());
        assert!(append_roots(
            &found,
            &account,
            "second-binding",
            std::slice::from_ref(&root)
        )
        .unwrap());
        assert!(!append_roots(
            &found,
            &account,
            "second-binding",
            std::slice::from_ref(&root)
        )
        .unwrap());
        assert_eq!(
            fs::read_to_string(first).unwrap(),
            template("first-binding", "first")
        );
        let edited = fs::read_to_string(second).unwrap();
        assert!(edited.contains("# keep this comment"));
        assert!(edited.contains("/existing"));
        assert!(edited.contains(root.to_str().unwrap()));
    }

    #[test]
    fn invalid_folder_does_not_change_config() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        let original = "[accounts.bot.policy.workspace]\nallowed_roots = []\n";
        fs::write(&config, original).unwrap();
        assert!(append_roots(&config, "bot", "binding", &[dir.path().join("missing")]).is_err());
        assert_eq!(fs::read_to_string(config).unwrap(), original);
    }

    #[test]
    fn desktop_named_config_can_be_found_by_binding() {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join("cheers-daemon.host-one.toml");
        fs::write(&config, "[accounts.bot.bridge]\ncontrol_url = 'https://example.test/control?binding_id=host-binding'\n[accounts.bot.policy.workspace]\nallowed_roots = []\n").unwrap();
        let (found, account) = find_config(home.path(), "host-binding").unwrap();
        assert_eq!(found, config);
        assert_eq!(account, "bot");
    }

    #[test]
    fn duplicate_bindings_fail_closed() {
        let home = tempfile::tempdir().unwrap();
        let config = "[accounts.bot.bridge]\ncontrol_url = 'https://example.test/control?binding_id=duplicate'\n";
        fs::write(home.path().join("cheers-daemon.first.toml"), config).unwrap();
        fs::write(home.path().join("cheers-daemon.second.toml"), config).unwrap();
        assert!(find_config(home.path(), "duplicate").is_err());
    }

    #[test]
    fn multiple_roots_are_validated_before_writing() {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join("config.toml");
        let original = "[accounts.bot.bridge]\ncontrol_url = 'https://example.test/control?binding_id=host-binding'\n[accounts.bot.policy.workspace]\nallowed_roots = []\n";
        fs::write(&config, original).unwrap();
        let root = home.path().join("project");
        fs::create_dir(&root).unwrap();
        assert!(append_roots(
            &config,
            "bot",
            "host-binding",
            &[root, home.path().join("missing")]
        )
        .is_err());
        assert_eq!(fs::read_to_string(config).unwrap(), original);
    }

    #[tokio::test]
    async fn local_inventory_includes_desktop_named_config_without_daemon_metadata() {
        let home = tempfile::tempdir().unwrap();
        let config_dir = home.path().join("configs");
        fs::create_dir(&config_dir).unwrap();
        fs::write(config_dir.join("cheers-daemon.host-one.toml"),
            "[accounts.bot.bridge]\ncontrol_url = 'https://example.test/control?binding_id=host-binding'\n").unwrap();
        let report = list_local_in(&config_dir, Some(&home.path().join("daemons")))
            .await
            .unwrap();
        assert_eq!(report.instances.len(), 1);
        assert_eq!(report.instances[0].name, "host-one");
        assert_eq!(report.instances[0].binding_id, "host-binding");
        assert_eq!(report.instances[0].runtime, "configuration");
    }

    #[tokio::test]
    async fn local_inventory_rejects_duplicate_bindings() {
        let home = tempfile::tempdir().unwrap();
        let config_dir = home.path().join("configs");
        fs::create_dir(&config_dir).unwrap();
        let content = "[accounts.bot.bridge]\ncontrol_url = 'https://example.test/control?binding_id=duplicate'\n";
        fs::write(config_dir.join("cheers-daemon.first.toml"), content).unwrap();
        fs::write(config_dir.join("cheers-daemon.second.toml"), content).unwrap();
        assert!(
            list_local_in(&config_dir, Some(&home.path().join("daemons")))
                .await
                .is_err()
        );
    }
}
