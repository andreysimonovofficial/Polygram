# Установка или обновление Polygram одной командой:
#   irm https://raw.githubusercontent.com/andreysimonovofficial/Polygram/main/.app/installer/install.ps1 | iex
# Права администратора не нужны. Карта в %USERPROFILE%\Polygram не меняется.
# POLYGRAM_INSTALL_CHECK=1 только скачивает и проверяет установщик.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $feed = 'https://github.com/andreysimonovofficial/Polygram/releases/latest/download/polygram-update.json'
    $folder = Join-Path ([IO.Path]::GetTempPath()) "polygram-$([guid]::NewGuid())"
    New-Item -ItemType Directory $folder | Out-Null
    try {
        $description = Join-Path $folder 'update.json'
        Invoke-WebRequest $feed -OutFile $description -UseBasicParsing
        $release = ([IO.File]::ReadAllText($description) | ConvertFrom-Json).payload | ConvertFrom-Json
        if (([uri]$release.url).Scheme -ne 'https') { throw 'Адрес установщика не защищён. Установка отменена.' }

        Write-Host "Скачиваю Polygram $($release.version)…"
        $setup = Join-Path $folder 'Polygram-Setup.exe'
        Invoke-WebRequest $release.url -OutFile $setup -UseBasicParsing
        $same = (Get-Item $setup).Length -eq $release.size -and (Get-FileHash $setup -Algorithm SHA256).Hash -eq $release.sha256
        if (-not $same) { throw 'Файл установщика повреждён. Установка отменена, повторите позже.' }
        if ($env:POLYGRAM_INSTALL_CHECK) { return Write-Host "Установщик $($release.version) проверен, установка не запускалась." }

        $process = Start-Process $setup '/SILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw 'Polygram не установлен. Если он открыт, закройте его и повторите команду: карта сохранится.' }
        Start-Process (Join-Path $env:LOCALAPPDATA 'Programs\Polygram\polygram.exe')
        Write-Host "Polygram $($release.version) установлен. Дальше он обновляется сам."
    }
    finally { Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue }
}
