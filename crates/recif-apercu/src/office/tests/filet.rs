//! Le Word vide que l'aperçu laisserait : une fausse fenêtre de Word, du programme d'essai, sans taille ni
//! focus. Les vraies formes, relevées sur Word, sont dans R932.

use std::cell::Cell;
use std::fs;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{MutexGuard, PoisonError};

use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EVENT_OBJECT_SHOW, IsWindow, OBJID_CARET,
    OBJID_WINDOW, RegisterClassW, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_STYLE, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use recif_sys::essais::{jamais_au_premier_plan, pomper};

use super::super::autres::repit_de;
use super::super::fenetres::fenetres;
use super::super::filet::{guetter, refermer, veiller};
use super::super::gestes::{Geste, REPIT, Vue, permis};
use super::super::processus::maintenant;
use super::super::serveurs::{Serveur, congedier_ceux, est_permis};
use super::*;

unsafe extern "system" fn procedure(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: l'appel de Windows, rendu tel quel : WM_CLOSE détruit la fenêtre.
    unsafe { DefWindowProcW(hwnd, m, w, l) }
}

struct FauxWord(HWND);

/// Le filet regarde le programme entier : un seul de ces essais à la fois.
static SEUL: Mutex<()> = Mutex::new(());

fn seul() -> MutexGuard<'static, ()> {
    SEUL.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FauxWord {
    /// Une fenêtre cachée comme celle du Word de l'aperçu, avec sa zone des documents.
    fn nouveau() -> Self {
        for classe in [w!("OpusApp"), w!("_WwF"), w!("_WwB"), w!("NetUIHWND")] {
            // SAFETY: le module des essais, qui vit autant qu'eux ; déjà inscrite, sans suite.
            unsafe {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: GetModuleHandleW(None).unwrap().into(),
                    lpszClassName: classe,
                    ..Default::default()
                })
            };
        }
        let word = Self(creer(w!("OpusApp"), w!("Word"), WS_POPUP, None));
        word.porter(w!("_WwF"), true);
        word.porter(w!("NetUIHWND"), false);
        word
    }

    /// Une autre fenêtre du programme, de ce `style` ; ses classes sont inscrites par [`Self::nouveau`].
    fn nouveau_de(classe: PCWSTR, style: WINDOW_STYLE) -> Self {
        let autre = Self(creer(classe, w!(""), WS_POPUP | style, None));
        // Loin des écrans : une barre de titre lui donne une taille.
        let sans_bouger = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: notre fenêtre, encore cachée.
        unsafe { SetWindowPos(autre.0, None, -32000, -32000, 0, 0, sans_bouger) }.unwrap();
        autre
    }

    fn cacher(&self) {
        // SAFETY: notre fenêtre.
        let _ = unsafe { ShowWindow(self.0, SW_HIDE) };
    }

    fn porter(&self, classe: PCWSTR, visible: bool) -> HWND {
        let visible = if visible { WS_VISIBLE } else { WINDOW_STYLE(0) };
        creer(classe, w!(""), WS_CHILD | visible, Some(self.0))
    }

    fn montrer(&self) {
        // SAFETY: notre fenêtre, sans l'activer.
        let _ = unsafe { ShowWindow(self.0, SW_SHOWNA) };
        jamais_au_premier_plan("le faux Word");
    }

    /// Sert ses messages jusqu'à sa fermeture ; faux si elle ne vient pas.
    fn se_ferme(&self) -> bool {
        let debut = Instant::now();
        while self.vit() && debut.elapsed() < GARDE_FOU {
            pomper();
        }
        !self.vit()
    }

    /// Ce que Récif dit de cette fenêtre.
    fn est_laisse_vide(&self) -> bool {
        let toutes = fenetres(std::process::id());
        let elle = toutes.iter().find(|f| f.hwnd == self.0);
        elle.expect("notre fenêtre").vue.laissee_vide
    }

    fn vit(&self) -> bool {
        // SAFETY: simple lecture.
        unsafe { IsWindow(Some(self.0)) }.as_bool()
    }
}

