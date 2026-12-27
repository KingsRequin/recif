//! Un processus au service de Récif : sans fenêtre ni console, il n'hérite que de ses tubes, et
//! ne lui survit jamais, même tué net (R423). Windows le crée déjà dans un objet travail dont
//! nous tenons la seule poignée : quand elle se ferme, il le tue.

mod autonome;
mod milieu;
mod prise;
mod tube;

use std::ffi::{OsString, c_void};
use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::time::Duration;

use windows::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_CREATION_FLAGS,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::erreurs::erreur_io;
use crate::liste::vers_wide;
use crate::ouvrir::ligne_de_commande;
use crate::systeme::memoire_de;

pub use autonome::Autonome;
pub use prise::rompre;
use tube::{Tube, sans_attente, tube};

/// Le processus ; lâché, il est tué.
pub struct Enfant {
    processus: OwnedHandle,
    numero: u32,
    _travail: OwnedHandle,
}

/// Un enfant et les bouts de ses tubes : ce qu'il lit, ce qu'il écrit.
pub struct Lance {
    pub enfant: Enfant,
    pub entree: File,
    pub sortie: File,
}

/// Lance `programme` (son chemin complet) avec `arguments`.
pub fn lancer(programme: &Path, arguments: &[OsString]) -> io::Result<Lance> {
    lancer_borne(programme, arguments, None)
}

/// [`lancer`], sans que le processus puisse demander plus de `memoire` octets à Windows : au-delà, il n'en reçoit pas.
pub fn lancer_borne(
    programme: &Path,
    arguments: &[OsString],
    memoire: Option<usize>,
) -> io::Result<Lance> {
    creer(programme, arguments, memoire, tube()?, Reste::default())
}

/// [`lancer`], avec un troisième tube : ce que le processus écrit sur sa sortie d'erreur. À vider pendant qu'il vit, sur
/// un fil à part : plein, il le retiendrait.
///
/// Avec une `variable`, qui s'ajoute à son environnement, son entrée se lit aussi sans attendre (`ReadFileEx`), ce que ne permet pas
/// celle de [`lancer`] : c'est à la variable de le lui dire.
pub fn lancer_avec_erreurs(
    programme: &Path,
    arguments: &[OsString],
    variable: Option<(&str, &str)>,
) -> io::Result<(Lance, File)> {
    let (erreurs, a_ecrire) = tube()?;
    let reste = Reste {
        erreurs: Some(a_ecrire),
        milieu: variable.map(milieu::avec),
    };
    let entree = match variable {
        Some(_) => sans_attente()?,
        None => tube()?,
    };
    let lance = creer(programme, arguments, None, entree, reste)?;
    Ok((lance, erreurs.into()))
}

/// Ce que [`lancer`] ne donne pas.
#[derive(Default)]
struct Reste {
    /// Le bout de tube où le processus écrit ses erreurs ; sans lui, elles se perdent.
    erreurs: Option<OwnedHandle>,
    /// Ses variables d'environnement ; sans elles, les nôtres.
    milieu: Option<Vec<u16>>,
}

fn creer(
    programme: &Path,
    arguments: &[OsString],
    memoire: Option<usize>,
    (a_lire, entree): Tube,
    Reste { erreurs, milieu }: Reste,
) -> io::Result<Lance> {
    let (sortie, a_ecrire) = tube()?;
    let travail = objet_travail(memoire)?;
    let application = vers_wide(programme.as_os_str());
    let mut ligne = ligne_de_commande(programme.as_os_str(), arguments)?;
    let mut siens = vec![poignee(&a_lire), poignee(&a_ecrire)];
    siens.extend(erreurs.as_ref().map(poignee));
    for &sienne in &siens {
        // SAFETY: poignée à nous, vivante.
        unsafe { SetHandleInformation(sienne, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
            .map_err(erreur_io)?;
    }
    let travaux = [poignee(&travail)];
    let mut attributs = Attributs::nouveaux(2)?;
    attributs.poser(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &siens)?;
    attributs.poser(PROC_THREAD_ATTRIBUTE_JOB_LIST, &travaux)?;
    let demarrage = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: siens[0],
            hStdOutput: siens[1],
            hStdError: siens.get(2).copied().unwrap_or_default(),
            ..Default::default()
        },
        lpAttributeList: attributs.liste(),
    };
    let mut cree = PROCESS_INFORMATION::default();
    // SAFETY: chaînes terminées par 0 et vivantes pendant l'appel, `ligne` modifiable ;
    // `demarrage` est la structure étendue qu'annoncent sa taille et le drapeau, sa liste et les
    // poignées qu'elle nomme vivent jusqu'au retour, comme `milieu`, en UTF-16 et fini par deux zéros ; `cree` reçoit deux
    // poignées à nous.
    let (processus, _fil) = unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(ligne.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            milieu.as_ref().map(|milieu| milieu.as_ptr().cast()),
            PCWSTR::null(),
            (&raw const demarrage).cast::<STARTUPINFOW>(),
            &mut cree,
        )
        .map_err(erreur_io)?;
        (
            OwnedHandle::from_raw_handle(cree.hProcess.0),
            OwnedHandle::from_raw_handle(cree.hThread.0),
        )
    };
    Ok(Lance {
        enfant: Enfant {
            processus,
            numero: cree.dwProcessId,
            _travail: travail,
        },
        entree: entree.into(),
        sortie: sortie.into(),
    })
}

impl Enfant {
    pub fn numero(&self) -> u32 {
        self.numero
    }

