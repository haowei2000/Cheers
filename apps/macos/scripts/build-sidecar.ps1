# Build the Connector and stage it as a Tauri sidecar for Windows.
# Sidecar binaries must carry the target-triple suffix + .exe (Tauri contract).
$ErrorActionPreference = "Stop"

$AppDir = Split-Path -Parent $PSScriptRoot
Push-Location $AppDir
try {
    $hostLine = (rustc -vV | Where-Object { $_ -like "host: *" })
    $triple = $hostLine.Substring(6).Trim()
    $destDir = Join-Path $AppDir "src-tauri\binaries"
    $dest = Join-Path $destDir "cce-acp-connector-$triple.exe"

    cargo build --release `
        --manifest-path ..\..\packages\cheers-acp-connector-rs\Cargo.toml `
        --bin cce-acp-connector

    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
    Copy-Item -Force "..\..\packages\cheers-acp-connector-rs\target\release\cce-acp-connector.exe" $dest
    Write-Host "sidecar staged: $dest"
} finally {
    Pop-Location
}
