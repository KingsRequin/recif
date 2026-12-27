//! Ouvrir un élément avec Windows, comme un double-clic dans l'Explorateur, et lancer les
//! programmes de Récif : Claude Code, Codex, un terminal, VS Code, Everything, une appli de soundboard.
//!
//! Ces appels peuvent prendre du temps (démarrage d'une appli, extensions du shell, terminal) :
//! à lancer sur un ouvrier, jamais sur le fil de l'interface. Les programmes reçoivent
//! l'environnement actuel de l'utilisateur et rien de Récif (`processus`, R170 et R171).

mod distant;
mod everything;
mod jeu;
mod processus;
mod soundboard;
mod texte;

use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use recif_core::assistants::{Assistant, Assistants, Permissions};
use recif_core::noms::nom_que_windows_change;
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION};
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::UI::Shell::{
    SE_ERR_NOASSOC, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::com::ComSta;
use crate::erreurs::{dit_introuvable, erreur_io};
use crate::liste::{chemin_etendu, sans_prefixe_etendu, vers_wide};
pub use distant::ouvrir_chez_un_serveur;
pub use everything::{everything_installe, lancer_everything};
pub use jeu::lancer_un_jeu;
pub(crate) use processus::ligne_de_commande;
use processus::{Environnement, candidats, creer, est_un_fichier, trouver_dans};
pub use soundboard::{ajouter_a_la_soundboard, soundboard_installee};
pub use texte::ouvrir_comme_un_texte;

/// Le terminal qui accueille les assistants : Windows Terminal, par son alias d'exécution.
const TERMINAL: &str = "wt.exe";
/// Le script de la ligne de commande de VS Code, que son installation met dans le PATH.
const SCRIPT_VSCODE: &str = "code.cmd";
/// L'exe de VS Code, dans le dossier parent du dossier `bin` de [`SCRIPT_VSCODE`] : lancé
/// directement, sans la console du script (R61).
const EXE_VSCODE: &str = "Code.exe";

/// Un programme introuvable, dans le PATH de l'utilisateur ou au registre : rien n'est lancé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Introuvable {
    /// Windows Terminal (`wt.exe`), pour les assistants et le terminal.
    Terminal,
    /// Le client OpenSSH de Windows, pour un terminal chez un serveur.
    Ssh,
    /// Claude Code ou Codex.
    Assistant(Assistant),
    /// VS Code (`code.cmd`, puis son `Code.exe`).
    VsCode,
    /// Everything, d'après le registre.
    Everything,
    /// L'appli de soundboard, dans son dossier d'installation.
    Soundboard,
}

impl fmt::Display for Introuvable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Introuvable::Terminal => {
                "Windows Terminal est introuvable (wt.exe n'est pas dans le PATH)."
            }
            Introuvable::Assistant(Assistant::ClaudeCode) => {
                "Claude Code n'est pas installé sur ce PC, ou seulement par npm (claude.exe n'est pas dans le PATH)."
            }
            Introuvable::Assistant(Assistant::Codex) => {
                "Codex n'est pas installé sur ce PC, ou seulement par npm (codex.exe n'est pas dans le PATH)."
            }
            Introuvable::Ssh => "Le client OpenSSH de Windows n'est pas installé.",
            Introuvable::VsCode => "VS Code est introuvable (code.cmd n'est pas dans le PATH).",
            Introuvable::Everything => "Everything n'est plus installé sur ce PC.",
            Introuvable::Soundboard => "L'appli de soundboard n'est plus installée.",
        })
    }
}

impl Error for Introuvable {}

/// L'élément visé n'existe plus : parti depuis qu'il a été choisi. Rien n'est lancé. Son texte, qui peut aller au
/// journal, ne le nomme pas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Absent(pub PathBuf);

impl fmt::Display for Absent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("l'élément visé n'existe plus")
    }
}

impl Error for Absent {}

/// Windows lirait un autre élément que celui visé, ce chemin (`noms::nom_que_windows_change`). Rien n'est lancé. Son
/// texte, qui peut aller au journal, ne le nomme pas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NomChange(pub PathBuf);

impl fmt::Display for NomChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Windows ne sait pas nommer l'élément visé")
    }
}

impl Error for NomChange {}

/// Le début du message du garde-fou des lancements.
#[cfg(any(test, feature = "garde-essais"))]
pub(crate) const GARDE_FOU_DES_LANCEMENTS: &str = "garde-fou des lancements";

/// Le garde-fou des lancements : un essai ne lance jamais rien, ni programme, ni feuille, ni
/// boîte de Windows. Appelé juste avant chaque appel à Windows qui en ouvrirait un
/// (ShellExecute de [`ouvrir`], `CreateProcessW` de `processus::creer`, et les trois appels de
/// la coquille) : l'essai qui y arrive panique au lieu d'agir, comme avec le garde-fou des
/// opérations (`garde-essais`).
#[cfg(any(test, feature = "garde-essais"))]
#[track_caller]
pub(crate) fn garde_des_lancements(quoi: impl fmt::Display) {
    panic!("{GARDE_FOU_DES_LANCEMENTS} : un essai allait ouvrir {quoi}");
}

/// Le programme introuvable que dit `erreur`, si c'est ce qu'elle dit.
pub fn programme_introuvable(erreur: &io::Error) -> Option<Introuvable> {
    erreur.get_ref()?.downcast_ref::<Introuvable>().copied()
}

