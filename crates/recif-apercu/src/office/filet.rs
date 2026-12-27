//! Le Word vide que l'aperçu laisserait à l'écran : sa boîte de conversion refermée, Word montre sa
//! fenêtre au lieu de finir, tout de suite ou juste après son congé (R932). Le filet la referme, si
//! personne n'y a rien ouvert : ce qui le dit est dans `fenetres.rs`.

use std::cell::Cell;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HWND, WAIT_TIMEOUT};
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_HIDE, EVENT_OBJECT_SHOW, GA_PARENT, GWL_STYLE, GetAncestor,
    GetDesktopWindow, GetWindowLongPtrW, IsWindow, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, OBJID_WINDOW, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    WINEVENT_OUTOFCONTEXT, WS_CAPTION,
};

use super::autres::est_a_lui;
use super::fenetres::{FENETRE_DE_WORD, FenetreVue, classe, fenetres, fermer};
use super::gestes::{Geste, permis};
use super::processus::Ouvert;

/// Word finit 2,5 s après son congé, ou se montre dans le même instant ; le reste est pour un PC chargé.
const VEILLE: Duration = Duration::from_secs(30);

/// Veille sur le Word `pid`, sur un fil à part qui finit avec lui, ou au bout de 30 s. `libre` dit si plus
/// aucun document ne s'y montre ; `repit` dit le temps à laisser à l'utilisateur ; `ferme` apprend que sa fenêtre
/// vide a été refermée.
pub(super) fn tendre(
    pid: u32,
    word: Ouvert,
    libre: impl Fn() -> bool + Send + 'static,
    repit: impl Fn() -> Option<Duration> + Send + 'static,
    ferme: impl FnOnce() + Send + 'static,
) {
    let fil = thread::Builder::new().name("recif-office-filet".into());
    // Le fil refusé, ou fini trop tôt, le prochain congé regardera encore.
    let _ = fil.spawn(move || {
        if veiller(pid, word.poignee(), VEILLE, libre, repit) {
            ferme();
        }
    });
}

/// La fenêtre vide parmi ces `fenetres` d'un programme, si c'est tout ce qu'il montre, et que l'utilisateur
/// ne l'a pas fait paraître.
fn fenetre_vide(fenetres: &[FenetreVue]) -> Option<HWND> {
    let vues: Vec<_> = fenetres.iter().map(|f| f.vue).collect();
    let vide = fenetres
        .iter()
        .find(|f| f.vue.laissee_vide && !est_a_lui(f.hwnd))?;
    permis(Geste::Refermer, &vues, false).then_some(vide.hwnd)
}

/// Referme la fenêtre vide du programme `pid`, si c'est tout ce qu'il montre et qu'aucun `repit` ne court ;
/// vrai si c'est demandé.
pub(super) fn refermer(pid: u32, repit: impl Fn() -> Option<Duration>) -> bool {
    // Dans cet ordre : une fenêtre parue après ce regard n'a pas encore pu être dite à l'utilisateur.
    let vues = fenetres(pid);
    let vide = || fenetre_vide(&vues).inspect(|&vide| fermer(vide));
    repit().is_none() && vide().is_some()
}

/// Attend que `pid` montre une fenêtre vide et la referme, jusqu'à la fin du processus `fin`, ou `delai` au
/// plus ; vrai si c'est fait. `repit` dit le temps à laisser d'abord à l'utilisateur, et retient les fenêtres
/// qui sont à lui ; une autre, vue pendant ce temps, se regarde encore une fois quand il finit, même après
/// `delai`. Rien ne tourne en attendant : Windows réveille le fil à chaque fenêtre qui paraît ou s'en va.
pub(super) fn veiller(
    pid: u32,
    fin: HANDLE,
    delai: Duration,
    libre: impl Fn() -> bool,
    repit: impl Fn() -> Option<Duration>,
) -> bool {
    let _ecoute = Ecoute::du_programme(pid, EVENT_OBJECT_HIDE, reveiller_le_filet);
    let echeance = Instant::now() + delai;
    // La fin du répit.
    let mut pas_avant = Instant::now();
    loop {
        // Le premier tour voit ce qui s'est montré avant l'écoute.
        pomper();
        let avant = ANNONCES.get();
        let maintenant = Instant::now();
        let vues = fenetres(pid);
        if vues.iter().any(|f| f.vue.visible) {
            if let Some(reste) = repit() {
                pas_avant = maintenant + reste;
            } else if libre()
                && let Some(vide) = fenetre_vide(&vues)
            {
                fermer(vide);
                return true;
            }
        }
        let heure = if maintenant < pas_avant {
            pas_avant
        } else {
            echeance
        };
        if maintenant >= heure {
            return false;
        }
        if !attendre_une_annonce(avant, fin, Some(heure)) {
            return false;
        }
    }
}

/// Guette le programme `pid`, sur un fil à part qui finit avec lui : voir [`guetter`].
pub(super) fn surveiller(pid: u32, programme: Ouvert, regarder: impl Fn() + Send + 'static) {
    let fil = thread::Builder::new().name("recif-office-guet".into());
    // Le fil refusé, les autres regards restent : la garde, le filet et le congé.
    let _ = fil.spawn(move || guetter(pid, programme.poignee(), regarder));
}

