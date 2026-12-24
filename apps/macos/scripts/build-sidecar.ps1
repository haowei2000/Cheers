# Build connector + MCP sidecars for the Windows Tauri shell.
# Sidecar binaries must carry the target-triple suffix (Tauri contract) and .exe.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$hostLine = rustc -vV | Select-String "^host: "
if (-not $hostLine) { throw "could not detect rustc host triple" }
$triple = ($hostLine -replace "^host:\s+", "").Trim()

$binDir = "src-tauri\binaries"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

# Prefer package-local target dirs (not sandbox CARGO_TARGET_DIR).
$env:CARGO_TARGET_DIR = $null
Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue

Write-Host "Building cce-acp-connector ($triple)…"
cargo build --release --locked `
  --manifest-path ..\..\packages\cheers-acp-connector-rs\Cargo.toml `
  --bin cce-acp-connector `
  --target $triple

Write-Host "Building cheers-mcp-server ($triple)…"
cargo build --release --locked `
  --manifest-path ..\..\packages\cheers-mcp-server\Cargo.toml `
  --bin cheers-mcp-server `
  --target $triple

$connSrc = "..\..\packages\cheers-acp-connector-rs\target\$triple\release\cce-acp-connector.exe"
if (-not (Test-Path $connSrc)) {
  $connSrc = "..\..\packages\cheers-acp-connector-rs\target\release\cce-acp-connector.exe"
}
$mcpSrc = "..\..\packages\cheers-mcp-server\target\$triple\release\cheers-mcp-server.exe"
if (-not (Test-Path $mcpSrc)) {
  $mcpSrc = "..\..\packages\cheers-mcp-server\target\release\cheers-mcp-server.exe"
}

$connDest = Join-Path $binDir "cce-acp-connector-$triple.exe"
$mcpDest = Join-Path $binDir "cheers-mcp-server-$triple.exe"
Copy-Item $connSrc $connDest -Force
Copy-Item $mcpSrc $mcpDest -Force
Write-Host "sidecars staged: $connDest, $mcpDest"
