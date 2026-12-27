//! La coquille : le fil où s'ouvrent les feuilles des propriétés que Récif demande, hors du fil
//! de l'interface (R62, R173). « Ouvrir avec » a chaque fois son propre fil (R173).
//!
//! La coquille est un fil STA (OLE) nommé « recif-coquille », avec sa boucle de messages. Il
//! naît à la première demande, pour ne rien coûter tant qu'on ne s'en sert pas, puis vit jusqu'à
//! la fin du processus. Il ne retient ni `--quit` ni la fin de la session : une feuille ouverte
//! se ferme avec Récif. Si sa boucle s'arrête quand même (un `WM_QUIT` posté par une extension
//! du shell), tout ce qui attend reçoit une erreur, et la demande suivante fait naître une autre
//! coquille.
//!
//! Les demandes attendent dans une file ; un message du fil (`WM_APP`) réveille la boucle, et un
//! réveil impossible rend aussitôt une erreur à sa demande. Les feuilles des propriétés sont non
//! modales : la boucle tourne pour qu'elles vivent (l'objet de données de plusieurs éléments est
//! né dans l'appartement de la coquille). « Ouvrir avec », modal, garderait la coquille dans sa
//! boucle tant qu'il est ouvert : chaque boîte a donc son fil STA, et la coquille reste libre
//! pour les feuilles. Ce fil pompe encore ses messages dix secondes après la boîte, le temps
//! que le shell y finisse de lancer l'appli choisie (DDE), puis meurt (R180).
//!
//! Chaque demande rend une seule issue, même si elle panique (`incidents::intercepter`, R135) ;
//! ses erreurs vont au journal avec leur cible, sauf un élément parti, que l'appelant dit
//! lui-même. En essai, rien ne s'ouvre : le garde-fou des lancements panique juste avant chaque
//! appel au shell.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use recif_core::sans_nom;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Shell::{
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SHMultiFileProperties, SHOP_FILEPATH,
    SHObjectProperties, SHOpenWithDialog,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GA_ROOT, GetAncestor, GetClassNameW, GetMessageW, GetWindowThreadProcessId,
    IsDialogMessageW, IsWindow, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_NOREMOVE,
    PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT, TranslateMessage, WM_APP, WM_QUIT,
};
use windows::core::PCWSTR;

use crate::com::OleSta;
use crate::donnees::donnees_du_shell;
use crate::incidents::{intercepter, signaler};
use crate::liste::vers_wide;
#[cfg(any(test, feature = "garde-essais"))]
use crate::ouvrir::garde_des_lancements;
use crate::ouvrir::{
    chemin_absent, chemin_pour_le_shell, exiger_present, nom_change, sans_annulation,
};

mod choisir;

pub use choisir::{AChoisir, Boite, Choisi, choisir};

/// Ce qui reçoit l'issue d'une demande, sur le fil qui l'a faite (ou sur celui qui demande, si
/// ce fil n'a pas pu naître ou être réveillé). Une boîte fermée sans rien choisir rend `Ok`.
pub type Reponse = Box<dyn FnOnce(io::Result<()>) + Send>;

/// Le travail d'une demande.
type Travail = Box<dyn FnOnce() -> io::Result<()> + Send>;

/// Le message du fil qui réveille la boucle : une demande attend dans la file.
const WM_DEMANDE: u32 = WM_APP;

/// Le temps pendant lequel le fil d'une boîte « Ouvrir avec » pompe encore ses messages après
/// elle (R180) : le shell peut y finir le lancement de l'appli choisie (DDE, ShellExecute
/// asynchrone).
const GRACE_APRES_LA_BOITE: Duration = Duration::from_secs(10);

/// Une demande : son nom pour le journal, avec sa cible, ce qu'elle fait, et son issue.
struct Demande {
    quoi: String,
    travail: Travail,
    reponse: Reponse,
}

impl Demande {
    fn nouvelle(
        quoi: String,
        travail: impl FnOnce() -> io::Result<()> + Send + 'static,
        reponse: Reponse,
    ) -> Self {
        Self {
            quoi,
            travail: Box::new(travail),
            reponse,
        }
    }
}

/// L'état partagé avec une coquille : la file des demandes, et son fil une fois sa file de
/// messages créée (avant, rien ne peut lui être posté ; elle relit la file en naissant).
struct Etat {
    demandes: VecDeque<Demande>,
    nee: bool,
    fil: Option<u32>,
}

impl Etat {
    /// Avant la naissance de la coquille, ou après sa fin.
    const AVANT: Etat = Etat {
        demandes: VecDeque::new(),
        nee: false,
        fil: None,
    };
}

/// Une coquille : son état, sous verrou. Celle de Récif est [`COQUILLE`] ; un essai peut avoir
/// la sienne.
type Coquille = Mutex<Etat>;

static COQUILLE: Coquille = Mutex::new(Etat::AVANT);

