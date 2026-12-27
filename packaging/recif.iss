; L'installeur de Récif (Inno Setup 6) : Recif-Setup-<version>.exe, pour la personne qui le lance, sans droits
; d'administrateur (R3025). Compilé par scripts\empaqueter.ps1 :
;   ISCC /DVersion=<x.y.z> /DPose=<dossier préparé> /O<sortie> recif.iss
;
; Il ne fait que poser les fichiers où la mise à jour les attend. Récif règle Windows lui-même (`recif.exe --installer` et
; `--desinstaller`, crates/recif-lien/src/installation.rs). Sans lui, la désinstallation rend quand même Windows : la porte,
; puis rendre-windows.ps1, comme scripts\uninstall.ps1.
;
; `/DEssai=<numéro> /DDossierEssai=<dossier>` en fait un installeur d'essai : un autre dossier, une autre ligne dans les
; applications de Windows, et les clés sous HKCU\Software\Recif-Essais\<numéro>. Cela se choisit ici, à la compilation :
; l'installeur publié n'a aucune option pour aller ailleurs.
;
; Fichier en UTF-8 avec BOM : sans lui, le compilateur lit les accents en ANSI.

#ifndef Version
  #error Version manque : compiler par scripts\empaqueter.ps1
#endif

#define Exe "recif.exe"

#ifdef Essai
  #define Identite "Recif-Essai-" + Essai
  #define Nom "Récif (essai " + Essai + ")"
  #define Fichier "Recif-Essai-" + Version
  #define DossierLocal DossierEssai + "\local"
  #define Donnees DossierEssai + "\donnees"
  #define Menu DossierEssai + "\menu"
  #define Demarrage "Software\Recif-Essais\" + Essai
  #define ANous Demarrage
  ; La porte et le secours connaissent ces options ; le vrai recif.exe refuse la sienne, et ne touche donc à rien.
  #define PourRecif " --essai"
  #define PourLaPorte " --essai " + Essai
  #define PourLeSecours " -Essai " + Essai
#else
  #define Identite "{{6F0B7C52-93C4-4E0B-8B7E-2B1C5D9E4A17}"
  #define Nom "Récif"
  #define Fichier "Recif-Setup-" + Version
  #define DossierLocal "{localappdata}"
  #define Donnees "{userappdata}\Recif"
  #define Menu "{userprograms}"
  #define Demarrage "Software\Microsoft\Windows\CurrentVersion"
  #define ANous "Software\Recif"
  #define PourRecif ""
  #define PourLaPorte ""
  #define PourLeSecours ""
#endif