/// Appelle `regarder` tout de suite, puis chaque fois que le programme `pid` montre une vraie fenêtre, jusqu'à
/// `fin`. L'utilisateur peut se servir de ce programme des heures : ni ses menus, ni ses bulles, ni ce qu'il
/// tape ne font regarder.
pub(super) fn guetter(pid: u32, fin: HANDLE, regarder: impl Fn()) {
    let _ecoute = Ecoute::du_programme(pid, EVENT_OBJECT_SHOW, reveiller_le_guet);
    loop {
        pomper();
        let avant = ANNONCES.get();
        regarder();
        if !attendre_une_annonce(avant, fin, None) {
            return;
        }
    }
}

/// Attend qu'une annonce compte, après les `avant` premières, ou que l'heure `jusqu_a` vienne ; faux si `fin`
/// est venue. Une annonce arrivée pendant le regard d'avant compte aussi : elle ne réveillerait plus personne.
fn attendre_une_annonce(avant: u32, fin: HANDLE, jusqu_a: Option<Instant>) -> bool {
    loop {
        pomper();
        let reste = jusqu_a.map(|heure| heure.saturating_duration_since(Instant::now()));
        if ANNONCES.get() != avant || reste.is_some_and(|r| r.is_zero()) {
            return true;
        }
        if !attendre(fin, reste) {
            return false;
        }
    }
}

/// Attend une nouvelle des fenêtres, ou la fin du délai, s'il y en a un ; faux si `fin` est venue.
fn attendre(fin: HANDLE, delai: Option<Duration>) -> bool {
    // SAFETY: poignée vivante, tenue par l'appelant.
    let recu = unsafe {
        MsgWaitForMultipleObjectsEx(
            Some(&[fin]),
            // Arrondi au-dessus : jamais un tour à vide avant l'heure.
            delai.map_or(INFINITE, |d| d.as_millis() as u32 + 1),
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };
    // Un seul objet attendu : 1, c'est la file des messages.
    recu == WAIT_TIMEOUT || recu.0 == 1
}

/// Sert la file de ce fil : Windows y livre ses annonces.
fn pomper() {
    let mut message = MSG::default();
    // SAFETY: message local.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

type Rappel = unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32);

/// L'écoute des fenêtres qu'un programme montre, et cache, s'il le faut ; lâchée, elle cesse.
struct Ecoute(HWINEVENTHOOK);

impl Ecoute {
    /// `rappel` reçoit les annonces, de `EVENT_OBJECT_SHOW` à `derniere`.
    fn du_programme(pid: u32, derniere: u32, rappel: Rappel) -> Self {
        // SAFETY: une fonction de ce module, appelée sur ce fil quand il pompe ses messages.
        Self(unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                derniere,
                None,
                Some(rappel),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        })
    }
}

impl Drop for Ecoute {
    fn drop(&mut self) {
        // SAFETY: notre écoute, sur son fil ; nulle si Windows l'a refusée, une erreur sans suite.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

thread_local! {
    /// Combien d'annonces ont compté pour ce fil.
    static ANNONCES: Cell<u32> = const { Cell::new(0) };
}

/// Une fenêtre de premier rang se montre ou se cache : [`veiller`] regarde de nouveau. Détruite depuis, on ne
/// sait plus ce qu'elle était : elle compte.
unsafe extern "system" fn reveiller_le_filet(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    objet: i32,
    enfant: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: simple lecture.
    let partie = || !unsafe { IsWindow(Some(hwnd)) }.as_bool();
    if est_une_fenetre(objet, enfant) && (est_de_premier_rang(hwnd) || partie()) {
        compter();
    }
}

/// Une vraie fenêtre se montre : [`guetter`] regarde.
unsafe extern "system" fn reveiller_le_guet(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    objet: i32,
    enfant: i32,
    _: u32,
    _: u32,
) {
    if est_une_fenetre(objet, enfant) && est_de_premier_rang(hwnd) && est_une_vraie_fenetre(hwnd) {
        compter();
    }
}

fn compter() {
    ANNONCES.set(ANNONCES.get().wrapping_add(1));
}

/// Vrai si l'annonce parle d'une fenêtre, pas du point d'insertion ni d'un élément qu'elle porte.
fn est_une_fenetre(objet: i32, enfant: i32) -> bool {
    objet == OBJID_WINDOW.0 && enfant == 0
}

fn est_de_premier_rang(hwnd: HWND) -> bool {
    // SAFETY: simples lectures ; une fenêtre partie n'a plus de parent.
    unsafe { GetAncestor(hwnd, GA_PARENT) == GetDesktopWindow() }
}

/// Celle de Word, ou toute autre à barre de titre (PowerPoint, une boîte de dialogue) : ni un menu, ni une
/// bulle, qui sont aussi de premier rang.
fn est_une_vraie_fenetre(hwnd: HWND) -> bool {
    // SAFETY: simple lecture.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    style & WS_CAPTION.0 == WS_CAPTION.0 || classe(hwnd) == FENETRE_DE_WORD
}
