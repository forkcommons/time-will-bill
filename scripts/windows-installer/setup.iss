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
Compression=lzma2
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
Type: filesandordirs; Name: "{app}\service"
Type: filesandordirs; Name: "{app}\pango"
Type: dirifempty; Name: "{app}"

[Run]
Filename: "{code:GetLocalUrl}"; Description: "Open {#ProductName}"; Flags: shellexec nowait postinstall skipifsilent

[Code]
const
  ReparsePointFlag = $400;
  ReadyWaitSeconds = 90;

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
  IsUpdate: Boolean;
  SettingsReadOK: Boolean;
  SettingsPort: Integer;
  NetworkEnabled: Boolean;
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

procedure ShowError(const Message: String);
begin
  MsgBox(Message + #13#10 + 'Log: ' + SetupLogPath, mbError, MB_OK);
end;

function ExecChecked(const FileName, Params, WorkingDir, What: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := False;
  if not Exec(FileName, Params, WorkingDir, SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    ShowError(What + ' failed.');
    Exit;
  end;
  if ResultCode <> 0 then
  begin
    ShowError(What + ' failed.');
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
  Body: String;
  NetworkText: String;
begin
  if NetworkPage.SelectedValueIndex = 1 then
    NetworkText := 'true'
  else
    NetworkText := 'false';
  Body := '{' + #13#10 +
    '  "username": "' + JsonEscape(Trim(SignInPage.Values[0])) + '",' + #13#10 +
    '  "password": "' + JsonEscape(SignInPage.Values[1]) + '",' + #13#10 +
    '  "company_name": "' + JsonEscape(Trim(BusinessPage.Values[0])) + '",' + #13#10 +
    '  "currency": "' + JsonEscape(Uppercase(Trim(BusinessPage.Values[1]))) + '",' + #13#10 +
    '  "network": ' + NetworkText + #13#10 +
    '}' + #13#10;
  Result := SaveStringToFile(Path, Body, False);
  if not Result then
    ShowError('Could not write the answers file.');
end;

function RunServer(const Params, What: String): Boolean;
begin
  Result := ExecChecked(PythonExe, '"' + ServerPy + '" ' + Params, ProgramDir, What);
end;

procedure RemoveInstallLinks;
begin
  if FileExists(PythonExe) and FileExists(ServerPy) then
    RunServer('unlink', 'Remove the upload links');
end;

function SkipJsonSpace(const Contents: AnsiString; var P: Integer): Boolean;
begin
  while (P <= Length(Contents)) and ((Contents[P] = ' ') or (Contents[P] = #9) or (Contents[P] = #13) or (Contents[P] = #10)) do
    Inc(P);
  Result := P <= Length(Contents);
end;

function ReadSettingsValues: Boolean;
var
  Contents: AnsiString;
  P: Integer;
  Value: Integer;
begin
  Result := False;
  SettingsReadOK := False;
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

  P := Pos('"network"', Contents);
  if P > 0 then
  begin
    while (P <= Length(Contents)) and (Contents[P] <> ':') do Inc(P);
    Inc(P);
    SkipJsonSpace(Contents, P);
    NetworkEnabled := Lowercase(Copy(Contents, P, 4)) = 'true';
  end;

  SettingsReadOK := SettingsPort > 0;
  Result := SettingsReadOK;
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

function LinksAreGone: Boolean;
begin
  Result := (not PathIsReparse(ProgramDir + '\uploads')) and
            (not PathIsReparse(ProgramDir + '\app\static\uploads'));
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
  Launched := ExecQuiet(ServiceExe, 'stop', ResultCode);
  Result := WaitForServiceStopped(60);
  if not Result then
  begin
    if not Launched then
      Log('The service stop command did not run.')
    else
      Log('The service stop command returned ' + IntToStr(ResultCode) + '.');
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
    ShowError('The app did not start.');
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
  Params := '/c mklink /J "' + Root + '\uploads" "' + AddBackslashIfNeeded(DataDir) + 'files"';
  if not ExecChecked(Cmd, Params, '', 'Link upload files') then
  begin
    Result := False;
    Exit;
  end;
  Params := '/c mklink /J "' + Root + '\app\static\uploads" "' + AddBackslashIfNeeded(DataDir) + 'static_uploads"';
  if not ExecChecked(Cmd, Params, '', 'Link uploaded pages') then
  begin
    Result := False;
    Exit;
  end;
  Result := True;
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
  Xml, Logs: String;
  EscapedName, EscapedLogs: String;
begin
  EscapedName := XmlEscape('{#ProductName}');
  Logs := AddBackslashIfNeeded(DataDir) + 'logs';
  EscapedLogs := XmlEscape(Logs);
  Xml := '<?xml version="1.0" encoding="UTF-8"?>' + #13#10 +
    '<service>' + #13#10 +
    '  <id>{#ShortName}</id>' + #13#10 +
    '  <name>' + EscapedName + '</name>' + #13#10 +
    '  <description>' + EscapedName + '</description>' + #13#10 +
    '  <executable>%BASE%\..\python\python.exe</executable>' + #13#10 +
    '  <arguments>"%BASE%\..\program\server.py" run</arguments>' + #13#10 +
    '  <workingdirectory>%BASE%\..\program</workingdirectory>' + #13#10 +
    '  <startmode>Automatic</startmode>' + #13#10 +
    '  <stoptimeout>15 sec</stoptimeout>' + #13#10 +
    '  <serviceaccount>' + #13#10 +
    '    <username>NT AUTHORITY\LocalService</username>' + #13#10 +
    '  </serviceaccount>' + #13#10 +
    '  <onfailure action="restart" delay="10 sec"/>' + #13#10 +
    '  <onfailure action="restart" delay="30 sec"/>' + #13#10 +
    '  <onfailure action="restart" delay="60 sec"/>' + #13#10 +
    '  <logpath>' + EscapedLogs + '</logpath>' + #13#10 +
    '  <log mode="roll-by-size">' + #13#10 +
    '    <sizeThreshold>10240</sizeThreshold>' + #13#10 +
    '    <keepFiles>5</keepFiles>' + #13#10 +
    '  </log>' + #13#10 +
    '</service>' + #13#10;
  Result := SaveStringToFile(ServiceXml, Xml, False);
  if not Result then
    ShowError('Could not write the service file.');
end;

function LockDataFolder: Boolean;
var
  Params: String;
begin
  ForceDirectories(DataDir);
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
begin
  if FirewallRuleExists then
    Result := ExecChecked(ExpandConstant('{sys}\netsh.exe'),
      'advfirewall firewall delete rule name="{#ProductName}"', '', 'Remove the firewall rule')
  else
    Result := True;
end;

function InstallAndStartService: Boolean;
begin
  if not WriteServiceXml then
  begin
    Result := False;
    Exit;
  end;
  if not ExecChecked(ServiceExe, 'install', '', 'Install the service') then
  begin
    Result := False;
    Exit;
  end;
  Result := ExecChecked(ServiceExe, 'start', '', 'Start the service');
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if Assigned(SignInPage) and (CurPageID = SignInPage.ID) then
  begin
    if not ValidUserName(Trim(SignInPage.Values[0])) then
    begin
      MsgBox('Your name: use letters, numbers, dot, or dash. No spaces.', mbError, MB_OK);
      Result := False;
      Exit;
    end;
    if Length(SignInPage.Values[1]) < 8 then
    begin
      MsgBox('Password must be at least 8 characters.', mbError, MB_OK);
      Result := False;
      Exit;
    end;
    if SignInPage.Values[1] <> SignInPage.Values[2] then
    begin
      MsgBox('The passwords do not match.', mbError, MB_OK);
      Result := False;
      Exit;
    end;
  end
  else if Assigned(BusinessPage) and (CurPageID = BusinessPage.ID) then
  begin
    if Trim(BusinessPage.Values[0]) = '' then
    begin
      MsgBox('Enter your company name.', mbError, MB_OK);
      Result := False;
      Exit;
    end;
    BusinessPage.Values[1] := Uppercase(Trim(BusinessPage.Values[1]));
    if not ValidCurrency(BusinessPage.Values[1]) then
    begin
      MsgBox('Currency must be 3 letters, for example USD.', mbError, MB_OK);
      Result := False;
      Exit;
    end;
  end;
end;

function InitializeSetup: Boolean;
begin
  DataDir := AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}';
  SettingsFile := DataDir + '\settings.json';
  IsUpdate := FileExists(SettingsFile);
  AnswersFile := ExpandConstant('{param:ANSWERS|}');
  SettingsReadOK := False;
  SettingsPort := StrToInt('{#DefaultPort}');
  NetworkEnabled := False;
  Result := True;

  if not IsUpdate then
  begin
    if (AnswersFile = '') and WizardSilent then
    begin
      MsgBox('Use /ANSWERS=<file> with /VERYSILENT.', mbError, MB_OK);
      Result := False;
      Exit;
    end;
    if (AnswersFile <> '') and (not FileExists(AnswersFile)) then
    begin
      MsgBox('The answers file was not found.', mbError, MB_OK);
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
  DbFile := AddBackslashIfNeeded(DataDir) + 'timeandbilling.db';
  SetAddresses;

  if IsUpdate then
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

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not IsUpdate then
    Exit;
  if not SettingsReadOK then
  begin
    Result := 'The data settings could not be read. Log: ' + SetupLogPath;
    Exit;
  end;
  if not StopService then
  begin
    Result := 'The service could not be stopped. Log: ' + SetupLogPath;
    Exit;
  end;
  if not RunServer('unlink', 'Remove the upload links') then
  begin
    Result := 'The upload links could not be removed. Log: ' + SetupLogPath;
    Exit;
  end;
  if DirExists(PreviousProgramDir) or DirExists(PreviousPythonDir) then
  begin
    MakeJunctionsForProgram(ProgramDir);
    StartServiceAndWait;
    Result := 'Old update files are in the way. Log: ' + SetupLogPath;
    Exit;
  end;
  if not RenameFile(ProgramDir, PreviousProgramDir) then
  begin
    MakeJunctionsForProgram(ProgramDir);
    StartServiceAndWait;
    Result := 'The old program could not be moved. Log: ' + SetupLogPath;
    Exit;
  end;
  if not RenameFile(PythonDir, PreviousPythonDir) then
  begin
    RenameFile(PreviousProgramDir, ProgramDir);
    MakeJunctionsForProgram(ProgramDir);
    StartServiceAndWait;
    Result := 'The old Python could not be moved. Log: ' + SetupLogPath;
    Exit;
  end;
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

function RestoreLatestBackup: Boolean;
var
  BackupFile: String;
begin
  Result := True;
  BackupFile := NewestBackupName;
  if BackupFile = '' then
    Exit;
  if (BackupBeforeUpdate <> '') and (BackupFile <= BackupBeforeUpdate) then
    Exit;
  DeleteFile(DbFile + '-wal');
  DeleteFile(DbFile + '-shm');
  DeleteFile(DbFile + '-journal');
  Result := FileCopy(AddBackslashIfNeeded(DataDir) + 'backups\' + BackupFile, DbFile, False);
  if not Result then
    Log('Could not restore the database copy.');
end;

function RollbackUpdate: Boolean;
begin
  Result := False;
  if not StopService then Exit;
  if not RunServer('unlink', 'Remove the new upload links') then Exit;
  if not LinksAreGone then Exit;
  if not DelTree(ProgramDir, True, True, True) then Exit;
  if not DelTree(PythonDir, True, True, True) then Exit;
  if not RenameFile(PreviousProgramDir, ProgramDir) then Exit;
  if not RenameFile(PreviousPythonDir, PythonDir) then Exit;
  if not RestoreLatestBackup then Exit;
  if not MakeJunctionsForProgram(ProgramDir) then Exit;
  if not StartServiceAndWait then Exit;
  Result := True;
end;

procedure TellRollbackResult;
begin
  if RollbackUpdate then
    MsgBox('The update failed. The old version is running again.' + #13#10 + 'Log: ' + SetupLogPath, mbError, MB_OK)
  else
    MsgBox('The update failed and could not be undone.' + #13#10 + 'Log: ' + SetupLogPath, mbError, MB_OK);
end;

procedure DoFirstInstall;
var
  TempAnswers: String;
  ResultCode: Integer;
begin
  if not LockDataFolder then
  begin
    Abort;
  end;

  if AnswersFile = '' then
  begin
    TempAnswers := AddBackslashIfNeeded(ExpandConstant('{tmp}')) + 'answers.json';
    if not SaveAnswers(TempAnswers) then
    begin
      Abort;
    end;
    AnswersFile := TempAnswers;
  end;

  if not RunServer('setup --answers "' + AnswersFile + '"', 'Set up the app') then
  begin
    RemoveInstallLinks;
    DeleteFile(AnswersFile);
    Abort;
  end;
  DeleteFile(AnswersFile);

  if not ReadSettingsValues then
  begin
    ShowError('The setup settings could not be read.');
    RemoveInstallLinks;
    Abort;
  end;
  SetAddresses;

  if not InstallAndStartService then
  begin
    if ServiceExists then
    begin
      StopService;
      ExecQuiet(ServiceExe, 'uninstall', ResultCode);
    end;
    DeleteFile(ServiceXml);
    RemoveInstallLinks;
    Abort;
  end;

  if NetworkEnabled then
  begin
    if not AddFirewallRule then
    begin
      StopService;
      ExecQuiet(ServiceExe, 'uninstall', ResultCode);
      DeleteFile(ServiceXml);
      RemoveInstallLinks;
      Abort;
    end;
  end;

  if not WaitForReady(SettingsPort, ReadyWaitSeconds) then
  begin
    ShowError('The app did not start.');
    StopService;
    ExecQuiet(ServiceExe, 'uninstall', ResultCode);
    DeleteFile(ServiceXml);
    if NetworkEnabled then
      RemoveFirewallRule;
    RemoveInstallLinks;
    Abort;
  end;
end;

procedure DoUpdate;
begin
  if not SettingsReadOK then
  begin
    ShowError('The data settings could not be read.');
    Abort;
  end;
  BackupBeforeUpdate := NewestBackupName;
  if not RunServer('upgrade', 'Update the database') then
  begin
    TellRollbackResult;
    Abort;
  end;
  if not StartServiceAndWait then
  begin
    TellRollbackResult;
    Abort;
  end;
  if DirExists(PreviousProgramDir) then
    DelTree(PreviousProgramDir, True, True, True);
  if DirExists(PreviousPythonDir) then
    DelTree(PreviousPythonDir, True, True, True);
  SetAddresses;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if IsUpdate then
      DoUpdate
    else
      DoFirstInstall;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpFinished then
  begin
    if (LocalUrl <> '') and (RemoteUrl <> '') then
      WizardForm.FinishedLabel.Caption :=
        'Open it on this computer:' + #13#10 + LocalUrl + #13#10#13#10 +
        'Open it on other computers and phones:' + #13#10 + RemoteUrl;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    DataDir := AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}';
    ProgramDir := ExpandConstant('{app}\program');
    PythonDir := ExpandConstant('{app}\python');
    PythonExe := PythonDir + '\python.exe';
    ServiceExe := ExpandConstant('{app}\service\{#ShortName}.exe');
    ServerPy := ProgramDir + '\server.py';

    if ServiceExists then
    begin
      if not StopService then
      begin
        ShowError('The service could not be stopped.');
        Abort;
      end;
      if not ExecChecked(ServiceExe, 'uninstall', '', 'Remove the service') then
        Abort;
    end;
    if not RemoveFirewallRule then
      Abort;

    if FileExists(PythonExe) and FileExists(ServerPy) then
    begin
      if not RunServer('unlink', 'Remove the upload links') then
      begin
        ShowError('The upload links could not be removed.');
        Abort;
      end;
    end;
    if not LinksAreGone then
    begin
      ShowError('The upload links are still there.');
      Abort;
    end;
  end
  else if CurUninstallStep = usPostUninstall then
  begin
    if not UninstallSilent then
      MsgBox('Your data was kept in:' + #13#10 + DataDir, mbInformation, MB_OK);
  end;
end;
