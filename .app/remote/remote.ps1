# Удалённый доступ Claude к Polygram и Obsidian: шлюз MCP и туннель Cloudflare.
#   on     — включить сейчас и при каждом входе в Windows
#   off    — выключить сейчас и убрать из автозапуска
#   status — показать состояние
#   obsidian — открыть Obsidian так, чтобы он отвечал и на заднем плане
#   run    — рабочий цикл, его запускает Планировщик
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateSet('on', 'off', 'status', 'obsidian', 'run')]
    [string]$Action
)
$ErrorActionPreference = 'Stop'

$TaskName = 'Polygram Remote MCP'
$Root = Join-Path $HOME '.polygram-remote'
$Gateway = Join-Path $Root 'bin\polygram-mcp.exe'
$Config = Join-Path $Root 'cloudflared.yml'
$PidFile = Join-Path $Root 'pids.json'
$Logs = Join-Path $Root 'logs'
$Cloudflared = Join-Path ${env:ProgramFiles(x86)} 'cloudflared\cloudflared.exe'
$Obsidian = Join-Path $HOME 'AppData\Local\Programs\Obsidian\Obsidian.exe'
# Без этих параметров Windows усыпляет неактивное окно и MCP отвечает раз в минуту.
$AwakeFlags = '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'
# Если Polygram установлен, шлюз ведёт в него, а не в запуск из исходников: карты у них разные.
$Connection = if (Test-Path (Join-Path $env:LOCALAPPDATA 'Programs\Polygram\installed.txt')) {
    Join-Path $HOME 'Polygram\Данные\logs\mcp-connection.json'
} else {
    Join-Path (Split-Path $PSScriptRoot) 'logs\mcp-connection.json'
}

