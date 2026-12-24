//! OS-specific helpers shared by the desktop shell (macOS + Windows).

use std::path::{Path, PathBuf};
use std::{env, fs};

/// Auth `client` field sent to the gateway for this shell.
pub fn auth_client() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "web"
    }
}

/// Human-readable device name for session listings.
pub fn auth_device_name() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Mac"
    }
    #[cfg(target_os = "windows")]
    {
        "Windows"
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Desktop"
    }
}

pub fn open_https_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(url)
            .spawn()
            .map_err(|_| "Could not open the system browser".to_string())?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        // `cmd /C start "" <url>` — empty title avoids treating the URL as a title.
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|_| "Could not open the system browser".to_string())?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = url;
        Err("opening URLs is not supported on this platform".into())
    }
}

/// Best-effort process liveness for the connector list / supervisor.
pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output();
        match output {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                text.lines().any(|line| {
                    line.split_whitespace()
                        .nth(1)
                        .is_some_and(|column| column == pid.to_string())
                })
            }
            _ => false,
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Restrict a token/secret file to the current user when the OS supports it.
pub fn set_owner_only_secret(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, PermissionsExt::from_mode(0o600));
    }
    #[cfg(windows)]
    {
        // Best-effort: strip inheritance and grant the current user full control.
        let user = env::var("USERNAME").unwrap_or_else(|_| "Users".into());
        let path_str = path.to_string_lossy();
        let grant = format!("{user}:F");
        let _ = std::process::Command::new("icacls")
            .args([&*path_str, "/inheritance:r", "/grant:r", &grant])
            .status();
    }
}

pub fn path_is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        match path.extension().and_then(|e| e.to_str()) {
            Some(ext) => {
                let ext = ext.to_ascii_lowercase();
                matches!(ext.as_str(), "exe" | "cmd" | "bat" | "com" | "ps1")
                    || path.is_file()
            }
            // Extension-less scripts (e.g. npm shims without .cmd in rare layouts)
            // still count if the file exists — `resolve_on_login_path` also tries
            // `.cmd` / `.exe` suffixes on Windows.
            None => path.is_file(),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.is_file()
    }
}

/// Directories to search for agent adapters / `gh` / editors.
pub fn login_path_dirs() -> Vec<PathBuf> {
    let mut path_dirs: Vec<PathBuf> = Vec::new();

    #[cfg(unix)]
    {
        let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let out = std::process::Command::new(&shell)
            .args(["-lic", "printf %s \"$PATH\""])
            .output()
            .ok();
        if let Some(p) = out
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        {
            path_dirs.extend(p.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
        }
        if let Some(home) = dirs::home_dir() {
            for extra in [".local/bin", ".cargo/bin", ".bun/bin", ".npm-global/bin"] {
                path_dirs.push(home.join(extra));
            }
        }
        for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            path_dirs.push(PathBuf::from(extra));
        }
    }

    #[cfg(windows)]
    {
        if let Ok(path) = env::var("PATH") {
            path_dirs.extend(path.split(';').filter(|s| !s.is_empty()).map(PathBuf::from));
        }
        if let Some(home) = dirs::home_dir() {
            for extra in [
                ".cargo\\bin",
                ".local\\bin",
                "AppData\\Roaming\\npm",
                "AppData\\Local\\Programs\\Microsoft VS Code\\bin",
                "AppData\\Local\\Programs\\cursor\\resources\\app\\bin",
            ] {
                path_dirs.push(home.join(extra));
            }
        }
        if let Ok(local) = env::var("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            path_dirs.push(local.join("Programs\\Microsoft VS Code\\bin"));
            path_dirs.push(local.join("Programs\\cursor\\resources\\app\\bin"));
        }
    }

    path_dirs
}

