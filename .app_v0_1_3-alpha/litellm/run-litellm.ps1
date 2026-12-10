$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$configPath = Join-Path $scriptDir "config.yaml"

Set-Location $scriptDir

chcp 65001 >$null
$env:PYTHONIOENCODING = "utf-8"

$nimKey = (Get-ItemProperty -Path "HKCU:\Environment" -Name "NVIDIA_API_KEY" -ErrorAction SilentlyContinue).NVIDIA_API_KEY
if ($nimKey) { $env:NVIDIA_API_KEY = $nimKey }

Write-Host "Starting LiteLLM proxy..."
Write-Host "Config: $configPath"

python -c "from litellm.proxy.proxy_cli import run_server; run_server(['--config', '$configPath'])"
