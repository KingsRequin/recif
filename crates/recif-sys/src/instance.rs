//! L'instance unique de Récif : un seul processus tourne par session. Il tient un mutex nommé
//! (`Local\Recif-<nom>`) et une fenêtre de messages (`HWND_MESSAGE`, classe `Recif-<nom>`) ;
//! un second lancement lui passe sa [`Demande`] par `WM_COPYDATA`, en JSON UTF-8, puis sort.
//!
//! La fenêtre de messages vit sur son propre fil, qui pompe ses messages : un second lancement
//! n'attend jamais le fil de l'interface. Le rappel branché par [`Recepteur::recevoir`] est
//! appelé sur ce fil ; une demande arrivée avant lui attend qu'il soit branché.
//!
//! `--quit` ([`arreter`]) attend la fin de l'instance. Pendant une opération (porte
//! [`Porte::occupee`]), elle répond qu'elle s'arrêtera après la dernière (R126), sans rien
//! noter ni remettre : le lancement le dit, et redemande à chaque tranche ; la demande qui suit
//! la dernière opération est acceptée, et l'arrêt part (R136). Seule une demande vivante arrête
//! donc Récif. L'instance ne répond « après ses opérations » que si son interface bat
//! ([`Porte::battre`]) ; figée, elle répond qu'elle ne répond plus, et le lancement sort en
//! erreur sans rien arrêter (R133). Le lancement abandonne aussi si son lanceur (la console,
//! le script) disparaît : aussitôt s'il attendait la fin des opérations, au bout du délai
//! d'une acceptation sinon, la demande pouvant encore agir (R137).

mod arret;
mod depuis_windows;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ffi::{OsString, c_void};
use std::fmt;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_CLASS_ALREADY_EXISTS,
    GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowExW, GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE, MSG, PostMessageW,
    PostQuitMessage, RegisterClassExW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_COPYDATA, WM_DESTROY, WNDCLASSEXW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::erreurs::erreur_io;
use crate::incidents::{appeler, signaler};

pub use arret::{Arret, arreter, naissance_du_processus};
pub use depuis_windows::{Choix, DepuisWindows, POUR_MONTRER, Quoi, Reponse, Verdict, demander};

/// Ce qu'un lancement demande à l'instance qui tourne.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Demande {
    /// Ouvrir `chemin` (le dossier de démarrage s'il manque) dans une nouvelle fenêtre. Le
    /// chemin voyage en unités UTF-16, isolées comprises : le JSON d'une chaîne les perdrait.
    Ouvrir { chemin: Option<Vec<u16>> },
    /// Arrêter l'instance (`recif.exe --quit`).
    Quitter,
    /// Montrer ce que Windows ouvre (`recif-porte.exe`).
    DepuisWindows(DepuisWindows),
    /// Choisir un élément dans un dossier que Windows vient d'ouvrir.
    Choisir(Choix),
}

/// Le journal écrit les demandes : aucun chemin.
impl fmt::Debug for Demande {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Ouvrir { chemin: None } => f.write_str("Ouvrir"),
            Self::Ouvrir { chemin: Some(_) } => f.write_str("Ouvrir(…)"),
            Self::Quitter => f.write_str("Quitter"),
            Self::DepuisWindows(demande) => demande.fmt(f),
            Self::Choisir(_) => f.write_str("Choisir(…)"),
        }
    }
}

/// Les unités UTF-16 de `chemin`, telles que [`Demande::Ouvrir`] les transporte.
pub fn unites_du_chemin(chemin: &Path) -> Vec<u16> {
    chemin.as_os_str().encode_wide().collect()
}

/// Le chemin que portent des unités UTF-16 : le contraire de [`unites_du_chemin`].
pub fn chemin_des_unites(unites: &[u16]) -> PathBuf {
    PathBuf::from(OsString::from_wide(unites))
}