fn verrou(coquille: &Coquille) -> MutexGuard<'_, Etat> {
    coquille.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ouvre la feuille des propriétés de `chemins`, à côté de la fenêtre `proprietaire` (un HWND)
/// : celle de Windows pour un seul élément (`SHObjectProperties`), la feuille commune pour
/// plusieurs (`SHMultiFileProperties`, qui ne prend pas de propriétaire). Rend aussitôt ;
/// `reponse` dit si la feuille s'est ouverte. Sans élément, rien ne s'ouvre et l'issue est une
/// erreur.
pub fn proprietes(chemins: Vec<PathBuf>, proprietaire: Option<isize>, reponse: Reponse) {
    let quoi = match chemins.as_slice() {
        [] => "Propriétés sans élément".to_owned(),
        _ => format!("Propriétés ({})", sans_nom::elements(&chemins)),
    };
    demander(
        &COQUILLE,
        Demande::nouvelle(
            quoi,
            move || montrer_les_proprietes(&chemins, proprietaire),
            reponse,
        ),
    );
}

/// Ouvre la boîte « Ouvrir avec » de `chemin`, au-dessus de la fenêtre `proprietaire` (R174),
/// sur un fil à elle ; l'appli choisie l'ouvre aussitôt. Rend aussitôt ; `reponse` reçoit
/// l'issue quand la boîte se ferme.
pub fn ouvrir_avec(chemin: PathBuf, proprietaire: Option<isize>, reponse: Reponse) {
    let quoi = format!("« Ouvrir avec » ({})", sans_nom::fichier(&chemin));
    a_part(
        "recif-ouvrir-avec",
        GRACE_APRES_LA_BOITE,
        Demande::nouvelle(
            quoi,
            move || ouvrir_la_boite(&chemin, proprietaire),
            reponse,
        ),
    );
}

/// Met `demande` dans la file de `coquille`, qui naît s'il le faut, et la réveille. Si son fil
/// ne peut pas naître, ou pas être réveillé, l'issue est rendue tout de suite, sur ce fil : la
/// demande ne reste jamais dans une file que personne ne lira.
fn demander(coquille: &'static Coquille, demande: Demande) {
    let mut etat = verrou(coquille);
    if !etat.nee {
        let naissance = thread::Builder::new()
            .name("recif-coquille".into())
            .spawn(move || boucle(coquille));
        if let Err(e) = naissance {
            drop(etat);
            refuser(
                demande,
                format_args!("la coquille de Récif n'a pas pu naître ({e})"),
            );
            return;
        }
        etat.nee = true;
    }
    let fil = etat.fil;
    etat.demandes.push_back(demande);
    // Sans fil connu, la coquille naît : elle lira la file une fois sa file de messages créée.
    let Some(fil) = fil else {
        return;
    };
    // SAFETY: simple message posté au fil que l'état nomme ; sa fin l'efface avant de mourir,
    // et le verrou tenu ici l'en empêche entre-temps.
    if let Err(e) = unsafe { PostThreadMessageW(fil, WM_DEMANDE, WPARAM(0), LPARAM(0)) } {
        // Le verrou est tenu depuis l'ajout : la dernière demande de la file est celle-ci.
        let demande = etat.demandes.pop_back();
        drop(etat);
        if let Some(demande) = demande {
            refuser(
                demande,
                format_args!("la coquille de Récif n'a pas pu être réveillée ({e})"),
            );
        }
    }
}

/// Rend une erreur à `demande` sans la faire, et le dit au journal avec sa cible.
fn refuser(demande: Demande, raison: impl Display) {
    let Demande { quoi, reponse, .. } = demande;
    let raison = raison.to_string();
    signaler(format_args!("{quoi} : {raison}"));
    let _ = intercepter(&quoi, move || reponse(Err(io::Error::other(raison))));
}