/// Resolve `cmd` on the login PATH. On Windows also tries `cmd.exe` / `cmd.cmd`.
pub fn resolve_on_login_path(cmd: &str) -> Option<PathBuf> {
    let candidates: Vec<String> = {
        #[cfg(windows)]
        {
            if cmd.contains('.') {
                vec![cmd.to_string()]
            } else {
                vec![
                    format!("{cmd}.exe"),
                    format!("{cmd}.cmd"),
                    format!("{cmd}.bat"),
                    cmd.to_string(),
                ]
            }
        }
        #[cfg(not(windows))]
        {
            vec![cmd.to_string()]
        }
    };

    for dir in login_path_dirs() {
        for name in &candidates {
            let candidate = dir.join(name);
            if candidate.is_file() && path_is_executable(&candidate) {
                return candidate.canonicalize().ok().or(Some(candidate));
            }
        }
    }
    None
}

/// Parse `ps -o pid=,rss=,%cpu=,stat=` output (unix). Kept here so health stays
/// unit-testable without spawning `ps` on every assertion.
#[cfg(any(unix, test))]
pub fn parse_ps_group(text: &str, pid: u32) -> Option<(f32, u64, u32, Option<String>)> {
    let mut cpu = 0.0f32;
    let mut mem: u64 = 0;
    let mut count = 0u32;
    let mut leader_state = None;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(row_pid), Some(rss), Some(pcpu), stat) =
            (it.next(), it.next(), it.next(), it.next())
        else {
            continue;
        };
        let Ok(row_pid) = row_pid.parse::<u32>() else {
            continue;
        };
        mem += rss.parse::<u64>().unwrap_or(0).saturating_mul(1024);
        cpu += pcpu.parse::<f32>().unwrap_or(0.0);
        count += 1;
        if row_pid == pid {
            leader_state = stat.map(str::to_string);
        }
    }
    (count > 0).then_some((cpu, mem, count, leader_state))
}

/// Sample process CPU/memory for the health panel. Unix uses `ps`; Windows
/// returns a minimal alive snapshot (no per-group CPU via `ps`).
pub fn sample_group(pid: u32, pgid: Option<u32>) -> Option<(f32, u64, u32, Option<String>)> {
    #[cfg(unix)]
    {
        let mut cmd = std::process::Command::new("ps");
        cmd.arg("-o").arg("pid=,rss=,%cpu=,stat=");
        match pgid {
            Some(g) => {
                cmd.arg("-g").arg(g.to_string());
            }
            None => {
                cmd.arg("-p").arg(pid.to_string());
            }
        };
        let out = cmd.output().ok()?;
        if !out.status.success() {
            return None;
        }
        parse_ps_group(&String::from_utf8_lossy(&out.stdout), pid)
    }
    #[cfg(windows)]
    {
        let _ = pgid;
        if !pid_alive(pid) {
            return None;
        }
        // tasklist does not give cheap CPU%; report alive + unknown mem.
        Some((0.0, 0, 1, Some("R".into())))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (pid, pgid);
        None
    }
}

pub fn folder_opener() -> (&'static str, &'static str) {
    #[cfg(target_os = "macos")]
    {
        ("finder", "Finder")
    }
    #[cfg(target_os = "windows")]
    {
        ("explorer", "Explorer")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        ("files", "Files")
    }
}

/// (key, label, detect-command) for editors. macOS also uses bundle ids via
/// Spotlight; Windows detects by resolving the command on PATH.
pub fn known_editors() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        ("vscode", "VS Code", "code"),
        ("cursor", "Cursor", "cursor"),
        ("zed", "Zed", "zed"),
        ("webstorm", "WebStorm", "webstorm"),
        ("pycharm", "PyCharm", "pycharm"),
        ("rustrover", "RustRover", "rustrover"),
        ("sublime", "Sublime Text", "subl"),
    ]
}

#[cfg(target_os = "macos")]
const MAC_EDITOR_BUNDLES: &[(&str, &str)] = &[
    ("vscode", "com.microsoft.VSCode"),
    ("cursor", "com.todesktop.230313mzl4w4u92"),
    ("zed", "dev.zed.Zed"),
    ("webstorm", "com.jetbrains.WebStorm"),
    ("pycharm", "com.jetbrains.pycharm"),
    ("rustrover", "com.jetbrains.RustRover"),
    ("sublime", "com.sublimetext.4"),
];