/// L'élément parti que dit `erreur`, si c'est ce qu'elle dit.
pub fn chemin_absent(erreur: &io::Error) -> Option<&Path> {
    erreur
        .get_ref()?
        .downcast_ref::<Absent>()
        .map(|absent| absent.0.as_path())
}

/// Le chemin dont Windows changerait un nom, si c'est ce que dit `erreur`.
pub fn nom_change(erreur: &io::Error) -> Option<&Path> {
    let change = erreur.get_ref()?.downcast_ref::<NomChange>()?;
    Some(&change.0)
}

/// Une erreur [`NomChange`] si Windows lirait un autre chemin que `chemin` : à appeler avant de le donner au shell ou à
/// un autre programme.
pub(crate) fn refuser_un_nom_change(chemin: &Path) -> io::Result<()> {
    if nom_que_windows_change(chemin).is_none() {
        return Ok(());
    }
    let change = NomChange(chemin.to_path_buf());
    Err(io::Error::new(io::ErrorKind::InvalidFilename, change))
}

/// Une erreur [`Absent`] si `chemin` n'existe plus, [`NomChange`] si Windows en ouvrirait un autre : seule la réponse « introuvable » de
/// Windows le prouve (un partage qui hoquette n'est pas une absence, le lancement le dira).
pub(crate) fn exiger_present(chemin: &Path) -> io::Result<()> {
    match fs::symlink_metadata(chemin_etendu(chemin)) {
        Err(e) if dit_introuvable(&e) => Err(io::Error::new(
            io::ErrorKind::NotFound,
            Absent(chemin.to_path_buf()),
        )),
        _ => refuser_un_nom_change(chemin),
    }
}

/// Le masque du premier appel de [`ouvrir`] : l'ouvrier s'arrête juste après, l'appel va au bout
/// avant de rendre la main (`SEE_MASK_NOASYNC`) ; et Windows ne montre aucune boîte d'erreur
/// (`SEE_MASK_FLAG_NO_UI`) : un échec ne se dit qu'une fois, par l'avis de Récif (R251).
const MASQUE_D_OUVERTURE: u32 = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
/// Le masque du second appel, le verbe « openas » : la boîte « Comment voulez-vous ouvrir ce
/// fichier ? » est ce qu'on veut y voir, sans `SEE_MASK_FLAG_NO_UI` (R251).
const MASQUE_D_OUVRIR_AVEC: u32 = SEE_MASK_NOASYNC;
/// Le verbe qui montre la boîte de choix d'une appli.
const VERBE_OUVRIR_AVEC: PCWSTR = w!("openas");

/// Vrai si `erreur` (et `h_inst_app`, le `SE_ERR_*` que ShellExecuteEx pose dans la structure)
/// dit qu'aucune appli n'est associée au fichier.
fn est_sans_association(erreur: &windows::core::Error, h_inst_app: usize) -> bool {
    erreur.code() == ERROR_NO_ASSOCIATION.to_hresult() || h_inst_app == SE_ERR_NOASSOC as usize
}