impl Drop for FauxWord {
    fn drop(&mut self) {
        // SAFETY: notre fenêtre, sur son fil ; déjà fermée, une erreur sans suite.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn creer(classe: PCWSTR, titre: PCWSTR, style: WINDOW_STYLE, parent: Option<HWND>) -> HWND {
    let discrete = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    // SAFETY: chaînes statiques ; fenêtre à ce fil, sans taille.
    unsafe {
        CreateWindowExW(
            discrete, classe, titre, style, 0, 0, 0, 0, parent, None, None, None,
        )
    }
    .expect("fenêtre d'essai")
}

/// Attend le filet en servant les messages : il demande son titre à la fenêtre.
fn attendre_un_regard(vu: &Receiver<()>) {
    let debut = Instant::now();
    while vu.try_recv().is_err() {
        assert!(debut.elapsed() < GARDE_FOU, "le filet ne regarde pas");
        pomper();
    }
}

/// Attend la fin d'un guet en servant les messages : s'il regarde encore, il demande son titre à la fenêtre.
fn finir(guet: thread::JoinHandle<()>) {
    let debut = Instant::now();
    while !guet.is_finished() {
        assert!(debut.elapsed() < GARDE_FOU, "le guet ne finit pas");
        pomper();
    }
    guet.join().unwrap();
}

/// Un autre programme `nom`, comme si l'utilisateur venait de le lancer ; il attend, sans fenêtre,
/// et finit avec l'essai.
struct AutreWord {
    processus: Child,
    _dossier: tempfile::TempDir,
}

impl AutreWord {
    fn lancer(nom: &str) -> Self {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let dossier = tempfile::tempdir().unwrap();
        let word = dossier.path().join(nom);
        // `sort` attend son entrée, qui ne vient pas.
        fs::copy(r"C:\Windows\System32\sort.exe", &word).unwrap();
        let processus = Command::new(&word)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Self {
            processus,
            _dossier: dossier,
        }
    }
}

impl Drop for AutreWord {
    fn drop(&mut self) {
        // Le nôtre, par sa poignée.
        let _ = self.processus.kill();
        let _ = self.processus.wait();
    }
}

/// La fin d'un guet, quand l'essai la fait venir.
struct Fin(HANDLE);

// SAFETY: une poignée d'événement sert depuis tous les fils.
unsafe impl Send for Fin {}
// SAFETY: comme au-dessus.
unsafe impl Sync for Fin {}

impl Fin {
    fn nouvelle() -> Arc<Self> {
        // SAFETY: sans pointeur ; la poignée est à nous.
        Arc::new(Self(
            unsafe { CreateEventW(None, true, false, None) }.unwrap(),
        ))
    }

