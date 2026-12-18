[Setup]
AppId=com.webprofusion.agentusage
AppName=Agent Usage
AppVersion={#Version}
VersionInfoVersion={#Version}.0
AppPublisher=Webprofusion
AppPublisherURL=https://github.com/webprofusion/agent-usage
AppUpdatesURL=https://github.com/webprofusion/agent-usage/releases
DefaultDirName={localappdata}\Programs\Agent Usage
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
WizardStyle=modern
SetupIconFile={#AppIcon}
UninstallDisplayIcon={app}\agent-usage.exe
OutputBaseFilename=Agent-Usage-{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "autostart"; Description: "Start Agent Usage in the tray when I sign in"; Flags: unchecked

[Files]
Source: "{#AppBinary}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Agent Usage"; Filename: "{app}\agent-usage.exe"
Name: "{userdesktop}\Agent Usage"; Filename: "{app}\agent-usage.exe"; Tasks: desktopicon
Name: "{userstartup}\Agent Usage"; Filename: "{app}\agent-usage.exe"; Parameters: "--tray"; Tasks: autostart

[Run]
Filename: "{app}\agent-usage.exe"; Description: "Launch Agent Usage"; Flags: nowait postinstall skipifsilent
