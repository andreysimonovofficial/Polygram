# Собирает выпуск Polygram одной командой:
#   .app\installer\release.ps1 -Version 0.1.5
# Ничего не публикует: готовые файлы остаются в папке Output.
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [string]$Output = (Join-Path $env:USERPROFILE "Polygram-release\$Version"),
    [string]$Inno = (Join-Path $env:USERPROFILE "Polygram-release\InnoSetup-6.7.3\ISCC.exe"),
    [string]$PrivateKey = (Join-Path $env:USERPROFILE ".polygram-release\update-key.pk8"),
    # Для проверки обновления на своём компьютере.
    [string]$BaseUrl = "https://github.com/andreysimonovofficial/Polygram/releases/download/v$Version"
)
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$App = Split-Path -Parent $PSScriptRoot
foreach ($Path in $Inno, $PrivateKey) {
    if (-not (Test-Path -LiteralPath $Path)) { throw "Не найден файл $Path" }
}

# Номер версии один на всё: сборка, установщик и описание выпуска.
$Manifest = Join-Path $App "Cargo.toml"
$Text = [IO.File]::ReadAllText($Manifest)
$Updated = [regex]::new('(?m)^version = "[^"]+"').Replace($Text, "version = `"$Version`"", 1)
if ($Updated -ne $Text) { [IO.File]::WriteAllText($Manifest, $Updated) }

# Статическая среда C: на чистой Windows нет vcruntime140.dll.
$env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $App "target" }
$Triple = "x86_64-pc-windows-msvc"
cargo build --release --target $Triple --manifest-path $Manifest -p polygram -p polygram-mcp -p polygram-release
$Bin = Join-Path $Target "$Triple\release"

$Payload = Join-Path $Target "installer-payload"
if (Test-Path -LiteralPath $Payload) { Remove-Item -LiteralPath $Payload -Recurse -Force }
$Voice = Join-Path $Payload "voice"
$PythonTarget = Join-Path $Voice "python"
New-Item -ItemType Directory -Path $PythonTarget -Force | Out-Null
Copy-Item "$Bin\polygram.exe", "$Bin\polygram-mcp.exe" $Payload
Copy-Item "$App\crates\polygram\assets\favicon.ico" "$Payload\polygram.ico"
Copy-Item (Join-Path (Split-Path -Parent $App) "LICENSE.md") "$Payload\LICENSE.txt"
[IO.File]::WriteAllText("$Payload\installed.txt", "Polygram $Version")

# В выпуск идут только перечисленные в git сценарии, без тестов и личных файлов.
$Scripts = git -C $App ls-files -- "voice/*.py" | Where-Object { $_ -notmatch '/test_' }
foreach ($Script in $Scripts) { Copy-Item -LiteralPath (Join-Path $App $Script) $Voice }

# Python и голосовая модель берутся из рабочего окружения voice\setup.ps1.
$Venv = Join-Path $App "voice\.venv"
$Model = Join-Path $App "voice\models\vosk-model-small-ru-0.22"
if ($env:POLYGRAM_VOICE_ROOT) {
    $Venv = Join-Path $env:POLYGRAM_VOICE_ROOT ".venv"
    $Model = Join-Path $env:POLYGRAM_VOICE_ROOT "models\vosk-model-small-ru-0.22"
}
$PythonHome = ((Get-Content -LiteralPath "$Venv\pyvenv.cfg") -match '^home = ')[0].Substring(7)
Copy-Item "$PythonHome\python.exe", "$PythonHome\*.dll", "$PythonHome\LICENSE.txt" $PythonTarget
function Copy-Tree($From, $To, $Skip) {
    # У robocopy коды 0–7 означают успех.
    $PSNativeCommandUseErrorActionPreference = $false
    robocopy $From $To /E /NFL /NDL /NJH /NJS /NP /MT:8 /XD @Skip __pycache__ /XF *.pyc | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Не скопирована папка $From" }
    $global:LASTEXITCODE = 0
}
Copy-Tree "$PythonHome\Lib" "$PythonTarget\Lib" @("$PythonHome\Lib\site-packages", "$PythonHome\Lib\test", "$PythonHome\Lib\idlelib", "$PythonHome\Lib\tkinter", "$PythonHome\Lib\turtledemo", "$PythonHome\Lib\ensurepip")
Copy-Tree "$PythonHome\DLLs" "$PythonTarget\DLLs" @()
Remove-Item "$PythonTarget\DLLs\tcl86t.dll", "$PythonTarget\DLLs\tk86t.dll", "$PythonTarget\DLLs\_tkinter.pyd", "$PythonTarget\DLLs\_test*.pyd", "$PythonTarget\DLLs\_ctypes_test.pyd" -ErrorAction SilentlyContinue
Copy-Tree "$Venv\Lib\site-packages" "$PythonTarget\Lib\site-packages" @("$Venv\Lib\site-packages\pip")
Copy-Tree $Model "$Voice\models\vosk-model-small-ru-0.22" @()
# Собственный список путей: чужой PYTHONPATH на компьютере пользователя не мешает.
[IO.File]::WriteAllLines("$PythonTarget\python312._pth", @("Lib", "DLLs", "Lib\site-packages", ".."))

New-Item -ItemType Directory -Path $Output -Force | Out-Null
& $Inno /Q "/DAppVersion=$Version" "/DPayload=$Payload" "/DOutput=$Output" "$PSScriptRoot\polygram.iss"
$Installer = Join-Path $Output "Polygram-Setup-$Version.exe"

# Кнопка на сайте ведёт на имя без номера: ссылка не меняется от выпуска к выпуску.
Copy-Item -LiteralPath $Installer (Join-Path $Output "Polygram-Setup.exe")
& "$Bin\polygram-release.exe" sign $PrivateKey "$PSScriptRoot\update-public-key.txt" $Installer $Version "$BaseUrl/Polygram-Setup-$Version.exe" (Join-Path $Output "polygram-update.json")
Write-Output "Готово, не опубликовано: $Output"