    fn venir(&self) {
        // SAFETY: notre poignée, vivante.
        unsafe { SetEvent(self.0) }.unwrap();
    }
}

impl Drop for Fin {
    fn drop(&mut self) {
        // SAFETY: notre poignée, fermée une fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Une boîte de Word, visible à côté de sa fenêtre.
fn une_boite() -> FauxWord {
    FauxWord::nouveau_de(w!("_WwB"), WINDOW_STYLE(0))
}

#[test]
fn le_vide_paru_derriere_une_boite_se_referme_quand_elle_part() {
    let _seul = seul();
    let (vide, boite) = (FauxWord::nouveau(), une_boite());
    vide.montrer();
    boite.montrer();
    let (pid, nous) = (
        std::process::id(),
        Serveur::des_essais(false, false).ouvrir().unwrap(),
    );
    let (regarde, vu) = mpsc::channel();
    let tour = Cell::new(0);
    let filet = thread::spawn(move || {
        veiller(
            pid,
            nous.poignee(),
            GARDE_FOU,
            || {
                let _ = regarde.send(());
                // Le deuxième tour ne regarde rien : il dit seulement que le premier l'a fait.
                tour.replace(tour.get() + 1) != 1
            },
            || None,
        )
    });
    attendre_un_regard(&vu);
    let autre = une_boite();
    autre.montrer();
    attendre_un_regard(&vu);
    // L'une se cache, l'autre se détruit : le filet le voit de même.
    autre.cacher();
    drop(boite);
    assert!(vide.se_ferme());
    assert!(filet.join().unwrap());
}

#[test]
fn un_conge_regarde_encore_un_word_deja_congedie() {
    let _seul = seul();
    let vide = FauxWord::nouveau();
    vide.montrer();
    Serveur::des_essais(true, true).congedier(|| true, &[], maintenant());
    pomper();
    assert!(!vide.vit());
}

#[test]
fn apres_un_echec_le_vide_se_guette_tant_qu_une_boite_se_voit() {
    let _seul = seul();
    let (vide, boite) = (FauxWord::nouveau(), une_boite());
    vide.montrer();
    boite.montrer();
    Serveur::des_essais(false, true).guetter_le_vide(|| true, &[], maintenant());
    pomper();
    assert!(vide.vit(), "sa boîte se voit");
    boite.cacher();
    assert!(vide.se_ferme());
}

#[test]
fn un_word_dont_aucun_document_n_a_echoue_ne_se_referme_jamais() {
    let _seul = seul();
    let vide = FauxWord::nouveau();
    vide.montrer();
    // L'utilisateur vient de lancer Word sans document, pendant l'aperçu d'un vrai.
    Serveur::des_essais(false, false).congedier(|| true, &[], maintenant());
    Serveur::des_essais(true, false).congedier(|| true, &[], maintenant());
    pomper();
    assert!(vide.vit());
}

#[test]
fn un_word_laisse_vide_se_referme_sauf_s_il_a_servi() {
    let _seul = seul();
    let vide = FauxWord::nouveau();
    assert!(!vide.est_laisse_vide(), "cachée, elle ne gêne personne");

    // Le filet est tendu avant qu'elle ne se montre.
    let (pid, nous) = (
        std::process::id(),
        Serveur::des_essais(false, false).ouvrir().unwrap(),
    );
    let filet = thread::spawn(move || veiller(pid, nous.poignee(), GARDE_FOU, || true, || None));
    pomper();
    vide.montrer();
    assert!(vide.se_ferme());
    assert!(filet.join().unwrap());

    // L'utilisateur y a ouvert un document, puis l'a fermé : le ruban reste.
    let ruban = FauxWord::nouveau();
    ruban.montrer();
    assert!(ruban.est_laisse_vide());
    ruban.porter(w!("NetUIHWND"), true);
    assert!(!ruban.est_laisse_vide());
    drop(ruban);
    let document = FauxWord::nouveau();
    document.montrer();
    document.porter(w!("_WwB"), true);
    assert!(!document.est_laisse_vide());
    drop(document);
    // Un titre qui n'est plus celui de Word seul, ou une boîte de dialogue ouverte.
    let titree = FauxWord::nouveau();
    titree.montrer();
    // SAFETY: notre fenêtre, chaîne statique.
    unsafe { SetWindowTextW(titree.0, w!("Document1 - Word")) }.unwrap();
    assert!(!titree.est_laisse_vide());
    // SAFETY: comme au-dessus.
    unsafe { SetWindowTextW(titree.0, w!("Word")) }.unwrap();
    assert!(titree.est_laisse_vide());
    // SAFETY: notre fenêtre.
    let _ = unsafe { EnableWindow(titree.0, false) };
    assert!(!titree.est_laisse_vide());
}

/// Une heure où plus rien de ce qui vient de naître ne retient Récif.
fn plus_tard() -> u64 {
    maintenant() + (REPIT + Duration::from_secs(1)).as_nanos() as u64 / 100
}

#[test]
fn un_autre_word_qui_vient_de_naitre_retient_tout_meme_fini() {
    let _seul = seul();
    let nom = "word lance.exe";
    let mut nes = [Serveur::des_essais(false, false).nomme(nom)];
    let permis = |nes: &[Serveur], heure| {
        [Geste::FermerUneBoite, Geste::Arreter, Geste::Congedier]
            .map(|geste| est_permis(geste, &nes[0], nes, heure))
    };
    let autre = AutreWord::lancer(nom);
    assert_eq!(permis(&nes, maintenant()), [false; 3]);
    // Il a passé la main à celui de l'aperçu, et finit : la fenêtre de l'utilisateur est là-bas.
    drop(autre);
    assert_eq!(permis(&nes, maintenant()), [false; 3]);
    let reste = congedier_ceux(&mut nes, |_| true, maintenant()).expect("un congé remis");
    assert!(reste > Duration::ZERO && reste <= REPIT);
    let plus_tard = plus_tard();
    assert_eq!(permis(&nes, plus_tard), [true; 3]);
    assert_eq!(congedier_ceux(&mut nes, |_| true, plus_tard), None);
}

#[test]
fn une_fenetre_parue_quand_un_autre_word_vient_de_naitre_est_a_l_utilisateur() {
    let _seul = seul();
    let nom = "word de l'utilisateur.exe";
    let nes = [Serveur::des_essais(false, false).nomme(nom)];
    let (pid, fin) = (std::process::id(), Fin::nouvelle());
    let sienne = FauxWord::nouveau();
    let (regarde, vu) = mpsc::channel();
    let guet = {
        let (nes, fin) = (nes.clone(), Arc::clone(&fin));
        thread::spawn(move || {
            guetter(pid, fin.0, || {
                repit_de(nom, &nes, maintenant());
                let _ = regarde.send(());
            })
        })
    };
    // Celui du départ : elle est encore cachée.
    attendre_un_regard(&vu);
    let autre = AutreWord::lancer(nom);
    sienne.montrer();
    attendre_un_regard(&vu);
    drop(autre);
    fin.venir();
    finir(guet);
    // Le répit passé, elle est encore vide : ni le congé, ni le filet n'y touchent.
    assert_eq!(repit_de(nom, &nes, plus_tard()), None);
    assert!(!refermer(pid, || None));
    assert!(!veiller(pid, fin.0, Duration::ZERO, || true, || None));
    pomper();
    assert!(sienne.vit());
    // Une autre, parue depuis, est bien celle de l'aperçu.
    sienne.cacher();
    let vide = FauxWord::nouveau();
    vide.montrer();
    assert!(refermer(pid, || None));
    assert!(vide.se_ferme());
}

#[test]
fn ni_menu_ni_bulle_ni_point_d_insertion_ne_reveille_le_guet() {
    let _seul = seul();
    let (pid, fin) = (std::process::id(), Fin::nouvelle());
    let (word, second) = (FauxWord::nouveau(), FauxWord::nouveau());
    // Une boîte de dialogue, comme une fenêtre de PowerPoint, n'a de Word que la barre de titre.
    let titree = FauxWord::nouveau_de(w!("_WwB"), WS_CAPTION);
    word.montrer();
    let (regarde, vu) = mpsc::channel();
    let guet = {
        let fin = Arc::clone(&fin);
        thread::spawn(move || {
            guetter(pid, fin.0, || {
                let _ = regarde.send(());
            })
        })
    };
    attendre_un_regard(&vu);
    // L'utilisateur se sert de ce Word : un menu, une sous-fenêtre, son point d'insertion.
    for _ in 0..8 {
        // Une bordure seule n'est pas une barre de titre.
        let menu = FauxWord::nouveau_de(w!("_WwB"), WS_BORDER);
        menu.montrer();
        menu.cacher();
        let enfant = word.porter(w!("_WwB"), false);
        // SAFETY: nos fenêtres ; une annonce comme Windows en fait.
        unsafe {
            let _ = ShowWindow(enfant, SW_SHOWNA);
            NotifyWinEvent(EVENT_OBJECT_SHOW, word.0, OBJID_CARET.0, 0);
            NotifyWinEvent(EVENT_OBJECT_SHOW, word.0, OBJID_WINDOW.0, 1);
        }
    }
    // Celles-là comptent : annoncées après les autres, elles valent chacune leur seul regard.
    for vraie in [second, titree] {
        vraie.montrer();
        attendre_un_regard(&vu);
    }
    fin.venir();
    finir(guet);
    assert_eq!(vu.try_iter().count(), 0);
}

#[test]
fn le_filet_regarde_une_derniere_fois_quand_le_repit_finit() {
    let _seul = seul();
    let vide = FauxWord::nouveau();
    vide.montrer();
    let (pid, nous) = (
        std::process::id(),
        Serveur::des_essais(false, false).ouvrir().unwrap(),
    );
    // Sa veille est déjà finie quand le répit, qui l'a empêché d'agir, le permet.
    let repits = Cell::new(2);
    let filet = thread::spawn(move || {
        veiller(
            pid,
            nous.poignee(),
            Duration::ZERO,
            || true,
            || {
                let reste = repits.replace(repits.get().max(1) - 1);
                (reste > 1).then_some(Duration::from_millis(1))
            },
        )
    });
    assert!(vide.se_ferme());
    assert!(filet.join().unwrap());
}

#[test]
fn le_filet_ne_se_referme_que_sur_une_fenetre_vide_et_seule() {
    let vue = |visible, laissee_vide| Vue {
        visible,
        a_un_maitre: false,
        sans_document: false,
        laissee_vide,
    };
    let refermer = |fenetres: &[Vue], repit| permis(Geste::Refermer, fenetres, repit);
    let (cachee, vide, autre) = (vue(false, false), vue(true, true), vue(true, false));
    assert!(refermer(&[cachee, vide], false));
    // Une boîte de dialogue, l'écran d'ouverture d'un document, une seconde fenêtre : quelqu'un s'en sert.
    assert!(!refermer(&[vide, autre], false));
    assert!(!refermer(&[vide, vide], false));
    assert!(!refermer(&[autre], false));
    assert!(!refermer(&[cachee], false));
    assert!(!refermer(&[], false));
    // Récif vient de faire ouvrir un document.
    assert!(!refermer(&[vide], true));
    // Vide ou non, elle interdit tout le reste, comme avant.
    for geste in [Geste::FermerUneBoite, Geste::Arreter, Geste::Congedier] {
        assert!(!permis(geste, &[vide], false), "{geste:?}");
    }
}
