; Inno Setup script for Time Will Bill on Windows.
; Product details come from product.json through /D defines supplied by build.py.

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
  #define StageDir "..\build\windows\stage"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{7E2C1B6A-4F3D-4B8E-9A21-5C6D8E0F1A33}
AppName={#ProductName}
AppVersion={#Version}
AppVerName={#ProductName} {#Version}
AppPublisher={#Publisher}
DefaultDirName={autopf}\{#ProductName}
DefaultGroupName={#ProductName}
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableWelcomePage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
OutputDir={#OutputDir}
OutputBaseFilename={#ShortName}-{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
SetupLogging=yes
UninstallDisplayName={#ProductName}
AllowNoIcons=yes
ChangesAssociations=no
CloseApplications=yes
RestartApplications=no
UsePreviousAppDir=yes

[Files]
Source: "{#StageDir}\twb.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\twb-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion skipifsourcedoesntexist

[UninstallDelete]
Type: files; Name: "{app}\install.json"
Type: files; Name: "{app}\service.json"
Type: files; Name: "{userprograms}\{#ProductName}.url"
Type: files; Name: "{commonprograms}\{#ProductName}.url"

[Run]
Filename: "{app}\twb.exe"; Parameters: "{code:GetRunParams}"; Description: "Open {#ProductName}"; Flags: nowait postinstall skipifsilent runhidden; Check: IsPersonalInstall
Filename: "{code:GetServiceUrl}"; Description: "Open {#ProductName}"; Flags: shellexec nowait postinstall skipifsilent; Check: IsServiceInstall

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  SettingsKey = 'Software\Time Will Bill';
  ReadyWaitSeconds = 60;

var
  AppDir: String;
  DataDir: String;
  LocalUrl: String;
  RemoteUrl: String;
  ServiceUrl: String;
  ListenAddr: String;
  Port: Integer;
  InstallIsService: Boolean;
  Updating: Boolean;
  BadMode: Boolean;
  InstallFailed: Boolean;
  KeepData: Boolean;
  FailureMessage: String;
  DataParam: String;
  PortParam: String;
  NetworkParam: String;
  AddressPage: TInputOptionWizardPage;

function AddBackslashIfNeeded(const Path: String): String;
begin
  if Path = '' then
    Result := Path
  else if Path[Length(Path)] = '\' then
    Result := Path
  else
    Result := Path + '\';
end;

function TrimDir(const Path: String): String;
begin
  Result := Path;
  while (Length(Result) > 3) and (Result[Length(Result)] = '\') do
    Delete(Result, Length(Result), 1);
end;

function LogPath: String;
begin
  Result := ExpandConstant('{log}');
end;

procedure RecordFailure(const Message: String);
begin
  if FailureMessage = '' then
    FailureMessage := Message;
  Log(Message);
end;

procedure ShowError(const Message: String);
begin
  SuppressibleMsgBox(Message + #13#10 + 'Log: ' + LogPath, mbError, MB_OK, IDOK);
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

function SameDir(const A, B: String): Boolean;
begin
  Result := Lowercase(TrimDir(A)) = Lowercase(TrimDir(B));
end;

function ReadSettingsFrom(Root: Integer): Boolean;
var
  ModeText, DataText, ListenText, PortText, AppText: String;
  StoredPort: Integer;
begin
  Result := False;
  if not RegQueryStringValue(Root, SettingsKey, 'Mode', ModeText) then
    Exit;
  ModeText := Lowercase(ModeText);
  if (ModeText <> 'service') and (ModeText <> 'user') then
    Exit;
  if not RegQueryStringValue(Root, SettingsKey, 'Data', DataText) then
    Exit;
  if DataText = '' then
    Exit;
  if RegQueryStringValue(Root, SettingsKey, 'AppDir', AppText) then
    if (AppText <> '') and (not SameDir(AppText, AppDir)) then
      Exit;
  InstallIsService := (ModeText = 'service');
  DataDir := TrimDir(DataText);
  if RegQueryStringValue(Root, SettingsKey, 'Listen', ListenText) then
    if ListenText <> '' then
      ListenAddr := ListenText;
  if RegQueryStringValue(Root, SettingsKey, 'Port', PortText) then
  begin
    StoredPort := StrToIntDef(PortText, Port);
    if (StoredPort >= 1) and (StoredPort <= 65535) then
      Port := StoredPort;
  end;
  Result := True;
end;

function ReadInstallInfo: Boolean;
begin
  Result := False;
  if ReadSettingsFrom(HKLM) then
  begin
    Result := True;
    Exit;
  end;
  if ReadSettingsFrom(HKCU) then
  begin
    Result := True;
    Exit;
  end;
end;

procedure DeleteSettings(Root: Integer);
begin
  RegDeleteValue(Root, SettingsKey, 'Mode');
  RegDeleteValue(Root, SettingsKey, 'Data');
  RegDeleteValue(Root, SettingsKey, 'Port');
  RegDeleteValue(Root, SettingsKey, 'Listen');
  RegDeleteValue(Root, SettingsKey, 'Version');
  RegDeleteValue(Root, SettingsKey, 'AppDir');
  RegDeleteKeyIfEmpty(Root, SettingsKey);
end;

function WriteInstallInfo: Boolean;
var
  Lines: TArrayOfString;
  ModeText: String;
  Root: Integer;
begin
  if InstallIsService then
  begin
    ModeText := 'service';
    Root := HKLM;
  end
  else
  begin
    ModeText := 'user';
    Root := HKCU;
  end;
  Result :=
    RegWriteStringValue(Root, SettingsKey, 'Mode', ModeText) and
    RegWriteStringValue(Root, SettingsKey, 'Data', DataDir) and
    RegWriteStringValue(Root, SettingsKey, 'Port', IntToStr(Port)) and
    RegWriteStringValue(Root, SettingsKey, 'Listen', ListenAddr) and
    RegWriteStringValue(Root, SettingsKey, 'Version', '{#Version}') and
    RegWriteStringValue(Root, SettingsKey, 'AppDir', AppDir);
  if not Result then
    RecordFailure('Could not write the settings.');
  SetArrayLength(Lines, 7);
  Lines[0] := '{';
  Lines[1] := '  "mode": "' + ModeText + '",';
  Lines[2] := '  "data": "' + JsonEscape(DataDir) + '",';
  Lines[3] := '  "port": ' + IntToStr(Port) + ',';
  Lines[4] := '  "listen": "' + JsonEscape(ListenAddr) + '",';
  Lines[5] := '  "version": "{#Version}"';
  Lines[6] := '}';
  if not SaveStringsToUTF8FileWithoutBOM(AppDir + 'install.json', Lines, False) then
  begin
    RecordFailure('Could not write install.json.');
    Result := False;
  end;
end;

function WriteServiceJson: Boolean;
var
  Lines: TArrayOfString;
begin
  SetArrayLength(Lines, 6);
  Lines[0] := '{';
  Lines[1] := '  "twb": "' + JsonEscape(AppDir + 'twb.exe') + '",';
  Lines[2] := '  "data": "' + JsonEscape(DataDir) + '",';
  Lines[3] := '  "port": ' + IntToStr(Port) + ',';
  Lines[4] := '  "listen": "' + JsonEscape(ListenAddr) + '"';
  Lines[5] := '}';
  Result := SaveStringsToUTF8FileWithoutBOM(AppDir + 'service.json', Lines, False);
  if not Result then
    RecordFailure('Could not write service.json.');
end;

procedure UpdateUrls;
var
  Name: String;
begin
  LocalUrl := 'http://localhost:' + IntToStr(Port);
  Name := Trim(GetEnv('COMPUTERNAME'));
  if Name = '' then
    Name := 'localhost';
  RemoteUrl := 'http://' + Name + ':' + IntToStr(Port);
end;

function ProgramsDir: String;
begin
  if InstallIsService then
    Result := ExpandConstant('{commonprograms}')
  else
    Result := ExpandConstant('{userprograms}');
end;

procedure MakeShortcut;
var
  Lines: TArrayOfString;
  Path: String;
begin
  Path := ProgramsDir + '\{#ProductName}.url';
  SetArrayLength(Lines, 3);
  Lines[0] := '[InternetShortcut]';
  Lines[1] := 'URL=' + LocalUrl + '/';
  Lines[2] := '';
  if not SaveStringsToUTF8FileWithoutBOM(Path, Lines, False) then
    Log('Could not write the Start menu link: ' + Path);
end;

procedure DeleteShortcuts;
var
  Path: String;
begin
  Path := ExpandConstant('{userprograms}') + '\{#ProductName}.url';
  if FileExists(Path) then
    DeleteFile(Path);
  Path := ExpandConstant('{commonprograms}') + '\{#ProductName}.url';
  if FileExists(Path) then
    DeleteFile(Path);
end;

procedure WriteRunEntry;
var
  Value: String;
begin
  Value := '"' + AppDir + 'twb.exe" --data "' + DataDir + '" --port ' + IntToStr(Port) +
    ' --listen 127.0.0.1 --no-browser';
  if not RegWriteStringValue(HKCU, RunKey, '{#ProductName}', Value) then
    RecordFailure('Could not set the start with Windows entry.');
end;

procedure DeleteRunEntry;
begin
  RegDeleteValue(HKCU, RunKey, '{#ProductName}');
end;

function ServiceExists: Boolean;
var
  ResultCode: Integer;
begin
  Result := ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'query "{#ShortName}"', ResultCode) and
            (ResultCode = 0);
end;

function ServiceIsStopped: Boolean;
var
  Params: String;
  ResultCode: Integer;
begin
  Params := '/NoProfile /NonInteractive /Command "if ((Get-Service -Name ''{#ShortName}'' -ErrorAction SilentlyContinue).Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) { exit 0 } elseif (-not (Get-Service -Name ''{#ShortName}'' -ErrorAction SilentlyContinue)) { exit 0 } else { exit 1 }"';
  Result := ExecQuiet(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ResultCode) and
            (ResultCode = 0);
end;

function StopService: Boolean;
var
  ResultCode, I: Integer;
begin
  Result := True;
  if not ServiceExists then
    Exit;
  ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'stop "{#ShortName}"', ResultCode);
  for I := 1 to 30 do
  begin
    if ServiceIsStopped then
      Exit;
    if I < 30 then
      Sleep(1000);
  end;
  RecordFailure('The service could not be stopped.');
  Result := False;
end;

function RemoveService: Boolean;
var
  ResultCode, I: Integer;
begin
  Result := True;
  if not ServiceExists then
    Exit;
  ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'delete "{#ShortName}"', ResultCode);
  for I := 1 to 15 do
  begin
    if not ServiceExists then
      Exit;
    Sleep(1000);
  end;
  RecordFailure('The service could not be removed.');
  Result := False;
end;

function EnsureService: Boolean;
var
  Params: String;
  ResultCode: Integer;
begin
  Result := False;
  if ServiceExists then
  begin
    Result := True;
    Exit;
  end;
  Params := 'create "{#ShortName}" binPath= "\"' + AppDir + 'twb-service.exe\"" start= auto DisplayName= "{#ProductName}" obj= "NT AUTHORITY\LocalService"';
  if not ExecChecked(ExpandConstant('{sys}\sc.exe'), Params, '', 'Create the service') then
  begin
    Result := False;
    Exit;
  end;
  if (not ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'description "{#ShortName}" "{#ProductName} time tracking and billing"', ResultCode)) or (ResultCode <> 0) then
    Log('The service description was not set.');
  if (not ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'failure "{#ShortName}" reset= 86400 actions= restart/10000/restart/30000/restart/60000', ResultCode)) or (ResultCode <> 0) then
    Log('The service restart rule was not set.');
  if (not ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'failureflag "{#ShortName}" 1', ResultCode)) or (ResultCode <> 0) then
    Log('The service restart flag was not set.');
  Result := True;
end;

function WaitForHealth(TimeoutSeconds: Integer): Boolean;
var
  I, ResultCode: Integer;
  Params: String;
begin
  Params := '-f -s -o NUL --max-time 3 "http://127.0.0.1:' + IntToStr(Port) + '/api/v1/health"';
  for I := 1 to TimeoutSeconds do
  begin
    if ExecQuiet(ExpandConstant('{sys}\curl.exe'), Params, ResultCode) and (ResultCode = 0) then
    begin
      Result := True;
      Exit;
    end;
    if I < TimeoutSeconds then
      Sleep(1000);
  end;
  Result := False;
end;

function StartServiceAndWait: Boolean;
var
  ResultCode: Integer;
begin
  if not ServiceExists then
  begin
    RecordFailure('The service is missing.');
    Result := False;
    Exit;
  end;
  ExecQuiet(ExpandConstant('{sys}\sc.exe'), 'start "{#ShortName}"', ResultCode);
  if not WaitForHealth(ReadyWaitSeconds) then
  begin
    RecordFailure('The app did not start.');
    Result := False;
    Exit;
  end;
  Result := True;
end;

function ReadSetupLink: String;
var
  TempFile, Params: String;
  ResultCode: Integer;
  Lines: TArrayOfString;
begin
  Result := '';
  TempFile := ExpandConstant('{tmp}\twb-setup-link.txt');
  DeleteFile(TempFile);
  Params := '/C ""' + AppDir + 'twb.exe" setup-link --data "' + DataDir + '" > "' + TempFile + '""';
  if Exec(ExpandConstant('{sys}\cmd.exe'), Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0) then
  begin
    if LoadStringsFromFile(TempFile, Lines) and (GetArrayLength(Lines) > 0) then
      Result := Trim(Lines[0]);
  end;
  DeleteFile(TempFile);
end;

function FirewallRuleExists: Boolean;
var
  Params: String;
  ResultCode: Integer;
begin
  Params := '/NoProfile /NonInteractive /Command "if (Get-NetFirewallRule -DisplayName ''{#ProductName}'' -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }"';
  Result := ExecQuiet(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ResultCode) and
            (ResultCode = 0);
end;

function RemoveFirewallRule: Boolean;
var
  ResultCode: Integer;
begin
  Result := True;
  if not FirewallRuleExists then
    Exit;
  if (not ExecQuiet(ExpandConstant('{sys}\netsh.exe'),
      'advfirewall firewall delete rule name="{#ProductName}"', ResultCode)) or (ResultCode <> 0) then
  begin
    RecordFailure('The firewall rule could not be removed.');
    Result := False;
  end;
end;

function AddFirewallRule: Boolean;
var
  Params: String;
begin
  Params := 'advfirewall firewall add rule name="{#ProductName}" dir=in action=allow ' +
    'protocol=TCP localport=' + IntToStr(Port) + ' remoteip=LocalSubnet';
  Result := ExecChecked(ExpandConstant('{sys}\netsh.exe'), Params, '', 'Add the firewall rule');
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

procedure CleanupFailedNew;
begin
  if InstallIsService then
  begin
    if ServiceExists then
    begin
      StopService;
      RemoveService;
    end;
    RemoveFirewallRule;
  end
  else
    DeleteRunEntry;
  DeleteShortcuts;
end;

function InitializeSetup: Boolean;
begin
  Result := True;
  DataParam := Trim(ExpandConstant('{param:DATA|}'));
  PortParam := Trim(ExpandConstant('{param:PORT|}'));
  NetworkParam := Lowercase(Trim(ExpandConstant('{param:NETWORK|}')));
  InstallFailed := False;
  FailureMessage := '';
  KeepData := False;
  Updating := False;
  BadMode := False;
  ListenAddr := '127.0.0.1';
  ServiceUrl := '';
  Port := {#DefaultPort};
end;

procedure InitializeWizard;
var
  ParsedPort: Integer;
begin
  AppDir := AddBackslashIfNeeded(WizardDirValue);
  if PortParam <> '' then
  begin
    ParsedPort := StrToIntDef(PortParam, 0);
    if (ParsedPort >= 1) and (ParsedPort <= 65535) then
      Port := ParsedPort;
  end;

  if IsAdminInstallMode then
    DataDir := AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}'
  else
    DataDir := AddBackslashIfNeeded(ExpandConstant('{localappdata}')) + '{#ProductName}\data';
  if DataParam <> '' then
    DataDir := DataParam;
  DataDir := TrimDir(DataDir);

  if ReadInstallInfo then
    Updating := True
  else if FileExists(AppDir + 'install.json') then
    Updating := True;

  if not Updating then
    InstallIsService := IsAdminInstallMode;

  if Updating and InstallIsService and (not IsAdminInstallMode) then
    BadMode := True;

  if (not Updating) and InstallIsService then
  begin
    AddressPage := CreateInputOptionPage(wpWelcome, 'Who can use it?', 'Who can use it?',
      'The office network link is not encrypted. Use it only on a network you trust.', True, False);
    AddressPage.Add('Only this computer');
    AddressPage.Add('Everyone on our office network (adds a firewall rule)');
    AddressPage.SelectedValueIndex := 0;
    if (NetworkParam = '1') or (NetworkParam = 'true') or (NetworkParam = 'yes') then
      AddressPage.SelectedValueIndex := 1;
  end;

  UpdateUrls;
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

function StopPersonalApp: Boolean;
var
  Params: String;
  ResultCode: Integer;
begin
  Result := True;
  Params := '-NoProfile -NonInteractive -Command "$p=' + PowerShellQuote(AppDir + 'twb.exe') +
    '; Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath -ieq $p) } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"';
  if (not ExecQuiet(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ResultCode)) or (ResultCode <> 0) then
  begin
    RecordFailure('The running app could not be stopped.');
    Result := False;
    Exit;
  end;
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  NeedsRestart := False;
  if BadMode then
  begin
    Result := 'This version is installed for all users. Run setup as administrator to update it.';
    Exit;
  end;
  if Updating then
  begin
    if InstallIsService then
    begin
      if not StopService then
      begin
        Result := 'The service could not be stopped. Log: ' + LogPath;
        Exit;
      end;
    end
    else if not StopPersonalApp then
    begin
      Result := 'The running app could not be stopped. Log: ' + LogPath;
      Exit;
    end;
  end
  else if InstallIsService then
  begin
    if not LockDataFolder then
    begin
      RecordFailure('The data folder could not be secured.');
      Result := 'The data folder could not be secured. Log: ' + LogPath;
      Exit;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  OK: Boolean;
begin
  if CurStep <> ssPostInstall then
    Exit;

  if not Updating then
  begin
    if InstallIsService and Assigned(AddressPage) and (AddressPage.SelectedValueIndex = 1) then
      ListenAddr := '0.0.0.0'
    else
      ListenAddr := '127.0.0.1';
  end;
  UpdateUrls;
  OK := True;

  if InstallIsService then
  begin
    if not WriteInstallInfo then
      OK := False;
    if OK and (not WriteServiceJson) then
      OK := False;
    if OK and (not RemoveFirewallRule) then
      OK := False;
    if OK and (ListenAddr = '0.0.0.0') and (not AddFirewallRule) then
      OK := False;
    if OK and (not EnsureService) then
      OK := False;
    if OK and (not StartServiceAndWait) then
      OK := False;
    if OK then
    begin
      ServiceUrl := ReadSetupLink;
      if ServiceUrl = '' then
        ServiceUrl := LocalUrl + '/';
    end;
  end
  else
  begin
    ForceDirectories(DataDir);
    if not WriteInstallInfo then
      OK := False;
    if OK then
      WriteRunEntry;
  end;

  if not OK then
  begin
    InstallFailed := True;
    if FailureMessage = '' then
      FailureMessage := 'Setup could not start the app.';
    if not Updating then
      CleanupFailedNew;
  end
  else
    MakeShortcut;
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
        'Log: ' + LogPath;
      SuppressibleMsgBox(
        'Setup did not finish.' + #13#10 + FailureMessage + #13#10 + 'Log: ' + LogPath,
        mbError, MB_OK, IDOK);
    end
    else if LocalUrl <> '' then
    begin
      WizardForm.FinishedLabel.Caption :=
        'Open it on this computer:' + #13#10 + LocalUrl;
      if InstallIsService and (Pos('/setup#code=', ServiceUrl) > 0) then
        WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 +
          'First setup link:' + #13#10 + ServiceUrl;
      if InstallIsService and (ListenAddr = '0.0.0.0') then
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
  if InstallFailed and (not Updating) then
    CleanupFailedNew;
end;

function IsPersonalInstall: Boolean;
begin
  Result := not InstallIsService;
end;

function IsServiceInstall: Boolean;
begin
  Result := InstallIsService;
end;

function GetRunParams(Param: String): String;
begin
  Result := '--data "' + DataDir + '" --port ' + IntToStr(Port) + ' --listen 127.0.0.1';
end;

function GetLocalUrl(Param: String): String;
begin
  Result := LocalUrl;
end;

function GetServiceUrl(Param: String): String;
begin
  if ServiceUrl <> '' then
    Result := ServiceUrl
  else
    Result := LocalUrl + '/';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    AppDir := AddBackslashIfNeeded(ExpandConstant('{app}'));
    InstallIsService := False;
    DataDir := AddBackslashIfNeeded(ExpandConstant('{localappdata}')) + '{#ProductName}\data';
    if not ReadSettingsFrom(HKLM) then
    begin
      if not ReadSettingsFrom(HKCU) then
      begin
        if DirExists(AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}') and
           (not DirExists(AddBackslashIfNeeded(ExpandConstant('{localappdata}')) + '{#ProductName}\data')) then
        begin
          InstallIsService := True;
          DataDir := AddBackslashIfNeeded(ExpandConstant('{commonappdata}')) + '{#ProductName}';
        end;
      end;
    end;
    DataDir := TrimDir(DataDir);
    KeepData := True;

    if InstallIsService then
    begin
      if not RemoveFirewallRule then
      begin
        ShowError('The firewall rule could not be removed.');
        Abort;
      end;
      if ServiceExists then
      begin
        if not StopService then
        begin
          ShowError('The service could not be stopped.');
          Abort;
        end;
        if not RemoveService then
        begin
          ShowError('The service could not be removed.');
          Abort;
        end;
      end;
    end
    else
      DeleteRunEntry;

    DeleteShortcuts;
    if InstallIsService then
      DeleteSettings(HKLM)
    else
      DeleteSettings(HKCU);

    if DirExists(DataDir) then
    begin
      if SuppressibleMsgBox(
        'Your data is in:' + #13#10 + DataDir + #13#10#13#10 +
        'Remove the data too? Choose No to keep it for later.',
        mbConfirmation, MB_YESNO, IDNO) = IDYES then
      begin
        if DelTree(DataDir, True, True, True) then
          KeepData := False
        else
        begin
          ShowError('The data could not be removed. It was kept in:' + #13#10 + DataDir);
          KeepData := True;
        end;
      end;
    end;
  end
  else if CurUninstallStep = usPostUninstall then
  begin
    if KeepData and DirExists(DataDir) then
      SuppressibleMsgBox('Your data was kept in:' + #13#10 + DataDir, mbInformation, MB_OK, IDOK);
  end;
end;