    /// Le tue ; sans effet s'il est déjà fini.
    pub fn tuer(&self) {
        // SAFETY: poignée à nous, avec tous les droits.
        let _ = unsafe { TerminateProcess(poignee(&self.processus), 1) };
    }

    /// Vrai s'il est fini, de lui-même ou tué.
    pub fn fini(&self) -> bool {
        // SAFETY: poignée à nous ; l'attente est nulle.
        unsafe { WaitForSingleObject(poignee(&self.processus), 0) == WAIT_OBJECT_0 }
    }

    /// Son code de fin, attendu au plus `attente` ; aucun s'il vit encore.
    pub fn code_de_fin(&self, attente: Duration) -> Option<u32> {
        code_de_fin(&self.processus, attente)
    }

    /// Sa mémoire privée, en octets.
    pub fn memoire(&self) -> Option<u64> {
        memoire_de(poignee(&self.processus))
    }
}

fn code_de_fin(processus: &OwnedHandle, attente: Duration) -> Option<u32> {
    let attente = u32::try_from(attente.as_millis()).unwrap_or(u32::MAX - 1);
    let mut code = 0;
    // SAFETY: poignée à nous, avec tous les droits ; `code` est local.
    unsafe {
        if WaitForSingleObject(poignee(processus), attente) != WAIT_OBJECT_0 {
            return None;
        }
        GetExitCodeProcess(poignee(processus), &mut code).ok()?;
    }
    Some(code)
}

fn poignee(a_nous: &OwnedHandle) -> HANDLE {
    HANDLE(a_nous.as_raw_handle())
}

/// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` : seuls ses drapeaux et la mémoire de chaque processus
/// (la première des quatre) servent ici.
#[repr(C)]
#[derive(Default)]
struct Limites {
    temps: [i64; 2],
    drapeaux: u32,
    memoire_de_travail: [usize; 2],
    processus: u32,
    affinite: usize,
    priorites: [u32; 2],
    entrees_sorties: [u64; 6],
    memoire: [usize; 4],
}

/// Un objet travail qui tue ses processus quand sa dernière poignée se ferme, et borne la `memoire` de chacun.
fn objet_travail(memoire: Option<usize>) -> io::Result<OwnedHandle> {
    // Comme pour `tube` : `Win32_System_JobObjects` recompilerait Slint.
    windows::core::link!("kernel32.dll" "system" fn CreateJobObjectW(securite: *const c_void, nom: *const u16) -> *mut c_void);
    windows::core::link!("kernel32.dll" "system" fn SetInformationJobObject(travail: *mut c_void, classe: i32, valeur: *const c_void, taille: u32) -> BOOL);
    const LIMITES_ETENDUES: i32 = 9;
    const TUER_A_LA_FERMETURE: u32 = 0x2000;
    const BORNER_LA_MEMOIRE: u32 = 0x100;
    let bornee = memoire.map_or(0, |_| BORNER_LA_MEMOIRE);
    let limites = Limites {
        drapeaux: TUER_A_LA_FERMETURE | bornee,
        memoire: [memoire.unwrap_or(0), 0, 0, 0],
        ..Default::default()
    };
    // SAFETY: sans nom ni sécurité ; la poignée rendue est à nous, vérifiée non nulle ; `limites`
    // a la forme et la taille de la structure de sa classe.
    unsafe {
        let travail = CreateJobObjectW(ptr::null(), ptr::null());
        if travail.is_null() {
            return Err(io::Error::last_os_error());
        }
        let travail = OwnedHandle::from_raw_handle(travail);
        SetInformationJobObject(
            travail.as_raw_handle(),
            LIMITES_ETENDUES,
            (&raw const limites).cast(),
            size_of::<Limites>() as u32,
        )
        .ok()
        .map_err(erreur_io)?;
        Ok(travail)
    }
}

/// La liste d'attributs d'un processus à créer.
struct Attributs {
    /// Alignée comme un pointeur.
    place: Vec<usize>,
}

impl Attributs {
    fn nouveaux(nombre: u32) -> io::Result<Self> {
        let mut octets = 0;
        // SAFETY: sans liste, l'appel rend la taille voulue, et l'erreur qui le dit.
        let _ = unsafe { InitializeProcThreadAttributeList(None, nombre, None, &mut octets) };
        let mut place = vec![0_usize; octets.div_ceil(size_of::<usize>())];
        let liste = LPPROC_THREAD_ATTRIBUTE_LIST(place.as_mut_ptr().cast());
        // SAFETY: la place a la taille que Windows vient de demander.
        unsafe { InitializeProcThreadAttributeList(Some(liste), nombre, None, &mut octets) }
            .map_err(erreur_io)?;
        Ok(Self { place })
    }

    fn liste(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.place.as_mut_ptr().cast())
    }

    /// Pose `poignees` sous `attribut` ; elles doivent vivre jusqu'à la création du processus.
    fn poser(&mut self, attribut: u32, poignees: &[HANDLE]) -> io::Result<()> {
        // SAFETY: liste initialisée ; la valeur est un tableau de poignées de la taille donnée,
        // que l'appelant garde.
        unsafe {
            UpdateProcThreadAttribute(
                self.liste(),
                0,
                attribut as usize,
                Some(poignees.as_ptr().cast()),
                size_of_val(poignees),
                None,
                None,
            )
        }
        .map_err(erreur_io)
    }
}

impl Drop for Attributs {
    fn drop(&mut self) {
        // SAFETY: liste initialisée par `nouveaux`, détruite une fois.
        unsafe { DeleteProcThreadAttributeList(self.liste()) }
    }
}

#[cfg(test)]
mod tests;
