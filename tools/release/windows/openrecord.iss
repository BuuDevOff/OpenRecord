; Open Record Windows installer (Inno Setup 6), built by
; .github/workflows/release.yml (ADR-0035):
;
;   iscc /DAppVersion=0.1.0 /DAppNumericVersion=0.1.0 /DStageDir=<staged files>
;        /DOutputDir=<folder> /DOutputBaseFilename=OpenRecord-0.1.0-windows-x64-setup
;        tools\release\windows\openrecord.iss
;
; It installs for the current user by default, without administrator rights,
; in %LOCALAPPDATA%\Programs\Open Record, or for all users when chosen in
; the first dialog. It adds a Start menu shortcut (and a desktop one if
; ticked) and an uninstaller. It ships the virtual camera component next to
; openrecord.exe but does not register it: Open Record installs it from
; there when the user first turns the camera on (ADR-0033).
; Open Record starts it with /SILENT /SUPPRESSMSGBOXES /NORESTART
; /RELAUNCH=1 to install an update (crates/updates, ADR-0036).

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
; Windows wants a version of numbers only: 1.2.3 of 1.2.3-rc.1.
#ifndef AppNumericVersion
  #define AppNumericVersion AppVersion
#endif
; The folder with openrecord.exe and the documents (tools/release/stage.sh).
#ifndef StageDir
  #error Pass /DStageDir=<folder with openrecord.exe>
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "OpenRecord-" + AppVersion + "-windows-x64-setup"
#endif

#define AppName "Open Record"
#define AppPublisher "BuuDevOff"
#define AppURL "https://github.com/BuuDevOff/OpenRecord"
#define AppExe "openrecord.exe"

[Setup]
; Never change the AppId: Windows recognises installs and upgrades of
; Open Record by it.
AppId={{76FCCBDD-5E3B-4559-A0E8-1D5934B2F15A}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
AppCopyright=Copyright (c) 2026 {#AppPublisher}
VersionInfoVersion={#AppNumericVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} installer
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#StageDir}\LICENSE
SetupIconFile=..\..\..\apps\desktop\assets\openrecord.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
; An update closes a running Open Record before it replaces the program.
CloseApplications=yes
RestartApplications=no
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ShowLanguageDialog=auto
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
; The app user model id of the running program (APP_USER_MODEL_ID in
; crates/platform/src/toast.rs): Windows shows its notifications and groups
; its windows with these shortcuts by it. Never change it (ADR-0247).
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "BuuDevOff.OpenRecord"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "BuuDevOff.OpenRecord"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; An update started from Open Record passes /RELAUNCH=1 (ADR-0036): the
; installer then opens it again once installed, also when silent, as the
; user who started the installer. Not a postinstall entry, so it never
; shows a checkbox.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: RelaunchRequested

[Code]
function RelaunchRequested: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