pub fn available_openers() -> Vec<(String, String)> {
    let (folder_key, folder_label) = folder_opener();
    let mut out = vec![(folder_key.into(), folder_label.into())];

    #[cfg(target_os = "macos")]
    {
        for (key, label, _) in known_editors() {
            if let Some((_, bundle)) = MAC_EDITOR_BUNDLES.iter().find(|(k, _)| k == key) {
                if bundle_installed(bundle) {
                    out.push(((*key).into(), (*label).into()));
                }
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        for (key, label, cmd) in known_editors() {
            if resolve_on_login_path(cmd).is_some() {
                out.push(((*key).into(), (*label).into()));
            }
        }
    }

    out
}

#[cfg(target_os = "macos")]
fn bundle_installed(bundle_id: &str) -> bool {
    std::process::Command::new("mdfind")
        .arg(format!("kMDItemCFBundleIdentifier == '{bundle_id}'"))
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

pub fn run_opener(opener: &str, canon: &Path) -> Result<(), String> {
    let (folder_key, _) = folder_opener();
    if opener == folder_key || opener == "finder" || opener == "explorer" {
        return reveal_in_folder(canon);
    }

    #[cfg(target_os = "macos")]
    {
        let bundle_id = MAC_EDITOR_BUNDLES
            .iter()
            .find(|(k, _)| *k == opener)
            .map(|(_, id)| *id)
            .ok_or_else(|| format!("unknown opener: {opener}"))?;
        let status = std::process::Command::new("open")
            .arg("-b")
            .arg(bundle_id)
            .arg(canon)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{opener} could not open the path"))
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let cmd_name = known_editors()
            .iter()
            .find(|(k, _, _)| *k == opener)
            .map(|(_, _, c)| *c)
            .ok_or_else(|| format!("unknown opener: {opener}"))?;
        let bin = resolve_on_login_path(cmd_name)
            .ok_or_else(|| format!("{opener} is not installed"))?;
        let status = std::process::Command::new(&bin)
            .arg(canon)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{opener} could not open the path"))
        }
    }
}

fn reveal_in_folder(canon: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .arg("-R")
            .arg(canon)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("Finder could not open the path".into())
        }
    }
    #[cfg(target_os = "windows")]
    {
        let status = std::process::Command::new("explorer")
            .arg(format!("/select,{}", canon.display()))
            .status()
            .map_err(|e| e.to_string())?;
        // explorer often returns non-zero even on success — treat spawn OK as success
        // when the process started.
        let _ = status;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = canon;
        Err("reveal is not supported on this platform".into())
    }
}

pub fn quarantine_downloaded_file(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("xattr")
            .args(["-w", "com.apple.quarantine", "0181;00000000;Cheers;"])
            .arg(path)
            .status();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
    }
}

pub fn git_command() -> &'static str {
    "git"
}

/// Interactive screenshot → PNG at `target`. Returns Ok(()) when a file was
/// written; Err("cancelled") when the user dismissed the picker.
pub fn capture_interactive_screenshot(target: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("screencapture")
            .arg("-i")
            .arg("-x")
            .arg(target)
            .status()
            .map_err(|e| format!("could not launch screencapture: {e}"))?;
        if !status.success() {
            return Err("screencapture failed".into());
        }
        if !target.exists() {
            return Err("cancelled".into());
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        // Interactive region capture via Snipping Tool → clipboard → PNG file.
        // `/clip` copies the snip to the clipboard (Win10+).
        let _ = std::process::Command::new("SnippingTool.exe")
            .arg("/clip")
            .status();
        // Also try the modern Screen Sketch URI (Win11).
        let _ = std::process::Command::new("explorer")
            .arg("ms-screenclip:")
            .status();

        let target_str = target.to_string_lossy().replace('\'', "''");
        let script = format!(
            r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$deadline = (Get-Date).AddSeconds(90)
while ((Get-Date) -lt $deadline) {{
  $img = [System.Windows.Forms.Clipboard]::GetImage()
  if ($img -ne $null) {{
    $img.Save('{target_str}', [System.Drawing.Imaging.ImageFormat]::Png)
    exit 0
  }}
  Start-Sleep -Milliseconds 400
}}
exit 2
"#
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
            .status()
            .map_err(|e| format!("could not read screenshot clipboard: {e}"))?;
        if !status.success() || !target.exists() {
            return Err("cancelled".into());
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = target;
        Err("screenshot is not supported on this platform".into())
    }
}

pub fn host_platform() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "darwin-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "darwin-x86_64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x86_64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-aarch64"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
    )))]
    {
        "unknown"
    }
}

