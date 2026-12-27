//! L'API client de mpv (2.x), déclarée à la main d'après `client.h` et chargée à la demande (R274) :
//! les quelques fonctions dont le lecteur se sert. Ses événements se lisent dans
//! `ffi/evenements.rs`. Tout ce qui touche à un pointeur de mpv reste dans ces deux fichiers.

mod evenements;

use std::error::Error;
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_ulong, c_void};
use std::io;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, PoisonError};

use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library,
};

use super::options::DE_LUA;
use super::suivi::Signal;
use super::{ModeLecture, Refus};
use evenements::{Evenement, FORMAT_DRAPEAU, FORMAT_REEL, accroche, traduire};

/// La version majeure de l'API pour laquelle ces déclarations sont écrites.
const API_MAJEURE: c_ulong = 2;

const FORMAT_CHAINE: c_int = 1;

/// Trop de réponses attendent d'être lues : l'ordre n'est pas parti.
pub(super) const FILE_PLEINE: c_int = -1;
/// Un argument que mpv ne peut pas recevoir : un texte qui contient un zéro.
const ARGUMENT_FAUX: c_int = -4;
/// Une option que cette version de mpv n'a pas (`MPV_ERROR_OPTION_NOT_FOUND`).
const OPTION_INCONNUE: c_int = -5;

/// Un `mpv_handle`, opaque.
#[repr(C)]
struct Contexte {
    _prive: [u8; 0],
}

/// Les fonctions de la DLL. La bibliothèque n'est jamais déchargée : ses fils et ceux des pilotes
/// graphiques peuvent finir après `mpv_terminate_destroy`.
struct Api {
    creer: unsafe extern "C" fn() -> *mut Contexte,
    option: unsafe extern "C" fn(*mut Contexte, *const c_char, *const c_char) -> c_int,
    initialiser: unsafe extern "C" fn(*mut Contexte) -> c_int,
    commander: unsafe extern "C" fn(*mut Contexte, u64, *const *const c_char) -> c_int,
    regler: unsafe extern "C" fn(*mut Contexte, u64, *const c_char, c_int, *const c_void) -> c_int,
    observer: unsafe extern "C" fn(*mut Contexte, u64, *const c_char, c_int) -> c_int,
    ne_plus_observer: unsafe extern "C" fn(*mut Contexte, u64) -> c_int,
    attendre: unsafe extern "C" fn(*mut Contexte, c_double) -> *const Evenement,
    reveiller: unsafe extern "C" fn(*mut Contexte),
    detruire: unsafe extern "C" fn(*mut Contexte),
    erreur: unsafe extern "C" fn(c_int) -> *const c_char,
    accrocher: unsafe extern "C" fn(*mut Contexte, u64, *const c_char, c_int) -> c_int,
    reprendre: unsafe extern "C" fn(*mut Contexte, u64) -> c_int,
    lire: unsafe extern "C" fn(*mut Contexte, *const c_char) -> *mut c_char,
    liberer: unsafe extern "C" fn(*mut c_void),
}

/// Charge `dll`, une seule fois par chemin ; un échec n'est pas retenu, la DLL peut arriver plus
/// tard. Le verrou couvre le chargement : deux ouvriers ne le font pas ensemble.
fn api(dll: &Path) -> Result<&'static Api, Refus> {
    static CHARGEES: Mutex<Vec<(PathBuf, &'static Api)>> = Mutex::new(Vec::new());
    let mut chargees = CHARGEES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, api)) = chargees.iter().find(|(chemin, _)| chemin == dll) {
        return Ok(api);
    }
    let api: &'static Api = Box::leak(Box::new(charger(dll)?));
    chargees.push((dll.to_path_buf(), api));
    Ok(api)
}

