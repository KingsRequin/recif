//! Le vrai fil, ses vrais messages et ses vraies minuteries, sur un clavier inventé. Son « crochet » est une fenêtre
//! de messages, jamais visible : comme Windows avec le vrai, l'essai lui envoie (`SendMessageW`) chaque événement,
//! qui se traite pendant que le fil attend.

use std::cell::RefCell;
use std::ffi::c_void;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, IsWindow, PostThreadMessageW,
    RegisterClassExW, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_QUIT, WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use super::super::boucle::{self, Minuterie, Signal};
use super::super::juger::Modificateurs;
use super::super::rappel::{Brut, E, Systeme, recevoir};
use super::super::suite::Demandes;
use super::super::{ETAT, Ecoute, Numero, Ordre, lancer, poser};
use super::{Fait, WIN};

/// Un garde-fou contre un blocage, jamais une mesure.
const ATTENTE: Duration = Duration::from_secs(10);
const CLASSE: PCWSTR = w!("Recif.EssaiWinE");
const EVENEMENT: u32 = WM_APP + 40;

#[derive(Default)]
struct Partage {
    faits: Mutex<Vec<Fait>>,
    fenetre: AtomicIsize,
    pose_echoue: AtomicBool,
    /// L'horloge avance d'elle-même de tant à chaque lecture.
    pas: AtomicU32,
    heure: AtomicU32,
}

#[derive(Clone, Default)]
struct Banc(Arc<Partage>);

thread_local! {
    static BANC: RefCell<Option<Banc>> = const { RefCell::new(None) };
}

impl Banc {
    fn noter(&self, fait: Fait) {
        self.0.faits.lock().unwrap().push(fait);
    }

    fn fenetre(&self) -> HWND {
        HWND(self.0.fenetre.load(Ordering::SeqCst) as *mut c_void)
    }

    /// Envoie un événement de E au « crochet » ; vrai s'il l'a avalé.
    fn e(&self, relachement: bool) -> bool {
        // SAFETY: fenêtre du banc, message sans pointeur.
        let rendu = unsafe {
            SendMessageW(
                self.fenetre(),
                EVENEMENT,
                Some(WPARAM(relachement.into())),
                None,
            )
        };
        rendu.0 == 1
    }

    /// Attend que ces faits soient les seuls du crochet.
    fn attendre_les_faits(&self, attendus: &[Fait]) {
        let fin = Instant::now() + ATTENTE;
        while *self.0.faits.lock().unwrap() != attendus {
            assert!(Instant::now() < fin, "{:?}", self.0.faits.lock().unwrap());
            std::thread::yield_now();
        }
    }
}

impl Systeme for Banc {
    fn poser(&self) -> io::Result<()> {
        if self.0.pose_echoue.load(Ordering::SeqCst) {
            return Err(io::Error::from_raw_os_error(5));
        }
        BANC.with(|b| *b.borrow_mut() = Some(self.clone()));
        // SAFETY: module de l'exe, chaînes statiques, structure complète. La classe déjà inscrite sert telle quelle.
        let fenetre = unsafe {
            let module = GetModuleHandleW(None).unwrap();
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: module.into(),
                lpszClassName: CLASSE,
                ..Default::default()
            });
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASSE,
                CLASSE,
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
        .unwrap();
        let avant = self.0.fenetre.swap(fenetre.0 as isize, Ordering::SeqCst);
        assert_eq!(avant, 0, "deux crochets à la fois");
        self.noter(Fait::Pose);
        Ok(())
    }

    fn retirer(&self) {
        let fenetre = self.0.fenetre.swap(0, Ordering::SeqCst);
        if fenetre != 0 {
            // SAFETY: fenêtre créée par ce fil.
            unsafe { DestroyWindow(HWND(fenetre as *mut c_void)) }.unwrap();
            self.noter(Fait::Retrait);
        }
    }

    fn restant(&self) -> Option<Signal> {
        boucle::restant()
    }

    fn envoyer_la_touche_neutre(&self) {}

    fn tenues(&self) -> Modificateurs {
        WIN
    }

    fn exe_de_devant(&self, _: &mut [u16]) -> usize {
        0
    }

    fn maintenant(&self) -> u32 {
        let pas = self.0.pas.load(Ordering::SeqCst);
        self.0.heure.fetch_add(pas, Ordering::SeqCst)
    }

    fn poster(&self, signal: Signal) -> bool {
        boucle::poster_ici(signal)
    }

    /// Le filet est une vraie minuterie, mais la plus courte : l'essai n'attend pas. L'oubli ne sonne pas : il
    /// passerait parfois avant le relâchement.
    fn armer(&self, minuterie: Minuterie, _: u32) -> bool {
        minuterie != Minuterie::Filet || boucle::armer(minuterie, 0)
    }

    fn desarmer(&self, minuterie: Minuterie) {
        boucle::desarmer(minuterie);
    }
}

