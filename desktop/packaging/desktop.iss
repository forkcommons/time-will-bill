#ifndef ProductName
  #define ProductName "Time Will Bill Desktop"
#endif
#ifndef Version
  #define Version "0.1.1"
#endif
#ifndef Publisher
  #define Publisher "Fork Commons"
#endif
#ifndef BinaryPath
  #define BinaryPath "..\src-tauri\target\release\twb-desktop.exe"
#endif
#ifndef LicensePath
  #define LicensePath "..\..\LICENSE"
#endif
#ifndef IconPath
  #define IconPath "..\src-tauri\icons\icon.ico"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\packaging\dist"
#endif

[Setup]
AppId={{8F4C7F11-62B2-4F49-A29E-9A563C2B010D}
AppName={#ProductName}
AppVersion={#Version}
AppPublisher={#Publisher}
DefaultDirName={localappdata}\Programs\Time Will Bill Desktop
DefaultGroupName={#ProductName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=TimeWillBill-Desktop-{#Version}-windows-x64-setup
SetupIconFile={#IconPath}
UninstallDisplayIcon={app}\twb-desktop.exe
LicenseFile={#LicensePath}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BinaryPath}"; DestDir: "{app}"; DestName: "twb-desktop.exe"; Flags: ignoreversion
Source: "{#LicensePath}"; DestDir: "{app}"; DestName: "LICENSE"; Flags: ignoreversion

[Icons]
Name: "{group}\{#ProductName}"; Filename: "{app}\twb-desktop.exe"
Name: "{group}\Uninstall {#ProductName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#ProductName}"; Filename: "{app}\twb-desktop.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\twb-desktop.exe"; Description: "Launch {#ProductName}"; Flags: nowait postinstall skipifsilent

[Code]
function InitializeSetup(): Boolean;
var
  Version: String;
begin
  Result := True;
  if (not RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)) and
     (not RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)) then
  begin
    if MsgBox('Microsoft Edge WebView2 Runtime is required to run Time Will Bill Desktop, and it was not detected.' + #13#10#13#10 +
              'Install WebView2 Runtime from https://developer.microsoft.com/microsoft-edge/webview2/ and re-run setup. Continue anyway?',
              mbConfirmation, MB_YESNO) = IDNO then
      Result := False;
  end;
end;
