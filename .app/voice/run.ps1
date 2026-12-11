# Запускает локальную Поли; без параметров включается ожидание обращения «Поли».
param(
    [string]$Text,
    [switch]$NoSpeech,
    [switch]$Devices,
    [switch]$Once,
    [ValidateSet("local", "gemini")]
    [string]$Mode = "local"
)
$ErrorActionPreference = "Stop"
$env:PYTHONIOENCODING = "utf-8"
$VoiceRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$Python = Join-Path $VoiceRoot ".venv\Scripts\python.exe"
if (-not (Test-Path -LiteralPath $Python)) {
    throw "Сначала выполните voice\setup.ps1"
}
$Arguments = @((Join-Path $VoiceRoot "polygram_voice.py"), "--mode", $Mode)
if ($Text) { $Arguments += @("--text", $Text) }
if ($NoSpeech) { $Arguments += "--no-speech" }
if ($Devices) { $Arguments += "--devices" }
if ($Once) { $Arguments += "--once" }
& $Python @Arguments
