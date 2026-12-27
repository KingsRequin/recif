//! Les arrivées et départs de volumes (clé USB, image disque montée, lecteur réseau…), annoncés
//! par `WM_DEVICECHANGE`.
//!
//! Windows ne diffuse l'arrivée (`DBT_DEVICEARRIVAL`) et le départ (`DBT_DEVICEREMOVECOMPLETE`)
//! d'un volume qu'aux fenêtres de premier niveau : une fenêtre de messages (`HWND_MESSAGE`) ne
//! les reçoit pas. L'écouteur crée donc une fenêtre de premier niveau invisible, sur son propre
//! fil, qui pompe ses messages : rien ne passe par le fil de l'interface. Ces annonces portent
//! les lettres du volume (`dbcv_unitmask`) : quand elles arrivent, la lettre est posée (constaté
//! sur Windows 11 : une image disque montée par `Mount-DiskImage` apparaît à la relecture qui
//! suit, et disparaît après `Dismount-DiskImage`).
//!
//! Les annonces rapprochées (une clé à deux partitions, un lecteur et son support) ne font
//! qu'un rappel, [`FUSION`] après la dernière. Seul le `Drop` de l'[`Ecouteur`] arrête
//! l'écoute, par un message qui lui est propre ([`ARRET`]) : un `WM_CLOSE` venu d'ailleurs est
//! ignoré, et un arrêt imprévu de la pompe est signalé.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io;
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_VOLUME,
    DEV_BROADCAST_HDR, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer, WINDOW_EX_STYLE, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_DEVICECHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::erreurs::erreur_io;
use crate::incidents::{appeler, signaler};

/// Le délai de fusion : le rappel part quand aucune autre annonce n'est arrivée depuis.
pub const FUSION: Duration = Duration::from_millis(300);

/// Le message qui arrête l'écoute, posté par le `Drop` de l'[`Ecouteur`] et par lui seul.
pub const ARRET: u32 = WM_APP + 1;

/// La classe de la fenêtre de l'écouteur.
const CLASSE: PCWSTR = w!("Recif.Peripheriques");
/// La minuterie de fusion, relancée à chaque annonce.
const ID_FUSION: usize = 1;

type Rappel = Box<dyn Fn() + Send>;

thread_local! {
    /// Le rappel de l'écouteur, sur son fil : la procédure de sa fenêtre l'y trouve.
    static RAPPEL: RefCell<Option<Rappel>> = const { RefCell::new(None) };
    /// Vrai une fois [`ARRET`] reçu : la fin de la pompe était demandée.
    static ARRET_DEMANDE: Cell<bool> = const { Cell::new(false) };
}

/// L'écoute des volumes. Son `Drop` ferme la fenêtre et attend la fin de son fil : le temps que
/// sa pompe traite [`ARRET`], et un rappel en cours.
pub struct Ecouteur {
    /// La fenêtre invisible, sur le fil de l'écouteur.
    fenetre: isize,
    fil: Option<JoinHandle<()>>,
}

/// Écoute les arrivées et départs de volumes : `rappel` est appelé, sur le fil de l'écouteur,
/// [`FUSION`] après la dernière annonce d'une salve. Il ne doit pas attendre le fil qui lâche
/// l'[`Ecouteur`] (son `Drop` attend la fin du rappel) ; s'il panique, la panique est signalée
/// et l'écoute continue. Attend que la fenêtre soit créée : à appeler hors du fil de
/// l'interface.
pub fn ecouter_peripheriques(rappel: Rappel) -> io::Result<Ecouteur> {
    let (envoi, reception) = mpsc::channel();
    let fil = thread::Builder::new()
        .name("recif-peripheriques".into())
        .spawn(move || pomper(rappel, &envoi))?;
    let fenetre = reception.recv().unwrap_or_else(|_| {
        Err(io::Error::other(
            "le fil des périphériques s'est arrêté avant sa fenêtre",
        ))
    });
    match fenetre {
        Ok(fenetre) => Ok(Ecouteur {
            fenetre,
            fil: Some(fil),
        }),
        Err(e) => {
            let _ = fil.join();
            Err(e)
        }
    }
}