unsafe extern "system" fn procedure(
    fenetre: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == EVENEMENT {
        let banc = BANC.with(|b| b.borrow().clone()).unwrap();
        let brut = Brut {
            touche: E,
            relachement: wparam.0 != 0,
            simule: true,
            heure: 0,
        };
        let avale = ETAT.with(|etat| recevoir(etat, &banc, &brut));
        return LRESULT(avale.into());
    }
    // SAFETY: arguments reçus de Windows.
    unsafe { DefWindowProcW(fenetre, message, wparam, lparam) }
}

fn ecouter(
    banc: &Banc,
    demander: impl Fn(Numero) + Send + 'static,
    explorateur: impl Fn() + Send + Sync + 'static,
) -> io::Result<Ecoute> {
    let demandes = Demandes {
        ordre: Ordre::NeutrePuisDemande,
        demander: Box::new(demander),
        explorateur: Arc::new(explorateur),
    };
    lancer(banc.clone(), demandes)
}

#[test]
fn un_win_e_traverse_le_fil_et_drop_le_finit() {
    let banc = Banc::default();
    let (envoi, reception) = mpsc::channel();
    let ecoute = ecouter(&banc, move |n| envoi.send(n).unwrap(), || {}).unwrap();
    let fenetre = banc.fenetre();
    assert!(banc.e(false));
    assert!(banc.e(true));
    let n = reception.recv_timeout(ATTENTE).unwrap();
    assert!(ecoute.montree(n));
    drop(ecoute);
    // La demande, tenue par le fil, est lâchée avec lui : il est bien fini, et son crochet retiré.
    assert!(matches!(
        reception.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    // SAFETY: simple lecture.
    assert!(!unsafe { IsWindow(Some(fenetre)) }.as_bool());
    assert_eq!(*banc.0.faits.lock().unwrap(), [Fait::Pose, Fait::Retrait]);
}

#[test]
fn une_interface_muette_laisse_la_place_a_l_explorateur_une_fois() {
    let banc = Banc::default();
    // Chaque lecture de l'horloge vieillit la demande de 10 s : la première sonnerie est la bonne.
    banc.0.pas.store(10_000, Ordering::SeqCst);
    let (envoi, reception) = mpsc::channel();
    let ecoute = ecouter(&banc, |_| {}, move || envoi.send(()).unwrap()).unwrap();
    assert!(banc.e(false));
    reception.recv_timeout(ATTENTE).unwrap();
    drop(ecoute);
    assert!(reception.recv_timeout(ATTENTE).is_err(), "une seule fois");
}

#[test]
fn drop_attend_la_demande_en_cours() {
    let banc = Banc::default();
    let (entree, commencee) = mpsc::channel();
    let (finir, suite) = mpsc::channel::<()>();
    let finie = Arc::new(AtomicBool::new(false));
    let ecoute = ecouter(
        &banc,
        {
            let finie = Arc::clone(&finie);
            move |_| {
                entree.send(()).unwrap();
                suite.recv_timeout(ATTENTE).unwrap();
                finie.store(true, Ordering::SeqCst);
            }
        },
        || {},
    )
    .unwrap();
    assert!(banc.e(false));
    commencee.recv_timeout(ATTENTE).unwrap();
    let lache = std::thread::spawn(move || drop(ecoute));
    finir.send(()).unwrap();
    lache.join().unwrap();
    assert!(finie.load(Ordering::SeqCst));
    banc.attendre_les_faits(&[Fait::Pose, Fait::Retrait]);
}

/// Un Explorateur qui dit qu'il commence, attend qu'on le laisse finir, puis le note.
struct Lent {
    commence: mpsc::Receiver<()>,
    finir: mpsc::Sender<()>,
    fini: Arc<AtomicBool>,
}

fn lent() -> (impl Fn() + Send + Sync + 'static, Lent) {
    let (entree, commence) = mpsc::channel();
    let (finir, suite) = mpsc::channel();
    let suite = Mutex::new(suite);
    let fini = Arc::new(AtomicBool::new(false));
    let temoin = Arc::clone(&fini);
    let explorateur = move || {
        entree.send(()).unwrap();
        suite.lock().unwrap().recv_timeout(ATTENTE).unwrap();
        temoin.store(true, Ordering::SeqCst);
    };
    let lent = Lent {
        commence,
        finir,
        fini,
    };
    (explorateur, lent)
}

/// `Drop` attend l'Explorateur, qu'il s'ouvre à la fin (`filet` faux) ou que le filet l'ait déjà commencé : un fil
/// laissé seul mourrait avec le processus. Le crochet, lui, est déjà retiré.
#[test]
fn drop_attend_l_explorateur() {
    for filet in [false, true] {
        let banc = Banc::default();
        if filet {
            banc.0.pas.store(10_000, Ordering::SeqCst);
        }
        let (explorateur, lent) = lent();
        let mut ecoute = ecouter(&banc, |_| {}, explorateur).unwrap();
        ecoute.borne = ATTENTE;
        assert!(banc.e(false));
        if filet {
            lent.commence.recv_timeout(ATTENTE).unwrap();
        }
        let lache = std::thread::spawn(move || drop(ecoute));
        if !filet {
            lent.commence.recv_timeout(ATTENTE).unwrap();
        }
        banc.attendre_les_faits(&[Fait::Pose, Fait::Retrait]);
        lent.finir.send(()).unwrap();
        lache.join().unwrap();
        assert!(lent.fini.load(Ordering::SeqCst), "filet : {filet}");
    }
}

/// Un Explorateur qui ne rend pas la main ne retient pas l'arrêt de Récif.
#[test]
fn drop_n_attend_pas_sans_fin_l_explorateur() {
    let banc = Banc::default();
    let (explorateur, lent) = lent();
    let mut ecoute = ecouter(&banc, |_| {}, explorateur).unwrap();
    ecoute.borne = Duration::ZERO;
    assert!(banc.e(false));
    drop(ecoute);
    banc.attendre_les_faits(&[Fait::Pose, Fait::Retrait]);
    lent.commence.recv_timeout(ATTENTE).unwrap();
    assert!(!lent.fini.load(Ordering::SeqCst));
    lent.finir.send(()).unwrap();
}

#[test]
fn une_ecoute_morte_le_dit() {
    let banc = Banc::default();
    let ecoute = ecouter(&banc, |_| {}, || {}).unwrap();
    assert!(ecoute.montree(Numero(7)) && ecoute.reposer());
    assert!(boucle::poster(ecoute.numero_du_fil, Signal::Fin));
    let fin = Instant::now() + ATTENTE;
    while !ecoute.fil.as_ref().unwrap().is_finished() {
        assert!(Instant::now() < fin);
        std::thread::yield_now();
    }
    assert!(!ecoute.montree(Numero(7)));
    assert!(!ecoute.reposer());
}

/// L'appli la partage entre ses fils.
const _: fn() = || {
    fn partageable<T: Send + Sync>() {}
    partageable::<Ecoute>();
};

#[test]
fn reposer_pendant_un_e_avale_attend_son_relachement() {
    let banc = Banc::default();
    let (envoi, reception) = mpsc::channel();
    let ecoute = ecouter(&banc, move |n| envoi.send(n).unwrap(), || {}).unwrap();
    // Sans touche tenue, la relève est immédiate.
    assert!(ecoute.reposer());
    banc.attendre_les_faits(&[Fait::Pose, Fait::Retrait, Fait::Pose]);
    assert!(banc.e(false));
    reception.recv_timeout(ATTENTE).unwrap();
    assert!(ecoute.reposer());
    assert!(banc.e(true));
    let deux_releves = [
        Fait::Pose,
        Fait::Retrait,
        Fait::Pose,
        Fait::Retrait,
        Fait::Pose,
    ];
    banc.attendre_les_faits(&deux_releves);
    // Et Win+E marche encore, par le nouveau.
    assert!(banc.e(false));
    reception.recv_timeout(ATTENTE).unwrap();
}

#[test]
fn un_crochet_refuse_est_une_erreur_et_ne_laisse_pas_de_fil() {
    let banc = Banc::default();
    banc.0.pose_echoue.store(true, Ordering::SeqCst);
    let (envoi, reception) = mpsc::channel::<Numero>();
    let erreur = ecouter(&banc, move |n| envoi.send(n).unwrap(), || {})
        .err()
        .unwrap();
    assert_eq!(erreur.raw_os_error(), Some(5));
    assert!(matches!(
        reception.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
}

/// Seul le `Drop` arrête l'écoute ; un message d'ailleurs, non.
#[test]
fn un_message_etranger_n_arrete_pas_le_fil() {
    let banc = Banc::default();
    let (envoi, reception) = mpsc::channel();
    let ecoute = ecouter(&banc, move |n| envoi.send(n).unwrap(), || {}).unwrap();
    for message in [WM_QUIT, WM_APP + 300] {
        // SAFETY: message sans pointeur, à notre fil.
        unsafe { PostThreadMessageW(ecoute.numero_du_fil, message, WPARAM(0), LPARAM(0)) }.unwrap();
    }
    assert!(banc.e(false));
    reception.recv_timeout(ATTENTE).unwrap();
}

#[test]
fn poser_panique_sous_garde_essais() {
    let panique = std::panic::catch_unwind(|| poser(Ordre::NeutrePuisDemande, |_| {}, || {}))
        .err()
        .unwrap();
    let message = panique.downcast_ref::<&str>().unwrap();
    assert!(message.starts_with("garde-essais"), "{message}");
}

/// Les deux seuls gestes sur le vrai clavier sont gardés un par un, pas seulement à l'entrée du module.
#[test]
fn le_vrai_systeme_panique_sous_garde_essais() {
    use super::super::reel::Windows;
    let gestes: [fn(); 2] = [
        || drop(Windows.poser()),
        || Windows.envoyer_la_touche_neutre(),
    ];
    for geste in gestes {
        let panique = std::panic::catch_unwind(geste).unwrap_err();
        let message = panique.downcast_ref::<&str>().unwrap();
        assert!(message.starts_with("garde-essais"), "{message}");
    }
}
