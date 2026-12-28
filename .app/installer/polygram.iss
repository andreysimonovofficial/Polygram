; Установщик Polygram. Собирается через release.ps1.
; AppId менять нельзя: по нему Windows понимает, что это обновление, а не вторая программа.
#ifndef AppVersion
  #error Запускайте release.ps1
#endif

[Setup]
AppId={{6E0B1C52-7A3D-4C0F-9B63-5D2C8F1A47E9}
AppName=Polygram
AppVersion={#AppVersion}
AppVerName=Polygram {#AppVersion}
AppPublisher=Andrii Simonov
AppPublisherURL=https://polygram.id
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Polygram
PrivilegesRequired=lowest
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile={#Payload}\polygram.ico
UninstallDisplayIcon={app}\polygram.ico
OutputDir={#Output}
OutputBaseFilename=Polygram-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
; Закрытием Polygram управляет код ниже, чтобы карта успела сохраниться.
CloseApplications=no
; Галочка автозапуска показывает настоящее состояние, а не прошлый выбор в установщике.
UsePreviousTasks=no

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ru.CloseFirst=Закройте Polygram и запустите установку снова. Карта сохранится.
uk.CloseFirst=Закрийте Polygram і запустіть встановлення знову. Карта збережеться.
en.CloseFirst=Close Polygram and run the installer again. Your map will be kept.
ru.Autostart=Запускать Polygram вместе с Windows
uk.Autostart=Запускати Polygram разом із Windows
en.Autostart=Start Polygram with Windows

[Tasks]
; При первой установке галочка стоит. При повторной она такая, как сейчас в настройках Polygram.
Name: "autostart"; Description: "{cm:Autostart}"; Check: AutostartOffered(True)
Name: "autostartkeptoff"; Description: "{cm:Autostart}"; Flags: unchecked; Check: AutostartOffered(False)

[InstallDelete]
; Файлы прошлой версии Python не должны смешиваться с новыми.
Type: filesandordirs; Name: "{app}\voice"
Type: files; Name: "{app}\*.old"

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Polygram"; Filename: "{app}\polygram.exe"; IconFilename: "{app}\polygram.ico"

[Registry]
; Обновление автозапуск не меняет: его уже выбрали в установщике или в настройках. Удаление программы убирает и запись.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Polygram"; ValueData: """{app}\polygram.exe"" --minimized"; Tasks: autostart autostartkeptoff
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Polygram"; Flags: deletevalue; Tasks: not (autostart or autostartkeptoff); Check: not IsUpdate
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Polygram"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\polygram.exe"; Parameters: "{code:LaunchParameters}"; Flags: nowait; Check: LaunchAfterInstall

[UninstallDelete]
; Данные в %USERPROFILE%\Polygram не удаляются.
Type: filesandordirs; Name: "{app}\voice"
Type: files; Name: "{app}\*.old"

[Code]
var
  AutostartWasOff: Boolean;

function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:POLYGRAMUPDATE|0}') = '1';
end;

{ Запоминается до копирования файлов, пока видно, стоял ли Polygram раньше. }
function InitializeSetup: Boolean;
begin
  AutostartWasOff := FileExists(ExpandConstant('{localappdata}\Programs\Polygram\polygram.exe'))
    and not RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Polygram');
  Result := True;
end;

function AutostartOffered(Checked: Boolean): Boolean;
begin
  Result := not IsUpdate and (AutostartWasOff <> Checked);
end;

function LaunchAfterInstall: Boolean;
begin
  Result := IsUpdate or not WizardSilent;
end;

{ Свёрнутый Polygram и после обновления остаётся свёрнутым. }
function LaunchParameters(Param: String): String;
begin
  Result := '';
  if ExpandConstant('{param:POLYGRAMMINIMIZED|0}') = '1' then
    Result := '--minimized';
end;

{ Запущенный exe нельзя открыть на запись. }
function IsRunning(const Path: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(Path) then
    Exit;
  try
    Stream := TFileStream.Create(Path, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  App, Mcp: String;
  Attempts: Integer;
begin
  Result := '';
  App := ExpandConstant('{app}\polygram.exe');
  Attempts := 0;
  { При обновлении Polygram закрывается сам: ждём до минуты. }
  while IsRunning(App) and IsUpdate and (Attempts < 240) do
  begin
    Sleep(250);
    Attempts := Attempts + 1;
  end;
  if IsRunning(App) then
  begin
    Result := CustomMessage('CloseFirst');
    Exit;
  end;
  { MCP-мост может держать Claude. Его файл переименовывается, а не ломает установку. }
  Mcp := ExpandConstant('{app}\polygram-mcp.exe');
  if IsRunning(Mcp) then
    RenameFile(Mcp, ExpandConstant('{app}\polygram-mcp.') + GetDateTimeString('yyyymmddhhnnss', #0, #0) + '.old');
end;