/// La DLL par son chemin absolu, ses dépendances (dont `vulkan-1.dll`) dans son dossier ou dans
/// System32 seulement : ni le dossier courant ni le PATH. `libloading` tait les boîtes d'erreur de
/// Windows (`SEM_FAILCRITICALERRORS`) pendant le chargement.
fn charger(dll: &Path) -> Result<Api, Refus> {
    if !dll.is_absolute() {
        return Err(Refus::absent("la DLL de mpv n'a pas de chemin absolu"));
    }
    // SAFETY: le code d'initialisation de la DLL s'exécute ; c'est celle que Récif installe, à côté
    // de lui, ou celle que `RECIF_MPV` nomme.
    let bibliotheque = unsafe {
        Library::load_with_flags(
            dll,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map_err(|e| {
        Refus::absent(format!(
            "la DLL de mpv ne se charge pas ({})",
            de_windows(&e)
        ))
    })?;
    /// La fonction `$nom`, du type que le contexte attend.
    macro_rules! fonction {
        ($nom:literal) => {
            // SAFETY: les types sont ceux de `client.h` pour l'API 2.x, vérifiée ci-dessous avant
            // tout autre appel ; la bibliothèque reste chargée jusqu'à la fin du processus.
            *unsafe { bibliotheque.get($nom.to_bytes_with_nul()) }.map_err(|_| {
                Refus::absent(format!("la DLL de mpv n'a pas la fonction {:?}", $nom))
            })?
        };
    }
    let version: unsafe extern "C" fn() -> c_ulong = fonction!(c"mpv_client_api_version");
    // SAFETY: simple lecture, permise à tout moment.
    let version = unsafe { version() };
    let (majeure, mineure) = (version >> 16, version & 0xFFFF);
    if majeure != API_MAJEURE {
        return Err(Refus::absent(format!(
            "la DLL de mpv parle la version {majeure}.{mineure} de son API, et non la {API_MAJEURE}"
        )));
    }
    let api = Api {
        creer: fonction!(c"mpv_create"),
        option: fonction!(c"mpv_set_option_string"),
        initialiser: fonction!(c"mpv_initialize"),
        commander: fonction!(c"mpv_command_async"),
        regler: fonction!(c"mpv_set_property_async"),
        observer: fonction!(c"mpv_observe_property"),
        ne_plus_observer: fonction!(c"mpv_unobserve_property"),
        attendre: fonction!(c"mpv_wait_event"),
        reveiller: fonction!(c"mpv_wakeup"),
        detruire: fonction!(c"mpv_terminate_destroy"),
        erreur: fonction!(c"mpv_error_string"),
        accrocher: fonction!(c"mpv_hook_add"),
        reprendre: fonction!(c"mpv_hook_continue"),
        lire: fonction!(c"mpv_get_property_string"),
        liberer: fonction!(c"mpv_free"),
    };
    std::mem::forget(bibliotheque);
    Ok(api)
}

/// Une instance de mpv démarrée.
pub(super) struct Instance {
    api: &'static Api,
    contexte: *mut Contexte,
}

// SAFETY: l'API client de mpv s'appelle de n'importe quel fil, sauf `mpv_wait_event`, réservé à un
// seul à la fois : seul le fil des événements du lecteur appelle `attendre`.
unsafe impl Send for Instance {}
// SAFETY: comme ci-dessus.
unsafe impl Sync for Instance {}

impl Instance {
    /// Crée et initialise une instance. Une option refusée arrête tout : chacune compte pour ce que
    /// mpv n'a pas le droit de faire, et une option ignorée ne se verrait pas. Sauf celles de Lua, qu'une
    /// version sans Lua n'a pas : il n'y a alors rien à interdire.
    pub(super) fn demarrer(dll: &Path, options: &[(&str, String)]) -> Result<Self, Refus> {
        let api = api(dll)?;
        // SAFETY: création sans argument ; `LC_NUMERIC` est « C », que Rust ne change pas.
        let contexte = unsafe { (api.creer)() };
        if contexte.is_null() {
            return Err(Refus::illisible("mpv ne crée pas d'instance"));
        }
        // Détruite par `Drop` si la suite échoue.
        let instance = Self { api, contexte };
        for (nom, valeur) in options {
            match instance.poser(nom, valeur) {
                Err(OPTION_INCONNUE) if DE_LUA.contains(nom) => {}
                Err(code) => {
                    let cause = instance.dire_l_erreur(code);
                    let cause = format!("mpv refuse l'option {nom} ({cause})");
                    return Err(Refus::illisible(cause));
                }
                Ok(()) => {}
            }
        }
        // SAFETY: contexte vivant, initialisé une seule fois.
        reussi(unsafe { (api.initialiser)(contexte) }).map_err(|code| {
            let cause = instance.dire_l_erreur(code);
            Refus::illisible(format!("mpv ne démarre pas ({cause})"))
        })?;
        // Avant d'essayer les pistes d'un fichier ouvert, mpv attend qu'elles aient été regardées : un
        // échec ne dit plus ce qu'il y avait.
        // SAFETY: contexte vivant, nom statique.
        reussi(unsafe { (api.accrocher)(contexte, 0, c"on_preloaded".as_ptr(), 0) }).map_err(
            |code| {
                let cause = instance.dire_l_erreur(code);
                Refus::illisible(format!("mpv refuse d'attendre aux pistes ({cause})"))
            },
        )?;
        Ok(instance)
    }

    fn poser(&self, nom: &str, valeur: &str) -> Result<(), c_int> {
        let (nom, valeur) = (chaine(nom)?, chaine(valeur)?);
        // SAFETY: contexte vivant, chaînes terminées par un zéro, copiées par mpv.
        reussi(unsafe { (self.api.option)(self.contexte, nom.as_ptr(), valeur.as_ptr()) })
    }

    /// Ce que mpv dit de son erreur `code`, avec ce code.
    pub(super) fn dire_l_erreur(&self, code: c_int) -> String {
        // SAFETY: mpv rend une chaîne à lui, statique, quel que soit le code.
        let texte = unsafe { CStr::from_ptr((self.api.erreur)(code)) };
        format!("{}, {code}", texte.to_string_lossy())
    }

    /// Envoie la commande `mots` sans l'attendre ; sa réponse portera `reponse_a` (0 : personne ne
    /// la regarde).
    pub(super) fn commander(&self, reponse_a: u64, mots: &[&str]) -> Result<(), c_int> {
        let mots = mots
            .iter()
            .map(|mot| chaine(mot))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pointeurs: Vec<*const c_char> = mots.iter().map(|mot| mot.as_ptr()).collect();
        pointeurs.push(ptr::null());
        // SAFETY: tableau de chaînes terminé par un pointeur nul, copié par mpv avant son retour.
        reussi(unsafe { (self.api.commander)(self.contexte, reponse_a, pointeurs.as_ptr()) })
    }

    /// Pose une propriété sans l'attendre.
    pub(super) fn regler(&self, nom: &str, valeur: &str) -> Result<(), c_int> {
        let (nom, valeur) = (chaine(nom)?, chaine(valeur)?);
        let pointeur = valeur.as_ptr();
        // SAFETY: au format chaîne, mpv lit un `char *` par le pointeur donné, et copie la chaîne
        // avant son retour.
        reussi(unsafe {
            (self.api.regler)(
                self.contexte,
                0,
                nom.as_ptr(),
                FORMAT_CHAINE,
                (&raw const pointeur).cast(),
            )
        })
    }

    /// Observe la position, la durée, la pause et la fin au nom du chargement `chargement` : mpv dit
    /// tout de suite leur valeur, puis chaque changement, avec ce numéro.
    pub(super) fn observer(&self, chargement: u64) {
        for (nom, format) in [
            (c"duration", FORMAT_REEL),
            (c"time-pos", FORMAT_REEL),
            (c"pause", FORMAT_DRAPEAU),
            (c"eof-reached", FORMAT_DRAPEAU),
        ] {
            // SAFETY: contexte vivant, nom statique.
            unsafe { (self.api.observer)(self.contexte, chargement, nom.as_ptr(), format) };
        }
    }

    /// Le chargement `chargement` ne s'observe plus : mpv ne dit plus rien en son nom.
    pub(super) fn ne_plus_observer(&self, chargement: u64) {
        // SAFETY: contexte vivant.
        unsafe { (self.api.ne_plus_observer)(self.contexte, chargement) };
    }

    /// Le prochain signal de mpv, ou `None` pour un événement qui ne sert pas ou un réveil. À
    /// n'appeler que d'un fil. Attend sans limite. `mode` est celui de l'instance.
    pub(super) fn attendre(&self, mode: ModeLecture) -> Option<Signal> {
        // SAFETY: un seul fil appelle `mpv_wait_event` ; l'événement rendu, jamais nul, vit jusqu'à
        // l'appel suivant, et ni `accroche` ni `traduire` n'en gardent rien.
        unsafe {
            let evenement = &*(self.api.attendre)(self.contexte, -1.0);
            let Some(numero) = accroche(evenement) else {
                return traduire(evenement);
            };
            let a_lire = self.a_une_piste(mode);
            (self.api.reprendre)(self.contexte, numero);
            Some(Signal::Pistes { a_lire })
        }
    }

    /// Vrai si le fichier ouvert a une piste de `mode` ; une pochette n'en est pas une.
    fn a_une_piste(&self, mode: ModeLecture) -> bool {
        let genre = match mode {
            ModeLecture::Video => "video",
            ModeLecture::Son => "audio",
        };
        let lue = |nom: String| self.lire(&CString::new(nom).ok()?);
        let nombre = lue("track-list/count".into()).and_then(|n| n.parse().ok());
        (0..nombre.unwrap_or(0_u32)).any(|i| {
            lue(format!("track-list/{i}/type")).as_deref() == Some(genre)
                && lue(format!("track-list/{i}/albumart")).as_deref() != Some("yes")
        })
    }

    /// Fait rendre la main à [`Instance::attendre`].
    pub(super) fn reveiller(&self) {
        // SAFETY: permis de tout fil sur un contexte vivant.
        unsafe { (self.api.reveiller)(self.contexte) };
    }

    /// La propriété `nom`, en toutes lettres. Attend le cœur de mpv : aux pistes, où il ne fait rien
    /// d'autre, et dans les essais.
    pub(super) fn lire(&self, nom: &CStr) -> Option<String> {
        // SAFETY: contexte vivant ; la chaîne rendue est à nous, et rendue à mpv.
        unsafe {
            let valeur = (self.api.lire)(self.contexte, nom.as_ptr());
            if valeur.is_null() {
                return None;
            }
            let texte = CStr::from_ptr(valeur).to_string_lossy().into_owned();
            (self.api.liberer)(valeur.cast());
            Some(texte)
        }
    }
}

impl Drop for Instance {
    /// Arrête la lecture et attend la fin de l'instance.
    fn drop(&mut self) {
        // SAFETY: contexte vivant, que plus personne n'emploie ensuite.
        unsafe { (self.api.detruire)(self.contexte) };
    }
}

/// La cause de Windows, son code compris, sans le chemin de la DLL.
fn de_windows(erreur: &libloading::Error) -> String {
    match erreur
        .source()
        .and_then(<dyn Error>::downcast_ref::<io::Error>)
    {
        Some(cause) => cause.to_string(),
        None => erreur.to_string(),
    }
}

fn chaine(texte: &str) -> Result<CString, c_int> {
    CString::new(texte).map_err(|_| ARGUMENT_FAUX)
}

fn reussi(code: c_int) -> Result<(), c_int> {
    if code < 0 { Err(code) } else { Ok(()) }
}
