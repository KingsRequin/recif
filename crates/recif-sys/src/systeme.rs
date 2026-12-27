//! Le processus : sa façon de réagir aux erreurs critiques, sa mémoire, les tailles de ses
//! icônes, les animations de Windows, le premier plan, une appli en plein écran et ses fenêtres
//! visibles.

use std::time::Duration;

use windows::Win32::Foundation::{FILETIME, HANDLE, HWND, LPARAM};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Diagnostics::Debug::{
    GetErrorMode, SEM_FAILCRITICALERRORS, SetErrorMode, THREAD_ERROR_MODE,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetProcessTimes, GetThreadTimes,
    OpenProcessToken, TerminateProcess,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SM_CXICON,
    SM_CXSMICON, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetForegroundWindow, SystemParametersInfoW,
};
use windows::core::{BOOL, Owned};

/// Pour tout le processus et tous ses fils : un lecteur amovible sans disque (lecteur de carte
/// vide, lecteur optique) rend une erreur au lieu d'afficher la boîte « Insérez un disque ».
/// Les autres réglages d'erreur du processus sont gardés.
pub fn ignorer_les_erreurs_critiques() {
    // SAFETY: lecture puis écriture du mode d'erreur du processus, sans pointeur.
    unsafe {
        SetErrorMode(THREAD_ERROR_MODE(GetErrorMode()) | SEM_FAILCRITICALERRORS);
    }
}

/// Arrête ce processus sur-le-champ, sans rien finir : les bibliothèques n'en savent rien, et un fil figé ne peut pas le
/// retenir comme il retiendrait `std::process::exit`.
pub fn arreter_ce_processus(code: u32) {
    // SAFETY: le pseudo-handle du processus courant ; rien ne s'exécute après.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), code) };
}

/// Vrai si ce processus a les droits d'administrateur, ou si Windows ne le dit pas.
pub fn est_administrateur() -> bool {
    let mut droits = TOKEN_ELEVATION::default();
    let mut ecrits = 0;
    // SAFETY: le jeton de ce processus, fermé par `Owned` ; `droits` a la taille dite et vit pendant l'appel.
    let lu = unsafe {
        let mut jeton = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut jeton).and_then(|()| {
            let jeton = Owned::new(jeton);
            GetTokenInformation(
                *jeton,
                TokenElevation,
                Some((&raw mut droits).cast()),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut ecrits,
            )
        })
    };
    lu.is_err() || droits.TokenIsElevated != 0
}

/// L'heure ([`crate::signal::horloge`]) à laquelle l'utilisateur a touché la souris ou le clavier pour la dernière fois ;
/// maintenant, si Windows ne la dit pas.
pub fn dernier_geste() -> u64 {
    let mut dernier = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let maintenant = crate::signal::horloge();
    // SAFETY: structure à sa taille, vivante pendant l'appel.
    if unsafe { GetLastInputInfo(&mut dernier) }.as_bool() {
        // Windows compte ici sur 32 bits, qui repartent de zéro tous les 49 jours.
        let depuis = (maintenant as u32).wrapping_sub(dernier.dwTime);
        // Un geste fait pendant l'appel paraîtrait vieux de 49 jours.
        if depuis < u32::MAX / 2 {
            return maintenant.saturating_sub(depuis.into());
        }
    }
    maintenant
}

/// Vrai si Windows anime l'intérieur des fenêtres (Accessibilité, « Effets d'animation ») ; vrai
/// aussi si le réglage ne se lit pas.
pub fn animations_voulues() -> bool {
    let mut voulues = BOOL::from(true);
    // SAFETY: le réglage lu est un BOOL, écrit dans le nôtre, vivant pendant l'appel.
    let lu = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut voulues).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    lu.is_err() || voulues.as_bool()
}

/// Vrai si une autre appli occupe tout l'écran, ou si personne n'est devant (session verrouillée, écran
/// de veille). Faux sans rien demander à Windows quand ce processus est au premier plan, et si l'état ne
/// se lit pas.
pub fn ecran_pris() -> bool {
    let mut devant = 0;
    // SAFETY: lectures sans condition ; `devant` vit pendant l'appel, et reste nul sans fenêtre.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut devant)) };
    // SAFETY: lecture sans argument.
    if devant == unsafe { GetCurrentProcessId() } {
        return false;
    }
    // SAFETY: lecture sans argument.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(prend_l_ecran)
}

/// Les réglages de présentation (`QUNS_PRESENTATION_MODE`), l'heure calme et une appli du Store
/// (`QUNS_APP`) ne disent pas que l'écran est couvert.
fn prend_l_ecran(etat: QUERY_USER_NOTIFICATION_STATE) -> bool {
    [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_NOT_PRESENT].contains(&etat)
}

