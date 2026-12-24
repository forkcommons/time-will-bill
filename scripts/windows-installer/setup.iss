; Inno Setup script.
; All product details come from product.json through /D defines supplied by build.py.

#ifndef ProductName
  #error ProductName must be set with /DProductName=...
#endif
#ifndef ShortName
  #error ShortName must be set with /DShortName=...
#endif
#ifndef Version
  #error Version must be set with /DVersion=...
#endif
#ifndef Publisher
  #error Publisher must be set with /DPublisher=...
#endif
#ifndef DefaultPort
  #error DefaultPort must be set with /DDefaultPort=...
#endif
#ifndef StageDir
  #define StageDir "..\..\build\windows-installer"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\build\windows-installer"
#endif

[Setup]
AppId={{B0B5C0A3-6E1D-4C1E-9D0B-4B7C6A5E2F31}
AppName={#ProductName}
AppVersion={#Version}
AppVerName={#ProductName} {#Version}
AppPublisher={#Publisher}
DefaultDirName={autopf}\{#ProductName}
DefaultGroupName={#ProductName}
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableWelcomePage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
OutputDir={#OutputDir}
OutputBaseFilename={#ShortName}-Setup-{#Version}
#ifdef Fast
Compression=lzma2/fast
#else
Compression=lzma2
#endif
SolidCompression=yes
SetupLogging=yes
UninstallDisplayName={#ProductName}
AllowNoIcons=yes
ChangesAssociations=no
CloseApplications=yes
RestartApplications=no
UsePreviousAppDir=yes
#ifdef Signed
SignTool=signtool
#endif

[Files]
Source: "{#StageDir}\program\*"; DestDir: "{app}\program"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#StageDir}\python\*"; DestDir: "{app}\python"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#StageDir}\service\*"; DestDir: "{app}\service"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#StageDir}\pango\*.dll"; DestDir: "{app}\pango"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#StageDir}\THIRD-PARTY-NOTICES"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[UninstallDelete]
Type: filesandordirs; Name: "{app}\program"
Type: filesandordirs; Name: "{app}\python"
Type: filesandordirs; Name: "{app}\program.previous"
Type: filesandordirs; Name: "{app}\python.previous"
Type: filesandordirs; Name: "{app}\service"
Type: filesandordirs; Name: "{app}\pango"
Type: files; Name: "{commonprograms}\{#ProductName}.url"
Type: files; Name: "{commondesktop}\{#ProductName}.url"
Type: dirifempty; Name: "{app}"

[Run]
Filename: "{code:GetLocalUrl}"; Description: "Open {#ProductName}"; Flags: shellexec nowait postinstall skipifsilent

[Code]
const
  ReparsePointFlag = $400;
  ReadyWaitSeconds = 90;
  ModeNew = 0;
  ModeUpdate = 1;
  ModeReattach = 2;

var
  DataDir: String;
  ProgramDir: String;
  PreviousProgramDir: String;
  PythonDir: String;
  PythonExe: String;
  PreviousPythonDir: String;
  ServiceExe: String;
  ServiceXml: String;
  ServerPy: String;
  SettingsFile: String;
  DbFile: String;
  AnswersFile: String;
  LocalUrl: String;
  RemoteUrl: String;
  BackupBeforeUpdate: String;
  UpdateMarker: String;
  FailureMessage: String;
  InstallMode: Integer;
  SettingsReadOK: Boolean;
  SettingsSetupDone: Boolean;
  SettingsPort: Integer;
  NetworkEnabled: Boolean;
  SettingsExistedBefore: Boolean;
  DbExistedBefore: Boolean;
  DataExistedBefore: Boolean;
  InstallFailed: Boolean;
  UpdatePrepared: Boolean;
  UpdateFinished: Boolean;
  UpgradeStarted: Boolean;
  SignInPage: TInputQueryWizardPage;
  BusinessPage: TInputQueryWizardPage;
  NetworkPage: TInputOptionWizardPage;

function AddBackslashIfNeeded(const Path: String): String;
begin
  if Path = '' then
    Result := Path
  else if Path[Length(Path)] = '\' then
    Result := Path
  else
    Result := Path + '\';
end;

function SetupLogPath: String;
begin
  Result := AddBackslashIfNeeded(DataDir) + 'logs\setup.log';
end;

procedure RecordFailure(const Message: String);
var
  Lines: TArrayOfString;
begin
  if FailureMessage = '' then
    FailureMessage := Message;
  Log(Message);
  try
    ForceDirectories(AddBackslashIfNeeded(DataDir) + 'logs');
    SetArrayLength(Lines, 1);
    Lines[0] := Message;
    SaveStringsToUTF8FileWithoutBOM(SetupLogPath, Lines, True);
  except
  end;
end;

procedure ShowError(const Message: String);
begin
  SuppressibleMsgBox(Message + #13#10 + 'Log: ' + SetupLogPath, mbError, MB_OK, IDOK);
end;

function ExecChecked(const FileName, Params, WorkingDir, What: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := False;
  if not Exec(FileName, Params, WorkingDir, SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    RecordFailure(What + ' failed.');
    Exit;
  end;
  if ResultCode <> 0 then
  begin
    RecordFailure(What + ' failed.');
    Exit;
  end;
  Result := True;
end;

function ExecQuiet(const FileName, Params: String; var ResultCode: Integer): Boolean;
begin
  Result := Exec(FileName, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function IsAsciiAlphaNum(const C: Char): Boolean;
var
  N: Integer;
begin
  N := Ord(C);
  Result := ((N >= Ord('A')) and (N <= Ord('Z'))) or
            ((N >= Ord('a')) and (N <= Ord('z'))) or
            ((N >= Ord('0')) and (N <= Ord('9')));
end;

function ValidUserName(const Value: String): Boolean;
var
  I: Integer;
  C: Char;
begin
  Result := False;
  if Value = '' then Exit;
  for I := 1 to Length(Value) do
  begin
    C := Value[I];
    if not (IsAsciiAlphaNum(C) or (C = '.') or (C = '-')) then Exit;
  end;
  Result := True;
end;

function ValidCurrency(const Value: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  if Length(Value) <> 3 then Exit;
  for I := 1 to Length(Value) do
    if not IsAsciiAlphaNum(Value[I]) or ((Ord(Value[I]) >= Ord('0')) and (Ord(Value[I]) <= Ord('9'))) then Exit;
  Result := True;
end;

function JsonEscape(const Value: String): String;
var
  I: Integer;
  C: Char;
begin
  Result := '';
  for I := 1 to Length(Value) do
  begin
    C := Value[I];
    if C = '\' then
      Result := Result + '\\'
    else if C = '"' then
      Result := Result + '\"'
    else if C = #13 then
      Result := Result + '\r'
    else if C = #10 then
      Result := Result + '\n'
    else if C = #9 then
      Result := Result + '\t'
    else
      Result := Result + C;
  end;
end;

function SaveAnswers(const Path: String): Boolean;
var
  Lines: TArrayOfString;
  NetworkText: String;
begin
  if NetworkPage.SelectedValueIndex = 1 then
    NetworkText := 'true'
  else
    NetworkText := 'false';
  SetArrayLength(Lines, 8);
  Lines[0] := '{';
  Lines[1] := '  "username": "' + JsonEscape(Trim(SignInPage.Values[0])) + '",';
  Lines[2] := '  "password": "' + JsonEscape(SignInPage.Values[1]) + '",';
  Lines[3] := '  "company_name": "' + JsonEscape(Trim(BusinessPage.Values[0])) + '",';
  Lines[4] := '  "currency": "' + JsonEscape(Uppercase(Trim(BusinessPage.Values[1]))) + '",';
  Lines[5] := '  "network": ' + NetworkText;
  Lines[6] := '}';
  Lines[7] := '';
  Result := SaveStringsToUTF8FileWithoutBOM(Path, Lines, False);
  if not Result then
    RecordFailure('Could not write the answers file.');
end;

function RunServer(const Params, What: String): Boolean;
begin
  Result := ExecChecked(PythonExe, '-X utf8 "' + ServerPy + '" ' + Params, ProgramDir, What);
end;

function PathIsReparse(const Path: String): Boolean;
var
  FindRec: TFindRec;
begin
  Result := False;
  if FindFirst(Path, FindRec) then
  try
    Result := (FindRec.Attributes and ReparsePointFlag) <> 0;
  finally
    FindClose(FindRec);
  end;
end;

function PowerShellQuote(const Value: String): String;
var
  I: Integer;
begin
  Result := '''';
  for I := 1 to Length(Value) do
  begin
    Result := Result + Value[I];
    if Value[I] = '''' then
      Result := Result + '''';
  end;
  Result := Result + '''';
end;

function DataFolderTrusted(const Folder: String): Boolean;
var
  Params: String;
  ResultCode: Integer;
begin
  Result := False;
  if (not DirExists(Folder)) or PathIsReparse(Folder) then Exit;
  Params := '-NoProfile -NonInteractive -Command "$p=' + PowerShellQuote(Folder) +
    '; $i=Get-Item -LiteralPath $p -Force; ' +
    '$o=$i.GetAccessControl().GetOwner([Security.Principal.SecurityIdentifier]).Value; ' +
    'if ($o -eq ''S-1-5-32-544'' -or $o -eq ''S-1-5-18'') { exit 0 }; exit 1"';
  Result := ExecQuiet(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ResultCode) and
            (ResultCode = 0);
end;

function SettingsFileHasRequiredKeys: Boolean;
var
  Params: String;
  ResultCode: Integer;
begin
  Params := '-NoProfile -NonInteractive -Command "$p=' + PowerShellQuote(SettingsFile) +
    '; try { $s=Get-Content -LiteralPath $p -Raw -Encoding UTF8 -ErrorAction Stop | ' +
    'ConvertFrom-Json -ErrorAction Stop; ' +
    'if (($s.SECRET_KEY -is [string]) -and ($s.SECRET_KEY.Trim().Length -gt 0) -and ' +
    '($s.SETTINGS_ENCRYPTION_KEY -is [string]) -and ($s.SETTINGS_ENCRYPTION_KEY.Trim().Length -gt 0)) ' +
    '{ exit 0 } } catch {}; exit 1"';
  Result := ExecQuiet(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ResultCode) and
            (ResultCode = 0);
end;

function RemoveLinksIn(const Root: String): Boolean;
var
  Cmd, Params, Link: String;
  ResultCode: Integer;
begin
  Result := True;
  Cmd := ExpandConstant('{sys}\cmd.exe');
  Link := Root + '\uploads';
  if PathIsReparse(Link) then
  begin
    Params := '/c rmdir "' + Link + '"';
    if (not ExecQuiet(Cmd, Params, ResultCode)) or (ResultCode <> 0) or PathIsReparse(Link) then
    begin
      RecordFailure('The upload links could not be removed.');
      Result := False;
      Exit;
    end;
  end;
  Link := Root + '\app\static\uploads';
  if PathIsReparse(Link) then
  begin
    Params := '/c rmdir "' + Link + '"';
    if (not ExecQuiet(Cmd, Params, ResultCode)) or (ResultCode <> 0) or PathIsReparse(Link) then
    begin
      RecordFailure('The upload links could not be removed.');
      Result := False;
      Exit;
    end;
  end;
end;

function RemoveLinksWithCmd: Boolean;
begin
  Result := RemoveLinksIn(ProgramDir);
end;

function LinksAreGone: Boolean;
begin
  Result := (not PathIsReparse(ProgramDir + '\uploads')) and
            (not PathIsReparse(ProgramDir + '\app\static\uploads'));
end;
function SkipJsonSpace(const Contents: AnsiString; var P: Integer): Boolean;
begin
  while (P <= Length(Contents)) and ((Contents[P] = ' ') or (Contents[P] = #9) or (Contents[P] = #13) or (Contents[P] = #10)) do
    Inc(P);
  Result := P <= Length(Contents);
end;

function ReadJsonBool(const Contents: AnsiString; const Key: String; Default: Boolean): Boolean;
var
  P: Integer;
  Tail: AnsiString;
begin
  Result := Default;
  P := Pos('"' + Key + '"', Contents);
  if P = 0 then Exit;
  while (P <= Length(Contents)) and (Contents[P] <> ':') do Inc(P);
  Inc(P);
  if not SkipJsonSpace(Contents, P) then Exit;
  Tail := Lowercase(Copy(Contents, P, 4));
  Result := Tail = 'true';
end;

function ReadSettingsValues: Boolean;
var
  Contents: AnsiString;
  P: Integer;
  Value: Integer;
begin
  Result := False;
  SettingsReadOK := False;
  SettingsSetupDone := False;
  SettingsPort := StrToInt('{#DefaultPort}');
  NetworkEnabled := False;
  if not LoadStringFromFile(SettingsFile, Contents) then Exit;

  P := Pos('"port"', Contents);
  if P > 0 then
  begin
    while (P <= Length(Contents)) and (Contents[P] <> ':') do Inc(P);
    Inc(P);
    SkipJsonSpace(Contents, P);
    Value := 0;
    while (P <= Length(Contents)) and (Contents[P] >= '0') and (Contents[P] <= '9') do
    begin
      Value := Value * 10 + (Ord(Contents[P]) - Ord('0'));
      Inc(P);
    end;
    if Value > 0 then SettingsPort := Value;
  end;

  NetworkEnabled := ReadJsonBool(Contents, 'network', False);
  SettingsSetupDone := ReadJsonBool(Contents, 'setup_done', False);
  SettingsReadOK := SettingsPort > 0;
  Result := SettingsReadOK;
end;

function GetInstallMode: Integer;
begin
  ReadSettingsValues;
  if (not SettingsReadOK) or (not SettingsSetupDone) or (not FileExists(DbFile)) then
    Result := ModeNew
  else if FileExists(ServerPy) then
    Result := ModeUpdate
  else
    Result := ModeReattach;
end;

function GetComputerAddressName: String;
begin
  Result := Trim(GetEnv('COMPUTERNAME'));
  if Result = '' then
    Result := 'localhost';
end;

procedure SetAddresses;
begin
  LocalUrl := 'http://localhost:' + IntToStr(SettingsPort);
  RemoteUrl := 'http://' + GetComputerAddressName + ':' + IntToStr(SettingsPort);
end;

function GetLocalUrl(Param: String): String;
begin
  Result := LocalUrl;
end;

function ServiceExists: Boolean;
var
  ResultCode: Integer;
begin
  Result := ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'query "{#ShortName}"', ResultCode) and
            (ResultCode = 0);
end;

function WaitForServiceStopped(TimeoutSeconds: Integer): Boolean;
var
  I: Integer;
  ResultCode: Integer;
  Params: String;
begin
  Params := '/NoProfile /NonInteractive /Command "if ((Get-Service -Name ''{#ShortName}'' -ErrorAction SilentlyContinue).Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) { exit 0 } else { exit 1 }"';
  for I := 1 to TimeoutSeconds do
  begin
    if ExecQuiet(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ResultCode) and (ResultCode = 0) then
    begin
      Result := True;
      Exit;
    end;
    if I < TimeoutSeconds then
      Sleep(1000);
  end;
  Result := False;
end;

function StopService: Boolean;
var
  ResultCode: Integer;
  Launched: Boolean;
begin
  if not ServiceExists then
  begin
    Result := True;
    Exit;
  end;
  if FileExists(ServiceExe) then
    Launched := ExecQuiet(ServiceExe, 'stop', ResultCode)
  else
    Launched := ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'stop "{#ShortName}"', ResultCode);
  Result := WaitForServiceStopped(60);
  if not Result then
  begin
    if not Launched then
      Log('The service stop command did not run.')
    else
      Log('The service stop command returned ' + IntToStr(ResultCode) + '.');
    RecordFailure('The service could not be stopped.');
  end;
end;

function WaitForReady(Port, TimeoutSeconds: Integer): Boolean;
var
  I, MaxTry: Integer;
  ResultCode: Integer;
  Params: String;
begin
  MaxTry := TimeoutSeconds div 2;
  if MaxTry < 1 then MaxTry := 1;
  Params := '-f -s -o NUL --max-time 3 "http://localhost:' + IntToStr(Port) + '/_ready"';
  for I := 1 to MaxTry do
  begin
    if ExecQuiet(ExpandConstant('{sys}\curl.exe'), Params, ResultCode) and (ResultCode = 0) then
    begin
      Result := True;
      Exit;
    end;
    if I < MaxTry then
      Sleep(2000);
  end;
  Result := False;
end;
function StartServiceAndWait: Boolean;
begin
  if not ExecChecked(ServiceExe, 'start', '', 'Start the service') then
  begin
    Result := False;
    Exit;
  end;
  if not WaitForReady(SettingsPort, ReadyWaitSeconds) then
  begin
    RecordFailure('The app did not start.');
    Result := False;
    Exit;
  end;
  Result := True;
end;

function MakeJunctionsForProgram(const Root: String): Boolean;
var
  Cmd, Params: String;
begin
  Cmd := ExpandConstant('{sys}\cmd.exe');
  if not PathIsReparse(Root + '\uploads') then
  begin
    Params := '/c mklink /J "' + Root + '\uploads" "' + AddBackslashIfNeeded(DataDir) + 'files"';
    if not ExecChecked(Cmd, Params, '', 'Link upload files') then
    begin
      Result := False;
      Exit;
    end;
  end;
  if not PathIsReparse(Root + '\app\static\uploads') then
  begin
    Params := '/c mklink /J "' + Root + '\app\static\uploads" "' + AddBackslashIfNeeded(DataDir) + 'static_uploads"';
    if not ExecChecked(Cmd, Params, '', 'Link uploaded pages') then
    begin
      Result := False;
      Exit;
    end;
  end;
  Result := True;
end;

function RestoreLinksAndService: Boolean;
begin
  Result := MakeJunctionsForProgram(ProgramDir);
  if (not Result) or (not ServiceExists) then
  begin
    if FileExists(UpdateMarker) then
      DeleteFile(UpdateMarker);
    Exit;
  end;
  Result := StartServiceAndWait;
  if FileExists(UpdateMarker) then
    DeleteFile(UpdateMarker);
end;

function XmlEscape(const Value: String): String;
var
  I: Integer;
  C: Char;
begin
  Result := '';
  for I := 1 to Length(Value) do
  begin
    C := Value[I];
    case C of
      '&': Result := Result + '&amp;';
      '<': Result := Result + '&lt;';
      '>': Result := Result + '&gt;';
      '"': Result := Result + '&quot;';
      '''': Result := Result + '&apos;';
    else
      Result := Result + C;
    end;
  end;
end;

function WriteServiceXml: Boolean;
var
  Lines: TArrayOfString;
  EscapedName, EscapedLogs, Logs: String;
begin
  EscapedName := XmlEscape('{#ProductName}');
  Logs := AddBackslashIfNeeded(DataDir) + 'logs';
  EscapedLogs := XmlEscape(Logs);
  SetArrayLength(Lines, 23);
  Lines[0] := '<?xml version="1.0" encoding="UTF-8"?>';
  Lines[1] := '<service>';
  Lines[2] := '  <id>{#ShortName}</id>';
  Lines[3] := '  <name>' + EscapedName + '</name>';
  Lines[4] := '  <description>' + EscapedName + '</description>';
  Lines[5] := '  <executable>%BASE%\..\python\python.exe</executable>';
  Lines[6] := '  <arguments>-X utf8 "%BASE%\..\program\server.py" run</arguments>';
  Lines[7] := '  <workingdirectory>%BASE%\..\program</workingdirectory>';
  Lines[8] := '  <startmode>Automatic</startmode>';
  Lines[9] := '  <stoptimeout>15 sec</stoptimeout>';
  Lines[10] := '  <serviceaccount>';
  Lines[11] := '    <domain>NT AUTHORITY</domain>';
  Lines[12] := '    <user>LocalService</user>';
  Lines[13] := '  </serviceaccount>';
  Lines[14] := '  <onfailure action="restart" delay="10 sec"/>';
  Lines[15] := '  <onfailure action="restart" delay="30 sec"/>';
  Lines[16] := '  <onfailure action="restart" delay="60 sec"/>';
  Lines[17] := '  <logpath>' + EscapedLogs + '</logpath>';
  Lines[18] := '  <log mode="roll-by-size">';
  Lines[19] := '    <sizeThreshold>10240</sizeThreshold>';
  Lines[20] := '    <keepFiles>5</keepFiles>';
  Lines[21] := '  </log>';
  Lines[22] := '</service>';
  Result := SaveStringsToUTF8FileWithoutBOM(ServiceXml, Lines, False);
  if not Result then
    RecordFailure('Could not write the service file.');
end;

function LockDataFolder: Boolean;
var
  Params: String;
begin
  ForceDirectories(DataDir);
  ForceDirectories(AddBackslashIfNeeded(DataDir) + 'uploads');
  ForceDirectories(AddBackslashIfNeeded(DataDir) + 'files');
  ForceDirectories(AddBackslashIfNeeded(DataDir) + 'static_uploads');
  ForceDirectories(AddBackslashIfNeeded(DataDir) + 'backups');
  ForceDirectories(AddBackslashIfNeeded(DataDir) + 'logs');

  Params := '"' + DataDir + '" /setowner *S-1-5-32-544 /T /Q';
  if not ExecChecked(ExpandConstant('{sys}\icacls.exe'), Params, '', 'Set the data folder owner') then
  begin
    Result := False;
    Exit;
  end;
  Params := '"' + DataDir + '" /reset /T /Q';
  if not ExecChecked(ExpandConstant('{sys}\icacls.exe'), Params, '', 'Reset data folder permissions') then
  begin
    Result := False;
    Exit;
  end;
  Params := '"' + DataDir + '" /inheritance:r /grant:r ' +
    '*S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-19:(OI)(CI)M';
  Result := ExecChecked(ExpandConstant('{sys}\icacls.exe'), Params, '', 'Secure the data folder');
end;

function AddFirewallRule: Boolean;
var
  Params: String;
begin
  Params := 'advfirewall firewall add rule name="{#ProductName}" dir=in action=allow ' +
    'protocol=TCP localport=' + IntToStr(SettingsPort) + ' remoteip=LocalSubnet';
  Result := ExecChecked(ExpandConstant('{sys}\netsh.exe'), Params, '', 'Add the firewall rule');
end;

function FirewallRuleExists: Boolean;
var
  ResultCode: Integer;
  Params: String;
begin
  Params := '/c netsh advfirewall firewall show rule name="{#ProductName}" >nul';
  Result := ExecQuiet(ExpandConstant('{sys}\cmd.exe'), Params, ResultCode) and (ResultCode = 0);
end;

function RemoveFirewallRule: Boolean;
var
  ResultCode: Integer;
  Params: String;
begin
  Result := True;
  if not FirewallRuleExists then Exit;
  Params := 'advfirewall firewall delete rule name="{#ProductName}"';
  if (not ExecQuiet(ExpandConstant('{sys}\netsh.exe'), Params, ResultCode)) or (ResultCode <> 0) then
  begin
    RecordFailure('The firewall rule could not be removed.');
    Result := False;
  end;
end;

function EnsureService: Boolean;
begin
  Result := False;
  if not ReadSettingsValues then
  begin
    RecordFailure('The settings could not be read.');
    Exit;
  end;
  SetAddresses;
  if not WriteServiceXml then Exit;
  if not ServiceExists then
  begin
    if not ExecChecked(ServiceExe, 'install', '', 'Install the service') then Exit;
  end;
  if not RemoveFirewallRule then Exit;
  if NetworkEnabled then
  begin
    if not AddFirewallRule then Exit;
  end;
  if not ExecChecked(ServiceExe, 'start', '', 'Start the service') then Exit;
  Result := True;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if Assigned(SignInPage) and (CurPageID = SignInPage.ID) then
  begin
    if not ValidUserName(Trim(SignInPage.Values[0])) then
    begin
      SuppressibleMsgBox('Your name: use letters, numbers, dot, or dash. No spaces.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
    if (Trim(SignInPage.Values[1]) = '') or (Length(SignInPage.Values[1]) < 8) then
    begin
      SuppressibleMsgBox('Password must be at least 8 characters.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
    if SignInPage.Values[1] <> SignInPage.Values[2] then
    begin
      SuppressibleMsgBox('The passwords do not match.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
  end
  else if Assigned(BusinessPage) and (CurPageID = BusinessPage.ID) then
  begin
    if Trim(BusinessPage.Values[0]) = '' then
    begin
      SuppressibleMsgBox('Enter your company name.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
    BusinessPage.Values[1] := Uppercase(Trim(BusinessPage.Values[1]));
    if not ValidCurrency(BusinessPage.Values[1]) then
    begin
      SuppressibleMsgBox('Currency must be 3 letters, for example USD.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
  end;
end;
function InitializeSetup: Boolean;
begin
  DataDir := AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}';
  SettingsFile := DataDir + '\settings.json';
  DbFile := AddBackslashIfNeeded(DataDir) + 'timewillbill.db';
  UpdateMarker := AddBackslashIfNeeded(DataDir) + 'update-in-progress.txt';
  AnswersFile := ExpandConstant('{param:ANSWERS|}');
  SettingsReadOK := False;
  SettingsSetupDone := False;
  SettingsPort := StrToInt('{#DefaultPort}');
  NetworkEnabled := False;
  DataExistedBefore := DirExists(DataDir) or PathIsReparse(DataDir);
  SettingsExistedBefore := FileExists(SettingsFile);
  DbExistedBefore := FileExists(DbFile);
  FailureMessage := '';
  InstallFailed := False;
  UpdatePrepared := False;
  UpdateFinished := False;
  UpgradeStarted := False;
  Result := True;

  if DataExistedBefore and (not DataFolderTrusted(DataDir)) then
  begin
    SuppressibleMsgBox(
      'The data folder was not made by this setup. Move it or delete it, then run setup again.' + #13#10 + DataDir,
      mbError, MB_OK, IDOK);
    Result := False;
    Exit;
  end;

  if FileExists(DbFile) then
  begin
    if not FileExists(SettingsFile) then
    begin
      SuppressibleMsgBox(
        'The settings file is missing. Put back a copy of settings.json from a backup, then run setup again. ' +
        'A copy is in backups\settings-copy.json.' + #13#10 + SettingsFile,
        mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
    if not SettingsFileHasRequiredKeys then
    begin
      SuppressibleMsgBox(
        'The settings file is damaged. Put back a copy of settings.json from a backup, then run setup again. ' +
        'A copy is in backups\settings-copy.json.' + #13#10 + SettingsFile,
        mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
  end;

  ReadSettingsValues;
  if (not SettingsReadOK) or (not SettingsSetupDone) or (not FileExists(DbFile)) then
  begin
    if (AnswersFile = '') and WizardSilent then
    begin
      SuppressibleMsgBox('Use /ANSWERS=<file> with /VERYSILENT.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
    if (AnswersFile <> '') and (not FileExists(AnswersFile)) then
    begin
      SuppressibleMsgBox('The answers file was not found.', mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
  end;
end;

procedure InitializeWizard;
begin
  ProgramDir := AddBackslashIfNeeded(WizardDirValue) + 'program';
  PreviousProgramDir := ProgramDir + '.previous';
  PythonDir := AddBackslashIfNeeded(WizardDirValue) + 'python';
  PythonExe := PythonDir + '\python.exe';
  PreviousPythonDir := PythonDir + '.previous';
  ServiceExe := AddBackslashIfNeeded(WizardDirValue) + 'service\{#ShortName}.exe';
  ServiceXml := AddBackslashIfNeeded(WizardDirValue) + 'service\{#ShortName}.xml';
  ServerPy := ProgramDir + '\server.py';
  SetAddresses;

  InstallMode := GetInstallMode;
  if InstallMode <> ModeNew then
  begin
    ReadSettingsValues;
    SetAddresses;
    Exit;
  end;

  if AnswersFile <> '' then
    Exit;

  SignInPage := CreateInputQueryPage(wpWelcome, 'Your sign-in', 'Your sign-in', 'Enter the first sign-in.');
  SignInPage.Add('Your name:', False);
  SignInPage.Add('Password:', True);
  SignInPage.Add('Password again:', True);

  BusinessPage := CreateInputQueryPage(SignInPage.ID, 'Your business', 'Your business', 'Enter your business details.');
  BusinessPage.Add('Company name:', False);
  BusinessPage.Add('Currency (3 letters):', False);
  BusinessPage.Values[1] := 'USD';

  NetworkPage := CreateInputOptionPage(
    BusinessPage.ID,
    'Who can use it?',
    'Who can use it?',
    'The office network link is not encrypted. Use it only on a network you trust.',
    True,
    False);
  NetworkPage.Add('Only this computer');
  NetworkPage.Add('Everyone on our office network');
  NetworkPage.SelectedValueIndex := 0;
end;

function NewestBackupName: String;
var
  FindRec: TFindRec;
  Mask, Best: String;
begin
  Best := '';
  Mask := AddBackslashIfNeeded(DataDir) + 'backups\before-update-*.db';
  if FindFirst(Mask, FindRec) then
  try
    repeat
      if FindRec.Name > Best then
        Best := FindRec.Name;
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
  Result := Best;
end;

function WriteUpdateMarker: Boolean;
var
  Lines: TArrayOfString;
begin
  SetArrayLength(Lines, 1);
  Lines[0] := NewestBackupName;
  Result := SaveStringsToUTF8FileWithoutBOM(UpdateMarker, Lines, False);
end;

function ReadUpdateMarker: String;
var
  Lines: TArrayOfString;
begin
  Result := '';
  if FileExists(UpdateMarker) and LoadStringsFromFile(UpdateMarker, Lines) and
     (GetArrayLength(Lines) > 0) then
    Result := Trim(Lines[0]);
end;

procedure DeleteUpdateMarker;
begin
  if FileExists(UpdateMarker) then
    DeleteFile(UpdateMarker);
end;

function RestoreLatestBackup: Boolean;
var
  BackupFile: String;
begin
  Result := True;
  BackupFile := NewestBackupName;
  if BackupFile = '' then Exit;
  if (BackupBeforeUpdate <> '') and (BackupFile <= BackupBeforeUpdate) then Exit;
  DeleteFile(DbFile + '-wal');
  DeleteFile(DbFile + '-shm');
  DeleteFile(DbFile + '-journal');
  Result := CopyFile(AddBackslashIfNeeded(DataDir) + 'backups\' + BackupFile, DbFile, False);
  if not Result then
    RecordFailure('The database copy could not be restored.');
end;

function RollbackPreviousFolders: Boolean;
begin
  Result := False;
  if not StopService then Exit;
  if not RemoveLinksWithCmd then Exit;
  if DirExists(PreviousProgramDir) then
  begin
    if DirExists(ProgramDir) and (not DelTree(ProgramDir, True, True, True)) then Exit;
    if not RenameFile(PreviousProgramDir, ProgramDir) then Exit;
  end;
  if DirExists(PreviousPythonDir) then
  begin
    if DirExists(PythonDir) and (not DelTree(PythonDir, True, True, True)) then Exit;
    if not RenameFile(PreviousPythonDir, PythonDir) then Exit;
  end;
  if UpgradeStarted then
  begin
    if not RestoreLatestBackup then Exit;
  end;
  if not MakeJunctionsForProgram(ProgramDir) then Exit;
  if ServiceExists and (not StartServiceAndWait) then Exit;
  DeleteUpdateMarker;
  Result := True;
end;

function RecoverPreviousFolders: Boolean;
begin
  Result := True;
  if (not DirExists(PreviousProgramDir)) and (not DirExists(PreviousPythonDir)) then
  begin
    DeleteUpdateMarker;
    Exit;
  end;
  if FileExists(UpdateMarker) then
  begin
    BackupBeforeUpdate := ReadUpdateMarker;
    UpgradeStarted := True;
    Result := RollbackPreviousFolders;
    Exit;
  end;
  if DirExists(PreviousProgramDir) and (not DelTree(PreviousProgramDir, True, True, True)) then
  begin
    RecordFailure('The old program files could not be removed.');
    Result := False;
    Exit;
  end;
  if DirExists(PreviousPythonDir) and (not DelTree(PreviousPythonDir, True, True, True)) then
  begin
    RecordFailure('The old Python files could not be removed.');
    Result := False;
    Exit;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  NeedsRestart := False;
  if DirExists(PreviousProgramDir) or DirExists(PreviousPythonDir) or FileExists(UpdateMarker) then
  begin
    ReadSettingsValues;
    if not RecoverPreviousFolders then
    begin
      RecordFailure('The old version could not be restored.');
      Result := 'The old version could not be restored. Log: ' + SetupLogPath;
      Exit;
    end;
    InstallMode := GetInstallMode;
  end;
  if InstallMode = ModeNew then
  begin
    if (not DataExistedBefore) and (DirExists(DataDir) or PathIsReparse(DataDir)) and (not DataFolderTrusted(DataDir)) then
    begin
      Result := 'The data folder was not made by this setup. Move it or delete it, then run setup again.' + #13#10 + DataDir;
      Exit;
    end;
    if not LockDataFolder then
    begin
      RecordFailure('The data folder could not be secured.');
      Result := 'The data folder could not be secured. Log: ' + SetupLogPath;
      Exit;
    end;
    Exit;
  end;

  if not StopService then
  begin
    Result := 'The service could not be stopped. Log: ' + SetupLogPath;
    Exit;
  end;
  if not RemoveLinksWithCmd then
  begin
    RestoreLinksAndService;
    Result := 'The upload links could not be removed. Log: ' + SetupLogPath;
    Exit;
  end;
  if InstallMode = ModeReattach then Exit;

  if not SettingsReadOK then
  begin
    RecordFailure('The data settings could not be read.');
    RestoreLinksAndService;
    Result := 'The data settings could not be read. Log: ' + SetupLogPath;
    Exit;
  end;
  if not WriteUpdateMarker then
  begin
    RecordFailure('The update marker could not be written.');
    RestoreLinksAndService;
    Result := 'The update marker could not be written. Log: ' + SetupLogPath;
    Exit;
  end;
  if not RenameFile(ProgramDir, PreviousProgramDir) then
  begin
    RecordFailure('The old program could not be moved.');
    RestoreLinksAndService;
    Result := 'The old program could not be moved. Log: ' + SetupLogPath;
    Exit;
  end;
  if DirExists(PythonDir) and (not RenameFile(PythonDir, PreviousPythonDir)) then
  begin
    RenameFile(PreviousProgramDir, ProgramDir);
    RecordFailure('The old Python could not be moved.');
    RestoreLinksAndService;
    Result := 'The old Python could not be moved. Log: ' + SetupLogPath;
    Exit;
  end;
  UpdatePrepared := True;
end;
procedure FailSetup(const Message: String);
begin
  InstallFailed := True;
  if FailureMessage = '' then
    RecordFailure(Message)
  else
    Log(Message);
end;

procedure CleanupFailedNew;
var
  ResultCode: Integer;
begin
  if ServiceExists then
  begin
    StopService;
    if FileExists(ServiceExe) then
      ExecQuiet(ServiceExe, 'uninstall', ResultCode)
    else
      ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'delete "{#ShortName}"', ResultCode);
  end;
  RemoveFirewallRule;
  RemoveLinksWithCmd;
  if (not DbExistedBefore) and FileExists(DbFile) then
  begin
    DeleteFile(DbFile);
    DeleteFile(DbFile + '-wal');
    DeleteFile(DbFile + '-shm');
    DeleteFile(DbFile + '-journal');
  end;
  if (not SettingsExistedBefore) and FileExists(SettingsFile) then
    DeleteFile(SettingsFile);
end;

procedure DoFirstInstall;
var
  TempAnswers: String;
begin
  if AnswersFile = '' then
  begin
    TempAnswers := AddBackslashIfNeeded(ExpandConstant('{tmp}')) + 'answers.json';
    if not SaveAnswers(TempAnswers) then
    begin
      FailSetup('Could not write the answers file.');
      CleanupFailedNew;
      Exit;
    end;
    AnswersFile := TempAnswers;
  end;

  if not RunServer('setup --answers "' + AnswersFile + '"', 'Set up the app') then
  begin
    FailSetup('First setup failed.');
    CleanupFailedNew;
    Exit;
  end;
  DeleteFile(AnswersFile);

  if not ReadSettingsValues then
  begin
    FailSetup('The setup settings could not be read.');
    CleanupFailedNew;
    Exit;
  end;
  SetAddresses;

  if not EnsureService then
  begin
    FailSetup('The service could not be set up.');
    CleanupFailedNew;
    Exit;
  end;
  if not WaitForReady(SettingsPort, ReadyWaitSeconds) then
  begin
    RecordFailure('The app did not start.');
    FailSetup('The app did not start.');
    CleanupFailedNew;
    Exit;
  end;
end;

procedure DoUpdate;
begin
  ReadSettingsValues;
  if FileExists(UpdateMarker) then
    BackupBeforeUpdate := ReadUpdateMarker
  else
    BackupBeforeUpdate := NewestBackupName;
  UpgradeStarted := True;
  if not RunServer('upgrade', 'Update the database') then
  begin
    FailSetup('The database update failed.');
    if RollbackPreviousFolders then
      UpdatePrepared := False;
    Exit;
  end;
  if not EnsureService then
  begin
    FailSetup('The service could not be set up.');
    if RollbackPreviousFolders then
      UpdatePrepared := False;
    Exit;
  end;
  if not WaitForReady(SettingsPort, ReadyWaitSeconds) then
  begin
    RecordFailure('The app did not start.');
    FailSetup('The app did not start.');
    if RollbackPreviousFolders then
      UpdatePrepared := False;
    Exit;
  end;
  DeleteUpdateMarker;
  if DirExists(PreviousProgramDir) then
    DelTree(PreviousProgramDir, True, True, True);
  if DirExists(PreviousPythonDir) then
    DelTree(PreviousPythonDir, True, True, True);
  UpdatePrepared := False;
  UpdateFinished := True;
  SetAddresses;
end;

procedure DoReattach;
begin
  if not RunServer('upgrade', 'Update the database') then
  begin
    FailSetup('The database update failed.');
    Exit;
  end;
  if not EnsureService then
  begin
    FailSetup('The service could not be set up.');
    Exit;
  end;
  if not WaitForReady(SettingsPort, ReadyWaitSeconds) then
  begin
    RecordFailure('The app did not start.');
    FailSetup('The app did not start.');
    Exit;
  end;
  SetAddresses;
end;

{ The port is known only after the install, so these links are made here and not in an Icons section. }
procedure MakeShortcuts;
var
  Lines: TArrayOfString;
begin
  SetArrayLength(Lines, 4);
  Lines[0] := '[InternetShortcut]';
  Lines[1] := 'URL=' + LocalUrl;
  Lines[2] := 'IconFile=' + ProgramDir + '\app\static\images\favicon.ico';
  Lines[3] := 'IconIndex=0';
  if not SaveStringsToUTF8FileWithoutBOM(ExpandConstant('{commonprograms}\{#ProductName}.url'), Lines, False) then
    Log('The Start menu link could not be made.');
  if not SaveStringsToUTF8FileWithoutBOM(ExpandConstant('{commondesktop}\{#ProductName}.url'), Lines, False) then
    Log('The desktop link could not be made.');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if InstallMode = ModeNew then
      DoFirstInstall
    else if InstallMode = ModeUpdate then
      DoUpdate
    else
      DoReattach;
    if (not InstallFailed) and (LocalUrl <> '') then
      MakeShortcuts;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpFinished then
  begin
    if InstallFailed then
    begin
      WizardForm.RunList.Visible := False;
      if WizardForm.RunList.Items.Count > 0 then
      begin
        WizardForm.RunList.Checked[0] := False;
        WizardForm.RunList.ItemEnabled[0] := False;
      end;
      WizardForm.FinishedLabel.Caption :=
        'Setup did not finish.' + #13#10 + FailureMessage + #13#10#13#10 +
        'Log: ' + SetupLogPath;
      SuppressibleMsgBox(
        'Setup did not finish.' + #13#10 + FailureMessage + #13#10 + 'Log: ' + SetupLogPath,
        mbError, MB_OK, IDOK);
    end
    else if LocalUrl <> '' then
    begin
      WizardForm.FinishedLabel.Caption :=
        'Open it on this computer:' + #13#10 + LocalUrl;
      if NetworkEnabled then
        WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 +
          'Open it on other computers and phones:' + #13#10 + RemoteUrl;
    end;
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  if InstallFailed then
    Result := 1
  else
    Result := 0;
end;

procedure DeinitializeSetup;
begin
  if UpdatePrepared and (not UpdateFinished) then
  begin
    if RollbackPreviousFolders then
      UpdatePrepared := False
    else
    begin
      InstallFailed := True;
      RecordFailure('The update could not be undone.');
    end;
  end;
  if InstallFailed and (InstallMode = ModeNew) then
    CleanupFailedNew;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    DataDir := AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}';
    ProgramDir := ExpandConstant('{app}\program');
    PreviousProgramDir := ExpandConstant('{app}\program.previous');
    PythonDir := ExpandConstant('{app}\python');
    PythonExe := PythonDir + '\python.exe';
    ServiceExe := ExpandConstant('{app}\service\{#ShortName}.exe');
    ServerPy := ProgramDir + '\server.py';

    if not RemoveLinksIn(PreviousProgramDir) then
    begin
      ShowError('The upload links could not be removed.');
      Abort;
    end;

    if ServiceExists then
    begin
      if not StopService then
      begin
        ShowError('The service could not be stopped.');
        Abort;
      end;
      if not ExecChecked(ServiceExe, 'uninstall', '', 'Remove the service') then
      begin
        ShowError('The service could not be removed.');
        Abort;
      end;
    end;
    if not RemoveFirewallRule then
    begin
      ShowError('The firewall rule could not be removed.');
      Abort;
    end;

    if not RemoveLinksWithCmd then
    begin
      ShowError('The upload links could not be removed.');
      Abort;
    end;
    if not LinksAreGone then
    begin
      ShowError('The upload links are still there.');
      Abort;
    end;
  end
  else if CurUninstallStep = usPostUninstall then
  begin
    SuppressibleMsgBox(
      'Your data was kept in:' + #13#10 + DataDir,
      mbInformation, MB_OK, IDOK);
  end;
end;