/// Le corps d'une coquille : OLE en STA, sa file de messages, puis la boucle, jusqu'à la fin du
/// processus, sauf `WM_QUIT` ou erreur de `GetMessageW` ([`Fin`]).
fn boucle(coquille: &'static Coquille) {
    // Déclarée la première, la fin passe la dernière, après OLE, même sur une panique.
    let mut fin = Fin {
        coquille,
        raison: "arrêt imprévu".into(),
    };
    let _ole = OleSta::initialiser()
        .inspect_err(|e| signaler(format_args!("Coquille : OLE non initialisé : {e}")));
    let mut message = MSG::default();
    // SAFETY: crée la file de messages du fil (aucun message n'est retiré).
    let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
    // SAFETY: simple lecture.
    verrou(coquille).fil = Some(unsafe { GetCurrentThreadId() });
    loop {
        faire_les_demandes(coquille);
        // SAFETY: `message` est à nous ; 0 (WM_QUIT) ou -1 (erreur) arrêtent la boucle.
        let lu = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if lu.0 == 0 || lu.0 == -1 {
            fin.raison = if lu.0 == 0 {
                "WM_QUIT".to_owned()
            } else {
                io::Error::last_os_error().to_string()
            };
            signaler(format_args!(
                "Coquille : sa boucle s'arrête ({})",
                fin.raison
            ));
            return;
        }
        if message.hwnd.is_invalid() && message.message == WM_DEMANDE {
            continue;
        }
        if !boite_de_dialogue(&message) {
            // SAFETY: message tout juste lu par GetMessageW.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

/// La fin d'une coquille, même par une panique : son état redevient celui d'avant sa naissance
/// (rien n'est plus posté à ce fil, et la demande suivante fera naître une autre coquille),
/// puis tout ce qui attendait encore reçoit une erreur.
struct Fin {
    coquille: &'static Coquille,
    raison: String,
}

impl Drop for Fin {
    fn drop(&mut self) {
        let restantes = {
            let mut etat = verrou(self.coquille);
            etat.nee = false;
            etat.fil = None;
            std::mem::take(&mut etat.demandes)
        };
        for demande in restantes {
            refuser(
                demande,
                format_args!("la coquille de Récif s'est arrêtée ({})", self.raison),
            );
        }
    }
}

/// Fait les demandes de la file, dans l'ordre, jusqu'à ce qu'elle soit vide.
fn faire_les_demandes(coquille: &Coquille) {
    loop {
        let demandes = std::mem::take(&mut verrou(coquille).demandes);
        if demandes.is_empty() {
            return;
        }
        for demande in demandes {
            faire(demande);
        }
    }
}

/// Fait une demande et rend son issue, une seule fois, même si le travail ou la réponse
/// paniquent : la panique est signalée, l'issue dit l'erreur interne, le fil continue.
fn faire(demande: Demande) {
    let Demande {
        quoi,
        travail,
        reponse,
    } = demande;
    let issue = match intercepter(&quoi, travail) {
        Ok(Err(e)) if chemin_absent(&e).is_none() && nom_change(&e).is_none() => {
            signaler(format_args!("{quoi} : {e}"));
            Err(e)
        }
        Ok(issue) => issue,
        // Déjà signalée par `intercepter`.
        Err(message) => Err(io::Error::other(format!(
            "erreur interne de Récif : {message}"
        ))),
    };
    let _ = intercepter(&quoi, move || reponse(issue));
}

/// Fait `demande` sur un fil STA à elle, nommé `nom` : « Ouvrir avec », modal, ne retient ainsi
/// ni la coquille ni une autre boîte. L'issue rendue, le fil pompe encore ses messages pendant
/// `grace` (ce que le shell a laissé à finir sur lui), puis meurt ; il ne retient ni `--quit`
/// ni la fin de la session. S'il ne peut pas naître, l'issue est rendue tout de suite, sur le
/// fil appelant. Rend le fil né, qu'un essai peut attendre.
fn a_part(nom: &str, grace: Duration, demande: Demande) -> Option<JoinHandle<()>> {
    // La demande passe au fil par une case : s'il ne naît pas, elle y est encore.
    let case = Arc::new(Mutex::new(Some(demande)));
    let pour_le_fil = Arc::clone(&case);
    let nom_du_fil = nom.to_owned();
    let naissance = thread::Builder::new().name(nom.to_owned()).spawn(move || {
        let _ole = OleSta::initialiser()
            .inspect_err(|e| signaler(format_args!("Fil {nom_du_fil} : OLE non initialisé : {e}")));
        if let Some(demande) = prendre(&pour_le_fil) {
            faire(demande);
        }
        pomper_jusqu_a(Instant::now().checked_add(grace));
    });
    match naissance {
        Ok(fil) => Some(fil),
        Err(e) => {
            if let Some(demande) = prendre(&case) {
                refuser(demande, format_args!("son fil n'a pas pu naître ({e})"));
            }
            None
        }
    }
}

/// La demande de la case, si elle y est encore.
fn prendre(case: &Mutex<Option<Demande>>) -> Option<Demande> {
    case.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// Pompe les messages du fil jusqu'à `echeance` (aucune : sans fin), ou jusqu'à un `WM_QUIT`.
/// Ce qui est déjà dans la file est distribué, même l'échéance passée ; entre deux messages, le
/// fil dort.
fn pomper_jusqu_a(echeance: Option<Instant>) {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` est à nous ; chaque message retiré est distribué aussitôt.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_QUIT {
                return;
            }
            // SAFETY: message tout juste lu par PeekMessageW.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let reste = echeance.map_or(Duration::MAX, |e| {
            e.saturating_duration_since(Instant::now())
        });
        if reste.is_zero() {
            return;
        }
        // En millisecondes arrondies au-dessus (pas d'attente nulle dans la dernière), sous
        // INFINITE.
        let attente = u32::try_from(reste.as_nanos().div_ceil(1_000_000))
            .unwrap_or(u32::MAX)
            .min(u32::MAX - 1);
        // SAFETY: aucune poignée ; rend à l'arrivée d'un message, même déjà vu, ou à l'échéance.
        let _ =
            unsafe { MsgWaitForMultipleObjectsEx(None, attente, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}

/// Vrai si `message` va à une boîte de dialogue de la coquille, qui l'a pris (Tab, Entrée) : une
/// feuille non modale née sur ce fil en a besoin pour son clavier.
fn boite_de_dialogue(message: &MSG) -> bool {
    if message.hwnd.is_invalid() {
        return false;
    }
    // SAFETY: simples lectures sur une fenêtre de ce fil.
    let racine = unsafe { GetAncestor(message.hwnd, GA_ROOT) };
    if racine.is_invalid() {
        return false;
    }
    let mut classe = [0u16; 8];
    // SAFETY: tampon local, sa longueur passée avec lui.
    let n = unsafe { GetClassNameW(racine, &mut classe) } as usize;
    // « #32770 » : la classe des boîtes de dialogue.
    let boite: Vec<u16> = "#32770".encode_utf16().collect();
    // SAFETY: message tout juste lu, boîte de ce fil.
    classe[..n.min(classe.len())] == boite[..]
        && unsafe { IsDialogMessageW(racine, message) }.as_bool()
}

/// La fenêtre `proprietaire`, si elle existe encore et appartient à Récif ; sinon aucune. Une
/// demande faite plus tard (une fenêtre fermée entre-temps) ne prend pas pour propriétaire une
/// fenêtre détruite, ni celle d'un autre programme qui aurait repris sa poignée.
fn proprietaire_vivant(proprietaire: Option<isize>) -> Option<HWND> {
    let fenetre = HWND(proprietaire? as *mut c_void);
    let mut processus = 0;
    // SAFETY: simples lectures ; une poignée morte rend faux, ou 0 pour son processus.
    let a_nous = unsafe {
        IsWindow(Some(fenetre)).as_bool()
            && GetWindowThreadProcessId(fenetre, Some(&mut processus)) != 0
            && processus == GetCurrentProcessId()
    };
    a_nous.then_some(fenetre)
}

/// La feuille des propriétés (voir [`proprietes`]), sur la coquille.
fn montrer_les_proprietes(chemins: &[PathBuf], proprietaire: Option<isize>) -> io::Result<()> {
    if chemins.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "aucun élément pour la feuille des propriétés",
        ));
    }
    for chemin in chemins {
        exiger_present(chemin)?;
    }
    // Le chemin que le shell sait lire, comme pour « Ouvrir avec » : au-delà de MAX_PATH, ses
    // noms courts.
    let pour_le_shell: Vec<PathBuf> = chemins
        .iter()
        .map(|chemin| PathBuf::from(chemin_pour_le_shell(chemin)))
        .collect();
    if let [seul] = pour_le_shell.as_slice() {
        let nom = vers_wide(seul.as_os_str());
        #[cfg(any(test, feature = "garde-essais"))]
        garde_des_lancements(format_args!(
            "la feuille des propriétés de {}",
            seul.display()
        ));
        // SAFETY: chaîne terminée par 0, vivante pendant l'appel ; page par défaut.
        let ouverte = unsafe {
            SHObjectProperties(
                proprietaire_vivant(proprietaire),
                SHOP_FILEPATH,
                PCWSTR(nom.as_ptr()),
                PCWSTR::null(),
            )
        };
        return if ouverte.as_bool() {
            Ok(())
        } else {
            Err(io::Error::other(
                "Windows n'a pas ouvert la feuille des propriétés",
            ))
        };
    }
    let donnees = donnees_du_shell(&pour_le_shell)?;
    #[cfg(any(test, feature = "garde-essais"))]
    garde_des_lancements(format_args!(
        "la feuille des propriétés de {pour_le_shell:?}"
    ));
    // SAFETY: objet de données valide, né sur ce fil ; aucun drapeau.
    sans_annulation(unsafe { SHMultiFileProperties(&donnees, 0) })
}

/// La boîte « Ouvrir avec » (voir [`ouvrir_avec`]), modale, sur son fil.
fn ouvrir_la_boite(chemin: &Path, proprietaire: Option<isize>) -> io::Result<()> {
    exiger_present(chemin)?;
    // L'appli choisie reçoit ce chemin : au-delà de MAX_PATH, ses noms courts.
    let fichier = vers_wide(&chemin_pour_le_shell(chemin));
    let info = OPENASINFO {
        pcszFile: PCWSTR(fichier.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
    };
    #[cfg(any(test, feature = "garde-essais"))]
    garde_des_lancements(format_args!(
        "la boîte « Ouvrir avec » de {}",
        chemin.display()
    ));
    // SAFETY: `info` et sa chaîne vivent pendant l'appel, qui ne rend la main qu'à la fermeture.
    sans_annulation(unsafe { SHOpenWithDialog(proprietaire_vivant(proprietaire), &info) })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use windows::Win32::Foundation::TRUE;
    use windows::Win32::System::Com::{
        APTTYPE, APTTYPE_MAINSTA, APTTYPE_STA, APTTYPEQUALIFIER, CoGetApartmentType,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, EnumThreadWindows, GetDesktopWindow, HWND_MESSAGE,
        IsWindowVisible, SMTO_NORMAL, SendMessageTimeoutW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL,
    };
    use windows::core::{BOOL, w};

    use super::*;
    use crate::essais::jamais_au_premier_plan;
    use crate::incidents::signales;
    use crate::ouvrir::GARDE_FOU_DES_LANCEMENTS;

    /// Garde-fou contre un blocage seulement : la coquille répond en bien moins.
    const GARDE_FOU: Duration = Duration::from_secs(30);

    /// Une réponse qui envoie l'issue sur un canal.
    fn canal() -> (Reponse, Receiver<io::Result<()>>) {
        let (envoi, reception) = mpsc::channel();
        (Box::new(move |issue| envoi.send(issue).unwrap()), reception)
    }

    fn issue(reception: &Receiver<io::Result<()>>) -> io::Result<()> {
        reception
            .recv_timeout(GARDE_FOU)
            .expect("la coquille répond")
    }

    /// Une coquille à l'essai seul, hors de celle de Récif.
    fn nouvelle_coquille() -> &'static Coquille {
        Box::leak(Box::new(Mutex::new(Etat::AVANT)))
    }

    /// Attend que `condition` soit vraie (garde-fou contre un blocage).
    fn attendre(condition: impl Fn() -> bool) {
        let limite = Instant::now() + GARDE_FOU;
        while !condition() {
            assert!(Instant::now() < limite, "la condition n'est jamais venue");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Le fil qui fait un travail : son nom, s'il est en STA, son numéro.
    struct Fil {
        nom: Option<String>,
        sta: bool,
        numero: u32,
    }

    fn fil_courant() -> Fil {
        let (mut genre, mut precision) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
        // SAFETY: simples lectures dans des variables locales.
        unsafe { CoGetApartmentType(&mut genre, &mut precision) }.unwrap();
        Fil {
            nom: thread::current().name().map(str::to_owned),
            sta: matches!(genre, APTTYPE_STA | APTTYPE_MAINSTA),
            // SAFETY: simple lecture.
            numero: unsafe { GetCurrentThreadId() },
        }
    }

    /// Le fil où `coquille` fait ses demandes, sondé par une demande sans rien d'autre.
    fn sonder(coquille: &'static Coquille) -> Fil {
        let (envoi, sonde) = mpsc::channel();
        let (reponse, reception) = canal();
        demander(
            coquille,
            Demande::nouvelle(
                "Sonde".into(),
                move || {
                    envoi.send(fil_courant()).unwrap();
                    Ok(())
                },
                reponse,
            ),
        );
        issue(&reception).unwrap();
        sonde.try_recv().unwrap()
    }

    /// Les fenêtres visibles du fil `fil`.
    fn fenetres_visibles(fil: u32) -> usize {
        unsafe extern "system" fn compter(fenetre: HWND, compte: LPARAM) -> BOOL {
            // SAFETY: `compte` désigne le compteur de l'appelant, vivant pendant l'énumération.
            unsafe {
                if IsWindowVisible(fenetre).as_bool() {
                    *(compte.0 as *mut usize) += 1;
                }
            }
            TRUE
        }
        let mut compte = 0usize;
        // SAFETY: le rappel n'écrit que dans `compte`, vivant pendant l'appel.
        let _ = unsafe {
            EnumThreadWindows(
                fil,
                Some(compter),
                LPARAM(&mut compte as *mut usize as isize),
            )
        };
        compte
    }

    #[test]
    fn la_coquille_repond() {
        // Une demande vide : aucun élément, donc aucune feuille. Elle revient par son canal.
        let (reponse, reception) = canal();
        proprietes(Vec::new(), None, reponse);
        let erreur = issue(&reception).unwrap_err();
        assert_eq!(erreur.kind(), io::ErrorKind::InvalidInput, "rien à montrer");

        // Le travail se fait sur la coquille : un fil STA nommé, sans fenêtre visible.
        let fil = sonder(&COQUILLE);
        assert_eq!(fil.nom.as_deref(), Some("recif-coquille"));
        assert!(fil.sta, "la coquille est en STA");
        assert_eq!(fenetres_visibles(fil.numero), 0);
        jamais_au_premier_plan("la coquille");
    }

    #[test]
    fn un_nom_que_windows_change_n_ouvre_rien() {
        signales();
        let racine = tempfile::tempdir().unwrap();
        let voisin = racine.path().join("a.e8f31d");
        let change = racine.path().join("a.e8f31d.");
        for chemin in [&voisin, &change] {
            std::fs::write(crate::liste::chemin_etendu(chemin), "x").unwrap();
        }
        let (reponse, reception) = canal();
        ouvrir_avec(change.clone(), None, reponse);
        let boite = issue(&reception).unwrap_err();
        let (reponse, reception) = canal();
        proprietes(vec![voisin, change.clone()], None, reponse);
        let feuille = issue(&reception).unwrap_err();
        for erreur in [boite, feuille] {
            assert_eq!(nom_change(&erreur), Some(change.as_path()));
        }
        assert!(
            signales()
                .iter()
                .all(|ligne| !ligne.contains("nommer l'élément"))
        );
    }

    #[test]
    fn un_element_parti_n_ouvre_rien() {
        // L'absence se voit avant tout appel au shell : ni feuille ni boîte.
        signales();
        let racine = tempfile::tempdir().unwrap();
        let present = racine.path().join("present.txt");
        std::fs::write(&present, "x").unwrap();
        let parti = racine.path().join("parti.e8f31c");

        let (reponse, reception) = canal();
        ouvrir_avec(parti.clone(), None, reponse);
        let erreur = issue(&reception).unwrap_err();
        assert_eq!(chemin_absent(&erreur), Some(parti.as_path()));

        let (reponse, reception) = canal();
        proprietes(vec![present, parti.clone()], None, reponse);
        let erreur = issue(&reception).unwrap_err();
        assert_eq!(chemin_absent(&erreur), Some(parti.as_path()));
        // Un élément parti n'est pas un incident : le journal n'en dit rien (cette extension n'est qu'à
        // cet essai).
        assert!(
            !signales().iter().any(|s| s.contains("e8f31c")),
            "{:?}",
            signales()
        );
        jamais_au_premier_plan("la coquille");
    }

    #[test]
    fn une_panique_rend_une_erreur_et_la_coquille_continue() {
        signales();
        let (reponse, reception) = canal();
        demander(
            &COQUILLE,
            Demande::nouvelle("Essai 4b9e".into(), || panic!("bogue 4b9e"), reponse),
        );
        let erreur = issue(&reception).unwrap_err();
        assert_eq!(erreur.to_string(), "erreur interne de Récif : bogue 4b9e");
        assert!(
            signales().contains(&"Essai 4b9e : panique : bogue 4b9e".to_owned()),
            "{:?}",
            signales()
        );
        // Une réponse qui panique est signalée, et la coquille répond encore ensuite.
        demander(
            &COQUILLE,
            Demande::nouvelle(
                "Essai 9c3d".into(),
                || Ok(()),
                Box::new(|_| panic!("réponse 9c3d")),
            ),
        );
        let (reponse, reception) = canal();
        demander(
            &COQUILLE,
            Demande::nouvelle("Essai suivant".into(), || Ok(()), reponse),
        );
        issue(&reception).unwrap();
        assert!(
            signales().contains(&"Essai 9c3d : panique : réponse 9c3d".to_owned()),
            "{:?}",
            signales()
        );
        // Une erreur ordinaire va au journal, avec le nom de la demande (et sa cible).
        let (reponse, reception) = canal();
        demander(
            &COQUILLE,
            Demande::nouvelle(
                "Essai 7a21".into(),
                || Err(io::Error::other("refus 7a21")),
                reponse,
            ),
        );
        assert_eq!(issue(&reception).unwrap_err().to_string(), "refus 7a21");
        assert!(
            signales().contains(&"Essai 7a21 : refus 7a21".to_owned()),
            "{:?}",
            signales()
        );
    }

    #[test]
    fn le_journal_dit_la_cible_sans_la_nommer() {
        signales();
        let racine = tempfile::tempdir().unwrap();
        let a = racine.path().join("secret-5d1c.txt");
        std::fs::write(&a, "x").unwrap();
        // Une erreur de Windows (ici, la panique du garde-fou, qui seule nomme l'élément) se signale.
        let (reponse, reception) = canal();
        proprietes(vec![a.clone()], None, reponse);
        issue(&reception).unwrap_err();
        let (reponse, reception) = canal();
        ouvrir_avec(a.clone(), None, reponse);
        issue(&reception).unwrap_err();
        let dites: Vec<_> = (signales().into_iter())
            .filter(|s| s.contains("secret-5d1c"))
            .map(|s| s.split(" : ").next().unwrap().to_owned())
            .collect();
        let lettre = recif_core::chemin::lettre_du_chemin(&a).unwrap();
        assert_eq!(
            dites,
            [
                format!(r"Propriétés (1 × {lettre}:\…)"),
                format!(r"« Ouvrir avec » ({lettre}:\…\*.txt)")
            ]
        );
    }

    #[test]
    fn le_garde_fou_arrete_feuilles_et_boite() {
        // Des éléments présents : sans le garde-fou, la feuille ou la boîte s'ouvrirait. Il
        // panique juste avant l'appel au shell ; la panique devient l'issue.
        let racine = tempfile::tempdir().unwrap();
        let a = racine.path().join("a.txt");
        let b = racine.path().join("b.txt");
        std::fs::write(&a, "x").unwrap();
        std::fs::write(&b, "y").unwrap();
        let arretee = |reception: Receiver<io::Result<()>>| {
            let erreur = issue(&reception).unwrap_err().to_string();
            assert!(
                erreur.starts_with(&format!(
                    "erreur interne de Récif : {GARDE_FOU_DES_LANCEMENTS}"
                )),
                "{erreur}"
            );
        };
        let (reponse, reception) = canal();
        proprietes(vec![a.clone()], None, reponse);
        arretee(reception);
        let (reponse, reception) = canal();
        proprietes(vec![a.clone(), b], None, reponse);
        arretee(reception);
        let (reponse, reception) = canal();
        ouvrir_avec(a, None, reponse);
        arretee(reception);
        jamais_au_premier_plan("la coquille");
    }

    #[test]
    fn ouvrir_avec_ne_retient_pas_la_coquille() {
        // Une boîte « Ouvrir avec » reste ouverte (son travail attend) : elle est sur un fil
        // STA à elle, et la coquille répond pendant ce temps.
        let (envoi, sonde) = mpsc::channel();
        let (liberer, attente) = mpsc::channel::<()>();
        let (reponse, reception) = canal();
        a_part(
            "recif-ouvrir-avec",
            Duration::ZERO,
            Demande::nouvelle(
                "Essai 6d2b".into(),
                move || {
                    envoi.send(fil_courant()).unwrap();
                    let _ = attente.recv_timeout(GARDE_FOU);
                    Ok(())
                },
                reponse,
            ),
        );
        let fil = sonde.recv_timeout(GARDE_FOU).unwrap();
        assert_eq!(fil.nom.as_deref(), Some("recif-ouvrir-avec"));
        assert!(fil.sta, "le fil de la boîte est en STA");
        assert_ne!(fil.numero, sonder(&COQUILLE).numero, "pas sur la coquille");

        let (autre, reception_autre) = canal();
        proprietes(Vec::new(), None, autre);
        assert_eq!(
            issue(&reception_autre).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(reception.try_recv().is_err(), "la boîte est encore ouverte");
        liberer.send(()).unwrap();
        issue(&reception).unwrap();
    }

    /// Une fenêtre de messages seulement, sur le fil appelant : elle ne se montre ni ne s'active
    /// jamais, et meurt avec son fil.
    fn fenetre_de_messages() -> HWND {
        // SAFETY: classe système, aucun paramètre.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap()
    }

    /// Une demande qui crée une fenêtre de messages sur son fil, et en rend la poignée et le
    /// numéro du fil.
    fn demande_qui_cree_une_fenetre(reponse: Reponse) -> (Demande, Receiver<(isize, u32)>) {
        let (envoi, reception) = mpsc::channel();
        let demande = Demande::nouvelle(
            "Essai 2f7c".into(),
            move || {
                let fenetre = fenetre_de_messages();
                // SAFETY: simple lecture.
                let fil = unsafe { GetCurrentThreadId() };
                envoi.send((fenetre.0 as isize, fil)).unwrap();
                Ok(())
            },
            reponse,
        );
        (demande, reception)
    }

    #[test]
    fn le_fil_d_une_boite_pompe_encore_apres_elle() {
        // Une grâce qui ne s'écoule pas pendant l'essai (l'essai ne dépend pas du temps qui
        // passe) : l'issue arrive aussitôt, puis le fil pompe jusqu'à son WM_QUIT.
        let (reponse, reception) = canal();
        let (demande, fenetre) = demande_qui_cree_une_fenetre(reponse);
        let fil = a_part("recif-ouvrir-avec", Duration::from_secs(3600), demande).expect("né");
        issue(&reception).unwrap();
        let (fenetre, numero) = fenetre.recv_timeout(GARDE_FOU).unwrap();
        // Un message envoyé à sa fenêtre n'est traité que si le fil pompe encore ses messages.
        // SAFETY: simple message, sans données ; la poignée vit tant que son fil vit.
        let traite = unsafe {
            SendMessageTimeoutW(
                HWND(fenetre as *mut c_void),
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_NORMAL,
                GARDE_FOU.as_millis() as u32,
                None,
            )
        };
        assert_ne!(traite.0, 0, "le fil pompe encore après l'issue");
        assert!(!fil.is_finished(), "la grâce n'est pas finie");
        // Un WM_QUIT arrête la grâce : le fil meurt.
        // SAFETY: simple message posté au fil de cet essai.
        unsafe { PostThreadMessageW(numero, WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
        attendre(|| fil.is_finished());
        fil.join().unwrap();
        jamais_au_premier_plan("le fil d'une boîte");
    }

    #[test]
    fn le_fil_d_une_boite_meurt_a_la_fin_de_sa_grace() {
        // Une grâce déjà écoulée : le fil distribue ce qui lui reste, puis meurt sans attendre,
        // et sa fenêtre avec lui.
        let (reponse, reception) = canal();
        let (demande, fenetre) = demande_qui_cree_une_fenetre(reponse);
        let fil = a_part("recif-ouvrir-avec", Duration::ZERO, demande).expect("né");
        issue(&reception).unwrap();
        let (fenetre, _) = fenetre.recv_timeout(GARDE_FOU).unwrap();
        attendre(|| fil.is_finished());
        fil.join().unwrap();
        // SAFETY: simple lecture ; une poignée morte rend faux.
        assert!(!unsafe { IsWindow(Some(HWND(fenetre as *mut c_void))) }.as_bool());
    }

    #[test]
    fn une_coquille_arretee_repond_et_renait() {
        signales();
        let coquille = nouvelle_coquille();
        let premiere = sonder(coquille);
        // Une extension du shell poste WM_QUIT à la coquille : sa boucle s'arrête, et son état
        // redevient celui d'avant sa naissance.
        // SAFETY: simple message posté au fil de cette coquille d'essai.
        unsafe { PostThreadMessageW(premiere.numero, WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
        attendre(|| !verrou(coquille).nee);
        {
            let etat = verrou(coquille);
            assert!(etat.fil.is_none() && etat.demandes.is_empty());
        }
        assert!(
            signales().contains(&"Coquille : sa boucle s'arrête (WM_QUIT)".to_owned()),
            "{:?}",
            signales()
        );
        // La demande suivante fait naître une autre coquille, qui répond.
        let seconde = sonder(coquille);
        assert_eq!(seconde.nom.as_deref(), Some("recif-coquille"));
        assert!(verrou(coquille).nee);
    }

    #[test]
    fn la_fin_d_une_coquille_repond_a_ce_qui_attend() {
        signales();
        let coquille = nouvelle_coquille();
        let (reponse, reception) = canal();
        {
            let mut etat = verrou(coquille);
            etat.nee = true;
            etat.fil = Some(1);
            etat.demandes.push_back(Demande::nouvelle(
                "Essai 5e1f".into(),
                || panic!("jamais faite"),
                reponse,
            ));
        }
        drop(Fin {
            coquille,
            raison: "raison 5e1f".into(),
        });
        let erreur = reception.try_recv().expect("réponse aussitôt").unwrap_err();
        assert_eq!(
            erreur.to_string(),
            "la coquille de Récif s'est arrêtée (raison 5e1f)"
        );
        let etat = verrou(coquille);
        assert!(!etat.nee && etat.fil.is_none() && etat.demandes.is_empty());
        assert!(
            signales().contains(
                &"Essai 5e1f : la coquille de Récif s'est arrêtée (raison 5e1f)".to_owned()
            ),
            "{:?}",
            signales()
        );
    }

    #[test]
    fn un_reveil_rate_repond_aussitot() {
        signales();
        // Un fil sans file de messages : rien ne peut lui être posté.
        let (envoi, numero) = mpsc::channel();
        let (liberer, attente) = mpsc::channel::<()>();
        let muet = thread::spawn(move || {
            // SAFETY: simple lecture.
            envoi.send(unsafe { GetCurrentThreadId() }).unwrap();
            let _ = attente.recv_timeout(GARDE_FOU);
        });
        let coquille = nouvelle_coquille();
        {
            let mut etat = verrou(coquille);
            etat.nee = true;
            etat.fil = Some(numero.recv_timeout(GARDE_FOU).unwrap());
        }
        let (reponse, reception) = canal();
        demander(
            coquille,
            Demande::nouvelle("Essai 3c8a".into(), || panic!("jamais faite"), reponse),
        );
        let erreur = reception.try_recv().expect("réponse aussitôt").unwrap_err();
        assert!(
            erreur
                .to_string()
                .starts_with("la coquille de Récif n'a pas pu être réveillée"),
            "{erreur}"
        );
        assert!(
            verrou(coquille).demandes.is_empty(),
            "rien ne reste en file"
        );
        assert!(
            signales()
                .iter()
                .any(|s| s.starts_with("Essai 3c8a : la coquille de Récif n'a pas pu")),
            "{:?}",
            signales()
        );
        liberer.send(()).unwrap();
        muet.join().unwrap();
    }

    #[test]
    fn un_proprietaire_mort_ou_etranger_n_est_pas_pris() {
        let fenetre = fenetre_de_messages();
        let poignee = fenetre.0 as isize;
        assert_eq!(proprietaire_vivant(Some(poignee)), Some(fenetre));
        // SAFETY: fenêtre créée par ce fil, détruite une fois.
        unsafe { DestroyWindow(fenetre) }.unwrap();
        assert_eq!(proprietaire_vivant(Some(poignee)), None, "détruite");
        // SAFETY: simple lecture.
        let bureau = unsafe { GetDesktopWindow() };
        assert_eq!(
            proprietaire_vivant(Some(bureau.0 as isize)),
            None,
            "d'un autre processus"
        );
        assert_eq!(proprietaire_vivant(None), None);
        jamais_au_premier_plan("la fenêtre de messages");
    }
}
