; L'installeur de YouTube Downloader (YTD) pour Windows (Inno Setup 6), sur le modèle de Kéo. Installation pour
; l'utilisateur seul, sans droits d'administrateur, dans %LOCALAPPDATA%\Programs\YTD ; raccourci dans le menu Démarrer ;
; démarrage avec Windows (icône seulement) ; YTD s'ouvre à la fin.
; Compiler : "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" ytd\installeur\ytd.iss  (après cargo build --release -p ytd)
;
; Ce que l'installeur déclare, pour l'utilisateur courant seulement (HKCU), et retire à la désinstallation :
;  - le relais native messaging « com.ytd.youtube_downloader » sous la clé de CHROME (Brave lit celle-là, essai L0-①) ;
;  - l'identité des notifications « YTD.YouTubeDownloader » ;
;  - le lancement avec Windows (« --demarrage » : icône près de l'horloge, pas de fenêtre).

#define Version "0.1.0"
#define Hote "com.ytd.youtube_downloader"
#define IdExtension "padgpenildahhcohgoicobmgcmgniocp"
; yt-dlp n'est pas dans le dépôt : on prend celui de la machine qui compile (il se met à jour tout seul chaque jour).
#ifndef YtDlp
  #define YtDlp "..\..\backend\yt-dlp.exe"
#endif

[Setup]
AppId={{9C41D7E2-5B3A-4F68-8E21-7A0D4C9B1E57}
AppName=YouTube Downloader
AppVersion={#Version}
AppPublisher=David
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\YTD
DefaultGroupName=YouTube Downloader
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
OutputDir=..\target\installeur
OutputBaseFilename=YTD-installation-{#Version}
SetupIconFile=..\app\ressources\ytd.ico
UninstallDisplayIcon={app}\ytd.exe
UninstallDisplayName=YouTube Downloader
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; YTD tourne peut-être : il est fermé avant d'être remplacé ou désinstallé (verrou tenu par le logiciel).
AppMutex=Local\YTD-ouvert
CloseApplications=force
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Files]
Source: "..\target\release\ytd.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\app\ressources\ytd.ico"; DestDir: "{app}"; Flags: ignoreversion
; Jamais par-dessus une version déjà mise à jour par YTD.
Source: "{#YtDlp}"; DestDir: "{localappdata}\YTD\outils"; DestName: "yt-dlp.exe"; Flags: onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{userprograms}\YouTube Downloader"; Filename: "{app}\ytd.exe"; IconFilename: "{app}\ytd.ico"

[Registry]
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\{#Hote}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#Hote}.json"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\YTD.YouTubeDownloader"; ValueType: string; ValueName: "DisplayName"; ValueData: "YouTube Downloader"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "YouTube Downloader"; ValueData: """{app}\ytd.exe"" --demarrage"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\ytd.exe"; Description: "Ouvrir YouTube Downloader"; Flags: nowait postinstall

[UninstallDelete]
Type: files; Name: "{app}\{#Hote}.json"

[Code]
{ Le manifeste du relais : seule l'extension YTD (identifiant fixé par sa clé publique) peut le lancer. }
procedure EcrireManifeste();
var
  Chemin, Json: String;
begin
  Chemin := ExpandConstant('{app}\ytd.exe');
  StringChangeEx(Chemin, '\', '\\', True);
  Json := '{' + #13#10 +
    '  "name": "{#Hote}",' + #13#10 +
    '  "description": "YouTube Downloader : relais de l''extension",' + #13#10 +
    '  "path": "' + Chemin + '",' + #13#10 +
    '  "type": "stdio",' + #13#10 +
    '  "allowed_origins": ["chrome-extension://{#IdExtension}/"]' + #13#10 +
    '}' + #13#10;
  SaveStringToFile(ExpandConstant('{app}\{#Hote}.json'), Json, False);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    EcrireManifeste();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    if SuppressibleMsgBox('Effacer aussi la mémoire de YouTube Downloader (liste des projets et des vidéos) et le compte de secours connecté ?' + #13#10 +
              'Les vidéos rangées dans vos dossiers ne sont jamais touchées.' + #13#10 +
              'Non : tout est gardé pour une prochaine installation.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{localappdata}\YTD'), True, True, True);
end;