/// Le message qui arrête la fenêtre de messages, posté par le `Drop` du [`Recepteur`].
const ARRET: u32 = WM_APP + 1;
/// Marque les `WM_COPYDATA` de Récif (« RECI ») : tout autre est refusé.
const SIGNATURE: usize = 0x5245_4349;
/// Une demande plus grosse n'est pas de Récif : elle est refusée. Un chemin de 32 767 unités,
/// écrit en JSON (jusqu'à 6 caractères par unité), tient dans cette limite.
const TAILLE_MAX: usize = 256 * 1024;
/// Le temps laissé à l'instance qui tourne pour se montrer ou répondre.
const ATTENTE_INSTANCE: Duration = Duration::from_secs(5);
/// L'attente entre deux essais, quand l'instance qui tient le mutex n'a pas encore sa fenêtre.
const REESSAI: Duration = Duration::from_millis(25);
/// La réponse d'une instance qui a accepté la demande.
const ACCEPTEE: usize = 1;
/// La réponse d'une instance qui ne comprend pas la demande (d'une autre version de Récif) :
/// refusée pour toujours, inutile de réessayer.
const INCOMPRISE: usize = 2;
/// La réponse d'une instance qui s'arrêtera après la fin de ses opérations en cours (R126) : la
/// demande n'est ni remise ni notée, le lancement redemande à chaque tranche (R136).
const APRES_SES_OPERATIONS: usize = 3;
/// La réponse d'une instance qui a des opérations en cours mais dont l'interface ne bat plus
/// (figée) : l'arrêt n'est pas remis, le lancement qui le demande sort en erreur (R133).
const NE_REPOND_PLUS: usize = 4;
/// Le temps de réponse accordé à la fenêtre de messages d'une instance.
const DELAI_REPONSE: Duration = Duration::from_secs(2);
/// Plus vieux, le pouls de l'interface ([`Porte::battre`]) ne compte plus : elle est figée.
pub const FRAICHEUR_POULS: Duration = Duration::from_secs(10);
/// Un arrêt remis que l'interface traite plus tard que cela est ignoré (l'appli le vérifie) :
/// le lancement qui l'a demandé, s'il attend encore, a redemandé depuis ; parti, il a dit Récif
/// intact (R136).
pub const FRAICHEUR_DEMANDE: Duration = Duration::from_secs(2);

/// Ce qu'une instance a répondu à une demande qu'elle accepte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Accord {
    Acceptee,
    /// Un arrêt, qui attend la fin des opérations en cours.
    ApresSesOperations,
    /// Un arrêt pendant des opérations, refusé : l'interface ne bat plus.
    NeRepondPlus,
}

/// Ce qu'a donné un lancement : la main, ou sa demande acceptée par l'instance qui la tient.
enum Issue {
    Prise(Recepteur),
    Transmise(Accord),
}

/// Le rappel des demandes : chacune avec l'instant de son acceptation (la réponse donnée au
/// lancement), qui la date même si elle a attendu le branchement du rappel (R136).
type Rappel = Box<dyn Fn(Demande, Instant) + Send>;

/// Les demandes reçues : en attente du rappel (avec l'instant de leur acceptation), puis
/// remises à lui.
enum Demandes {
    Attente(Vec<(Demande, Instant)>),
    Rappel(Rappel),
}

/// Ce que se partagent le récepteur et le fil de sa fenêtre de messages.
struct Boite {
    demandes: Demandes,
    /// La porte fermée (voir [`Porte`]) : les demandes qui arrivent sont refusées.
    fermee: bool,
    /// Voir [`Porte::occupee`].
    occupee: bool,
    /// Le dernier battement de l'interface (voir [`Porte::battre`]).
    pouls: Option<Instant>,
    /// Levé par le `Drop` du récepteur juste avant de poster [`ARRET`]. La fenêtre de messages
    /// se trouve par sa classe : n'importe quel processus peut lui poster un `WM_APP + 1`, qui
    /// n'arrête rien sans ce drapeau.
    arret: bool,
}

thread_local! {
    /// La boîte du récepteur, sur le fil de sa fenêtre : la procédure l'y trouve.
    static BOITE: RefCell<Option<Arc<Mutex<Boite>>>> = const { RefCell::new(None) };
}