[Setup]
AppId={#Identite}
AppName={#Nom}
AppVersion={#Version}
AppPublisher=KingsRequin
AppPublisherURL=https://github.com/KingsRequin/recif/
AppSupportURL=https://github.com/KingsRequin/recif/issues
AppUpdatesURL=https://github.com/KingsRequin/recif/releases
VersionInfoVersion={#Version}
; Le seul dossier où Récif accepte de régler Windows et de se mettre à jour.
DefaultDirName={#DossierLocal}\Programs\Recif
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename={#Fichier}
Compression=lzma2/max
SolidCompression=yes
SetupIconFile=..\app\recif.ico
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName={#Nom}
WizardStyle=modern dynamic
ShowLanguageDialog=no
; Récif s'arrête par sa propre demande, qui laisse finir une copie en cours.
CloseApplications=no

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Messages]
ReadyLabel1=Tout est prêt.
ReadyLabel2b=Récif s'installe pour ce compte seulement, sans droits d'administrateur. S'il est ouvert, il se fermera d'abord.
FinishedLabel=Récif est installé. Il s'ouvre depuis le menu Démarrer, et se mettra à jour tout seul.
ConfirmUninstall=Désinstaller %1 ? Windows retrouvera son Explorateur, son clic droit et Win+E.

[Files]
Source: "{#Pose}\recif\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Pose}\recif\compagnons\*"; DestDir: "{app}\compagnons"; Flags: ignoreversion recursesubdirs
; Une DLL de ce nom déjà là est la même, ou celle que la personne a mise à sa place : sa licence le permet.
Source: "{#Pose}\lecteur\*"; DestDir: "{app}"; Flags: onlyifdoesntexist skipifsourcedoesntexist

[InstallDelete]
; Où en était une mise à jour (crates/recif-pose/src/lieux.rs) : ses preuves ne valent pas pour la version posée ici, qui se
; croirait tombée et rendrait la place. Les versions refusées et celles déjà téléchargées restent.
Type: files; Name: "{#DossierLocal}\Recif\maj\pose.json"
Type: files; Name: "{#DossierLocal}\Recif\maj\epreuve.json"
Type: files; Name: "{#DossierLocal}\Recif\maj\je-vis.json"
Type: files; Name: "{#DossierLocal}\Recif\maj\essais.json"
Type: files; Name: "{#DossierLocal}\Recif\maj\avis.json"
Type: filesandordirs; Name: "{#DossierLocal}\Recif\maj\etat"
Type: files; Name: "{app}\recif.exe.neuf"
Type: files; Name: "{app}\recif.exe.precedent"

[Run]
; Il tourne déjà en fond (LancerEnFond) : ceci lui demande une fenêtre.
Filename: "{app}\{#Exe}"; Description: "Ouvrir Récif"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Ce que la mise à jour a posé depuis.
Type: files; Name: "{app}\recif.exe*"
Type: files; Name: "{app}\libmpv-*"
Type: filesandordirs; Name: "{app}\compagnons"
Type: dirifempty; Name: "{app}"

[Code]
#ifdef Essai
function SetEnvironmentVariable(Nom, Valeur: String): Boolean;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';
#endif
function GetCurrentProcess: THandle;
  external 'GetCurrentProcess@kernel32.dll stdcall';
function GetCurrentProcessId: DWORD;
  external 'GetCurrentProcessId@kernel32.dll stdcall';
function GetProcessTimes(Processus: THandle; var Ne, Mort, Noyau, Utilisateur: TFileTime): Boolean;
  external 'GetProcessTimes@kernel32.dll stdcall';

var
  Marque: String;
  Arrete, Installe: Boolean;

// Le vrai Récif de la personne n'entend rien de ce que fait un essai.
procedure Isoler;
begin
#ifdef Essai
  SetEnvironmentVariable('RECIF_INSTANCE', 'essai-installeur-{#Essai}');
  SetEnvironmentVariable('LOCALAPPDATA', '{#DossierLocal}');
#endif
end;

function InitializeSetup: Boolean;
begin
  Isoler;
  Result := True;
end;

function InitializeUninstall: Boolean;
begin
  Isoler;
  Result := True;
end;

// Le code de sortie, ou -1 si le programme ne se lance pas.
function Lancer(const Programme, Demande: String): Integer;
begin
  if not Exec(Programme, Demande, '', SW_HIDE, ewWaitUntilTerminated, Result) then Result := -1;
  Log(Format('%s %s : %d', [ExtractFileName(Programme), Demande, Result]));
end;

// Tant que cette marque est là et que l'installeur vit, la porte donne les dossiers à l'Explorateur, sans relancer le Récif qu'on
// remplace (scripts\versions.ps1).
procedure PoserLaMarque;
var
  Ne, Mort, Noyau, Utilisateur: TFileTime;
  Naissance: Int64;
  Porte: String;
begin
  Porte := ExpandConstant('{#DossierLocal}\Recif\porte');
  if not DirExists(Porte) then Exit;
  if not GetProcessTimes(GetCurrentProcess, Ne, Mort, Noyau, Utilisateur) then Exit;
  Naissance := Int64(Ne.dwHighDateTime) * 4294967296 + Int64(Ne.dwLowDateTime);
  Marque := Porte + '\installation.txt';
  SaveStringToFile(Marque, Format('%d %s', [GetCurrentProcessId, IntToStr(Naissance)]), False);
end;

// Le verrou de la mise à jour (crates/recif-pose/src/verrou.rs) : son veilleur relancerait Récif au milieu de la copie.
function PrendreLeVerrou: Boolean;
var
  Verrou: String;
  Tours: Integer;
begin
  Verrou := 'Local\Recif-pose-' + Copy(GetSHA256OfString(Utf8Encode(Lowercase(ExpandConstant('{app}')))), 1, 16);
  for Tours := 1 to 240 do begin
    if not CheckForMutexes(Verrou) then begin
      CreateMutex(Verrou);
      Result := True;
      Exit;
    end;
    Sleep(500);
  end;
  Result := False;
end;

procedure LancerEnFond;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{app}\{#Exe}'), '--fond', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Exe: String;
begin
  Result := '';
  if not PrendreLeVerrou then begin
    Result := 'Récif est en train de se mettre à jour. Relancer cet installeur dans quelques minutes.';
    Exit;
  end;
  PoserLaMarque;
  Exe := ExpandConstant('{app}\{#Exe}');
  if not FileExists(Exe) then Exit;
  if Lancer(Exe, '--quit') <> 0 then
    Result := 'Récif n''a pas pu se fermer : une copie est peut-être en cours, ou un menu est ouvert. Rien n''a changé.'
  else
    Arrete := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then Exit;
  Installe := True;
  if Lancer(ExpandConstant('{app}\{#Exe}'), '--installer{#PourRecif}') <> 0 then
    SuppressibleMsgBox('Récif est installé, mais Windows n''a pas tout accepté : le menu Démarrer ou le clic droit est peut-être incomplet. Récif réessaiera à son prochain départ. Le détail est dans %APPDATA%\Recif\recif-installation.log.',
      mbInformation, MB_OK, IDOK);
  // Windows réglé d'abord : comme au début d'une session.
  LancerEnFond;
end;

procedure DeinitializeSetup;
begin
  if Marque <> '' then DeleteFile(Marque);
  // Fermé pour rien : l'installation n'est pas allée au bout.
  if Arrete and not Installe then LancerEnFond;
end;

// Le secours posé avec Récif, ou venu avec une mise à jour. Vide s'il n'y en a plus.
function TrouverLeSecours: String;
var
  Trouve: TFindRec;
  Compagnons: String;
begin
  Result := ExpandConstant('{#DossierLocal}\Recif\rendre-windows.ps1');
  if FileExists(Result) then Exit;
  Result := '';
  Compagnons := ExpandConstant('{app}\compagnons\');
  if not FindFirst(Compagnons + '*', Trouve) then Exit;
  try
    repeat
      if FileExists(Compagnons + Trouve.Name + '\rendre-windows.ps1') then
        Result := Compagnons + Trouve.Name + '\rendre-windows.ps1';
    until not FindNext(Trouve);
  finally
    FindClose(Trouve);
  end;
end;

// Rend Windows sans recif.exe, effacé ou en quarantaine ; comme Undo-LienSansRecif de scripts\uninstall.ps1. Rend ce qui n'a pas
// marché, ou rien. Coupé n'importe où, un dossier s'ouvre encore, et recommencer finit.
function RendreSansRecif: String;
var
  Local, Porte, Secours, Valeur: String;
  Code: Integer;
begin
  Result := '';
  Local := ExpandConstant('{#DossierLocal}\Recif\');
  // La porte sait remettre ce qu'un autre logiciel avait mis là ; ce qu'elle refuse, le secours le finit.
  Porte := Local + 'porte\recif-porte.exe';
  if FileExists(Porte) then begin
    Lancer(Porte, '--rendre{#PourLaPorte}');
    Lancer(Porte, '--retirer-codex{#PourLaPorte}');
    Lancer(Porte, '--retirer-claude{#PourLaPorte}');
  end;
  Secours := TrouverLeSecours;
  if Secours = '' then begin
    Result := 'Il manque trop de fichiers pour rendre Windows. Réinstaller Récif, puis le désinstaller.';
    Exit;
  end;
  Code := Lancer(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + Secours + '"{#PourLeSecours}');
  if Code = 2 then
    Result := 'Windows garde encore une entrée du clic droit. Redémarrer le PC, puis désinstaller de nouveau.'
  else if Code <> 0 then
    Result := 'Windows n''a pas tout repris. Redémarrer le PC, puis désinstaller de nouveau.';
  if Result <> '' then Exit;

  // Le départ avec la session : la valeur de Récif seulement, pas celle d'un autre programme de ce nom.
  if RegQueryStringValue(HKCU, '{#Demarrage}\Run', 'Recif', Valeur) and (Pos('\recif.exe', Lowercase(Valeur)) > 0) then
    RegDeleteValue(HKCU, '{#Demarrage}\Run', 'Recif');
  if RegValueExists(HKCU, '{#Demarrage}\Run', 'Recif.ClesCreees') then begin
    RegDeleteValue(HKCU, '{#Demarrage}\Run', 'Recif.ClesCreees');
    RegDeleteKeyIfEmpty(HKCU, '{#Demarrage}\Run');
  end;
  RegDeleteValue(HKCU, '{#Demarrage}\Explorer\StartupApproved\Run', 'Recif');
  DeleteFile(ExpandConstant('{#Menu}\Récif.lnk'));

  // Plus rien ne vise la porte : les fichiers, puis les choix en dernier, qui disent encore que le lien a été retiré.
  DelTree(Local + 'porte', True, True, True);
  DelTree(Local + 'paquet', True, True, True);
  DelTree(Local + 'paquet-codex', True, True, True);
  DelTree(Local + 'nuanceurs', True, True, True);
  DelTree(Local + 'maj', True, True, True);
  DelTree(Local + 'apercus', True, True, True);
  DeleteFile(Local + 'demarrage.json');
  DeleteFile(Local + 'rendre-windows.ps1');
  RemoveDir(ExpandConstant('{#DossierLocal}\Recif'));
  RegDeleteKeyIncludingSubkeys(HKCU, '{#ANous}\Reglages');
  RegDeleteKeyIfEmpty(HKCU, '{#ANous}');
end;

function RendreWindows: String;
var
  Exe: String;
begin
  Exe := ExpandConstant('{app}\{#Exe}');
  if not FileExists(Exe) then begin
    Result := RendreSansRecif;
    Exit;
  end;
  case Lancer(Exe, '--desinstaller{#PourRecif}') of
    0: Result := '';
    2: Result := 'Récif est occupé, ou Windows n''a pas répondu à temps. Attendre la fin d''une copie, puis désinstaller de nouveau.';
  else
    Result := 'Windows n''a pas tout repris. Le détail est dans %APPDATA%\Recif\recif-installation.log. Redémarrer le PC, puis désinstaller de nouveau.';
  end;
end;

// Sans question possible, `/EFFACERREGLAGES` le demande.
function EffacerLesReglages: Boolean;
var
  Rang: Integer;
begin
  Result := False;
  for Rang := 1 to ParamCount do
    if CompareText(ParamStr(Rang), '/EFFACERREGLAGES') = 0 then Result := True;
  if not Result and not UninstallSilent then
    Result := MsgBox('Effacer aussi les réglages de Récif (favoris, onglets, serveurs) ? Gardés, ils reviennent si Récif est réinstallé.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Refus: String;
begin
  case CurUninstallStep of
    // Avant que quoi que ce soit s'efface : sans la porte, un dossier que Windows lui confie encore ne s'ouvrirait plus.
    usUninstall: begin
      Refus := RendreWindows;
      if Refus <> '' then begin
        SuppressibleMsgBox('Récif n''est pas désinstallé. ' + Refus, mbError, MB_OK, IDOK);
        Abort;
      end;
    end;
    usPostUninstall: begin
      // Les copies ouvertes peuvent porter un travail qui n'est pas encore reparti.
      if DirExists(ExpandConstant('{#DossierLocal}\Recif\ailleurs')) then
        SuppressibleMsgBox('Des fichiers ouverts depuis un serveur ou un téléphone ont pu changer sans y être renvoyés. Leurs copies restent dans %LOCALAPPDATA%\Recif\ailleurs.',
          mbInformation, MB_OK, IDOK);
      if EffacerLesReglages then DelTree(ExpandConstant('{#Donnees}'), True, True, True);
    end;
  end;
end;
