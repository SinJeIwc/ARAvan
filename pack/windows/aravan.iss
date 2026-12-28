; The installer for Windows, for Inno Setup 6. The version comes from outside:
;   iscc /DVersion=0.2.0 pack\windows\aravan.iss
; It is for one person and does not ask for the rights of an administrator, so
; the program can later put new versions on by itself.
#ifndef Version
  #error Which version is it? Say /DVersion=0.2.0
#endif

[Setup]
AppId={{B4D4B80A-5510-4633-A3DB-DB5513CCEC89}
AppName=ARAvan
; Without a number: it would be wrong after the program renews itself.
AppVerName=ARAvan
AppPublisher=ARAvan
AppPublisherURL=https://github.com/SinJeIwc/ARAvan
AppSupportURL=https://github.com/SinJeIwc/ARAvan/issues
DefaultDirName={autopf}\ARAvan
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
; For whatever is left after the program has been asked to leave, see below.
CloseApplications=force
RestartApplications=no
WizardStyle=modern
SetupIconFile=..\..\apps\desktop\icon\aravan.ico
UninstallDisplayIcon={app}\aravan.exe
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=ARAvan-{#Version}-windows-x86_64-setup

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\aravan.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\licences.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; The same name as in apps/desktop/src/program.rs, or Windows would take the
; window and its notices for another program.
Name: "{autoprograms}\ARAvan"; Filename: "{app}\aravan.exe"; AppUserModelID: "ARAvan.Desktop"
Name: "{autodesktop}\ARAvan"; Filename: "{app}\aravan.exe"; AppUserModelID: "ARAvan.Desktop"; Tasks: desktopicon

[Run]
Filename: "{app}\aravan.exe"; Description: "{cm:LaunchProgram,ARAvan}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; The program lives near the clock, does not end with its window and would stay
; with the friends after it has been removed.
Filename: "{app}\aravan.exe"; Parameters: "--leave"; Flags: runhidden skipifdoesntexist; RunOnceId: "Leave"

[UninstallDelete]
; What an update leaves behind.
Type: files; Name: "{app}\aravan.exe.old*"
Type: files; Name: "{app}\aravan.exe.new"

[Code]
{ Lets the last version close the history itself instead of being killed. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Installed: String;
  Code: Integer;
begin
  Installed := ExpandConstant('{app}\aravan.exe');
  if FileExists(Installed) then
    Exec(Installed, '--leave', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

{ The program has put itself here, once for every profile. }
procedure ForgetAutostart(const Key: String);
var
  Names: TArrayOfString;
  I: Integer;
begin
  if RegGetValueNames(HKEY_CURRENT_USER, Key, Names) then
    for I := 0 to GetArrayLength(Names) - 1 do
      if (Names[I] = 'ARAvan') or (Pos('ARAvan ', Names[I]) = 1) then
        RegDeleteValue(HKEY_CURRENT_USER, Key, Names[I]);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usPostUninstall then
  begin
    ForgetAutostart('Software\Microsoft\Windows\CurrentVersion\Run');
    ForgetAutostart('Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run');
  end;
end;
