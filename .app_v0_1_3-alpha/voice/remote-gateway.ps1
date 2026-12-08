# Запускает защищённый MCP-шлюз локально; публичный туннель не создаётся автоматически.
param(
    [string]$PublicHost,
    [string]$Bind = "127.0.0.1:47655"
)
$ErrorActionPreference = "Stop"
$VoiceRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$AppRoot = Split-Path -Parent $VoiceRoot
$LogRoot = Join-Path $AppRoot "logs"
New-Item -ItemType Directory -Path $LogRoot -Force | Out-Null
$TokenPath = Join-Path $LogRoot "mcp-remote-token.txt"
if (-not (Test-Path -LiteralPath $TokenPath)) {
    $Bytes = New-Object byte[] 48
    [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($Bytes)
    $Token = [Convert]::ToBase64String($Bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_')
    [System.IO.File]::WriteAllText($TokenPath, $Token)
}
$env:POLYGRAM_REMOTE_TOKEN = [System.IO.File]::ReadAllText($TokenPath).Trim()
$env:POLYGRAM_REMOTE_BIND = $Bind
if ($PublicHost) {
    $env:POLYGRAM_REMOTE_PUBLIC_HOST = $PublicHost
}
& (Join-Path $AppRoot "target\debug\polygram-mcp.exe") --remote-gateway
