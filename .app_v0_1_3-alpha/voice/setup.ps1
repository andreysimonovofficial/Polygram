# Устанавливает локальную русскую модель и пакеты только внутри каталога voice.
$ErrorActionPreference = "Stop"
$VoiceRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$Python = Get-Command python -ErrorAction Stop
& $Python.Source -m venv (Join-Path $VoiceRoot ".venv")
& (Join-Path $VoiceRoot ".venv\Scripts\python.exe") -m pip install --disable-pip-version-check -r (Join-Path $VoiceRoot "requirements.txt")
$ModelRoot = Join-Path $VoiceRoot "models"
$ModelPath = Join-Path $ModelRoot "vosk-model-small-ru-0.22"
if (-not (Test-Path -LiteralPath $ModelPath)) {
    New-Item -ItemType Directory -Path $ModelRoot -Force | Out-Null
    $Archive = Join-Path $ModelRoot "vosk-model-small-ru-0.22.zip"
    Invoke-WebRequest -Uri "https://alphacephei.com/vosk/models/vosk-model-small-ru-0.22.zip" -OutFile $Archive
    Expand-Archive -LiteralPath $Archive -DestinationPath $ModelRoot -Force
    Remove-Item -LiteralPath $Archive -Force
}
Write-Output "Поли готова к запуску. Все модели и пакеты находятся в каталоге voice."