/// Un appel à ShellExecuteEx sur `fichier`, chaque chaîne terminée par 0 : rend son issue et le `SE_ERR_*` posé par
/// Windows.
fn executer(
    fichier: &[u16],
    arguments: Option<&[u16]>,
    dossier: Option<&[u16]>,
    verbe: Option<PCWSTR>,
    masque: u32,
) -> (windows::core::Result<()>, usize) {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: masque,
        lpVerb: verbe.unwrap_or(PCWSTR::null()),
        lpFile: PCWSTR(fichier.as_ptr()),
        lpParameters: arguments.map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
        lpDirectory: dossier.map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` est complet et ses chaînes, terminées par 0, vivent pendant l'appel.
    let issue = unsafe { ShellExecuteExW(&mut info) };
    (issue, info.hInstApp.0 as usize)
}

/// Ouvre `chemin` avec le verbe par défaut (ShellExecute) : l'appli associée pour un fichier,
/// l'Explorateur pour un dossier. Un élément parti est vu avant tout appel au shell
/// ([`Absent`]). Un seul message pour un échec (R251) : Windows ne montre pas ses boîtes
/// d'erreur (`SEE_MASK_FLAG_NO_UI`), l'erreur revient et Récif en fait son avis ; sauf quand
/// aucune appli n'est associée, où la boîte de choix de Windows (verbe « openas ») s'ouvre, et
/// la fermer sans choisir (`ERROR_CANCELLED`) ne dit rien.
pub fn ouvrir(chemin: &Path) -> io::Result<()> {
    exiger_present(chemin)?;
    // Les extensions du shell demandent COM en STA sur le fil appelant.
    let _com = ComSta::initialiser();
    let chemin = PathBuf::from(chemin_pour_le_shell(chemin));
    let fichier = vers_wide(chemin.as_os_str());
    // Le dossier de l'élément devient le dossier de travail de l'appli, comme dans l'Explorateur.
    let dossier = chemin.parent().map(|p| vers_wide(p.as_os_str()));
    #[cfg(any(test, feature = "garde-essais"))]
    garde_des_lancements(chemin.display());
    ouvrir_avec_repli(|verbe, masque| executer(&fichier, None, dossier.as_deref(), verbe, masque))
}

/// Ouvre `adresse` (`http`, `https` ou `mailto`, triée par l'appelant) avec l'appli de Windows pour
/// elle. Comme pour [`ouvrir`], Windows ne montre pas ses boîtes d'erreur.
pub fn ouvrir_adresse(adresse: &str) -> io::Result<()> {
    let _com = ComSta::initialiser();
    let large = vers_wide(OsStr::new(adresse));
    #[cfg(any(test, feature = "garde-essais"))]
    garde_des_lancements(adresse);
    sans_annulation(executer(&large, None, None, Some(w!("open")), MASQUE_D_OUVERTURE).0)
}

/// La suite des appels d'[`ouvrir`], l'exécuteur donné (`verbe`, `masque` -> issue et `SE_ERR_*`) :
/// les essais y mettent un faux qui ne lance rien. Un premier appel au verbe par défaut sans
/// boîte d'erreur ; s'il dit « aucune appli associée », un second, au verbe « openas » (la boîte
/// de choix), et jamais de troisième ; la boîte fermée sans choix ne dit rien (R251).
fn ouvrir_avec_repli(
    mut executer: impl FnMut(Option<PCWSTR>, u32) -> (windows::core::Result<()>, usize),
) -> io::Result<()> {
    let (issue, h_inst_app) = executer(None, MASQUE_D_OUVERTURE);
    match issue {
        Err(e) if est_sans_association(&e, h_inst_app) => {
            sans_annulation(executer(Some(VERBE_OUVRIR_AVEC), MASQUE_D_OUVRIR_AVEC).0)
        }
        autre => sans_annulation(autre),
    }
}

/// Plus long chemin accepté par ShellExecute et la plupart des applis : MAX_PATH moins le 0
/// final.
const MAX_CHEMIN: usize = 259;

/// Le chemin à donner au shell. Au-delà de [`MAX_CHEMIN`], la plupart des applis associées ne
/// savent pas ouvrir le fichier (constaté sur Windows 11 : la Visionneuse Photos, sur une image
/// de 289 caractères, s'ouvre avec le bandeau « Il semble que le fichier ait été déplacé ou
/// renommé », et montre l'image quand on lui donne le même chemin en noms courts). Les noms
/// courts 8.3, quand le volume en garde, ramènent souvent le chemin sous la limite ; sinon le
/// chemin reste tel quel et l'appli dit elle-même ce qui ne va pas.
pub(crate) fn chemin_pour_le_shell(chemin: &Path) -> OsString {
    let brut = chemin.as_os_str();
    if brut.encode_wide().count() <= MAX_CHEMIN {
        return brut.to_os_string();
    }
    let long = vers_wide(&chemin_etendu(chemin));
    let mut court = vec![0u16; 32_768];
    // SAFETY: `long` est une chaîne UTF-16 terminée par 0 ; `court` est un tampon valide dont
    // la longueur est passée avec lui.
    let n = unsafe { GetShortPathNameW(PCWSTR(long.as_ptr()), Some(&mut court)) } as usize;
    let court = (n > 0 && n < court.len()).then(|| &court[..n]);
    choisir_chemin(brut, court)
}

/// Entre le chemin long `brut` et celui que `GetShortPathNameW` a rendu (`None` s'il a échoué),
/// celui qui tient sous [`MAX_CHEMIN`]. Un volume sans noms courts rend le chemin long lui-même :
/// il reste trop long, et le chemin d'origine est gardé.
fn choisir_chemin(brut: &OsStr, court: Option<&[u16]>) -> OsString {
    match court.map(sans_prefixe_etendu) {
        Some(court) if court.len() <= MAX_CHEMIN => OsString::from_wide(&court),
        _ => brut.to_os_string(),
    }
}

/// Une annulation (« Ouvrir avec » fermé sans choisir d'appli) n'est pas une erreur : c'est
/// la personne qui a décidé de ne rien ouvrir, et aucun avis n'en est fait. Les autres erreurs
/// portent leur code Win32 (donc le bon `ErrorKind`, et le message de Windows) : seul avis de
/// l'échec (R251). Tous les chemins d'ouverture y passent : l'ouverture ([`ouvrir`]), la boîte
/// « Ouvrir avec », les verbes du menu de Windows et les feuilles des propriétés.
pub(crate) fn sans_annulation(resultat: windows::core::Result<()>) -> io::Result<()> {
    match resultat {
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(()),
        autre => autre.map_err(erreur_io),
    }
}

/// Lance `recif`, avec ce seul argument, depuis son propre dossier : celui de l'appli qui le demande ne se laisserait
/// plus supprimer.
pub fn lancer_recif(recif: &Path, argument: &OsStr) -> io::Result<()> {
    let dossier = recif.parent().unwrap_or(recif);
    creer(
        recif,
        &[argument.to_owned()],
        dossier,
        &Environnement::actuel(),
    )
}

/// Le programme d'un assistant, et ce qui le lance sans demande de permission, pour qui l'a choisi (R3022) : le seul endroit
/// où ces options s'écrivent.
const fn programme(assistant: Assistant) -> (&'static str, &'static str) {
    match assistant {
        Assistant::ClaudeCode => ("claude.exe", "--dangerously-skip-permissions"),
        Assistant::Codex => ("codex.exe", "--dangerously-bypass-approvals-and-sandbox"),
    }
}

/// Le chemin entier du programme d'un assistant, dans les dossiers de `path`. Son exe seulement : le script que pose npm
/// (`.cmd`) lance `node` par son seul nom, et un `node.exe` posé dans le dossier ouvert partirait à sa place.
fn trouver_l_assistant(path: &OsStr, assistant: Assistant) -> Option<PathBuf> {
    trouver_dans(path, programme(assistant).0)
}

/// Les assistants qui peuvent s'ouvrir sur ce PC, et si Windows Terminal y est, d'après le PATH actuel de l'utilisateur :
/// ils s'ouvrent dans le Terminal, sans lui aucun ne se propose. Lit le disque : sur un ouvrier.
pub fn assistants_et_terminal() -> (Assistants, bool) {
    a_proposer(&Environnement::actuel().path().unwrap_or_default())
}

fn a_proposer(path: &OsStr) -> (Assistants, bool) {
    match trouver_dans(path, TERMINAL) {
        Some(_) => (assistants_dans(path), true),
        None => (Assistants::AUCUN, false),
    }
}

fn assistants_dans(path: &OsStr) -> Assistants {
    let trouve = |assistant| trouver_l_assistant(path, assistant).is_some();
    Assistants {
        claude_code: trouve(Assistant::ClaudeCode),
        codex: trouve(Assistant::Codex),
    }
}

/// Ouvre cet assistant dans `dossier`, dans une fenêtre de Windows Terminal.
pub fn ouvrir_l_assistant(
    assistant: Assistant,
    permissions: Permissions,
    dossier: &Path,
) -> io::Result<()> {
    lancer_le_terminal(dossier, |path| {
        arguments_ou_refus(assistant, permissions, dossier, path)
    })
}

/// Les arguments de [`TERMINAL`] pour cet assistant, trouvé dans `path` ; sinon un refus, jamais son seul nom.
fn arguments_ou_refus(
    assistant: Assistant,
    permissions: Permissions,
    dossier: &Path,
    path: &OsStr,
) -> io::Result<Vec<OsString>> {
    let introuvable = || io::Error::new(io::ErrorKind::NotFound, Introuvable::Assistant(assistant));
    let programme = trouver_l_assistant(path, assistant).ok_or_else(introuvable)?;
    let arguments = arguments_de_l_assistant(assistant, permissions, dossier, &programme);
    Ok(arguments)
}

/// Ouvre une fenêtre de Windows Terminal dans `dossier`.
pub fn ouvrir_terminal(dossier: &Path) -> io::Result<()> {
    lancer_le_terminal(dossier, |_| Ok(arguments_terminal(dossier)))
}

/// Lance [`TERMINAL`], trouvé dans le PATH actuel de l'utilisateur, avec les `arguments` que ce PATH donne, et
/// `dossier` pour dossier de travail.
fn lancer_le_terminal(
    dossier: &Path,
    arguments: impl FnOnce(&OsStr) -> io::Result<Vec<OsString>>,
) -> io::Result<()> {
    exiger_present(dossier)?;
    let environnement = Environnement::actuel();
    let path = environnement.path().unwrap_or_default();
    let terminal = trouver_dans(&path, TERMINAL)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, Introuvable::Terminal))?;
    creer(&terminal, &arguments(&path)?, dossier, &environnement)
}

/// La ligne de commande de [`TERMINAL`] pour ouvrir `dossier` : `-d "<dossier>"`. Chaque
/// argument est cité selon les règles MSVC (`processus::ligne_de_commande`) ; le dossier n'est
/// jamais collé dans une chaîne de commande.
pub fn arguments_terminal(dossier: &Path) -> Vec<OsString> {
    vec!["-d".into(), echapper_pour_terminal(dossier)]
}

/// La ligne de commande de [`TERMINAL`] pour un assistant : [`arguments_terminal`], puis le chemin entier de son
/// programme et, pour qui ne veut aucune demande, son option. Par son seul nom, un programme posé dans le dossier ouvert
/// pourrait partir à sa place.
fn arguments_de_l_assistant(
    assistant: Assistant,
    permissions: Permissions,
    dossier: &Path,
    son_programme: &Path,
) -> Vec<OsString> {
    let mut arguments = arguments_terminal(dossier);
    arguments.push(echapper_pour_terminal(son_programme));
    if permissions == Permissions::SansDemande {
        arguments.push(programme(assistant).1.into());
    }
    arguments
}

/// Le `Code.exe` de VS Code d'après `path` (un PATH) : celui du dossier parent du dossier `bin`
/// de chaque [`SCRIPT_VSCODE`] de ses dossiers, dans l'ordre ; un script sans exe à côté de lui
/// (le reste d'une installation) laisse sa place au suivant (R178). `None` si aucun n'a d'exe.
pub fn trouver_vscode(path: &OsStr) -> Option<PathBuf> {
    candidats(path, SCRIPT_VSCODE).find_map(|script| {
        let exe = script.parent()?.parent()?.join(EXE_VSCODE);
        est_un_fichier(&exe).then_some(exe)
    })
}

/// Vrai si VS Code est installé, d'après le PATH actuel de l'utilisateur. Lit le disque : sur un ouvrier.
pub fn vscode_installe() -> bool {
    let path = Environnement::actuel().path();
    path.is_some_and(|path| trouver_vscode(&path).is_some())
}

/// Ouvre `chemin` (un fichier ou un dossier) dans VS Code, lancé par son `Code.exe` (sans
/// console), dans le PATH actuel de l'utilisateur. Le dossier de travail est `chemin` lui-même
/// pour un dossier, son dossier parent pour un fichier.
pub fn ouvrir_vscode(chemin: &Path) -> io::Result<()> {
    exiger_present(chemin)?;
    let environnement = Environnement::actuel();
    let vscode = environnement
        .path()
        .and_then(|path| trouver_vscode(&path))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, Introuvable::VsCode))?;
    let est_un_dossier = fs::metadata(chemin_etendu(chemin)).is_ok_and(|m| m.is_dir());
    let dossier = match chemin.parent() {
        Some(parent) if !est_un_dossier => parent,
        _ => chemin,
    };
    creer(
        &vscode,
        &[chemin.as_os_str().to_os_string()],
        dossier,
        &environnement,
    )
}

/// Windows Terminal sépare ses sous-commandes (`new-tab`, `split-pane`…) par « ; », même entre
/// guillemets : chaque « ; » du chemin devient « \; ». Le reste passe tel quel, unités UTF-16
/// non valides comprises (un nom de fichier peut en contenir), et « % » aussi : `-d` ne
/// développe pas les variables d'environnement (vérifié sur Windows Terminal 1.25).
fn echapper_pour_terminal(chemin: &Path) -> OsString {
    const POINT_VIRGULE: u16 = b';' as u16;
    const BARRE: u16 = b'\\' as u16;
    let mut unites = Vec::new();
    for unite in chemin.as_os_str().encode_wide() {
        if unite == POINT_VIRGULE {
            unites.push(BARRE);
        }
        unites.push(unite);
    }
    OsString::from_wide(&unites)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::incidents::message_de_panique;
    use crate::{depot, donnees, menu_windows};
    use recif_core::chemin::chemin_exact;

    /// Le dossier que reçoit Windows Terminal, le même pour les deux assistants.
    #[track_caller]
    fn dossier_donne(dossier: &OsStr) -> OsString {
        let donne = |assistant| {
            let programme = Path::new(r"C:\outils\assistant.exe");
            let arguments = arguments_de_l_assistant(
                assistant,
                Permissions::default(),
                Path::new(dossier),
                programme,
            );
            arguments[1].clone()
        };
        assert_eq!(donne(Assistant::ClaudeCode), donne(Assistant::Codex));
        donne(Assistant::Codex)
    }

    #[test]
    fn un_assistant_demande_ses_permissions_d_origine() {
        for (assistant, option) in [
            (Assistant::ClaudeCode, "--dangerously-skip-permissions"),
            (
                Assistant::Codex,
                "--dangerously-bypass-approvals-and-sandbox",
            ),
        ] {
            let programme = Path::new(r"C:\outils;à moi\assistant.exe");
            let dossier = Path::new(r"D:\Été ; a & b");
            let ligne =
                |permissions| arguments_de_l_assistant(assistant, permissions, dossier, programme);
            let seul = ["-d", r"D:\Été \; a & b", r"C:\outils\;à moi\assistant.exe"];
            assert_eq!(ligne(Permissions::default()), seul);
            let avec = ligne(Permissions::SansDemande);
            assert_eq!(
                (&avec[..3], &avec[3..]),
                (&seul.map(OsString::from)[..], &[OsString::from(option)][..])
            );
        }
    }

    /// Un script de npm lance `node` par son seul nom, que cmd.exe cherche d'abord dans le dossier ouvert : il ne compte
    /// pas. Seul l'exe part, par son chemin entier.
    #[track_caller]
    fn seul_son_exe_part(assistant: Assistant, nom: &str) {
        let racine = tempfile::tempdir().unwrap();
        let [exe, npm, ouvert] = ["exe", "npm", "ouvert"].map(|d| racine.path().join(d));
        for dossier in [&exe, &npm, &ouvert] {
            fs::create_dir(dossier).unwrap();
        }
        for script in ["", ".cmd", ".ps1", ".bat"] {
            fs::write(npm.join(format!("{nom}{script}")), "").unwrap();
        }
        // Le piège : de faux programmes dans le dossier ouvert.
        for piege in ["node.exe".to_owned(), format!("{nom}.exe")] {
            fs::write(ouvert.join(piege), "").unwrap();
        }
        let path = std::env::join_paths([Path::new("."), Path::new(""), &npm, &exe]).unwrap();
        for path in [OsStr::new(""), &path] {
            assert!(!assistants_dans(path).a(assistant));
            let refus =
                arguments_ou_refus(assistant, Permissions::default(), &ouvert, path).unwrap_err();
            let attendu = Introuvable::Assistant(assistant);
            assert_eq!(programme_introuvable(&refus), Some(attendu));
            let dit = refus.to_string();
            assert!(dit.contains("ou seulement par npm"), "{dit}");
            assert!(dit.contains(&format!("{nom}.exe")), "{dit}");
        }
        let vrai = exe.join(format!("{nom}.exe"));
        fs::write(&vrai, "").unwrap();
        assert!(assistants_dans(&path).a(assistant));
        let arguments =
            arguments_ou_refus(assistant, Permissions::default(), &ouvert, &path).unwrap();
        assert_eq!(arguments[2], echapper_pour_terminal(&vrai));
        assert!(Path::new(&arguments[2]).is_absolute());
    }

    #[test]
    fn sans_le_terminal_aucun_assistant_ne_se_propose() {
        let dossier = tempfile::tempdir().unwrap();
        let poser = |nom| fs::write(dossier.path().join(nom), "").unwrap();
        poser("claude.exe");
        let path = dossier.path().as_os_str();
        assert_eq!(a_proposer(path), (Assistants::AUCUN, false));
        poser(TERMINAL);
        let claude = Assistants::AUCUN.avec(Assistant::ClaudeCode, true);
        assert_eq!(a_proposer(path), (claude, true));
    }

    #[test]
    fn claude_code_ne_part_que_de_son_exe() {
        seul_son_exe_part(Assistant::ClaudeCode, "claude");
    }

    #[test]
    fn codex_ne_part_que_de_son_exe() {
        seul_son_exe_part(Assistant::Codex, "codex");
    }

    #[test]
    fn terminal_dans_un_dossier_au_point_virgule() {
        assert_eq!(
            arguments_terminal(Path::new(r"D:\a;b\c")),
            vec![OsString::from("-d"), OsString::from(r"D:\a\;b\c")]
        );
    }

    #[test]
    fn vscode_trouve_par_code_cmd() {
        // Y n'existe pas ; A\bin\code.cmd sans A\Code.exe (un reste d'installation) ; puis
        // X\bin\code.cmd et X\Code.exe : fichiers vides.
        let racine = tempfile::tempdir().unwrap();
        let script_seul = |dossier: &Path| {
            let bin = dossier.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("code.cmd"), "").unwrap();
            bin
        };
        let a = racine.path().join("Ancien VS Code");
        let x = racine.path().join("Microsoft VS Code");
        let mut path = racine.path().join("Y").into_os_string();
        for bin in [script_seul(&a), script_seul(&x)] {
            path.push(";");
            path.push(bin);
        }

        // Aucun Code.exe : rien.
        assert_eq!(trouver_vscode(&path), None);
        // Le premier code.cmd n'a pas d'exe à côté : le suivant compte (R178).
        std::fs::write(x.join("Code.exe"), "").unwrap();
        assert_eq!(trouver_vscode(&path), Some(x.join("Code.exe")));
        // Le premier qui a son exe l'emporte.
        std::fs::write(a.join("Code.exe"), "").unwrap();
        assert_eq!(trouver_vscode(&path), Some(a.join("Code.exe")));
        // PATH vide : rien.
        assert_eq!(trouver_vscode(OsStr::new("")), None);
    }

    #[test]
    fn le_garde_fou_arrete_ouvrir() {
        // ShellExecute sur un fichier présent : sans le garde-fou, son appli s'ouvrirait. Il
        // panique avant tout appel à Windows.
        let racine = tempfile::tempdir().unwrap();
        let fichier = racine.path().join("present.txt");
        std::fs::write(&fichier, "x").unwrap();
        let panique =
            std::panic::catch_unwind(|| ouvrir(&fichier)).expect_err("le garde-fou panique");
        let message = message_de_panique(&*panique);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
        assert!(
            message.contains(&fichier.display().to_string()),
            "{message}"
        );
        // Une adresse aussi.
        let adresse = "https://exemple.fr";
        let panique =
            std::panic::catch_unwind(|| ouvrir_adresse(adresse)).expect_err("le garde-fou panique");
        let message = message_de_panique(&*panique);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
        assert!(message.contains(adresse), "{message}");
    }

    #[test]
    fn point_virgule_echappe_pour_windows_terminal() {
        // Windows Terminal sépare ses sous-commandes par « ; », même entre guillemets.
        assert_eq!(dossier_donne(r"E:\a;b c;;d".as_ref()), r"E:\a\;b c\;\;d");
    }

    /// Windows lirait « d » pour « d. » : rien ne part, ni vers le shell ni vers un programme.
    #[test]
    fn un_nom_que_windows_change_n_ouvre_pas_son_voisin() {
        let racine = tempfile::tempdir().unwrap();
        let change = racine.path().join("d.");
        fs::create_dir(racine.path().join("d")).unwrap();
        fs::create_dir(chemin_exact(&change)).unwrap();
        let dedans = change.join("x.txt");
        fs::write(racine.path().join(r"d\x.txt"), "x").unwrap();
        fs::write(chemin_exact(&dedans), "x").unwrap();
        let refus = |quoi: &str, issue: io::Result<()>| {
            let erreur = issue.expect_err(quoi);
            let vise = nom_change(&erreur).expect(quoi);
            assert!(vise.starts_with(&change), "{quoi}");
            assert!(
                !erreur.to_string().contains("d."),
                "{quoi} : au journal sans nom"
            );
        };
        refus("terminal", ouvrir_terminal(&change));
        for assistant in Assistant::TOUS {
            refus(
                assistant.nom(),
                ouvrir_l_assistant(assistant, Permissions::default(), &change),
            );
        }
        refus("VS Code", ouvrir_vscode(&dedans));
        let _com = ComSta::initialiser();
        refus("ouvrir", ouvrir(&dedans));
        for chemin in [&change, &dedans] {
            let un = std::slice::from_ref(chemin);
            refus("menu", menu_windows::preparer(un).map(drop));
            refus("glisser", donnees::donnees_a_glisser(un, &[]).map(drop));
            let nomme = donnees::donnees_a_glisser(un, &["nom".into()]);
            refus("glisser nommé", nomme.map(drop));
        }
        refus("fond", menu_windows::preparer_fond(&change, None).map(drop));
        refus("dépôt", depot::cible_du_shell(&change, None).map(drop));
        let environnement = Environnement::actuel();
        let programme = Path::new(r"C:\absent.exe");
        refus("dossier", creer(programme, &[], &change, &environnement));
        // Parti, il se dit parti.
        fs::remove_dir_all(chemin_exact(&change)).unwrap();
        let erreur = ouvrir(&change).unwrap_err();
        assert_eq!(chemin_absent(&erreur), Some(change.as_path()));
    }

    #[test]
    fn lancer_vers_un_element_parti_ne_lance_rien() {
        // L'absence se voit avant toute recherche du programme : rien n'est lancé.
        let racine = tempfile::tempdir().unwrap();
        let parti = racine.path().join("parti");
        for (quoi, issue) in [
            ("terminal", ouvrir_terminal(&parti)),
            (
                "Claude Code",
                ouvrir_l_assistant(Assistant::ClaudeCode, Permissions::default(), &parti),
            ),
            (
                "Codex",
                ouvrir_l_assistant(Assistant::Codex, Permissions::default(), &parti),
            ),
            ("VS Code", ouvrir_vscode(&parti.join("notes.txt"))),
        ] {
            let erreur = issue.expect_err(quoi);
            assert!(
                chemin_absent(&erreur).is_some_and(|c| c.starts_with(&parti)),
                "{quoi}"
            );
            assert_eq!(programme_introuvable(&erreur), None, "{quoi}");
        }
        // Le texte d'un programme introuvable est celui du plan, mot pour mot.
        let erreur = io::Error::new(io::ErrorKind::NotFound, Introuvable::VsCode);
        assert_eq!(
            erreur.to_string(),
            "VS Code est introuvable (code.cmd n'est pas dans le PATH)."
        );
        assert_eq!(programme_introuvable(&erreur), Some(Introuvable::VsCode));
        assert_eq!(chemin_absent(&erreur), None);
        // Une erreur ordinaire ne dit ni l'un ni l'autre.
        let ordinaire = io::Error::from_raw_os_error(5);
        assert_eq!(
            (chemin_absent(&ordinaire), programme_introuvable(&ordinaire)),
            (None, None)
        );
    }

    #[test]
    fn racine_d_un_disque_gardee_telle_quelle() {
        // La barre oblique finale reste : la mise entre guillemets (règles MSVC) la double si
        // l'argument doit être cité.
        assert_eq!(dossier_donne(r"D:\".as_ref()), r"D:\");
        assert_eq!(
            dossier_donne(r"D:\Mes dossiers\".as_ref()),
            r"D:\Mes dossiers\"
        );
    }

    #[test]
    fn espaces_apostrophe_et_accents_passent_tels_quels() {
        assert_eq!(
            dossier_donne(r"E:\Mes projets\l'été 2026".as_ref()),
            r"E:\Mes projets\l'été 2026"
        );
    }

    #[test]
    fn pourcent_passe_tel_quel() {
        // Windows Terminal ne développe pas %VAR% dans -d (constaté : un
        // dossier nommé « %USERNAME% » s'ouvre lui-même, pas son voisin « Essai ») : rien
        // à échapper.
        assert_eq!(
            dossier_donne(r"E:\essai\%USERNAME%".as_ref()),
            r"E:\essai\%USERNAME%"
        );
    }

    #[test]
    fn nom_hors_unicode_garde_ses_unites() {
        // Un nom de fichier Windows peut contenir une demi-paire de substitution : elle ne doit
        // pas devenir « � », sans quoi le dossier n'existerait pas.
        let unites = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let nom = [unites(r"E:\a"), vec![0xD800], unites(";b")].concat();
        let attendu = [unites(r"E:\a"), vec![0xD800], unites(r"\;b")].concat();
        assert_eq!(
            dossier_donne(&OsString::from_wide(&nom)),
            OsString::from_wide(&attendu)
        );
    }

    #[test]
    fn annuler_ouvrir_avec_n_est_pas_une_erreur() {
        let annule = windows::core::Error::from_hresult(ERROR_CANCELLED.to_hresult());
        assert!(sans_annulation(Err(annule)).is_ok());
        // Les autres erreurs restent des erreurs, avec leur code Win32 (donc leur `ErrorKind`).
        let acces_refuse = windows::Win32::Foundation::ERROR_ACCESS_DENIED;
        let refuse = windows::core::Error::from_hresult(acces_refuse.to_hresult());
        let erreur = sans_annulation(Err(refuse)).unwrap_err();
        assert_eq!(erreur.raw_os_error(), Some(acces_refuse.0 as i32));
        assert_eq!(erreur.kind(), io::ErrorKind::PermissionDenied);
    }

    /// Un faux exécuteur : rend les issues données, une par appel, et note chaque appel (verbe
    /// « openas » ou non, masque) ; au-delà, il panique (un appel de trop).
    fn faux_executeur(
        issues: Vec<windows::Win32::Foundation::WIN32_ERROR>,
        appels: &std::cell::RefCell<Vec<(bool, u32)>>,
    ) -> impl FnMut(Option<PCWSTR>, u32) -> (windows::core::Result<()>, usize) + '_ {
        let mut issues = issues.into_iter();
        move |verbe, masque| {
            appels.borrow_mut().push((verbe.is_some(), masque));
            let code = issues.next().expect("un appel de trop");
            let issue = if code.0 == 0 {
                Ok(())
            } else {
                Err(windows::core::Error::from_hresult(code.to_hresult()))
            };
            (issue, 0)
        }
    }

    #[test]
    fn sans_appli_puis_boite_fermee_ne_dit_rien() {
        use std::cell::RefCell;
        let appels = RefCell::new(Vec::new());
        let issue = ouvrir_avec_repli(faux_executeur(
            vec![ERROR_NO_ASSOCIATION, ERROR_CANCELLED],
            &appels,
        ));
        assert!(issue.is_ok(), "{issue:?}");
        // Deux appels : le premier sans boîte d'erreur, le second « openas » avec la boîte.
        let appels = appels.into_inner();
        assert_eq!(appels.len(), 2, "{appels:?}");
        assert!(!appels[0].0);
        assert_ne!(appels[0].1 & SEE_MASK_FLAG_NO_UI, 0);
        assert!(appels[1].0);
        assert_eq!(appels[1].1 & SEE_MASK_FLAG_NO_UI, 0);
    }

    #[test]
    fn sans_appli_deux_fois_s_arrete_au_second_appel() {
        use std::cell::RefCell;
        let appels = RefCell::new(Vec::new());
        let erreur = ouvrir_avec_repli(faux_executeur(
            vec![ERROR_NO_ASSOCIATION, ERROR_NO_ASSOCIATION],
            &appels,
        ))
        .unwrap_err();
        assert_eq!(erreur.raw_os_error(), Some(ERROR_NO_ASSOCIATION.0 as i32));
        assert_eq!(appels.borrow().len(), 2, "pas de troisième appel");
    }

    #[test]
    fn un_acces_refuse_est_dit_sans_boite_de_choix() {
        use std::cell::RefCell;
        let appels = RefCell::new(Vec::new());
        let erreur = ouvrir_avec_repli(faux_executeur(
            vec![windows::Win32::Foundation::ERROR_ACCESS_DENIED],
            &appels,
        ))
        .unwrap_err();
        assert_eq!(erreur.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(*appels.borrow(), [(false, MASQUE_D_OUVERTURE)]);
    }

    #[test]
    fn une_ouverture_reussie_n_appelle_qu_une_fois() {
        use std::cell::RefCell;
        let appels = RefCell::new(Vec::new());
        let issue = ouvrir_avec_repli(faux_executeur(
            vec![windows::Win32::Foundation::WIN32_ERROR(0)],
            &appels,
        ));
        assert!(issue.is_ok());
        assert_eq!(appels.borrow().len(), 1);
    }

    #[test]
    fn sans_appli_associee_seulement_pour_une_association_manquante() {
        let erreur = |code: windows::Win32::Foundation::WIN32_ERROR| {
            windows::core::Error::from_hresult(code.to_hresult())
        };
        // Le code de Windows, ou le `SE_ERR_NOASSOC` de la structure.
        assert!(est_sans_association(&erreur(ERROR_NO_ASSOCIATION), 0));
        assert!(est_sans_association(
            &erreur(windows::Win32::Foundation::ERROR_FILE_NOT_FOUND),
            SE_ERR_NOASSOC as usize
        ));
        // Introuvable, accès refusé, annulation : pas de boîte de choix.
        for (code, h_inst_app) in [
            (windows::Win32::Foundation::ERROR_FILE_NOT_FOUND, 2),
            (windows::Win32::Foundation::ERROR_ACCESS_DENIED, 5),
            (ERROR_CANCELLED, 0),
        ] {
            assert!(!est_sans_association(&erreur(code), h_inst_app), "{code:?}");
        }
    }

    #[test]
    fn chemin_court_garde_tel_quel() {
        let chemin = Path::new(r"E:\Visuels\PetitRenard-Logo\image.png");
        assert_eq!(chemin_pour_le_shell(chemin), chemin.as_os_str());
    }

    #[test]
    fn chemin_trop_long_raccourci_si_le_volume_a_des_noms_courts() {
        // Au-delà de MAX_PATH, les applis associées perdent le fichier (la Visionneuse Photos le
        // dit « déplacé ou renommé ») : les noms 8.3 le ramènent sous la limite. Le dossier
        // temporaire disparaît même si le test échoue.
        let racine = tempfile::tempdir().unwrap();
        let dossier = racine
            .path()
            .join("a".repeat(70))
            .join("b".repeat(70))
            .join("c".repeat(70));
        let fichier = dossier.join("fichier long.txt");
        std::fs::create_dir_all(chemin_etendu(&dossier)).unwrap();
        std::fs::write(chemin_etendu(&fichier), "x").unwrap();
        assert!(fichier.as_os_str().len() > MAX_CHEMIN);

        let pour_le_shell = chemin_pour_le_shell(&fichier);
        if pour_le_shell != fichier.as_os_str() {
            // Le volume garde des noms courts : chemin sous la limite, même fichier.
            assert!(pour_le_shell.encode_wide().count() <= MAX_CHEMIN);
            assert_eq!(std::fs::read_to_string(&pour_le_shell).unwrap(), "x");
        }
    }

    #[test]
    fn sans_noms_courts_le_chemin_long_est_garde() {
        let unites = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let long = format!(r"C:\{}\fichier.txt", "a".repeat(300));
        let brut = OsStr::new(&long);
        // GetShortPathNameW a échoué.
        assert_eq!(choisir_chemin(brut, None), brut);
        // Volume sans noms courts : il rend le chemin long, préfixé, toujours trop long.
        let rendu = unites(&format!(r"\\?\{long}"));
        assert_eq!(choisir_chemin(brut, Some(&rendu)), brut);
        // Volume avec noms courts : le chemin court, sans préfixe.
        let court = unites(r"\\?\C:\AAAAAA~1\FICHIER.TXT");
        assert_eq!(
            choisir_chemin(brut, Some(&court)),
            OsStr::new(r"C:\AAAAAA~1\FICHIER.TXT")
        );
    }

    #[test]
    fn ouvrir_un_element_parti_n_ouvre_rien() {
        // Vu avant tout appel au shell : ni message de Windows, ni garde-fou.
        let racine = tempfile::tempdir().unwrap();
        let parti = racine.path().join("rien.txt");
        let erreur = ouvrir(&parti).unwrap_err();
        assert_eq!(chemin_absent(&erreur), Some(parti.as_path()));
    }
}
