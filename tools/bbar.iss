; Installs bbar and blood-tree for one user, without administrator rights. tools\package.ps1 builds it.

[Setup]
; Windows knows bbar by this, so another one would install a second bbar beside the first.
AppId=dev.aquitano.bbar
AppName=bbar
AppVersion={#Version}
AppPublisher=Thomas Breindl
AppPublisherURL=https://github.com/Aquitano/bbar
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\bbar
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\bbar.exe
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
OutputDir=..\target
OutputBaseFilename=bbar-windows-x64-setup
; Both programs wait in the tray, where Windows cannot ask them to close, so the code below stops them.
CloseApplications=no

[Tasks]
Name: autostart; Description: "Start bbar with Windows"

[Files]
Source: "{#Folder}\*"; DestDir: "{app}"; Excludes: "\assets,\README.md"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\bbar"; Filename: "{app}\bbar.exe"

[Registry]
; The same value as the setting in bbar writes.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "dev.aquitano.bbar"; ValueData: """{app}\bbar.exe"" --background"; Tasks: autostart; Check: IsNew

[Run]
Filename: "{app}\bbar.exe"; Description: "Open bbar"; Flags: nowait postinstall skipifsilent
; After an update without questions, such as one by winget, bbar goes on where it was: in the tray.
Filename: "{app}\bbar.exe"; Parameters: "--background"; Flags: nowait; Check: WizardSilent

[Code]
var
  IsUpdate: Boolean;

{ An update leaves alone what the user chose in bbar since. }
function IsNew: Boolean;
begin
  Result := not IsUpdate;
end;

{ Stops the programs of this folder, and no others with the same name. }
procedure StopPrograms;
var
  Code: Integer;
  Folder: String;
begin
  Folder := ExpandConstant('{app}');
  StringChangeEx(Folder, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), '-NoProfile -NonInteractive -Command "Get-Process bbar, blood-tree -ErrorAction SilentlyContinue | ' +
    'Where-Object Path -like ''' + Folder + '\*'' | ForEach-Object { Stop-Process $_ -Force; $_.WaitForExit(5000) }"',
    '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  IsUpdate := FileExists(ExpandConstant('{app}\bbar.exe'));
  StopPrograms;
end;

{ Windows would go on trying to start a program that is gone. A blood-tree somewhere else keeps its entry. }
procedure ForgetStart(Name: String);
var
  Command: String;
begin
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', Name, Command) and
     (Pos(Lowercase(ExpandConstant('"{app}\')), Lowercase(Command)) = 1) then
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', Name);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
  begin
    StopPrograms;
    ForgetStart('dev.aquitano.bbar');
    ForgetStart('blood-tree');
  end;
end;