/// La main prise par cette instance : tant qu'il vit, les lancements suivants lui transmettent
/// leur demande. Son `Drop` ferme la fenêtre de messages, attend la fin de son fil, puis rend le
/// mutex.
pub struct Recepteur {
    mutex: isize,
    fenetre: isize,
    fil: Option<JoinHandle<()>>,
    boite: Arc<Mutex<Boite>>,
}

impl Recepteur {
    /// Branche le rappel des demandes, appelé sur le fil de la fenêtre de messages : il ne doit
    /// pas attendre (il retient le lancement qui transmet). Les demandes arrivées avant lui lui
    /// sont remises tout de suite, sur le fil appelant, chacune avec l'instant de son
    /// acceptation, pas celui du branchement : un arrêt accepté pendant un démarrage lent se sait
    /// vieux (R136).
    pub fn recevoir(&self, rappel: Rappel) {
        let mut boite = self.boite.lock().unwrap_or_else(PoisonError::into_inner);
        let en_attente = match &mut boite.demandes {
            Demandes::Attente(demandes) => std::mem::take(demandes),
            Demandes::Rappel(_) => Vec::new(),
        };
        // Les demandes en attente ont été acceptées : elles sont remises, porte fermée ou non.
        for (demande, acceptee) in en_attente {
            rappel(demande, acceptee);
        }
        boite.demandes = Demandes::Rappel(rappel);
    }

    /// Une demande attend qu'on branche le rappel.
    pub fn a_une_demande(&self) -> bool {
        let boite = self.boite.lock().unwrap_or_else(PoisonError::into_inner);
        matches!(&boite.demandes, Demandes::Attente(demandes) if !demandes.is_empty())
    }

    /// Sa porte : voir [`Porte`].
    pub fn porte(&self) -> Porte {
        Porte(self.boite.clone())
    }
}

/// La porte des demandes d'un [`Recepteur`], que l'appli garde pour la fermer quand l'arrêt est
/// décidé : les demandes qui arrivent ensuite sont refusées. Le lancement qui transmet le sait,
/// et réessaie : il prendra la main quand celle-ci la rendra. Sans cela, une demande acceptée
/// entre l'arrêt de la boucle et le `Drop` du récepteur serait perdue.
pub struct Porte(Arc<Mutex<Boite>>);

impl Porte {
    /// L'arrêt est décidé : les demandes sont refusées.
    pub fn fermer(&self) {
        self.poser(true);
    }

    /// L'arrêt n'a pas pu se faire : les demandes passent de nouveau, au même rappel.
    pub fn rouvrir(&self) {
        self.poser(false);
    }

    /// L'appli a des opérations en cours (`occupee`), ou plus aucune : un arrêt demandé pendant
    /// qu'elle travaille n'est ni remis ni noté, et le lancement qui le demande apprend qu'il
    /// attendra la fin de la dernière (il redemande ensuite), tant que l'interface bat (voir
    /// [`Porte::battre`]). Se dire occupée compte pour un battement.
    pub fn occupee(&self, occupee: bool) {
        let mut boite = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        boite.occupee = occupee;
        if occupee {
            boite.pouls = Some(Instant::now());
        }
    }

    /// L'interface vit : à appeler du fil de l'interface, par une minuterie, tant qu'elle est
    /// occupée. Un pouls de plus de [`FRAICHEUR_POULS`] la dit figée : un arrêt est alors
    /// refusé (« ne répond plus »), sans être remis.
    pub fn battre(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).pouls = Some(Instant::now());
    }

    fn poser(&self, fermee: bool) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).fermee = fermee;
    }
}