/// La mémoire privée du processus (`PrivateUsage`), en octets.
pub fn memoire_privee() -> Option<u64> {
    // SAFETY: le pseudo-handle du processus courant, qui ne se ferme pas.
    memoire_de(unsafe { GetCurrentProcess() })
}

/// Le plus haut qu'a atteint la mémoire privée du processus depuis son début, en octets.
pub fn memoire_au_plus_haut() -> Option<u64> {
    // SAFETY: le pseudo-handle du processus courant, qui ne se ferme pas.
    compteurs_de(unsafe { GetCurrentProcess() }).map(|c| c.PeakPagefileUsage as u64)
}

/// La mémoire privée de `processus`, une poignée vivante qui a le droit de le regarder.
pub(crate) fn memoire_de(processus: HANDLE) -> Option<u64> {
    compteurs_de(processus).map(|c| c.PrivateUsage as u64)
}

fn compteurs_de(processus: HANDLE) -> Option<PROCESS_MEMORY_COUNTERS_EX> {
    let mut compteurs = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: une poignée vivante ; la structure locale est complète et sa
    // taille est donnée.
    unsafe {
        GetProcessMemoryInfo(
            processus,
            &mut compteurs as *mut PROCESS_MEMORY_COUNTERS_EX as *mut _,
            compteurs.cb,
        )
    }
    .ok()?;
    Some(compteurs)
}

/// Le temps de processeur consommé par le processus depuis son début (noyau et utilisateur,
/// tous fils confondus) : pour les mesures de consommation.
pub fn temps_processeur() -> Option<Duration> {
    // SAFETY: le pseudo-handle du processus courant ; `lire_les_temps` donne des FILETIME vivants.
    lire_les_temps(|[creation, fin, noyau, utilisateur]| unsafe {
        GetProcessTimes(GetCurrentProcess(), creation, fin, noyau, utilisateur)
    })
}

/// Le même, pour le seul fil appelant ; Windows le compte par tranches de 15,6 ms environ.
pub fn temps_du_fil() -> Option<Duration> {
    // SAFETY: le pseudo-handle du fil courant ; `lire_les_temps` donne des FILETIME vivants.
    lire_les_temps(|[creation, fin, noyau, utilisateur]| unsafe {
        GetThreadTimes(GetCurrentThread(), creation, fin, noyau, utilisateur)
    })
}

/// La somme des temps noyau et utilisateur que remplit `lire` (création, fin, noyau, utilisateur).
fn lire_les_temps(
    lire: impl FnOnce([&mut FILETIME; 4]) -> windows::core::Result<()>,
) -> Option<Duration> {
    let mut temps = [FILETIME::default(); 4];
    lire(temps.each_mut()).ok()?;
    // Des intervalles de 100 ns, en deux mots de 32 bits.
    let cents_de_ns = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    let [_, _, noyau, utilisateur] = temps.map(cents_de_ns);
    Some(Duration::from_nanos((noyau + utilisateur) * 100))
}

/// Les côtés, en pixels, de la petite icône d'une fenêtre (barre de titre, Alt+Tab réduit) et
/// de la grande (barre des tâches, Alt+Tab), à l'échelle de l'écran principal.
pub fn tailles_des_icones() -> (u32, u32) {
    // SAFETY: lectures de métriques du système, sans pointeur.
    let (petite, grande) = unsafe {
        let dpi = GetDpiForSystem();
        (
            GetSystemMetricsForDpi(SM_CXSMICON, dpi),
            GetSystemMetricsForDpi(SM_CXICON, dpi),
        )
    };
    (petite.max(16) as u32, grande.max(32) as u32)
}

/// Met la fenêtre `fenetre` au premier plan, si Windows le permet (le lancement qui a transmis
/// sa demande y autorise l'instance : voir `instance`).
pub fn premier_plan(fenetre: isize) {
    // SAFETY: une fenêtre de premier niveau du processus ; un refus est sans effet.
    unsafe {
        let _ = SetForegroundWindow(HWND(fenetre as *mut std::ffi::c_void));
    }
}

/// Le nombre de fenêtres de premier niveau visibles du processus : le rendu hors écran vérifie
/// qu'il n'en a montré aucune.
pub fn fenetres_visibles_du_processus() -> usize {
    // SAFETY: simple lecture.
    fenetres_visibles(unsafe { GetCurrentProcessId() }).len()
}

