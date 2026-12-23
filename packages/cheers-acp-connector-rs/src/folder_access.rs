//! Host-local folder grants for connector instances installed by install.sh.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use toml_edit::{Array, DocumentMut, Item};

fn config_dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("CHEERS_CONFIG_DIR") {
        return Ok(PathBuf::from(path));
    }
    Ok(
        PathBuf::from(std::env::var_os("HOME").ok_or_else(|| anyhow!("HOME is not set"))?)
            .join(".cheers"),
    )
}

fn installed_configs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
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
    Ok(paths)
}

fn matching_account(doc: &DocumentMut, binding_id: &str) -> Option<String> {
    let accounts = doc.get("accounts")?.as_table_like()?;
    accounts.iter().find_map(|(id, account)| {
        let url = account.get("bridge")?.get("control_url")?.as_str()?;
        let url = reqwest::Url::parse(url).ok()?;
        url.query_pairs()
            .any(|(key, value)| key == "binding_id" && value == binding_id)
            .then(|| id.to_owned())
    })
}

fn find_config(dir: &Path, binding_id: &str) -> Result<(PathBuf, String)> {
    let mut match_found = None;
    for path in installed_configs(dir)? {
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let doc = text
            .parse::<DocumentMut>()
            .with_context(|| format!("invalid TOML in {}", path.display()))?;
        if let Some(account) = matching_account(&doc, binding_id) {
            if path.file_name().and_then(|name| name.to_str())
                != Some(format!("cheers-daemon.{account}.toml").as_str())
            {
                bail!("matching connector config does not use the installed service name; edit it manually");
            }
            if match_found.is_some() {
                bail!("multiple connector configs match this binding; edit them manually");
            }
            match_found = Some((path, account));
        }
    }
    match_found.ok_or_else(|| {
        anyhow!(
            "no installed connector config matches this binding in {}",
            dir.display()
        )
    })
}

fn append_root(config: &Path, account_id: &str, binding_id: &str, root: &Path) -> Result<bool> {
    let canonical = root
        .canonicalize()
        .with_context(|| format!("folder does not exist: {}", root.display()))?;
    if !canonical.is_dir() {
        bail!("folder is not a directory: {}", root.display());
    }
    let canonical = canonical.to_string_lossy().into_owned();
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
    if roots
        .iter()
        .any(|entry| entry.as_str() == Some(canonical.as_str()))
    {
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
    updated.push(canonical);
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

fn restart_installed_service(dir: &Path, account_id: &str) -> Result<bool> {
    if !account_id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        bail!("connector account name cannot be used as a service name");
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or_else(|| anyhow!("HOME is not set"))?);
    let (program, args, unit) = if cfg!(target_os = "macos") {
        let label = format!("com.cheers.connector.{account_id}");
        let plist = home
            .join("Library/LaunchAgents")
            .join(format!("{label}.plist"));
        (
            "launchctl",
            vec![
                "kickstart".to_owned(),
                "-k".to_owned(),
                format!("gui/{}/{label}", unsafe { libc::geteuid() }),
            ],
            plist,
        )
    } else {
        let name = format!("cheers-connector-{account_id}.service");
        let unit = home.join(".config/systemd/user").join(&name);
        (
            "systemctl",
            vec!["--user".to_owned(), "restart".to_owned(), name],
            unit,
        )
    };
    if !unit.is_file() {
        return Ok(false);
    }
    let status = Command::new(program).args(args).status().with_context(|| {
        format!(
            "could not restart connector service; config was updated at {}",
            dir.display()
        )
    })?;
    if !status.success() {
        bail!("connector config was updated, but its service did not restart; restart it manually");
    }
    Ok(true)
}

pub async fn allow_root(binding_id: &str, root: &Path) -> Result<()> {
    let dir = config_dir()?;
    let (config, account_id) = find_config(&dir, binding_id)?;
    if !append_root(&config, &account_id, binding_id, root)? {
        println!("folder is already allowed: {}", root.display());
        return Ok(());
    }
    if restart_installed_service(&dir, &account_id)? {
        println!("allowed folder and restarted connector: {}", root.display());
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
        assert!(append_root(&found, &account, "first-binding", &root).is_err());
        assert!(append_root(&found, &account, "second-binding", &root).unwrap());
        assert!(!append_root(&found, &account, "second-binding", &root).unwrap());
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
        assert!(append_root(&config, "bot", "binding", &dir.path().join("missing")).is_err());
        assert_eq!(fs::read_to_string(config).unwrap(), original);
    }
}