impl Drop for Ecouteur {
    fn drop(&mut self) {
        // SAFETY: message posté à la fenêtre de l'écouteur, sans pointeur ; si elle n'existe
        // plus, l'envoi échoue sans effet.
        let poste = unsafe {
            PostMessageW(
                Some(HWND(self.fenetre as *mut c_void)),
                ARRET,
                WPARAM(0),
                LPARAM(0),
            )
        };
        let Some(fil) = self.fil.take() else { return };
        // Sans `ARRET`, une pompe encore en vie ne s'arrêterait pas : le fil est alors laissé
        // à lui-même plutôt que d'attendre sans fin. Une fenêtre disparue avec son fil (pompe
        // arrêtée d'elle-même) n'a plus rien à attendre.
        if poste.is_ok() || fil.is_finished() {
            let _ = fil.join();
        }
    }
}

/// Comment la pompe s'est arrêtée.
enum Fin {
    /// `WM_QUIT` reçu.
    Quitte,
    /// `GetMessageW` a échoué.
    Erreur(io::Error),
}

/// Le fil de l'écouteur : sa fenêtre, annoncée par `pret`, puis sa pompe jusqu'à [`ARRET`].
fn pomper(rappel: Rappel, pret: &mpsc::Sender<io::Result<isize>>) {
    RAPPEL.with(|r| *r.borrow_mut() = Some(rappel));
    match creer_fenetre() {
        Ok(hwnd) => {
            let _ = pret.send(Ok(hwnd.0 as isize));
        }
        Err(e) => {
            let _ = pret.send(Err(e));
            return;
        }
    }
    let mut message = MSG::default();
    let fin = loop {
        // SAFETY: `message` est une structure locale complète ; la pompe ne lit que les
        // messages de ce fil. `GetMessageW` rend 0 sur `WM_QUIT` et -1 sur erreur.
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            0 => break Fin::Quitte,
            -1 => break Fin::Erreur(io::Error::last_os_error()),
            // SAFETY: message reçu par `GetMessageW` à l'instant, transmis tel quel.
            _ => unsafe {
                DispatchMessageW(&message);
            },
        }
    };
    match fin {
        Fin::Erreur(e) => signaler(format_args!("Écoute des volumes arrêtée : {e}")),
        Fin::Quitte if !ARRET_DEMANDE.get() => {
            signaler("Écoute des volumes arrêtée sans qu'on le demande");
        }
        Fin::Quitte => {}
    }
    // Le rappel part avec le fil : rien ne le rappelle plus.
    RAPPEL.with(|r| r.borrow_mut().take());
}

/// Si la classe de la fenêtre n'est pas encore inscrite, l'inscrit par `inscrire`. Un échec
/// est rendu à cet appel, et le suivant réessaie.
fn inscrire_une_fois(
    inscrite: &Mutex<bool>,
    inscrire: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let mut inscrite = inscrite.lock().unwrap_or_else(PoisonError::into_inner);
    if !*inscrite {
        inscrire()?;
        *inscrite = true;
    }
    Ok(())
}

/// La fenêtre de l'écouteur : de premier niveau (elle reçoit les diffusions), jamais montrée,
/// hors de la barre des tâches et d'Alt+Tab.
fn creer_fenetre() -> io::Result<HWND> {
    // SAFETY: le module de l'exe, qui vit autant que le processus.
    let module = unsafe { GetModuleHandleW(None) }.map_err(erreur_io)?;
    static INSCRITE: Mutex<bool> = Mutex::new(false);
    inscrire_une_fois(&INSCRITE, || {
        let classe = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: CLASSE,
            ..Default::default()
        };
        // SAFETY: structure complète ; le nom est une chaîne statique.
        if unsafe { RegisterClassExW(&classe) } != 0 {
            return Ok(());
        }
        let erreur = windows::core::Error::from_thread();
        // Déjà inscrite (par un écouteur d'avant dont l'inscription n'a pas été notée) : elle
        // sert telle quelle.
        if erreur.code() == ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Ok(());
        }
        Err(erreur_io(erreur))
    })?;
    // SAFETY: classe inscrite pour ce module ; chaînes statiques ; ni parent ni menu.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
            CLASSE,
            w!("Récif — périphériques"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
    }
    .map_err(erreur_io)
}

