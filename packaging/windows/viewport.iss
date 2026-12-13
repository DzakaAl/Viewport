; Builds viewport-<version>-windows-x64-setup.exe from an extracted release folder.
; usage: iscc /DAppVersion=0.1.0 /DSource=<release-folder> /DOutput=<output-dir> viewport.iss
[Setup]
; Never change AppId: it is how a new version finds and replaces the old one.
AppId={{7C0B5C0E-6A0B-4B39-9E0B-5D1C2F6E8A41}
AppName=Viewport
AppVersion={#AppVersion}
AppVerName=Viewport {#AppVersion}
AppPublisher=DzakaAl
AppPublisherURL=https://github.com/DzakaAl/Viewport
; Installs for the current user, so no administrator prompt.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Viewport
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\app\assets\icons\viewport.ico
UninstallDisplayIcon={app}\viewport.exe
UninstallDisplayName=Viewport
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
OutputDir={#Output}
OutputBaseFilename=viewport-{#AppVersion}-windows-x64-setup

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Viewport"; Filename: "{app}\viewport.exe"
Name: "{autodesktop}\Viewport"; Filename: "{app}\viewport.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\viewport.exe"; Description: "{cm:LaunchProgram,Viewport}"; Flags: nowait postinstall skipifsilent
