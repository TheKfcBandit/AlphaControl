; Inno Setup script for AlphaControl.
;
; The installer does very little on purpose: it copies the same two
; executables that are in the portable zip, adds a Start menu entry and an
; uninstaller, and leaves a marker file so the app knows it is installed.
; It installs for the current user without asking for administrator rights
; unless the user chooses "all users".
;
; Built by .github/workflows/build.yml:
;   ISCC /DAppVersion=0.2.0 /DArch=x64 /DSourceDir=..\portable installer\AlphaControl.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef SourceDir
  #define SourceDir "..\target\release"
#endif
#ifndef OutputName
  #define OutputName "AlphaControl-" + AppVersion + "-windows-" + Arch + "-setup"
#endif

[Setup]
; Never change the AppId: it is how an update finds the existing install.
AppId={{8F6C1E0B-5B0E-4E57-9C55-6A7D0B4D5A11}
AppName=AlphaControl
AppVersion={#AppVersion}
AppVerName=AlphaControl {#AppVersion}
AppPublisher=AlphaControl
AppPublisherURL=https://github.com/TheKfcBandit/AlphaControl
AppSupportURL=https://github.com/TheKfcBandit/AlphaControl/issues
DefaultDirName={autopf}\AlphaControl
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir=output
OutputBaseFilename={#OutputName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\crates\app\assets\icon.ico
UninstallDisplayIcon={app}\AlphaControl.exe
UninstallDisplayName=AlphaControl
; The built-in updater starts the installer and quits; if the app is still
; closing, close it rather than fail on a file in use.
CloseApplications=force
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\AlphaControl.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\alphactl.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "AlphaControl.installed"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\AlphaControl"; Filename: "{app}\AlphaControl.exe"
Name: "{autodesktop}\AlphaControl"; Filename: "{app}\AlphaControl.exe"; Tasks: desktopicon

[Run]
; After a normal install: the usual "Launch AlphaControl" checkbox.
Filename: "{app}\AlphaControl.exe"; Description: "{cm:LaunchProgram,AlphaControl}"; Flags: nowait postinstall skipifsilent
; After an update started by the app itself (/SILENT /RELAUNCH=1): start it again.
Filename: "{app}\AlphaControl.exe"; Flags: nowait; Check: ShouldRelaunch

[UninstallDelete]
; Left behind by the app when it could not write beside itself.
Type: files; Name: "{app}\AlphaControl.json"

[Code]
function ShouldRelaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

// The settings file is the only thing the app writes outside its folder.
// Ask before removing it, and keep it on a silent uninstall.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  SettingsDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    SettingsDir := ExpandConstant('{userappdata}\AlphaControl');
    if DirExists(SettingsDir) and not UninstallSilent then
    begin
      if MsgBox('Also remove your AlphaControl settings and presets?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(SettingsDir, True, True, True);
    end;
  end;
end;