impl Drop for Recepteur {
    fn drop(&mut self) {
        self.boite
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .arret = true;
        // SAFETY: message sans pointeur posté à notre fenêtre de messages ; si elle n'existe
        // plus, l'envoi échoue sans effet.
        let poste = unsafe {
            PostMessageW(
                Some(HWND(self.fenetre as *mut c_void)),
                ARRET,
                WPARAM(0),
                LPARAM(0),
            )
        };
        if let Some(fil) = self.fil.take()
            && (poste.is_ok() || fil.is_finished())
        {
            let _ = fil.join();
        }
        // SAFETY: le mutex a été ouvert par `prendre` et n'est fermé qu'ici.
        let _ = unsafe { CloseHandle(HANDLE(self.mutex as *mut c_void)) };
    }
}

/// Prend la main si aucune instance ne la tient ; sinon transmet `demande` à celle qui la tient
/// et rend `None` : le processus n'a plus qu'à sortir. Attend au plus quelques secondes une
/// instance qui démarre (mutex pris, fenêtre pas encore née) ou qui s'arrête.
pub fn prendre_ou_transmettre(nom: &str, demande: &Demande) -> io::Result<Option<Recepteur>> {
    match prendre_ou_envoyer(nom, ATTENTE_INSTANCE, &|fenetre| {
        transmettre(fenetre, demande)
    })? {
        Issue::Prise(recepteur) => Ok(Some(recepteur)),
        Issue::Transmise(_) => Ok(None),
    }
}

/// [`prendre_ou_transmettre`], l'envoi à la fenêtre de l'instance étant donné (les tests y
/// mettent un envoi qui n'est pas une `Demande`, [`arreter`] y ouvre le processus). `attente`
/// est le délai au bout duquel une instance qui n'accepte pas est nommée en erreur : les appels
/// réels passent [`ATTENTE_INSTANCE`], un essai le fixe à zéro pour ne pas attendre le temps (R247).
fn prendre_ou_envoyer(
    nom: &str,
    attente: Duration,
    envoyer: &dyn Fn(HWND) -> io::Result<Option<Accord>>,
) -> io::Result<Issue> {
    let fin = Instant::now() + attente;
    // Une fenêtre a été trouvée et a refusé : elle répond, mais pas ce qu'il faut.
    let mut refusee = false;
    loop {
        if let Some(recepteur) = prendre(nom)? {
            return Ok(Issue::Prise(recepteur));
        }
        if let Some(fenetre) = trouver_fenetre(nom) {
            if let Some(accord) = envoyer(fenetre)? {
                return Ok(Issue::Transmise(accord));
            }
            refusee = true;
        }
        if Instant::now() >= fin {
            // Une instance d'une ancienne version répond toujours « refusée » (elle ne lit pas
            // le nouveau format), comme une instance qui s'arrête : on ne peut pas les
            // distinguer, et l'attente légitime de la seconde reste de 5 s.
            let raison = if refusee {
                "l'instance de Récif qui tourne ne répond pas, ou est d'une autre version : \
                 l'arrêter (`recif.exe --quit`) puis relancer"
            } else {
                "l'instance de Récif qui tourne ne répond pas"
            };
            return Err(io::Error::new(io::ErrorKind::TimedOut, raison));
        }
        thread::sleep(REESSAI);
    }
}

/// Vrai si une instance de ce nom tourne : rien qu'un regard, qui ne gêne pas celle qui naîtrait au même moment.
pub fn tourne(nom: &str) -> bool {
    trouver_fenetre(nom).is_some()
}

/// Prend la main si aucune instance ne la tient, sans rien transmettre sinon (`None`) : pour un
/// lancement qui n'a rien à demander (`--fond`).
pub fn prendre(nom: &str) -> io::Result<Option<Recepteur>> {
    let Some(mutex) = creer_mutex(nom)? else {
        return Ok(None);
    };
    match demarrer(nom) {
        Ok((fenetre, fil, boite)) => Ok(Some(Recepteur {
            mutex: mutex.0 as isize,
            fenetre,
            fil: Some(fil),
            boite,
        })),
        Err(e) => {
            // SAFETY: mutex ouvert à l'instant, que rien d'autre ne tient.
            let _ = unsafe { CloseHandle(mutex) };
            Err(e)
        }
    }
}