function Start-Gateway {
    # Токен виден только процессу шлюза: туннель запускается без него.
    $env:POLYGRAM_REMOTE_TOKEN = (Get-Content (Join-Path $Root 'token-polygram.txt') -Raw).Trim()
    $env:POLYGRAM_REMOTE_BIND = '127.0.0.1:47655'
    $env:POLYGRAM_REMOTE_PUBLIC_HOST = 'remote.polygram.id'
    $env:POLYGRAM_MCP_CONNECTION = $Connection
    try {
        Start-Process $Gateway '--remote-gateway' -WindowStyle Hidden -PassThru `
            -RedirectStandardError (Join-Path $Logs 'gateway.log')
    } finally {
        Remove-Item Env:POLYGRAM_REMOTE_TOKEN
    }
}

function Start-Tunnel {
    Start-Process $Cloudflared "tunnel --config `"$Config`" --no-autoupdate run" -WindowStyle Hidden -PassThru `
        -RedirectStandardError (Join-Path $Logs 'tunnel.log')
}

# Возвращает только процессы, запущенные этим сценарием: сверяет номер, путь и время старта.
function Get-OwnProcess {
    if (-not (Test-Path $PidFile)) { return }
    # PowerShell 5.1 отдаёт массив из JSON одним объектом, поэтому сначала присваиваем, потом перебираем.
    $items = Get-Content $PidFile -Raw | ConvertFrom-Json
    foreach ($item in $items) {
        $process = Get-Process -Id $item.id -ErrorAction SilentlyContinue
        if ($process -and $process.Path -eq $item.path -and "$($process.StartTime.Ticks)" -eq $item.started) { $process }
    }
}

function Save-Pids($processes) {
    $items = @($processes | Where-Object { $_ -and -not $_.HasExited } | ForEach-Object {
        @{ id = $_.Id; path = $_.Path; started = "$($_.StartTime.Ticks)" }
    })
    ConvertTo-Json -InputObject $items | Set-Content $PidFile -Encoding UTF8
}

function Stop-Own {
    Get-OwnProcess | Stop-Process -Force
    if (Test-Path $PidFile) { Remove-Item $PidFile }
}

function Invoke-Run {
    $mutex = New-Object Threading.Mutex($false, 'Local\PolygramRemoteMcp')
    try { $owned = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $owned = $true }
    if (-not $owned) { return }
    Stop-Own
    $running = @{ gateway = $null; tunnel = $null }
    $delay = 5
    try {
        while ($true) {
            $restarted = $false
            foreach ($name in 'gateway', 'tunnel') {
                if (-not $running[$name] -or $running[$name].HasExited) {
                    $running[$name] = if ($name -eq 'gateway') { Start-Gateway } else { Start-Tunnel }
                    $restarted = $true
                }
            }
            if ($restarted) { Save-Pids $running.Values }
            # Пауза растёт до минуты, если процесс падает снова и снова.
            $delay = if ($restarted) { [Math]::Min(60, $delay * 2) } else { 5 }
            Start-Sleep -Seconds $delay
        }
    } finally {
        Stop-Own
        $mutex.ReleaseMutex()
    }
}

# Прямой доступ к Планировщику: командлеты ScheduledTasks на загруженной машине отвечают по 10+ секунд.
function Get-RemoteTask {
    $service = New-Object -ComObject Schedule.Service
    $service.Connect()
    try { $service.GetFolder('\').GetTask($TaskName) } catch { $null }
}

function Enable-Remote {
    $arguments = "--headless powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File `"$PSCommandPath`" run"
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $task = @{
        TaskName    = $TaskName
        Description = 'Шлюз MCP Polygram и туннель Cloudflare для Claude из облака.'
        Action      = New-ScheduledTaskAction -Execute 'conhost.exe' -Argument $arguments
        Trigger     = New-ScheduledTaskTrigger -AtLogOn -User $user
        Principal   = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
        Settings    = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
    }
    Register-ScheduledTask @task -Force | Out-Null
    [void](Get-RemoteTask).Run($null)
    'Удалённый доступ включён.'
}

function Disable-Remote {
    $task = Get-RemoteTask
    if ($task) {
        $task.Enabled = $false
        $task.Stop(0)
    }
    # Цикл мог пережить остановку задачи, поэтому завершаем и его.
    Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" |
        Where-Object { $_.CommandLine -like "*$PSCommandPath*" -and $_.CommandLine -match '\srun\s*$' } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Stop-Own
    # Проверяем по факту: сообщать «выключен» можно, только если процессов не осталось.
    $left = @(Get-CimInstance Win32_Process -Filter "Name='polygram-mcp.exe' or Name='cloudflared.exe'" |
        Where-Object { $_.CommandLine -like '*--remote-gateway*' -or $_.CommandLine -like "*$Config*" })
    foreach ($process in $left) { Stop-Process -Id $process.ProcessId -Force }
    'Удалённый доступ выключен.'
}

function Test-ObsidianAwake {
    [bool](Get-CimInstance Win32_Process -Filter "Name='Obsidian.exe'" |
        Where-Object { $_.CommandLine -notmatch '--type=' -and $_.CommandLine -like "*$($AwakeFlags[0])*" })
}

function Open-Obsidian {
    if (Get-Process Obsidian -ErrorAction SilentlyContinue) {
        if (Test-ObsidianAwake) { return 'Obsidian уже открыт в нужном режиме.' }
        return 'Сначала закройте Obsidian полностью, затем повторите команду.'
    }
    Start-Process $Obsidian -ArgumentList $AwakeFlags
    'Obsidian открыт в режиме для Claude.'
}

function Show-Status {
    $task = Get-RemoteTask
    "Автозапуск: $(if (-not $task) { 'не настроен' } elseif ($task.Enabled) { 'включён' } else { 'выключен' })"
    $names = @(Get-OwnProcess | ForEach-Object ProcessName)
    "Шлюз Polygram: $(if ($names -contains 'polygram-mcp') { 'работает' } else { 'остановлен' })"
    "Туннель: $(if ($names -contains 'cloudflared') { 'работает' } else { 'остановлен' })"
    "Polygram: $(if (Get-Process polygram -ErrorAction SilentlyContinue) { 'открыт' } else { 'закрыт' })"
    "Obsidian: $(if (Test-ObsidianAwake) { 'открыт' } elseif (Get-Process Obsidian -ErrorAction SilentlyContinue) { 'открыт, но засыпает на заднем плане: закройте его и запустите remote.ps1 obsidian' } else { 'закрыт' })"
}

switch ($Action) {
    'on' { Enable-Remote }
    'off' { Disable-Remote }
    'status' { Show-Status }
    'obsidian' { Open-Obsidian }
    'run' { Invoke-Run }
}
