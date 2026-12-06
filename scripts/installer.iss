; Inno Setup script for AETHER.
; Build with: iscc.exe /DMyAppVersion=0.1.0 scripts\installer.iss
; Requires dist\AETHER.exe (produced by scripts\release.ps1).

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#define MyAppName "AETHER"
#define MyAppPublisher "AETHER"
#define MyAppExeName "AETHER.exe"

[Setup]
AppId={{6F1C2F8E-2A63-4C9B-9F0E-5F1B3D2A7C41}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputBaseFilename=AETHER-Setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
; Unsigned build: do not claim a signature anywhere in the wizard.
DisableDirPage=no
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Start AETHER when I sign in"; GroupDescription: "Startup:"; Flags: unchecked
Name: "replace_taskbar"; Description: "Use the AETHER dock as an AppBar (reversible)"; GroupDescription: "Desktop:"; Flags: unchecked

[Files]
Source: "..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\UNSIGNED.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; \
    ValueName: "AETHER"; ValueData: """{app}\{#MyAppExeName}"""; Flags: uninsdeletevalue; \
    Tasks: autostart

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "doctor"; Description: "Run the environment check"; \
    Flags: postinstall shellexec nowait skipifsilent

[UninstallRun]
; The watchdog restores the desktop work area on next start if the shell was killed,
; so uninstalling never leaves a reserved strip of screen behind.
Filename: "{app}\{#MyAppExeName}"; Parameters: "doctor"; Flags: runhidden; RunOnceId: "AetherDoctor"
