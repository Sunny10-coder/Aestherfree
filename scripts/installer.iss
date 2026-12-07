; Inno Setup script for AETHER.
;
; Build with:
;   iscc.exe /DMyAppVersion=0.1.0 /Odist scripts\installer.iss
; Requires dist\AETHER.exe and dist\aether-cli.exe (produced by scripts\build.ps1).
;
; Behaviour that matters:
;   * installs per user by default ({autopf} resolves to %LOCALAPPDATA%\Programs when
;     not elevated), so no administrator prompt and no UAC in CI;
;   * the Start Menu shortcut and optional desktop shortcut launch AETHER.exe with no
;     arguments, which opens the launcher;
;   * the optional autostart entry passes --startup, so sign-in starts the app in the
;     notification area instead of stealing focus with a panel;
;   * uninstall stops the running app, runs AETHER.exe --cleanup to restore the desktop
;     work area and disarm the crash watchdog, and removes the autostart value.
;
; Signing is NOT performed here and the wizard never claims the build is signed.

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#define MyAppName "AETHER"
#define MyAppPublisher "AETHER"
#define MyAppExeName "AETHER.exe"
#define MyAppCliName "aether-cli.exe"
; The console tool cannot be aether.exe: Windows file names are case-insensitive, so it
; would be the same file as AETHER.exe.

[Setup]
AppId={{6F1C2F8E-2A63-4C9B-9F0E-5F1B3D2A7C41}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion} (unsigned)
AppPublisher={#MyAppPublisher}
VersionInfoVersion={#MyAppVersion}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
UninstallDisplayName={#MyAppName} {#MyAppVersion}
UninstallDisplayIcon={app}\{#MyAppExeName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputBaseFilename=AETHER-Setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
DisableDirPage=no
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
; Let the uninstaller replace a running binary, then restart nothing.
CloseApplications=yes
RestartApplications=no
AllowNoIcons=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked
Name: "autostart"; Description: "Start AETHER in the notification area when I sign in"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\{#MyAppCliName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\UNSIGNED.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\SHA256SUMS"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
; Shortcuts pass no arguments: launching AETHER shows the launcher panel.
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; \
    Comment: "AETHER desktop shell"
Name: "{group}\AETHER diagnostics"; Filename: "{app}\docs\TEST_RESULTS.md"; \
    Comment: "What this build verifies and what it does not"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; \
    Tasks: desktopicon

[Registry]
; Sign-in start uses --startup so the app lives in the tray instead of opening a panel.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; \
    ValueName: "AETHER"; ValueData: """{app}\{#MyAppExeName}"" --startup"; \
    Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Open AETHER now"; \
    Flags: postinstall nowait skipifsilent

[UninstallRun]
; Restore the desktop work area and disarm the crash watchdog before files go away.
Filename: "{app}\{#MyAppExeName}"; Parameters: "--cleanup"; Flags: runhidden; \
    RunOnceId: "AetherCleanup"

[UninstallDelete]
; Remove only the files this installer owns; never delete the whole directory, which
; may contain user data or files from other installers.
Type: files; Name: "{app}\{#MyAppExeName}"
Type: files; Name: "{app}\{#MyAppCliName}"
Type: files; Name: "{app}\README.md"
Type: files; Name: "{app}\UNSIGNED.txt"
Type: files; Name: "{app}\SHA256SUMS"
Type: filesandordirs; Name: "{app}\docs"
Type: dirifempty; Name: "{app}"
