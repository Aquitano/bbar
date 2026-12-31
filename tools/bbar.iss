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
; An update leaves alone what the user chose in bbar since.
Name: autostart; Description: "Start bbar with Windows"; Check: IsNew

[InstallDelete]
; Removed from the launcher in the single-executable build.
Type: files; Name: "{app}\bbar_core.dll"

[Files]
Source: "{#Folder}\fonts\Inter-*.ttf"; DestDir: "{app}\fonts"; Flags: ignoreversion
Source: "{#Folder}\*"; DestDir: "{app}"; Excludes: "\assets,\README.md"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\bbar"; Filename: "{app}\bbar.exe"
Name: "{app}\bbar in the tray"; Filename: "{app}\bbar.exe"; Parameters: "--background"

[Registry]
; The same value as the setting in bbar writes.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "dev.aquitano.bbar"; ValueData: """{app}\bbar.exe"" --background"; Tasks: autostart

[Run]
Filename: "{app}\bbar.exe"; Description: "Open bbar"; Flags: nowait postinstall skipifsilent; Check: not IsAdmin
; Without questions, such as by winget, bbar only goes to the tray. Explorer starts it without the rights of an administrator,
; which everything that bbar opens would have, too.
Filename: "{win}\explorer.exe"; Parameters: """{app}\bbar in the tray.lnk"""; Flags: nowait; Check: WizardSilent or IsAdmin

[Code]
var
  IsUpdate: Boolean;

function InitializeSetup: Boolean;
begin
  IsUpdate := FileExists(ExpandConstant('{localappdata}\Programs\bbar\bbar.exe'));
  Result := True;
end;

function IsNew: Boolean;
begin
  Result := not IsUpdate;
end;

{ Whether a program is gone or does not run, because Windows lets nobody write to one that does. }
function IsFree(Name: String): Boolean;
var
  Stream: TFileStream;
begin
  Name := ExpandConstant('{app}\') + Name;
  Result := not FileExists(Name);
  if not Result then
  try
    Stream := TFileStream.Create(Name, fmOpenReadWrite or fmShareDenyNone);
    Stream.Free;
    Result := True;
  except
  end;
end;

{ Also stops those from the zip, or the old bbar would go on in place of the new one. }
function StopPrograms: Boolean;
var
  Code, Tries: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM bbar.exe /IM blood-tree.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for Tries := 1 to 50 do
  begin
    Result := IsFree('bbar.exe') and IsFree('blood-tree.exe');
    if Result then
      Exit;
    Sleep(100);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not StopPrograms then
    Result := 'bbar or blood-tree runs as administrator. Quit both from the tray, and try again.';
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