/// Le mutex nommé, s'il n'existait pas encore ; `None` s'il est déjà tenu (ou refusé : tenu
/// par une instance d'un autre niveau de droits).
fn creer_mutex(nom: &str) -> io::Result<Option<HANDLE>> {
    let nom = nom_du_mutex(nom);
    // SAFETY: nom valide pendant l'appel, attributs par défaut ; `GetLastError` est lu juste
    // après, avant tout autre appel.
    let (mutex, erreur) = unsafe {
        let mutex = CreateMutexW(None, false, &nom);
        (mutex, GetLastError())
    };
    match mutex {
        Ok(mutex) if erreur == ERROR_ALREADY_EXISTS => {
            // SAFETY: le handle ouvert à l'instant ; seul celui de l'instance garde le mutex.
            let _ = unsafe { CloseHandle(mutex) };
            Ok(None)
        }
        Ok(mutex) => Ok(Some(mutex)),
        Err(_) if erreur == ERROR_ACCESS_DENIED => Ok(None),
        Err(e) => Err(erreur_io(e)),
    }
}

fn nom_du_mutex(nom: &str) -> HSTRING {
    HSTRING::from(format!(r"Local\Recif-{nom}"))
}

fn classe(nom: &str) -> HSTRING {
    HSTRING::from(format!("Recif-{nom}"))
}

/// La fenêtre de messages de l'instance qui tient le mutex, si elle est déjà née.
fn trouver_fenetre(nom: &str) -> Option<HWND> {
    // SAFETY: recherche parmi les fenêtres de messages ; la classe vit pendant l'appel.
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, &classe(nom), PCWSTR::null()) }.ok()
}

/// Passe `demande` à la fenêtre de messages `fenetre` ; `None` si elle l'a refusée.
fn transmettre(fenetre: HWND, demande: &Demande) -> io::Result<Option<Accord>> {
    let json = serde_json::to_vec(demande).map_err(io::Error::other)?;
    envoyer(fenetre, &json)
}

/// Le processus de la fenêtre `fenetre` (0 si elle n'existe plus).
fn processus_de(fenetre: HWND) -> u32 {
    let mut processus = 0;
    // SAFETY: lecture du processus d'une fenêtre, dans une variable locale.
    unsafe { GetWindowThreadProcessId(fenetre, Some(&mut processus)) };
    processus
}

/// Envoie les octets d'une demande déjà écrite (voir [`transmettre`]).
fn envoyer(fenetre: HWND, json: &[u8]) -> io::Result<Option<Accord>> {
    envoyer_avant(fenetre, json, DELAI_REPONSE)
}

/// [`envoyer`], la réponse attendue pendant `delai`.
fn envoyer_avant(fenetre: HWND, json: &[u8], delai: Duration) -> io::Result<Option<Accord>> {
    let donnees = COPYDATASTRUCT {
        dwData: SIGNATURE,
        cbData: json.len() as u32,
        lpData: json.as_ptr() as *mut c_void,
    };
    // L'instance qui reçoit montrera une fenêtre : ce lancement, au premier plan, lui en donne
    // le droit.
    // SAFETY: simple autorisation, sans pointeur ; un refus ne fait que laisser la fenêtre
    // derrière les autres.
    let _ = unsafe { AllowSetForegroundWindow(processus_de(fenetre)) };
    let mut reponse = 0usize;
    // SAFETY: `donnees` et `json` vivent pendant tout l'envoi, qui attend la réponse (ou le
    // délai) ; Windows recopie les octets vers le processus qui reçoit.
    let envoye = unsafe {
        SendMessageTimeoutW(
            fenetre,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&donnees as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            delai.as_millis() as u32,
            Some(&mut reponse),
        )
    };
    if envoye.0 != 0 && reponse == INCOMPRISE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "l'instance de Récif qui tourne est d'une autre version : l'arrêter \
             (`recif.exe --quit`) puis relancer",
        ));
    }
    Ok(match reponse {
        _ if envoye.0 == 0 => None,
        ACCEPTEE => Some(Accord::Acceptee),
        APRES_SES_OPERATIONS => Some(Accord::ApresSesOperations),
        NE_REPOND_PLUS => Some(Accord::NeRepondPlus),
        _ => None,
    })
}