/// Vrai si le message annonce l'arrivée ou le départ d'un volume.
///
/// # Safety
/// `wparam` et `lparam` sont ceux d'un `WM_DEVICECHANGE` en cours de traitement.
unsafe fn annonce_un_volume(wparam: WPARAM, lparam: LPARAM) -> bool {
    let evenement = wparam.0 as u32;
    if !matches!(evenement, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) || lparam.0 == 0 {
        return false;
    }
    // SAFETY: pour ces deux événements, lParam pointe un `DEV_BROADCAST_HDR` valide pendant
    // tout le message (documentation de `WM_DEVICECHANGE`).
    let entete = unsafe { &*(lparam.0 as *const DEV_BROADCAST_HDR) };
    entete.dbch_devicetype == DBT_DEVTYP_VOLUME
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // SAFETY: arguments du `WM_DEVICECHANGE` en cours.
        WM_DEVICECHANGE if unsafe { annonce_un_volume(wparam, lparam) } => {
            // Relancée à chaque annonce : elle ne sonne qu'après la dernière d'une salve.
            // SAFETY: minuterie de notre fenêtre, sans procédure (elle arrive en `WM_TIMER`).
            unsafe { SetTimer(Some(hwnd), ID_FUSION, FUSION.as_millis() as u32, None) };
        }
        WM_TIMER if wparam.0 == ID_FUSION => {
            // SAFETY: minuterie posée ci-dessus sur notre fenêtre.
            let _ = unsafe { KillTimer(Some(hwnd), ID_FUSION) };
            RAPPEL.with(|r| {
                if let Some(rappel) = r.borrow().as_ref() {
                    // Une panique ne traverse pas la procédure (elle arrêterait le processus).
                    appeler("Rappel des volumes", rappel);
                }
            });
            return LRESULT(0);
        }
        // Seul le `Drop` de l'écouteur l'arrête ; la fermeture qu'un autre programme demande
        // à toutes les fenêtres est ignorée.
        WM_CLOSE => return LRESULT(0),
        ARRET => {
            ARRET_DEMANDE.set(true);
            // SAFETY: notre fenêtre, détruite sur son propre fil.
            if let Err(e) = unsafe { DestroyWindow(hwnd) } {
                signaler(format_args!("Fenêtre des volumes non détruite : {e}"));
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

#[cfg(test)]
mod tests {
    use super::*;

    use std::ffi::c_void;
    use std::sync::{Arc, mpsc};
    use std::time::Instant;

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED, DBT_DEVTYP_PORT,
        DBT_DEVTYP_VOLUME, DBTF_MEDIA, DEV_BROADCAST_HDR_DEVICE_TYPE, DEV_BROADCAST_VOLUME,
        DEV_BROADCAST_VOLUME_FLAGS, GA_PARENT, GetAncestor, GetDesktopWindow,
        GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostThreadMessageW, SendMessageW,
        WM_QUIT,
    };

    /// Assez long pour un rappel sur une machine chargée.
    const ATTENTE: Duration = Duration::from_secs(5);

    /// Le pas de l'horloge qui fait sonner les minuteries : à une horloge plus fine, l'une d'elles
    /// peut paraître en avance d'autant (2,5 ms au plus vus, 4 fois sur 320).
    const TIC: Duration = Duration::from_millis(16);

    fn fenetre(e: &Ecouteur) -> HWND {
        HWND(e.fenetre as *mut c_void)
    }

    /// Un écouteur dont chaque rappel arrive dans le canal rendu.
    fn ecouteur() -> (Ecouteur, mpsc::Receiver<Instant>) {
        let (envoi, reception) = mpsc::channel();
        let e = ecouter_peripheriques(Box::new(move || {
            let _ = envoi.send(Instant::now());
        }))
        .expect("écouteur");
        (e, reception)
    }

    /// Envoie à la fenêtre de l'écouteur l'annonce que Windows diffuse : `evenement` pour un
    /// périphérique de genre `genre` (la lettre Z: pour un volume).
    fn annoncer(e: &Ecouteur, evenement: u32, genre: DEV_BROADCAST_HDR_DEVICE_TYPE) {
        annoncer_avec(e, evenement, genre, DEV_BROADCAST_VOLUME_FLAGS(0));
    }

    /// [`annoncer`], avec les drapeaux du volume (`DBTF_MEDIA` : un support inséré ou retiré).
    fn annoncer_avec(
        e: &Ecouteur,
        evenement: u32,
        genre: DEV_BROADCAST_HDR_DEVICE_TYPE,
        drapeaux: DEV_BROADCAST_VOLUME_FLAGS,
    ) {
        let volume = DEV_BROADCAST_VOLUME {
            dbcv_size: size_of::<DEV_BROADCAST_VOLUME>() as u32,
            dbcv_devicetype: genre.0,
            dbcv_reserved: 0,
            dbcv_unitmask: 1 << 25,
            dbcv_flags: drapeaux,
        };
        // SAFETY: message envoyé (et donc traité avant le retour) à une fenêtre de ce
        // processus ; `volume` vit pendant tout l'appel.
        unsafe {
            SendMessageW(
                fenetre(e),
                WM_DEVICECHANGE,
                Some(WPARAM(evenement as usize)),
                Some(LPARAM(&volume as *const DEV_BROADCAST_VOLUME as isize)),
            );
        }
    }

    #[test]
    fn arrivees_rapprochees_un_seul_rappel() {
        let (e, rappels) = ecouteur();
        let depart = Instant::now();
        for _ in 0..3 {
            annoncer(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME);
        }
        let rappel = rappels.recv_timeout(ATTENTE).expect("un rappel");
        let attente = rappel - depart;
        assert!(
            attente + TIC >= FUSION,
            "le rappel attend la fin de la salve : {attente:?}"
        );
        assert!(
            rappels.recv_timeout(3 * FUSION).is_err(),
            "trois annonces, un seul rappel"
        );
    }

    #[test]
    fn depart_d_un_volume_rappelle() {
        let (e, rappels) = ecouteur();
        annoncer(&e, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_VOLUME);
        assert!(rappels.recv_timeout(ATTENTE).is_ok());
    }

    #[test]
    fn support_insere_ou_retire_rappelle() {
        // Un disque remis dans un lecteur optique dont la lettre n'a jamais quitté la liste.
        let (e, rappels) = ecouteur();
        annoncer_avec(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME, DBTF_MEDIA);
        assert!(rappels.recv_timeout(ATTENTE).is_ok(), "support inséré");
        annoncer_avec(&e, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_VOLUME, DBTF_MEDIA);
        assert!(rappels.recv_timeout(ATTENTE).is_ok(), "support retiré");
    }

    #[test]
    fn autres_annonces_ignorees() {
        let (e, rappels) = ecouteur();
        // Un port série qui arrive, et l'annonce sans détail d'un changement de périphériques.
        annoncer(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_PORT);
        // SAFETY: message envoyé à une fenêtre de ce processus, sans pointeur.
        unsafe {
            SendMessageW(
                fenetre(&e),
                WM_DEVICECHANGE,
                Some(WPARAM(DBT_DEVNODES_CHANGED as usize)),
                Some(LPARAM(0)),
            );
        }
        assert!(rappels.recv_timeout(3 * FUSION).is_err());
        // L'écouteur écoute toujours.
        annoncer(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME);
        assert!(rappels.recv_timeout(ATTENTE).is_ok());
    }

    #[test]
    fn fenetre_invisible_de_premier_niveau() {
        let (e, _) = ecouteur();
        let hwnd = fenetre(&e);
        // SAFETY: lectures d'état sur une fenêtre de ce processus.
        unsafe {
            assert!(IsWindow(Some(hwnd)).as_bool());
            assert!(!IsWindowVisible(hwnd).as_bool());
            // Une fenêtre de messages a pour parent la fenêtre cachée des messages : elle ne
            // recevrait pas les diffusions des volumes.
            assert_eq!(GetAncestor(hwnd, GA_PARENT), GetDesktopWindow());
        }
    }

    #[test]
    fn drop_ferme_la_fenetre_et_arrete_le_fil() {
        let compteur = Arc::new(());
        let garde = Arc::clone(&compteur);
        let e = ecouter_peripheriques(Box::new(move || {
            let _ = &garde;
        }))
        .expect("écouteur");
        let hwnd = fenetre(&e);
        assert_eq!(Arc::strong_count(&compteur), 2);
        drop(e);
        // SAFETY: lecture d'état ; une fenêtre détruite rend faux.
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
        assert_eq!(Arc::strong_count(&compteur), 1, "le rappel est lâché");
    }

    #[test]
    fn wm_close_n_arrete_pas_l_ecoute() {
        let (e, rappels) = ecouteur();
        // SAFETY: message envoyé à une fenêtre de ce processus, sans pointeur.
        unsafe {
            SendMessageW(fenetre(&e), WM_CLOSE, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        // SAFETY: lecture d'état sur une fenêtre de ce processus.
        assert!(unsafe { IsWindow(Some(fenetre(&e))) }.as_bool());
        annoncer(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME);
        assert!(rappels.recv_timeout(ATTENTE).is_ok(), "l'écoute continue");
    }

    #[test]
    fn panique_du_rappel_signalee_et_l_ecoute_continue() {
        crate::incidents::signales();
        let (envoi, rappels) = mpsc::channel();
        let premier = std::sync::atomic::AtomicBool::new(true);
        let e = ecouter_peripheriques(Box::new(move || {
            let _ = envoi.send(());
            if premier.swap(false, std::sync::atomic::Ordering::Relaxed) {
                panic!("panique d'essai 93ab");
            }
        }))
        .expect("écouteur");
        annoncer(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME);
        assert!(rappels.recv_timeout(ATTENTE).is_ok());
        annoncer(&e, DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME);
        assert!(rappels.recv_timeout(ATTENTE).is_ok(), "l'écoute continue");
        // Le second rappel suit le signalement de la panique, sur le même fil.
        let attendu = "Rappel des volumes : panique : panique d'essai 93ab".to_owned();
        assert!(crate::incidents::signales().contains(&attendu));
    }

    #[test]
    fn arret_imprevu_de_la_pompe_signale() {
        crate::incidents::signales();
        let (e, _) = ecouteur();
        // SAFETY: lecture du fil d'une fenêtre de ce processus, puis `WM_QUIT` posté à ce fil
        // sans pointeur : sa pompe s'arrête sans que l'écouteur l'ait demandé.
        unsafe {
            let fil = GetWindowThreadProcessId(fenetre(&e), None);
            PostThreadMessageW(fil, WM_QUIT, WPARAM(0), LPARAM(0)).expect("WM_QUIT posté");
        }
        // Le `Drop` attend la fin du fil, qui signale avant de finir.
        drop(e);
        let attendu = "Écoute des volumes arrêtée sans qu'on le demande".to_owned();
        assert!(
            crate::incidents::signales().contains(&attendu),
            "{:?}",
            crate::incidents::signales()
        );
    }

    #[test]
    fn inscription_ratee_retentee_au_prochain_appel() {
        let inscrite = Mutex::new(false);
        let echec = || Err(io::Error::other("refusée"));
        assert_eq!(
            inscrire_une_fois(&inscrite, echec).unwrap_err().to_string(),
            "refusée"
        );
        let mut appels = 0;
        assert!(
            inscrire_une_fois(&inscrite, || {
                appels += 1;
                Ok(())
            })
            .is_ok()
        );
        assert!(
            inscrire_une_fois(&inscrite, || {
                appels += 1;
                Ok(())
            })
            .is_ok()
        );
        assert_eq!(appels, 1, "inscrite une seule fois, après l'échec");
    }
}