/// Les fenêtres de premier niveau visibles du processus `pid`.
fn fenetres_visibles(pid: u32) -> Vec<HWND> {
    struct Recherche {
        pid: u32,
        trouvees: Vec<HWND>,
    }
    unsafe extern "system" fn une_fenetre(fenetre: HWND, recherche: LPARAM) -> BOOL {
        // SAFETY: `recherche` est la structure passée à EnumWindows, vivante pendant l'appel.
        let recherche = unsafe { &mut *(recherche.0 as *mut Recherche) };
        let mut pid = 0;
        // SAFETY: simples lectures sur une fenêtre que Windows vient de nommer.
        let visible = unsafe {
            GetWindowThreadProcessId(fenetre, Some(&mut pid));
            IsWindowVisible(fenetre).as_bool()
        };
        if visible && pid == recherche.pid {
            recherche.trouvees.push(fenetre);
        }
        true.into()
    }
    let mut recherche = Recherche {
        pid,
        trouvees: Vec::new(),
    };
    // SAFETY: rappel appelé pendant l'énumération seulement ; `recherche` vit jusqu'au bout. Un
    // échec laisse la liste lue jusque-là.
    unsafe {
        let _ = EnumWindows(
            Some(une_fenetre),
            LPARAM(&mut recherche as *mut Recherche as isize),
        );
    }
    recherche.trouvees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_petite_icone_est_plus_petite_que_la_grande() {
        let (petite, grande) = tailles_des_icones();
        assert!(petite >= 16 && petite < grande, "{petite} / {grande}");
    }

    #[test]
    fn seul_un_plein_ecran_ou_une_session_sans_personne_prend_l_ecran() {
        let pris: Vec<i32> = (1..=7)
            .filter(|&n| prend_l_ecran(QUERY_USER_NOTIFICATION_STATE(n)))
            .collect();
        assert_eq!(pris, [1, 2, 3]);
    }

    #[test]
    fn erreurs_critiques_ignorees_sans_perdre_les_autres_reglages() {
        ignorer_les_erreurs_critiques();
        // SAFETY: lecture du mode d'erreur du processus.
        let mode = unsafe { GetErrorMode() };
        assert_ne!(mode & SEM_FAILCRITICALERRORS.0, 0);
    }

    #[test]
    fn les_temps_de_processeur_croissent_avec_le_travail() {
        for lire in [temps_processeur, temps_du_fil] {
            let avant = lire().expect("temps lu");
            // Du calcul que l'optimiseur ne retire pas.
            let somme =
                (0..40_000_000u64).fold(0, |a, x| std::hint::black_box(a ^ x.wrapping_mul(31)));
            std::hint::black_box(somme);
            let apres = lire().expect("temps lu");
            assert!(apres > avant, "{avant:?} puis {apres:?}");
        }
    }

    #[test]
    fn memoire_privee_lue() {
        let octets = memoire_privee().expect("mémoire lue");
        assert!(octets > 1024 * 1024, "{octets} octets");
        // 64 Mio pris puis rendus : le plus haut s'en souvient.
        drop(std::hint::black_box(vec![1u8; 64 << 20]));
        let haut = memoire_au_plus_haut().expect("plus haut lu");
        assert!(haut >= 64 << 20, "{haut} octets");
    }

    #[test]
    fn fenetre_visible_du_processus_comptee() {
        use crate::essais::jamais_au_premier_plan;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SW_SHOWNA, ShowWindow, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_POPUP,
        };
        use windows::core::w;

        // D'autres essais du processus montrent leurs fenêtres en même temps : on regarde
        // celle-ci, pas le total. Une fenêtre de la classe « STATIC » du système, hors des
        // écrans, sans activation ni bouton dans la barre des tâches.
        // SAFETY: création d'une fenêtre sur le fil du test.
        let fenetre = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("essai"),
                WS_POPUP,
                -32000,
                -32000,
                10,
                10,
                None,
                None,
                None,
                None,
            )
        }
        .expect("fenêtre d'essai");
        // SAFETY: simple lecture.
        let nous = unsafe { GetCurrentProcessId() };
        assert!(!fenetres_visibles(nous).contains(&fenetre), "cachée");
        // SAFETY: la fenêtre du test, montrée sans être activée.
        let _ = unsafe { ShowWindow(fenetre, SW_SHOWNA) };
        jamais_au_premier_plan("fenêtre visible comptée");
        assert!(fenetres_visibles(nous).contains(&fenetre), "montrée");
        assert!(fenetres_visibles_du_processus() >= 1);
        // Celles d'un autre processus ne sont pas les nôtres.
        assert!(!fenetres_visibles(nous + 4).contains(&fenetre));
        // SAFETY: la fenêtre du test, sur son fil.
        unsafe { DestroyWindow(fenetre) }.expect("fenêtre détruite");
        assert!(!fenetres_visibles(nous).contains(&fenetre), "détruite");
    }
}
