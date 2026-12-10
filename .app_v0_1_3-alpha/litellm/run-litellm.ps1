$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$litellmExe = "C:\Users\andre\AppData\Local\Programs\Python\Python312\Scripts\litellm-gateway.exe"
$configPath = Join-Path $scriptDir "config.yaml"

Set-Location $scriptDir

Write-Host "Starting LiteLLM proxy..."
Write-Host "Config: $configPath"

& $litellmExe --config "$configPath"
