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
  ; Par défaut, la copie de yt-dlp déjà installée par YTD sur ce PC (tenue à jour par le logiciel lui-même).
  #define YtDlp AddBackslash(GetEnv("LOCALAPPDATA")) + "YTD\outils\yt-dlp.exe"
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
; YTD tourne peut-être : l'installeur le signale (verrou tenu par le logiciel) et demande de le fermer ; les relais
; lancés par Brave sont arrêtés juste avant la copie (PrepareToInstall).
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
; Les notifications Windows sont remplacées par les toasts de YTD (banc du 28/12) : l'identité déclarée avant est effacée.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\YTD.YouTubeDownloader"; ValueType: none; Flags: deletekey dontcreatekey
; Démarrage avec Windows : écrit par le logiciel selon son réglage (activé par défaut) ; l'installeur ne fait que le
; retirer à la désinstallation (une mise à jour ne le réactive jamais si David l'a coupé).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "YouTube Downloader"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\ytd.exe"; Description: "Ouvrir YouTube Downloader"; Flags: nowait postinstall

[UninstallDelete]
Type: files; Name: "{app}\{#Hote}.json"
; Les copies d'essai des cookies du compte de secours partent toujours, quelle que soit la réponse plus bas.
Type: filesandordirs; Name: "{localappdata}\YTD\cookies-essai"

[Code]
{ Le manifeste du relais : seule l'extension YTD (identifiant fixé par sa clé publique) peut le lancer. }
procedure EcrireManifeste();
var
  Chemin: String;
  Lignes: TArrayOfString;
begin
  Chemin := ExpandConstant('{app}\ytd.exe');
  StringChangeEx(Chemin, '\', '\\', True);
  SetArrayLength(Lignes, 7);
  Lignes[0] := '{';
  Lignes[1] := '  "name": "{#Hote}",';
  Lignes[2] := '  "description": "YouTube Downloader : relais de l''extension",';
  Lignes[3] := '  "path": "' + Chemin + '",';
  Lignes[4] := '  "type": "stdio",';
  Lignes[5] := '  "allowed_origins": ["chrome-extension://{#IdExtension}/"]';
  Lignes[6] := '}';
  { UTF-8 sans marque : Brave lit de l'UTF-8 (un nom de profil accentué doit passer). }
  SaveStringsToUTF8FileWithoutBOM(ExpandConstant('{app}\{#Hote}.json'), Lignes, False);
end;

{ Les relais lancés par Brave tiennent ytd.exe : ils sont arrêtés avant la copie (Brave les relance seul). }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM ytd.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    EcrireManifeste();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
begin
  { Comme à l'installation : les relais tenus par Brave arrêtés avant l'effacement, sinon ytd.exe resterait. }
  if CurUninstallStep = usUninstall then
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM ytd.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  if CurUninstallStep = usPostUninstall then
    if SuppressibleMsgBox('Effacer aussi la mémoire de YouTube Downloader (liste des projets et des vidéos) et le compte de secours connecté ?' + #13#10 +
              'Les vidéos rangées dans vos dossiers ne sont jamais touchées.' + #13#10 +
              'Non : tout est gardé pour une prochaine installation.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{localappdata}\YTD'), True, True, True);
end;