pub fn run_login_shell(command: &str) -> std::io::Result<std::process::Output> {
    #[cfg(unix)]
    {
        let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        std::process::Command::new(&shell)
            .args(["-lic", command])
            .output()
    }
    #[cfg(windows)]
    {
        std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                command,
            ])
            .output()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = command;
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "login shell is not supported on this platform",
        ))
    }
}

/// Download `url` to `archive_path` then extract into `dest`.
pub fn download_and_extract_archive(
    url: &str,
    archive_path: &Path,
    dest: &Path,
) -> Result<(), String> {
    #[cfg(unix)]
    let download = format!(
        "curl -fsSL --retry 3 -o '{}' '{}'",
        archive_path.display(),
        url.replace('\'', "'\\''")
    );
    #[cfg(windows)]
    let download = format!(
        "curl.exe -fsSL --retry 3 -o \"{}\" \"{}\"",
        archive_path.display(),
        url.replace('"', "")
    );
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (url, archive_path, dest);
        return Err("download is not supported on this platform".into());
    }

    let out = run_login_shell(&download).map_err(|e| format!("download failed to start: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "download failed — {}",
            err.trim().lines().last().unwrap_or("see terminal")
        ));
    }

    #[cfg(target_os = "macos")]
    let extract = if archive_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        format!(
            "ditto -x -k '{}' '{}'",
            archive_path.display(),
            dest.display()
        )
    } else {
        format!(
            "tar -xzf '{}' -C '{}'",
            archive_path.display(),
            dest.display()
        )
    };
    #[cfg(target_os = "windows")]
    let extract = if archive_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        format!(
            "Expand-Archive -Force -Path \"{}\" -DestinationPath \"{}\"",
            archive_path.display(),
            dest.display()
        )
    } else {
        format!(
            "tar -xzf \"{}\" -C \"{}\"",
            archive_path.display(),
            dest.display()
        )
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let extract = format!(
        "tar -xzf '{}' -C '{}'",
        archive_path.display(),
        dest.display()
    );
    #[cfg(not(any(unix, windows)))]
    {
        return Err("extract is not supported on this platform".into());
    }

    let out = run_login_shell(&extract).map_err(|e| format!("extract failed to start: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "extract failed — {}",
            err.trim().lines().last().unwrap_or("see terminal")
        ));
    }
    let _ = fs::remove_file(archive_path);

    #[cfg(unix)]
    {
        let _ = std::process::Command::new("chmod")
            .args(["-R", "u+rx", &dest.to_string_lossy()])
            .status();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("xattr")
            .args(["-cr", &dest.to_string_lossy()])
            .status();
    }
    Ok(())
}

/// Install Astral `uv` when missing (platform installer).
pub fn ensure_uv_installed() -> Result<(), String> {
    if resolve_on_login_path("uvx").is_some() {
        return Ok(());
    }
    #[cfg(unix)]
    let install = "curl -LsSf https://astral.sh/uv/install.sh | sh";
    #[cfg(windows)]
    let install = "irm https://astral.sh/uv/install.ps1 | iex";
    #[cfg(not(any(unix, windows)))]
    {
        return Err("uv install is not supported on this platform".into());
    }
    let out = run_login_shell(install).map_err(|e| format!("uv install failed to start: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "uv install failed — {}",
            err.trim().lines().last().unwrap_or("see terminal")
        ));
    }
    Ok(())
}
