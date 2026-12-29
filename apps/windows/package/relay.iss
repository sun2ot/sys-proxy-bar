; The install location is separate from the per-user RelayClient data directory.
[Setup]
AppId={{9B91E2E8-6D68-41CD-A8BC-5C3E9C54A5A4}
AppName=Relay
AppVersion={#AppVersion}
AppPublisher=Relay
AppPublisherURL=https://github.com/sun2ot/sys-proxy-bar
DefaultDirName={localappdata}\Programs\Relay
DefaultGroupName=Relay
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\Relay.exe
SetupIconFile=..\..\..\assets\icons\relay.ico
OutputDir={#OutputDir}
OutputBaseFilename=Relay-{#AppVersion}-windows-x64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
RestartApplications=no
LicenseFile={#PayloadDir}\LICENSE

; ChineseSimplified.isl: kira-96/Inno-Setup-Chinese-Simplified-Translation
; commit 1ff90acc4ed4aee82b1cda43253243deee3daed4 (MIT, see inno-zh-LICENSE.txt).
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimp"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
Type: filesandordirs; Name: "{app}\ui"; Check: HasLegacyDashboard
Type: files; Name: "{app}\zashboard-LICENSE.txt"; Check: HasPreviousRelay

[Files]
Source: "inno-zh-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Relay"; Filename: "{app}\Relay.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Relay"; Filename: "{app}\Relay.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\Relay.exe"; Description: "{cm:LaunchProgram,Relay}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[CustomMessages]
english.CloseRelay=Relay is still running. Choose Exit in its notification-area menu before installing, upgrading or uninstalling.
chinesesimp.CloseRelay=Relay 仍在运行。请先通过通知区域托盘菜单退出 Relay，再安装、升级或卸载。
english.DataDirectory=Choose an installation directory outside the RelayClient user data directory.
chinesesimp.DataDirectory=请选择 RelayClient 用户数据目录之外的安装目录。

[Code]
function HasPreviousRelay: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\Relay.exe'));
end;

function HasLegacyDashboard: Boolean;
begin
  Result := HasPreviousRelay and
    FileExists(ExpandConstant('{app}\zashboard-LICENSE.txt')) and
    FileExists(ExpandConstant('{app}\ui\index.html'));
end;

function RelayIsRunning: Boolean;
begin
  Result := CheckForMutexes('Local\RelayClientLifecycle') or
    (FindWindowByClassName('RelayClientTray') <> 0);
end;

function InitializeSetup: Boolean;
begin
  Result := not RelayIsRunning;
  if not Result then begin
    Log('Relay tray is running; setup refused to interrupt proxy cleanup.');
    if not WizardSilent then
      MsgBox(CustomMessage('CloseRelay'), mbError, MB_OK);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if RelayIsRunning then
    Result := CustomMessage('CloseRelay');
  if Result <> '' then
    Exit;
  if Pos(Lowercase(AddBackslash(ExpandConstant('{localappdata}\RelayClient'))),
              Lowercase(AddBackslash(ExpandConstant('{app}')))) = 1 then
    Result := CustomMessage('DataDirectory');
end;

function InitializeUninstall: Boolean;
begin
  Result := not RelayIsRunning;
  if not Result then begin
    Log('Relay tray is running; uninstall refused to interrupt proxy cleanup.');
    if not UninstallSilent then
      MsgBox(CustomMessage('CloseRelay'), mbError, MB_OK);
  end;
end;
