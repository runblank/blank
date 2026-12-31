#define AppVersion GetEnv("BLANK_VERSION")

[Setup]
AppId={{B7E2C1A4-4D5F-4E8A-9C3B-2F1D6A7C8E90}
AppName=Blank
AppVersion={#AppVersion}
AppVerName=Blank {#AppVersion}
AppPublisher=Blank
AppCopyright=Copyright 2026 Blank. AGPL-3.0-or-later.
DefaultDirName={localappdata}\Programs\Blank
DefaultGroupName=Blank
DisableProgramGroupPage=yes
DisableStartupPrompt=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=no
RestartApplications=no
SetupIconFile=blank.ico
UninstallDisplayName=Blank
UninstallDisplayIcon={app}\blank.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "blank.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE-lucide.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "voice\*"; DestDir: "{app}\voice"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Blank"; Filename: "{app}\blank.exe"; WorkingDir: "{app}"

[Registry]
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Blank"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\blank.exe"",0"
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\blank.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsm"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xltx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xltm"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".csv"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".tsv"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".tab"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".docx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".docm"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".odt"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".ott"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".fodt"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".rtf"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".txt"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".text"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".markdown"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".html"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".htm"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xhtml"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".tex"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".latex"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".ltx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xls"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xlt"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsb"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".ods"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".slk"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".doc"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".dot"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".dotx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".dotm"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".mht"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".mhtml"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\blank.exe\SupportedTypes"; ValueType: string; ValueName: ".blank"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\.blank"; ValueType: string; ValueName: ""; ValueData: "BlankCopy"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\BlankCopy"; ValueType: string; ValueName: ""; ValueData: "Blank copy"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\BlankCopy\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\blank.exe"",0"
Root: HKCU; Subkey: "Software\Classes\BlankCopy\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\blank.exe"" ""%1"""

[Run]
Filename: "{app}\blank.exe"; Description: "Launch Blank"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}"

[Code]
function CreateFileW(lpFileName: String; dwDesiredAccess, dwShareMode: DWORD;
  lpSecurityAttributes, dwCreationDisposition, dwFlagsAndAttributes: DWORD;
  hTemplateFile: Cardinal): Cardinal;
  external 'CreateFileW@kernel32.dll stdcall';
function CloseHandle(hObject: Cardinal): DWORD;
  external 'CloseHandle@kernel32.dll stdcall';
function GetLastError: DWORD;
  external 'GetLastError@kernel32.dll stdcall';

function HasRelaunch: Boolean;
var
  I: Integer;
  Param: String;
begin
  Result := False;
  for I := 1 to ParamCount do
  begin
    Param := LowerCase(ParamStr(I));
    if (Param = '/relaunch') or (Copy(Param, 1, 10) = '/relaunch=') then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

function BlankIsRunning: Boolean;
var
  Path: String;
  Handle: Cardinal;
begin
  Result := False;
  Path := ExpandConstant('{app}\blank.exe');
  if not FileExists(Path) then Exit;
  Handle := CreateFileW(Path, $40000000, 0, 0, 3, $80, 0);
  if Handle = $FFFFFFFF then
    Result := GetLastError = 32
  else
    CloseHandle(Handle);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  while BlankIsRunning do
    Sleep(200);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  if (CurStep = ssPostInstall) and WizardSilent and HasRelaunch then
    Exec(ExpandConstant('{app}\blank.exe'), '', ExpandConstant('{app}'),
      SW_SHOWNORMAL, ewNoWait, Code);
end;
