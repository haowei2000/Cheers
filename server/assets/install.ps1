# Cheers connector installer for Windows PowerShell 5.1+.
# Usage: $env:CHEERS_PAIRING_CODE = '<one-time-code>'; irm https://<host>/api/v1/install.ps1 | iex
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$apiBase = if ($env:CHEERS_API_BASE) { $env:CHEERS_API_BASE.TrimEnd('/') } else { '__CHEERS_API_BASE__' }
$minimumVersion = '__CHEERS_MIN_CONNECTOR_VERSION__'
if ($apiBase -eq ('__CHEERS' + '_API_BASE__')) { throw 'Set CHEERS_API_BASE to the gateway /api/v1 URL.' }
$configDir = if ($env:CHEERS_CONFIG_DIR) { $env:CHEERS_CONFIG_DIR } else { Join-Path $env:USERPROFILE '.cheers' }
$binDir = Join-Path $configDir 'bin'
$binary = Join-Path $binDir 'cce-acp-connector.exe'

# Fetch and run-check the binary before redeeming a single-use pairing code.
if ($env:CHEERS_CONNECTOR_BIN) {
    $sourceBinary = (Resolve-Path -LiteralPath $env:CHEERS_CONNECTOR_BIN).Path
} else {
    $sourceBinary = (Get-Command cce-acp-connector.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source)
    if (-not $sourceBinary -and (Test-Path -LiteralPath $binary)) { $sourceBinary = $binary }
}
if ($sourceBinary) {
    $reportedVersion = (& $sourceBinary --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'The connector binary could not run.' }
    if ($minimumVersion -ne ('__CHEERS' + '_MIN_CONNECTOR_VERSION__')) {
        $versionMatch = [regex]::Match($reportedVersion, '\d+\.\d+\.\d+')
        if (-not $versionMatch.Success -or [version]$versionMatch.Value -lt [version]$minimumVersion) {
            throw "Connector $reportedVersion is older than the required $minimumVersion. Update it before pairing."
        }
    }
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    if ($sourceBinary -ne $binary) { Copy-Item -LiteralPath $sourceBinary -Destination $binary -Force }
    $sourceBinary = $binary
} else {
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    $download = "$apiBase/connector/download/cce-acp-connector-windows-amd64.exe"
    $tempBinary = Join-Path $binDir ('connector-' + [guid]::NewGuid().ToString('N') + '.exe')
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $download -OutFile $tempBinary
        & $tempBinary --version | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'The downloaded connector binary could not run.' }
        Move-Item -Force -LiteralPath $tempBinary -Destination $binary
    } finally {
        if (Test-Path -LiteralPath $tempBinary) { Remove-Item -LiteralPath $tempBinary -Force }
    }
    $sourceBinary = $binary
}

$code = $env:CHEERS_PAIRING_CODE
if (-not $code) {
    $code = Read-Host 'Host pairing code (agbpair_...)'
}
if (-not $code) { throw 'A host pairing code is required.' }
$payload = @{ pairing_code = $code; device_name = $env:COMPUTERNAME } | ConvertTo-Json -Compress
try {
    $reply = Invoke-RestMethod -Uri "$apiBase/hosts/redeem" -Method Post -ContentType 'application/json' -Body $payload
} finally {
    Remove-Item Env:CHEERS_PAIRING_CODE -ErrorAction SilentlyContinue
    $code = $null
    $payload = $null
}
if ($reply.account_id -notmatch '^[A-Za-z0-9_-]+$') { throw 'Invalid account id in pairing response.' }
if ([IO.Path]::IsPathRooted($reply.credential_file) -or $reply.credential_file -match '(^|[\\/])\.\.([\\/]|$)') {
    throw 'Invalid credential path in pairing response.'
}

New-Item -ItemType Directory -Force -Path $configDir, (Join-Path $configDir 'secrets') | Out-Null
$configPath = Join-Path $configDir "cheers-daemon.$($reply.account_id).toml"
$credentialPath = Join-Path $configDir $reply.credential_file
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $credentialPath) | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText($configPath, $reply.config_toml, $utf8)
[IO.File]::WriteAllText($credentialPath, $reply.credential, $utf8)

$agentEnv = @{}
foreach ($key in @('ANTHROPIC_API_KEY', 'CLAUDE_CODE_OAUTH_TOKEN', 'OPENAI_API_KEY', 'CODEX_API_KEY')) {
    $value = [Environment]::GetEnvironmentVariable($key)
    if ($value) { $agentEnv[$key] = $value }
}
$envPath = Join-Path $configDir "secrets\$($reply.account_id).env.json"
[IO.File]::WriteAllText($envPath, ($agentEnv | ConvertTo-Json -Compress), $utf8)

if ($reply.agent_type -eq 'claude' -and -not (Get-Command claude-agent-acp.cmd -ErrorAction SilentlyContinue)) {
    if (Get-Command npm.cmd -ErrorAction SilentlyContinue) {
        & npm.cmd install -g '@agentclientprotocol/claude-agent-acp'
    }
    if (-not (Get-Command claude-agent-acp.cmd -ErrorAction SilentlyContinue)) {
        Write-Warning 'Claude ACP adapter is missing. Install Node.js, then run npm install -g @agentclientprotocol/claude-agent-acp; the connector task will retry.'
    }
}

# A same-user task gets these files; inherited ACLs from arbitrary parent folders
# are removed from the credential and vendor-key sidecars.
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
foreach ($path in @($credentialPath, $envPath)) {
    & icacls.exe $path /inheritance:r /grant:r ("*{0}:(F)" -f $sid) | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not restrict access to $path" }
}

$runnerPath = Join-Path $configDir "cheers-connector-$($reply.account_id).ps1"
$runner = @'
param([string]$Binary, [string]$Config, [string]$AgentEnv)
$ErrorActionPreference = 'Stop'
$env:HOME = $env:USERPROFILE
$env:PATH = (Join-Path $env:APPDATA 'npm') + ';' + $env:PATH
if (Test-Path -LiteralPath $AgentEnv) {
    $variables = Get-Content -Raw -LiteralPath $AgentEnv | ConvertFrom-Json
    foreach ($property in $variables.PSObject.Properties) {
        [Environment]::SetEnvironmentVariable($property.Name, [string]$property.Value, 'Process')
    }
}
& $Binary --config $Config run
exit $LASTEXITCODE
'@
[IO.File]::WriteAllText($runnerPath, $runner, $utf8)
$taskName = "CheersConnector-$($reply.account_id)"
$arguments = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{0}" -Binary "{1}" -Config "{2}" -AgentEnv "{3}"' -f $runnerPath, $sourceBinary, $configPath, $envPath
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $arguments
$trigger = New-ScheduledTaskTrigger -AtLogOn -User ([Security.Principal.WindowsIdentity]::GetCurrent().Name)
$settings = New-ScheduledTaskSettingsSet -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit (New-TimeSpan -Seconds 0)
$principal = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName $taskName
[IO.File]::WriteAllText((Join-Path $configDir "cheers-connector-$($reply.account_id).task"), $taskName, $utf8)
Write-Host "Connector installed and started as $taskName."
