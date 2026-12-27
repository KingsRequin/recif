//! Le PC se réveille, ou la session se rouvre (déverrouillée, reprise à l'écran ou à distance) : Windows l'annonce à une
//! fenêtre invisible, sur un fil à elle qui dort entre deux messages. Aucune minuterie.

use std::cell::RefCell;
use std::ffi::c_void;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    HPOWERNOTIFY, RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, MSG, PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassExW,
    WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WTS_CONSOLE_CONNECT,
    WTS_REMOTE_CONNECT, WTS_SESSION_UNLOCK,
};
use windows::core::{PCWSTR, Result, w};

use crate::erreurs::erreur_io;
use crate::incidents::{appeler, signaler};

/// Le message qui arrête le guet, posté par le `Drop` de [`Reveils`].
const ARRET: u32 = WM_APP + 1;
/// Celui de [`Reveils::completer`].
const COMPLETER: u32 = WM_APP + 2;
const CLASSE: PCWSTR = w!("Recif.Reveils");

type Rappel = Box<dyn Fn() + Send>;

thread_local! {
    /// Le rappel de ce fil : la procédure de sa fenêtre l'y trouve.
    static RAPPEL: RefCell<Option<Rappel>> = const { RefCell::new(None) };
    /// De même, et ce que [`Reveils::complet`] en sait.
    static INSCRIPTIONS: RefCell<(Inscriptions, Arc<AtomicBool>)> = RefCell::default();
}

/// Le guet. Son `Drop` attend la fin d'un rappel en cours.
pub struct Reveils {
    fenetre: isize,
    fil: Option<JoinHandle<()>>,
    /// Windows a tout accepté.
    complet: Arc<AtomicBool>,
}

/// Appelle `rappel` à chaque réveil, sur le fil du guet ; il n'attend jamais celui qui lâche les [`Reveils`]. Attend que
/// la fenêtre soit créée : hors du fil de l'interface.
pub fn guetter(rappel: Rappel) -> io::Result<Reveils> {
    let (envoi, reception) = mpsc::channel();
    let complet = Arc::<AtomicBool>::default();
    let du_fil = Arc::clone(&complet);
    let fil = thread::Builder::new()
        .name("recif-reveils".into())
        .spawn(move || pomper(rappel, du_fil, &envoi))?;
    let fenetre = reception
        .recv()
        .unwrap_or_else(|_| Err(io::Error::other("le fil des réveils s'est arrêté")));
    match fenetre {
        Ok(fenetre) => Ok(Reveils {
            fenetre,
            fil: Some(fil),
            complet,
        }),
        Err(e) => {
            let _ = fil.join();
            Err(e)
        }
    }
}

impl Reveils {
    /// Redemande ce que Windows a refusé, sans l'attendre. Rien s'il a tout accepté.
    pub fn completer(&self) {
        if !self.complet.load(Ordering::Relaxed) {
            self.poster(COMPLETER);
        }
    }

    fn poster(&self, message: u32) -> bool {
        let fenetre = HWND(self.fenetre as *mut c_void);
        // SAFETY: message sans pointeur à notre fenêtre ; disparue, l'envoi échoue sans effet.
        unsafe { PostMessageW(Some(fenetre), message, WPARAM(0), LPARAM(0)) }.is_ok()
    }
}

/// Ce que Windows a accepté d'annoncer.
#[derive(Default)]
struct Inscriptions {
    session: bool,
    veille: Option<HPOWERNOTIFY>,
    /// Un refus est au journal : les suivants s'y répéteraient.
    dit: bool,
}

impl Inscriptions {
    /// Demande ce qui manque. Vrai si plus rien ne manque.
    fn completer(
        &mut self,
        session: impl FnOnce() -> Result<()>,
        veille: impl FnOnce() -> Result<HPOWERNOTIFY>,
    ) -> bool {
        if !self.session {
            let reponse = session();
            self.session = reponse.is_ok();
            self.dire("Le déverrouillage", reponse.err());
        }
        if self.veille.is_none() {
            let reponse = veille();
            self.dire("Le réveil du PC", reponse.as_ref().err().cloned());
            self.veille = reponse.ok();
        }
        let complet = self.session && self.veille.is_some();
        self.dit = !complet;
        complet
    }

    fn dire(&self, quoi: &str, refus: Option<windows::core::Error>) {
        if let Some(e) = refus.filter(|_| !self.dit) {
            signaler(format_args!("{quoi} ne se verra pas pour l'instant : {e}"));
        }
    }
}

impl Drop for Reveils {
    fn drop(&mut self) {
        let poste = self.poster(ARRET);
        if let Some(fil) = self.fil.take()
            && (poste || fil.is_finished())
        {
            let _ = fil.join();
        }
    }
}

fn pomper(rappel: Rappel, complet: Arc<AtomicBool>, pret: &mpsc::Sender<io::Result<isize>>) {
    RAPPEL.set(Some(rappel));
    INSCRIPTIONS.set((Inscriptions::default(), complet));
    let fenetre = match creer_fenetre() {
        Ok(fenetre) => fenetre,
        Err(e) => {
            let _ = pret.send(Err(e));
            return;
        }
    };
    s_inscrire(fenetre);
    let _ = pret.send(Ok(fenetre.0 as isize));
    let mut message = MSG::default();
    // SAFETY: structure locale ; la pompe ne lit que les messages de ce fil, transmis tels quels. 0 : `WM_QUIT` ; -1 : erreur.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
        if let Some(veille) = INSCRIPTIONS.take().0.veille {
            let _ = UnregisterSuspendResumeNotification(veille);
        }
    }
    RAPPEL.take();
}