/// Le fil de la fenêtre de messages : rend la fenêtre, son fil et la boîte des demandes une fois
/// la fenêtre née.
fn demarrer(nom: &str) -> io::Result<(isize, JoinHandle<()>, Arc<Mutex<Boite>>)> {
    let boite = Arc::new(Mutex::new(Boite {
        demandes: Demandes::Attente(Vec::new()),
        fermee: false,
        occupee: false,
        pouls: None,
        arret: false,
    }));
    let (envoi, reception) = mpsc::channel();
    let fil = {
        let (classe, boite) = (classe(nom), boite.clone());
        thread::Builder::new()
            .name("recif-instance".into())
            .spawn(move || pomper(&classe, boite, &envoi))?
    };
    let fenetre = reception.recv().unwrap_or_else(|_| {
        Err(io::Error::other(
            "le fil de l'instance s'est arrêté avant sa fenêtre",
        ))
    });
    match fenetre {
        Ok(fenetre) => Ok((fenetre, fil, boite)),
        Err(e) => {
            let _ = fil.join();
            Err(e)
        }
    }
}

fn pomper(classe: &HSTRING, boite: Arc<Mutex<Boite>>, pret: &mpsc::Sender<io::Result<isize>>) {
    BOITE.with(|b| *b.borrow_mut() = Some(boite));
    match creer_fenetre(classe) {
        Ok(hwnd) => {
            let _ = pret.send(Ok(hwnd.0 as isize));
        }
        Err(e) => {
            let _ = pret.send(Err(e));
            return;
        }
    }
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` est une structure locale complète ; seuls les messages de ce fil.
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            0 => break,
            -1 => {
                signaler(format_args!(
                    "Fenêtre de l'instance arrêtée : {}",
                    io::Error::last_os_error()
                ));
                break;
            }
            // SAFETY: message reçu à l'instant, transmis tel quel.
            _ => unsafe {
                DispatchMessageW(&message);
            },
        }
    }
    BOITE.with(|b| b.borrow_mut().take());
}

fn creer_fenetre(classe: &HSTRING) -> io::Result<HWND> {
    // SAFETY: le module de l'exe, qui vit autant que le processus.
    let module = unsafe { GetModuleHandleW(None) }.map_err(erreur_io)?;
    let description = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(procedure),
        hInstance: module.into(),
        lpszClassName: PCWSTR(classe.as_ptr()),
        ..Default::default()
    };
    // SAFETY: structure complète ; Windows recopie le nom pendant l'appel.
    if unsafe { RegisterClassExW(&description) } == 0 {
        let erreur = windows::core::Error::from_thread();
        // Déjà inscrite par un récepteur précédent du même processus : elle sert telle quelle.
        if erreur.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(erreur_io(erreur));
        }
    }
    // SAFETY: classe inscrite pour ce module ; fenêtre de messages, sans menu.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            classe,
            classe,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        )
    }
    .map_err(erreur_io)
}

/// La demande portée par un `WM_COPYDATA`, si c'est une demande de Récif.
///
/// # Safety
/// `lparam` est celui d'un `WM_COPYDATA` en cours de traitement.
unsafe fn lire_demande(lparam: LPARAM) -> Lue {
    if lparam.0 == 0 {
        return Lue::Etrangere;
    }
    // SAFETY: pour WM_COPYDATA, lParam pointe un COPYDATASTRUCT valide pendant tout le message.
    let donnees = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
    let taille = donnees.cbData as usize;
    if donnees.dwData != SIGNATURE || donnees.lpData.is_null() || taille > TAILLE_MAX {
        return Lue::Etrangere;
    }
    // SAFETY: `cbData` octets lisibles à `lpData` pendant tout le message.
    let octets = unsafe { std::slice::from_raw_parts(donnees.lpData as *const u8, taille) };
    match serde_json::from_slice(octets) {
        Ok(demande) => Lue::Demande(demande),
        Err(e) => {
            // Un exe d'une autre version réessaie pendant des secondes : une seule ligne
            // au journal suffit.
            if !ILLISIBLE_SIGNALEE.swap(true, Ordering::Relaxed) {
                signaler(format_args!(
                    "Demande d'un autre lancement illisible (autre version de Récif ?) : {e}"
                ));
            }
            Lue::Illisible
        }
    }
}

/// Ce qu'un `WM_COPYDATA` portait.
#[derive(Debug, PartialEq, Eq)]
enum Lue {
    Demande(Demande),
    /// Pas de Récif (autre signature, trop gros, vide) : refusée sans un mot.
    Etrangere,
    /// De Récif, mais dans un format que cette version ne lit pas.
    Illisible,
}

/// Vrai une fois la première demande illisible signalée au journal.
static ILLISIBLE_SIGNALEE: AtomicBool = AtomicBool::new(false);

/// Remet la demande au rappel, ou la garde jusqu'à ce qu'il soit branché, et rend la réponse
/// du `WM_COPYDATA` : [`ACCEPTEE`] ; pour un arrêt pendant une opération, sans le remettre ni
/// le noter, [`APRES_SES_OPERATIONS`], ou [`NE_REPOND_PLUS`] si l'interface ne bat plus (R136,
/// R133) ; 0 si elle est refusée (porte fermée) ou perdue (rappel en panique). La demande
/// acceptée est datée ici, à sa réponse (voir [`Rappel`]). La boîte reste prise pendant le
/// rappel : la porte ne se ferme pas au milieu d'une remise.
fn remettre(demande: Demande) -> usize {
    let acceptee = Instant::now();
    let Some(boite) = BOITE.with(|b| b.borrow().clone()) else {
        return 0;
    };
    let mut boite = boite.lock().unwrap_or_else(PoisonError::into_inner);
    if boite.fermee {
        return 0;
    }
    if demande == Demande::Quitter && boite.occupee {
        let vit = boite
            .pouls
            .is_some_and(|pouls| pouls.elapsed() < FRAICHEUR_POULS);
        return if vit {
            APRES_SES_OPERATIONS
        } else {
            NE_REPOND_PLUS
        };
    }
    let remise = match &mut boite.demandes {
        Demandes::Attente(demandes) => {
            demandes.push((demande, acceptee));
            true
        }
        // Une panique ne traverse pas la procédure (elle arrêterait le processus).
        Demandes::Rappel(rappel) => {
            appeler("Rappel de l'instance", || rappel(demande, acceptee)).is_some()
        }
    };
    if remise { ACCEPTEE } else { 0 }
}

/// Vrai si le `Drop` du récepteur a demandé l'arrêt de la fenêtre de messages.
fn arret_demande() -> bool {
    BOITE.with(|b| {
        b.borrow()
            .as_ref()
            .is_some_and(|boite| boite.lock().unwrap_or_else(PoisonError::into_inner).arret)
    })
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            // SAFETY: arguments du WM_COPYDATA en cours.
            return match unsafe { lire_demande(lparam) } {
                Lue::Demande(demande) => LRESULT(remettre(demande) as isize),
                Lue::Illisible => LRESULT(INCOMPRISE as isize),
                Lue::Etrangere => LRESULT(0),
            };
        }
        // Posté par un autre que notre `Drop` : ignoré.
        ARRET if !arret_demande() => return LRESULT(0),
        ARRET => {
            // SAFETY: notre fenêtre, détruite sur son propre fil.
            if let Err(e) = unsafe { DestroyWindow(hwnd) } {
                signaler(format_args!("Fenêtre de l'instance non détruite : {e}"));
                // SAFETY: arrête quand même la pompe de ce fil.
                unsafe { PostQuitMessage(0) };
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            // SAFETY: arrête la pompe de ce fil.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: procédure par défaut, arguments reçus de Windows.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
