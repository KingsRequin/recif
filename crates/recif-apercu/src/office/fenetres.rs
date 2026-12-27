//! Les fenêtres des autres programmes : leur classe, ce qui s'en voit, et de quoi les fermer.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GetClassNameW, GetWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::BOOL;

use super::gestes::Vue;
use super::molette::TABLEAU;

/// La fenêtre principale d'Excel.
const FENETRE_D_EXCEL: &str = "XLMAIN";
/// Celle de Word, cachée quand il ne sert que l'aperçu ; son titre sans document ; et la zone des
/// documents, seule à se voir dans une fenêtre qui n'en a jamais eu.
pub(super) const FENETRE_DE_WORD: &str = "OpusApp";
const WORD_SANS_DOCUMENT: &str = "Word";
const ZONE_DE_WORD: &str = "_WwF";

/// Demande à `hwnd` de se fermer, comme sa croix.
pub(super) fn fermer(hwnd: HWND) {
    // SAFETY: posté, sans attente ; une fenêtre partie rend une erreur.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub(super) struct FenetreVue {
    pub hwnd: HWND,
    pub classe: String,
    pub vue: Vue,
}

/// Les fenêtres de premier rang du processus `pid`.
pub(super) fn fenetres(pid: u32) -> Vec<FenetreVue> {
    premier_rang()
        .into_iter()
        .filter(|&hwnd| processus_de(hwnd) == pid)
        .map(|hwnd| (hwnd, classe(hwnd)))
        .map(|(hwnd, classe)| FenetreVue {
            hwnd,
            // SAFETY: sans pointeur ; une fenêtre partie entre-temps rend une erreur.
            vue: unsafe {
                Vue {
                    visible: IsWindowVisible(hwnd).as_bool(),
                    a_un_maitre: GetWindow(hwnd, GW_OWNER).is_ok(),
                    sans_document: classe == FENETRE_D_EXCEL && !a_un_classeur(hwnd),
                    laissee_vide: classe == FENETRE_DE_WORD && est_laissee_vide(hwnd),
                }
            },
            classe,
        })
        .collect()
}

/// Les fenêtres de premier rang de la session.
pub(super) fn premier_rang() -> Vec<HWND> {
    let mut toutes: Vec<HWND> = Vec::new();
    // SAFETY: `ajouter` n'écrit que dans `toutes`, qui vit pendant l'énumération.
    let _ = unsafe { EnumWindows(Some(ajouter), LPARAM(&raw mut toutes as isize)) };
    toutes
}

/// Le processus de `hwnd` ; 0 si elle est partie.
pub(super) fn processus_de(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: sortie locale.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Vrai si la fenêtre d'Excel `hwnd` porte un classeur.
fn a_un_classeur(hwnd: HWND) -> bool {
    enfants(hwnd).any(|enfant| classe(enfant) == TABLEAU)
}

/// Vrai si la fenêtre de Word `hwnd`, visible, est restée comme l'aperçu l'a fait naître. Le premier
/// document que l'utilisateur y ouvre ou y commence lui donne un ruban, qu'elle garde après lui : une
/// fenêtre vidée par l'utilisateur n'est donc jamais prise pour une autre (mesuré, R932).
fn est_laissee_vide(hwnd: HWND) -> bool {
    // SAFETY: sans pointeur ; éteinte, elle attend une boîte de dialogue.
    let allumee = unsafe { IsWindowEnabled(hwnd) }.as_bool();
    // SAFETY: comme au-dessus ; une fenêtre partie rend faux.
    let visibles = enfants(hwnd).filter(|&enfant| unsafe { IsWindowVisible(enfant) }.as_bool());
    allumee && titre(hwnd) == WORD_SANS_DOCUMENT && visibles.map(classe).eq([ZONE_DE_WORD])
}

/// Tout ce que porte la fenêtre `hwnd`, à toute profondeur.
pub(super) fn enfants(hwnd: HWND) -> impl Iterator<Item = HWND> {
    let mut enfants: Vec<HWND> = Vec::new();
    // SAFETY: `ajouter` n'écrit que dans `enfants`, qui vit pendant l'énumération.
    let _ =
        unsafe { EnumChildWindows(Some(hwnd), Some(ajouter), LPARAM(&raw mut enfants as isize)) };
    enfants.into_iter()
}

pub(super) unsafe extern "system" fn ajouter(hwnd: HWND, liste: LPARAM) -> BOOL {
    // SAFETY: l'adresse d'un `Vec<HWND>` de l'appelant, à lui seul pendant l'énumération.
    unsafe { &mut *(liste.0 as *mut Vec<HWND>) }.push(hwnd);
    true.into()
}

pub(super) fn classe(hwnd: HWND) -> String {
    let mut nom = [0u16; 64];
    // SAFETY: tampon local ; lit sans parler à la fenêtre.
    let lus = unsafe { GetClassNameW(hwnd, &mut nom) };
    String::from_utf16_lossy(&nom[..lus.max(0) as usize])
}

/// Le titre d'une fenêtre, ou son début.
fn titre(hwnd: HWND) -> String {
    let mut texte = [0u16; 64];
    // SAFETY: tampon local ; d'un autre programme, Windows rend le titre qu'il connaît, sans lui parler.
    let lus = unsafe { GetWindowTextW(hwnd, &mut texte) };
    String::from_utf16_lossy(&texte[..lus.max(0) as usize])
}