/// Demande à Windows ce qu'il n'a pas encore accepté. Un PC en veille moderne n'annonce son réveil qu'à qui s'inscrit.
fn s_inscrire(fenetre: HWND) {
    INSCRIPTIONS.with_borrow_mut(|(inscriptions, complet)| {
        // SAFETY: notre fenêtre, vivante ; défait à la fin de la pompe, et à `WM_DESTROY`.
        let session =
            || unsafe { WTSRegisterSessionNotification(fenetre, NOTIFY_FOR_THIS_SESSION) };
        // SAFETY: de même.
        let veille = || unsafe {
            RegisterSuspendResumeNotification(HANDLE(fenetre.0), DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        complet.store(inscriptions.completer(session, veille), Ordering::Relaxed);
    });
}

/// De premier niveau, jamais montrée, hors de la barre des tâches et d'Alt+Tab.
fn creer_fenetre() -> io::Result<HWND> {
    // SAFETY: le module de l'exe, qui vit autant que le processus.
    let module = unsafe { GetModuleHandleW(None) }.map_err(erreur_io)?;
    let classe = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(procedure),
        hInstance: module.into(),
        lpszClassName: CLASSE,
        ..Default::default()
    };
    // SAFETY: structure complète, nom statique. Elle reste inscrite d'un guet à l'autre.
    if unsafe { RegisterClassExW(&classe) } == 0 {
        let erreur = windows::core::Error::from_thread();
        if erreur.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(erreur_io(erreur));
        }
    }
    // SAFETY: classe inscrite pour ce module ; chaînes statiques ; ni parent ni menu.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
            CLASSE,
            w!("Récif — réveils"),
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

fn est_un_reveil(message: u32, evenement: u32) -> bool {
    match message {
        WM_POWERBROADCAST => evenement == PBT_APMRESUMEAUTOMATIC,
        WM_WTSSESSION_CHANGE => matches!(
            evenement,
            WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT
        ),
        _ => false,
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if est_un_reveil(msg, wparam.0 as u32) {
        RAPPEL.with_borrow(|rappel| {
            if let Some(rappel) = rappel {
                // Une panique ne traverse pas la procédure.
                appeler("Rappel des réveils", rappel);
            }
        });
    }
    match msg {
        // Seul le `Drop` arrête le guet.
        WM_CLOSE => return LRESULT(0),
        COMPLETER => {
            s_inscrire(hwnd);
            return LRESULT(0);
        }
        // SAFETY: notre fenêtre, sur son propre fil.
        ARRET => unsafe {
            if DestroyWindow(hwnd).is_err() {
                PostQuitMessage(0);
            }
            return LRESULT(0);
        },
        // SAFETY: notre fenêtre, encore là ; arrête la pompe de ce fil.
        WM_DESTROY => unsafe {
            let _ = WTSUnRegisterSessionNotification(hwnd);
            PostQuitMessage(0);
            return LRESULT(0);
        },
        _ => {}
    }
    // SAFETY: procédure par défaut, arguments reçus de Windows.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PBT_APMSUSPEND, SendMessageW, WTS_SESSION_LOCK,
    };

    use super::*;

    /// Au démarrage de la session, le service qui annonce le déverrouillage peut ne pas répondre encore.
    #[test]
    fn seul_ce_qui_a_ete_refuse_se_redemande() {
        let refus = || Err(windows::core::Error::from_hresult(E_FAIL));
        let mut inscriptions = Inscriptions::default();
        assert!(!inscriptions.completer(refus, || Ok(HPOWERNOTIFY(7))));
        // Demandée deux fois, la veille s'annoncerait deux fois.
        assert!(inscriptions.completer(|| Ok(()), || panic!("déjà acceptée")));
        assert!(inscriptions.completer(|| panic!("déjà acceptée"), || panic!("déjà acceptée")));
    }

    #[test]
    fn un_reveil_et_un_deverrouillage_se_disent_et_rien_d_autre() {
        let (envoi, recus) = mpsc::channel();
        let guet = guetter(Box::new(move || envoi.send(()).unwrap())).unwrap();
        let fenetre = HWND(guet.fenetre as *mut c_void);
        // Traité avant le retour : le nombre de rappels se compte sans attendre.
        let appels = |message, evenement: u32| {
            // SAFETY: message sans pointeur, à une fenêtre de ce processus.
            unsafe { SendMessageW(fenetre, message, Some(WPARAM(evenement as usize)), None) };
            recus.try_iter().count()
        };
        // SAFETY: simple lecture.
        assert!(!unsafe { IsWindowVisible(fenetre) }.as_bool());
        assert_eq!(appels(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC), 1);
        assert_eq!(appels(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK), 1);
        assert_eq!(appels(WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT), 1);
        assert_eq!(appels(WM_POWERBROADCAST, PBT_APMSUSPEND), 0);
        assert_eq!(appels(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK), 0);
        assert_eq!(appels(WM_CLOSE, 0), 0);
        assert_eq!(appels(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK), 1);
        drop(guet);
        // SAFETY: simple lecture.
        assert!(!unsafe { IsWindow(Some(fenetre)) }.as_bool());
        assert!(recus.recv().is_err(), "le rappel est parti avec le guet");
    }
}
