//! Les essais de la barre de titre avec de vraies fenêtres (cachées), créées sur le fil du test.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use recif_core::chrome::{RectLogique, ZonesTitre};
use recif_core::depot::{EffetsDepot, Touches};
use windows::Win32::Foundation::{
    DRAGDROP_E_ALREADYREGISTERED, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateSolidBrush, DeleteObject, EnumDisplayMonitors, FillRect, GetDC,
    GetMonitorInfoW, GetPixel, GetUpdateRect, HDC, HMONITOR, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow, ReleaseDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{RegisterDragDrop, RevokeDragDrop};
use windows::Win32::System::Shutdown::ShutdownBlockReasonQuery;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, ENDSESSION_CRITICAL,
    GWL_EXSTYLE, GetClientRect, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, HTCAPTION,
    HTCLIENT, HTLEFT, HTMAXBUTTON, HTTOP, HTTOPLEFT, IsIconic, IsWindowVisible, KillTimer,
    MINMAXINFO, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SC_MAXIMIZE, SET_WINDOW_POS_FLAGS,
    SIZE_MAXIMIZED, SW_HIDE, SW_MAXIMIZE, SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SendMessageW, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindow, WINDOW_EX_STYLE,
    WINDOW_STYLE, WINDOWPLACEMENT, WINDOWPOS, WM_APPCOMMAND, WM_CLIPBOARDUPDATE, WM_CREATE,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_EXITSIZEMOVE, WM_GETMINMAXINFO,
    WM_INPUTLANGCHANGE, WM_KILLFOCUS, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN,
    WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCXBUTTONDOWN, WM_NCXBUTTONUP, WM_PAINT,
    WM_QUERYENDSESSION, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WM_WINDOWPOSCHANGING, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW, WPF_RESTORETOMAXIMIZED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZE, WS_OVERLAPPEDWINDOW,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

use super::barres::Bord;
use super::crochet::CROCHET;
use super::geometrie::{
    TAILLE_ABSURDE, cadre_au_dpi, concerne_les_barres, epaisseur_cadre, est_agrandie, poser_barres,
    taille_max,
};
use super::theme::decouvert;
use super::{BarreDeTitre, BoucleModale, CLASSE_FENETRE, Habit, ModeDesApplis, Sens};
use crate::depot::{CibleDepot, Hote, IDataObject, Issue};
use crate::essais::jamais_au_premier_plan;
use crate::glisser::{Depart, IssueDuGlisser};
use crate::place;

const AUTRE_CLASSE: &str = "Recif.Essai.Autre";

thread_local! {
    /// Les commandes `WM_APPCOMMAND` arrivées à la procédure des fenêtres d'essai de ce fil.
    static COMMANDES_RECUES: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    /// Les `WM_SETTINGCHANGE` arrivés à la procédure des fenêtres d'essai de ce fil : à chacun, winit
    /// reposerait le thème de la fenêtre.
    static REGLAGES_RECUS: Cell<u32> = const { Cell::new(0) };
    /// Les calculs du cadre (`WM_NCCALCSIZE`) des fenêtres d'essai de ce fil.
    static CADRES_CALCULES: Cell<u32> = const { Cell::new(0) };
    /// Les `WM_SIZE` (type, largeur, hauteur) et `WM_DPICHANGED` (`None`) arrivés à la procédure
    /// des fenêtres d'essai de ce fil, comme winit les voit.
    static TAILLES_RECUES: RefCell<Vec<Option<(u32, i32, i32)>>> = const { RefCell::new(Vec::new()) };
}

/// Rend et oublie les commandes arrivées à la procédure des fenêtres d'essai de ce fil.
fn commandes_recues() -> Vec<u16> {
    COMMANDES_RECUES.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

unsafe extern "system" fn procedure_essai(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Comme winit : `WM_WINDOWPOSCHANGING` est répondu sans `DefWindowProc`, qui borne
    // sinon la taille à celle du bureau.
    if msg == WM_WINDOWPOSCHANGING {
        return LRESULT(0);
    }
    // Jamais à `DefWindowProc` : il remonte la commande au shell, qui l'exécute pour de bon (la
    // commande 8, `APPCOMMAND_VOLUME_MUTE`, coupait le son de Windows à chaque `cargo test`).
    // Elle est notée : la vraie fenêtre la laisse aller à Windows, le test le vérifie ici.
    if msg == WM_APPCOMMAND {
        let commande = ((lparam.0 >> 16) as u16) & 0x0FFF;
        COMMANDES_RECUES.with(|c| c.borrow_mut().push(commande));
        return LRESULT(1);
    }
    if msg == WM_NCCALCSIZE {
        CADRES_CALCULES.set(CADRES_CALCULES.get() + 1);
    }
    if msg == WM_SETTINGCHANGE {
        REGLAGES_RECUS.set(REGLAGES_RECUS.get() + 1);
    }
    if msg == WM_SIZE {
        let largeur = (lparam.0 & 0xFFFF) as i32;
        let hauteur = ((lparam.0 >> 16) & 0xFFFF) as i32;
        TAILLES_RECUES.with(|t| {
            t.borrow_mut()
                .push(Some((wparam.0 as u32, largeur, hauteur)))
        });
    }
    if msg == WM_DPICHANGED {
        TAILLES_RECUES.with(|t| t.borrow_mut().push(None));
    }
    // Comme winit : ses styles étendus sont réécrits pendant la création (`WM_STYLECHANGING`
    // passe donc par notre procédure avant `WM_CREATE`).
    if msg == WM_CREATE {
        // SAFETY: notre fenêtre, en cours de création ; lecture puis écriture de son style.
        unsafe {
            let etendu = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, etendu);
        }
    }
    // SAFETY: procédure par défaut, arguments reçus de Windows.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn module() -> HINSTANCE {
    // SAFETY: le module de l'exe de test, qui vit autant que le processus.
    unsafe { GetModuleHandleW(None) }.expect("module").into()
}

/// Inscrit nos deux classes d'essai, une fois pour tout le processus.
fn inscrire_classes() {
    static UNE_FOIS: Once = Once::new();
    UNE_FOIS.call_once(|| {
        for nom in [CLASSE_FENETRE, AUTRE_CLASSE] {
            let nom = HSTRING::from(nom);
            let classe = WNDCLASSW {
                lpfnWndProc: Some(procedure_essai),
                hInstance: module(),
                lpszClassName: PCWSTR(nom.as_ptr()),
                ..Default::default()
            };
            // SAFETY: structure complète ; Windows recopie le nom pendant l'appel.
            assert_ne!(unsafe { RegisterClassW(&classe) }, 0, "classe {nom}");
        }
    });
}

/// Une fenêtre cachée de 800 × 600, cadre de Windows complet (celui que winit demande).
fn creer(classe: &str) -> HWND {
    creer_avec(classe, WS_OVERLAPPEDWINDOW)
}

fn creer_avec(classe: &str, style: WINDOW_STYLE) -> HWND {
    inscrire_classes();
    // SAFETY: classe inscrite, chaînes valides pendant l'appel.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            &HSTRING::from(classe),
            w!("essai"),
            style,
            100,
            100,
            800,
            600,
            None,
            None,
            Some(module()),
            None,
        )
    }
    .expect("fenêtre d'essai")
}

fn detruire(hwnd: HWND) {
    // SAFETY: fenêtre créée par ce fil.
    unsafe { DestroyWindow(hwnd) }.expect("destruction");
}

fn crochet_pose() -> bool {
    CROCHET.with(Cell::get) != 0
}

fn rect(x: f32, largeur: f32) -> RectLogique {
    RectLogique {
        x,
        y: 0.0,
        largeur,
        hauteur: 40.0,
    }
}

fn zones_essai() -> ZonesTitre {
    ZonesTitre {
        hauteur: 40.0,
        agrandir: rect(700.0, 46.0),
        actives: vec![rect(654.0, 46.0), rect(60.0, 200.0)],
    }
}

/// `WM_NCHITTEST` au point `(x, y)` du client (pixels physiques ; le processus de test
/// n'est pas conscient du DPI, l'échelle vaut 1).
fn zone(hwnd: HWND, x: i32, y: i32) -> u32 {
    let mut origine = POINT::default();
    // SAFETY: fenêtre valide, point local.
    let _ = unsafe { ClientToScreen(hwnd, &mut origine) };
    let (sx, sy) = (origine.x + x, origine.y + y);
    let lparam = LPARAM(((sy as u16 as isize) << 16) | (sx as u16 as isize));
    // SAFETY: message envoyé à une fenêtre du fil courant.
    unsafe { SendMessageW(hwnd, WM_NCHITTEST, None, Some(lparam)) }.0 as u32
}

fn envoyer(hwnd: HWND, msg: u32, ht: u32) {
    // SAFETY: message envoyé à une fenêtre du fil courant.
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(ht as usize)), Some(LPARAM(0))) };
}

/// Retire et rend la commande système postée à la fenêtre, s'il y en a une.
fn commande_postee(hwnd: HWND) -> Option<u32> {
    let mut msg = MSG::default();
    // SAFETY: lecture de la file de messages du fil courant.
    let trouve = unsafe {
        PeekMessageW(
            &mut msg,
            Some(hwnd),
            WM_SYSCOMMAND,
            WM_SYSCOMMAND,
            PM_REMOVE,
        )
    };
    trouve.as_bool().then_some(msg.wParam.0 as u32)
}

#[test]
fn chrome_zones_de_la_fenetre_preparee() {
    let barre = BarreDeTitre::preparer(zones_essai(), Box::new(|_, _| {}));
    assert!(crochet_pose());
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(barre.hwnd(), Some(hwnd.0 as isize));
    assert!(!crochet_pose(), "crochet retiré quand la file est vide");

    assert_eq!(zone(hwnd, 400, 20), HTCAPTION);
    assert_eq!(zone(hwnd, 720, 20), HTMAXBUTTON);
    assert_eq!(zone(hwnd, 670, 20), HTCLIENT, "Réduire");
    assert_eq!(zone(hwnd, 100, 20), HTCLIENT, "rangée d'onglets");
    assert_eq!(zone(hwnd, 400, 2), HTTOP);
    assert_eq!(zone(hwnd, 400, 300), HTCLIENT);
    // Les bords gauche et bas restent ceux de Windows, hors du client.
    assert_eq!(zone(hwnd, -2, 300), HTLEFT);
    assert_eq!(zone(hwnd, -2, 2), HTTOPLEFT);

    barre.poser_zones(ZonesTitre {
        hauteur: 40.0,
        agrandir: rect(100.0, 46.0),
        actives: Vec::new(),
    });
    assert_eq!(zone(hwnd, 120, 20), HTMAXBUTTON);
    assert_eq!(zone(hwnd, 720, 20), HTCAPTION);

    detruire(hwnd);
    assert_eq!(barre.hwnd(), None);
    assert_eq!(Rc::strong_count(&barre), 1, "barre libérée à WM_NCDESTROY");
}

#[test]
fn chrome_taille_bornee_au_bureau() {
    let _barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let taille = |hwnd| {
        let mut r = RECT::default();
        // SAFETY: fenêtre valide, rectangle local.
        unsafe { GetWindowRect(hwnd, &mut r) }.expect("rectangle");
        (r.right - r.left, r.bottom - r.top)
    };
    let placer = |l, h| {
        // SAFETY: fenêtre créée par ce fil.
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                l,
                h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .expect("SetWindowPos");
        jamais_au_premier_plan("taille posée");
    };

    placer(40_000, 50_000);
    assert_eq!(taille(hwnd), taille_max(hwnd));
    assert!(taille_max(hwnd).0 <= TAILLE_ABSURDE && taille_max(hwnd).1 <= TAILLE_ABSURDE);
    // En deçà, la taille demandée est gardée.
    placer(1_000, 700);
    assert_eq!(taille(hwnd), (1_000, 700));
    // L'écran débordé du cadre de chaque côté (la place d'une fenêtre agrandie) aussi.
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: fenêtre valide, structure locale complète.
    let lu =
        unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) };
    assert!(lu.as_bool());
    let (m, cadre) = (info.rcMonitor, epaisseur_cadre(hwnd));
    let agrandie = (m.right - m.left + 2 * cadre, m.bottom - m.top + 2 * cadre);
    placer(agrandie.0, agrandie.1);
    assert_eq!(taille(hwnd), agrandie);

    detruire(hwnd);
}

#[test]
fn chrome_file_servie_dans_l_ordre_de_creation() {
    // Sans barre préparée, le crochet n'est pas posé : la fenêtre passe sans rien prendre.
    let libre = creer(CLASSE_FENETRE);
    let a = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let b = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    // Une fenêtre d'une autre classe ne prend rien.
    let autre = creer(AUTRE_CLASSE);
    assert_eq!(a.hwnd(), None);
    let fa = creer(CLASSE_FENETRE);
    let fb = creer(CLASSE_FENETRE);
    assert_eq!(a.hwnd(), Some(fa.0 as isize));
    assert_eq!(b.hwnd(), Some(fb.0 as isize));
    assert!(!crochet_pose());

    // Une barre abandonnée ne reste pas en file, et le crochet repart avec elle.
    let c = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    assert!(crochet_pose());
    c.abandonner();
    assert!(!crochet_pose());
    let fc = creer(CLASSE_FENETRE);
    assert_eq!(c.hwnd(), None);

    for f in [libre, autre, fa, fb, fc] {
        detruire(f);
    }
}

#[test]
fn chrome_bouton_agrandir() {
    let etats = Rc::new(RefCell::new(Vec::new()));
    let journal = etats.clone();
    let barre = BarreDeTitre::preparer(
        zones_essai(),
        Box::new(move |survol, appui| journal.borrow_mut().push((survol, appui))),
    );
    let hwnd = creer(CLASSE_FENETRE);

    // Survol, appui, relâché dessus : la fenêtre s'agrandit.
    envoyer(hwnd, WM_NCMOUSEMOVE, HTMAXBUTTON);
    envoyer(hwnd, WM_NCMOUSEMOVE, HTMAXBUTTON);
    envoyer(hwnd, WM_NCLBUTTONDOWN, HTMAXBUTTON);
    envoyer(hwnd, WM_NCLBUTTONUP, HTMAXBUTTON);
    assert_eq!(commande_postee(hwnd), Some(SC_MAXIMIZE));
    assert_eq!(
        *etats.borrow(),
        [(true, false), (true, true), (true, false)],
        "un état signalé seulement quand il change"
    );

    // Appui, glissé vers la bande de titre, revenu et relâché : rien ne bascule.
    etats.borrow_mut().clear();
    envoyer(hwnd, WM_NCLBUTTONDOWN, HTMAXBUTTON);
    envoyer(hwnd, WM_NCMOUSEMOVE, HTCAPTION);
    envoyer(hwnd, WM_NCMOUSEMOVE, HTMAXBUTTON);
    envoyer(hwnd, WM_NCLBUTTONUP, HTMAXBUTTON);
    assert_eq!(commande_postee(hwnd), None);
    assert_eq!(
        *etats.borrow(),
        [(true, true), (false, false), (true, false)]
    );

    // La souris quitte la zone non cliente : tout s'éteint.
    etats.borrow_mut().clear();
    envoyer(hwnd, WM_NCMOUSELEAVE, 0);
    assert_eq!(*etats.borrow(), [(false, false)]);

    detruire(hwnd);
    drop(barre);
}

/// Envoie `WM_GETMINMAXINFO` avec `mmi`, posé comme Windows le pose avant le message ; rend ce
/// que la fenêtre en a fait.
fn minmax(hwnd: HWND, mut mmi: MINMAXINFO) -> MINMAXINFO {
    // SAFETY: message envoyé à une fenêtre du fil courant ; `mmi` vit pendant l'appel.
    unsafe {
        SendMessageW(
            hwnd,
            WM_GETMINMAXINFO,
            None,
            Some(LPARAM(&mut mmi as *mut MINMAXINFO as isize)),
        )
    };
    mmi
}

/// Envoie un message souris ou de commande à la fenêtre ; rend sa réponse.
fn envoyer_avec(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: message envoyé à une fenêtre du fil courant.
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
}

#[test]
fn chrome_boutons_precedent_et_suivant_partout() {
    let barre = BarreDeTitre::preparer(zones_essai(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let recus = Rc::new(RefCell::new(Vec::new()));
    let journal = recus.clone();
    barre.suivre_navigation(Box::new(move |sens, point| {
        journal.borrow_mut().push((sens, point));
    }));

    // Le bouton 1 (Précédent) dans le client ; le bouton 2 (Suivant) dans la bande de titre. Le
    // même endroit de la fenêtre : en pixels du client pour le premier, de l'écran pour l'autre.
    let mot = |x: i32, y: i32| (((y as u16 as u32) << 16) | x as u16 as u32) as isize;
    let mut ecran = POINT { x: 210, y: 25 };
    // SAFETY: fenêtre du fil courant, point local.
    assert!(unsafe { ClientToScreen(hwnd, &mut ecran) }.as_bool());
    assert_ne!(
        (ecran.x, ecran.y),
        (210, 25),
        "la fenêtre n'est pas à l'origine"
    );
    let bouton = |b: u16| (b as usize) << 16;
    assert_eq!(envoyer_avec(hwnd, WM_XBUTTONDOWN, bouton(1), 0), 1);
    assert_eq!(envoyer_avec(hwnd, WM_XBUTTONUP, bouton(1), mot(210, 25)), 1);
    let caption = bouton(2) | HTCAPTION as usize;
    assert_eq!(envoyer_avec(hwnd, WM_NCXBUTTONDOWN, caption, 0), 1);
    assert_eq!(
        envoyer_avec(hwnd, WM_NCXBUTTONUP, caption, mot(ecran.x, ecran.y)),
        1
    );
    // Les touches d'un clavier multimédia arrivent en WM_APPCOMMAND (commande dans le mot
    // haut de lParam, appareil dans ses 4 bits hauts).
    let commande = |c: isize| (c | 0x8000) << 16;
    assert_eq!(envoyer_avec(hwnd, WM_APPCOMMAND, 0, commande(1)), 1);
    assert_eq!(envoyer_avec(hwnd, WM_APPCOMMAND, 0, commande(2)), 1);
    assert!(commandes_recues().is_empty(), "Précédent et Suivant pris");
    assert_eq!(
        *recus.borrow(),
        [
            (Sens::Precedent, Some((210, 25))),
            (Sens::Suivant, Some((210, 25))),
            (Sens::Precedent, None),
            (Sens::Suivant, None)
        ],
        "un geste par relâché, aucun à l'appui, et le point du client pour la souris"
    );

    // Une autre commande passe sans rien signaler : elle continue vers la procédure de la
    // fenêtre (pour Récif, celle de winit, puis Windows).
    envoyer_avec(hwnd, WM_APPCOMMAND, 0, commande(8));
    assert_eq!(recus.borrow().len(), 4);
    assert_eq!(commandes_recues(), [8], "la sourdine continue son chemin");

    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_sans_suivi_les_boutons_passent() {
    let barre = BarreDeTitre::preparer(zones_essai(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    // DefWindowProc rend 0 pour WM_XBUTTONDOWN : le bouton n'a pas été pris.
    assert_eq!(envoyer_avec(hwnd, WM_XBUTTONDOWN, 1 << 16, 0), 0);
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_place_agrandie_laissee_a_windows() {
    // `WM_GETMINMAXINFO` décrit la place agrandie sur l'écran principal, même pour une fenêtre
    // qui s'agrandit ailleurs : Windows l'adapte à l'écran visé (documentation de MINMAXINFO).
    // La fenêtre n'y touche pas, barres masquées ou non : leur retrait se fait sur le client.
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    // SAFETY: lecture de l'écran de la fenêtre.
    let ecran = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    for barres in [Vec::new(), vec![(ecran, Bord::Bas)]] {
        *barre.barres_masquees.borrow_mut() = barres;
        // Ce que Windows pose avant le message : le principal débordé du cadre.
        let mmi = minmax(
            hwnd,
            MINMAXINFO {
                ptMaxPosition: POINT { x: -8, y: -8 },
                ptMaxSize: POINT { x: 1936, y: 1096 },
                ..Default::default()
            },
        );
        assert_eq!((mmi.ptMaxPosition.x, mmi.ptMaxPosition.y), (-8, -8));
        assert_eq!((mmi.ptMaxSize.x, mmi.ptMaxSize.y), (1936, 1096));
    }
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_agrandie_ramenee_a_la_zone_de_travail_de_son_ecran() {
    // Une fenêtre agrandie à qui l'on propose au moins sa place est posée exactement à sa place,
    // position comprise : la zone de travail de l'écran qui porte la plus grande part de la
    // proposition, débordée du cadre au DPI de cet écran. Comptée depuis la proposition, elle ne
    // dépend pas de l'agencement des écrans de la machine.
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer_avec(CLASSE_FENETRE, WS_OVERLAPPEDWINDOW | WS_MAXIMIZE);
    assert!(est_agrandie(hwnd));
    let mut actuel = RECT::default();
    // SAFETY: fenêtre du fil courant, rectangle local.
    unsafe { GetWindowRect(hwnd, &mut actuel) }.expect("rectangle");
    // La place attendue pour la proposition (x, y, largeur, hauteur).
    let place = |(x, y, cx, cy): (i32, i32, i32, i32)| {
        let proposee = RECT {
            left: x,
            top: y,
            right: x + cx,
            bottom: y + cy,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut dpi_y) = (0, 0);
        // SAFETY: rectangle et structures locaux ; écran rendu par Windows.
        unsafe {
            let ecran = MonitorFromRect(&proposee, MONITOR_DEFAULTTONEAREST);
            assert!(GetMonitorInfoW(ecran, &mut info).as_bool());
            GetDpiForMonitor(ecran, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).expect("DPI");
        }
        let (t, cadre) = (info.rcWork, cadre_au_dpi(dpi));
        (
            t.left - cadre,
            t.top - cadre,
            t.right - t.left + 2 * cadre,
            t.bottom - t.top + 2 * cadre,
        )
    };
    // Ce que devient la proposition (x, y, largeur, hauteur) de drapeaux `flags`.
    let proposer = |(x, y, cx, cy): (i32, i32, i32, i32), flags| {
        let mut pos = WINDOWPOS {
            hwnd,
            x,
            y,
            cx,
            cy,
            flags: flags | SWP_NOZORDER | SWP_NOACTIVATE,
            ..Default::default()
        };
        // SAFETY: message envoyé à une fenêtre du fil courant ; `pos` vit pendant l'appel.
        unsafe {
            SendMessageW(
                hwnd,
                WM_WINDOWPOSCHANGING,
                None,
                Some(LPARAM(&mut pos as *mut WINDOWPOS as isize)),
            )
        };
        ((pos.x, pos.y, pos.cx, pos.cy), pos.flags)
    };
    let aucun = SET_WINDOW_POS_FLAGS(0);
    // L'écran principal entier, débordé du cadre : ce que Windows propose sans réponse à
    // `WM_GETMINMAXINFO` dans l'essai E1 (-8,-8, 1936 × 1096). Bornée en taille seulement, la
    // fenêtre couvrirait la barre du haut et laisserait une bande vide en bas.
    let (_, principal, _, dpi) = ecrans()
        .into_iter()
        .find(|e| (e.1.left, e.1.top) == (0, 0))
        .expect("écran principal");
    let cadre = cadre_au_dpi(dpi);
    let ecran_entier = (
        principal.left - cadre,
        principal.top - cadre,
        principal.right - principal.left + 2 * cadre,
        principal.bottom - principal.top + 2 * cadre,
    );
    assert_eq!(proposer(ecran_entier, aucun).0, place(ecran_entier));
    // Trop grande de l'écart entre un écran 4K et un principal en 1920 × 1080, comme la fenêtre née
    // discrète (outil) sur le plus grand.
    let (x, y) = (actuel.left, actuel.top);
    let ici = place((x, y, actuel.right - x, actuel.bottom - y));
    let trop_grande = (x, y, ici.2 + 1920, ici.3 + 1080);
    assert_eq!(proposer(trop_grande, aucun).0, place(trop_grande));
    // Sans déplacement, la proposition part du coin actuel de la fenêtre ; la position est posée
    // quand même.
    let (obtenue, flags) = proposer((0, 0, trop_grande.2, trop_grande.3), SWP_NOMOVE);
    assert_eq!(obtenue, place(trop_grande));
    assert!(!flags.contains(SWP_NOMOVE));
    // Plus petite dans les deux sens (la fenêtre rapetissée de la réserve) : telle quelle.
    assert_eq!(
        proposer((x, y, 400, 300), aucun),
        ((x, y, 400, 300), aucun | SWP_NOZORDER | SWP_NOACTIVATE)
    );
    // Un simple déplacement passe tel quel, comme pour toute fenêtre de Windows.
    let (deplacee, flags) = proposer((x + 50, y + 50, 0, 0), SWP_NOSIZE);
    assert_eq!((deplacee.0, deplacee.1), (x + 50, y + 50));
    assert!(flags.contains(SWP_NOSIZE));
    detruire(hwnd);
    drop(barre);
}

/// Masque la fenêtre par DWM : rien d'elle ne paraît à l'écran.
fn masquer_par_dwm(hwnd: HWND) {
    let vrai = BOOL::from(true);
    // SAFETY: fenêtre du fil courant ; `vrai` vit pendant l'appel, à sa taille.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            &vrai as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        )
    }
    .expect("masquée");
}

/// Agrandit la fenêtre sans l'activer, ni dans son fil ni au premier plan du système : réduite
/// sans activation pour être rétablie agrandie (rectangle rétabli `normal`, s'il est donné, en
/// coordonnées de la zone de travail), puis rétablie sans activation. Les essais se lancent
/// pendant que l'utilisateur travaille : `SW_MAXIMIZE`, `SW_SHOWMAXIMIZED` et `SW_RESTORE`
/// activent la fenêtre, et `SW_MINIMIZE` active la suivante.
fn agrandir_sans_activer(hwnd: HWND, normal: Option<RECT>) {
    let mut p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: fenêtre du fil courant ; structure locale à sa taille.
    unsafe {
        GetWindowPlacement(hwnd, &mut p).expect("placement");
        if let Some(normal) = normal {
            p.rcNormalPosition = normal;
        }
        p.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
        p.flags = WPF_RESTORETOMAXIMIZED;
        SetWindowPlacement(hwnd, &p).expect("réduite");
        jamais_au_premier_plan("réduite sans activation");
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        jamais_au_premier_plan("rétablie agrandie sans activation");
    }
    assert!(est_agrandie(hwnd), "agrandie sans activation");
}

/// Vrai si la fenêtre `hwnd` est active ou a le clavier dans son fil.
fn activee(hwnd: HWND) -> bool {
    // SAFETY: simples lectures de l'état du fil courant.
    unsafe { GetActiveWindow() == hwnd || GetFocus() == hwnd }
}

/// Un écran : sa poignée, son rectangle, sa zone de travail et son DPI.
type Ecran = (HMONITOR, RECT, RECT, u32);

/// Les écrans de la machine, tels qu'ils sont maintenant.
fn ecrans() -> Vec<Ecran> {
    unsafe extern "system" fn un(ecran: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        // SAFETY: `l` pointe le Vec de `ecrans`, vivant pendant l'énumération.
        unsafe { (*(l.0 as *mut Vec<HMONITOR>)).push(ecran) };
        true.into()
    }
    let mut poignees: Vec<HMONITOR> = Vec::new();
    // SAFETY: rappel ci-dessus ; `poignees` vit pendant l'appel.
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(un),
            LPARAM(&mut poignees as *mut Vec<HMONITOR> as isize),
        )
    }
    .ok()
    .expect("écrans");
    poignees
        .into_iter()
        .map(|ecran| {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (mut dpi, mut dpi_y) = (0, 0);
            // SAFETY: écran rendu par Windows, sorties locales.
            unsafe {
                assert!(GetMonitorInfoW(ecran, &mut info).as_bool());
                GetDpiForMonitor(ecran, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).expect("DPI");
            }
            (ecran, info.rcMonitor, info.rcWork, dpi)
        })
        .collect()
}

#[test]
fn chrome_agrandie_envoyee_sur_un_autre_ecran_y_prend_sa_place() {
    // Une fenêtre agrandie sur l'écran principal, envoyée agrandie sur chaque autre écran, puis
    // l'inverse : elle y prend la zone de travail débordée du cadre au DPI de cet écran. L'essai
    // dit le plus avec deux écrans d'échelles différentes. Elle part
    // agrandie, réduite ou rétablie, puis `SetWindowPlacement` la réduit pour être rétablie
    // agrandie sur l'autre écran, et elle y est rétablie. Ni touche, ni activation (voir
    // [`agrandir_sans_activer`]), et masquée par DWM : rien ne paraît à l'écran, et le premier
    // plan et le clavier restent à l'utilisateur.
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let tous = ecrans();
    let Some(&principal) = tous.iter().find(|e| (e.1.left, e.1.top) == (0, 0)) else {
        panic!("écran principal introuvable");
    };
    let autres: Vec<_> = tous
        .iter()
        .copied()
        .filter(|e| e.0 != principal.0)
        .collect();
    if autres.is_empty() {
        // Hors des sorties capturées : le compte rendu de `cargo test` le montre.
        let _ = writeln!(
            std::io::stderr(),
            "chrome_agrandie_envoyee_sur_un_autre_ecran_y_prend_sa_place : SAUTÉ, un seul écran"
        );
        return;
    }
    if autres.iter().all(|e| e.3 == principal.3) {
        let _ = writeln!(
            std::io::stderr(),
            "chrome_agrandie_envoyee_sur_un_autre_ecran_y_prend_sa_place : aucun écran d'un autre \
             DPI, changement d'échelle non essayé"
        );
    }
    let mut echecs = Vec::new();
    let sens = autres
        .iter()
        .flat_map(|&autre| [(principal, autre), (autre, principal)]);
    for (source, cible) in sens {
        for chemin in ["depuis agrandie", "depuis réduite", "depuis rétablie"] {
            // Les écrans sont réels : une zone de travail peut changer pendant le passage (la
            // barre des tâches, la barre d'une appli, un programme qui replace les fenêtres), ou
            // les écrans être réarrangés. Le passage est alors refait une fois, sur la nouvelle
            // disposition ; s'il est encore troublé, c'est un échec qui le dit.
            let (mut source, mut cible) = (source, cible);
            for tour in 1..=2 {
                let avant = ecrans();
                let ecarts = passage(source, cible, chemin);
                let apres = ecrans();
                if apres == avant {
                    echecs.extend(ecarts);
                    break;
                }
                let retrouve = |ecran: Ecran| apres.iter().copied().find(|e| e.0 == ecran.0);
                match (tour, retrouve(source), retrouve(cible)) {
                    (1, Some(s), Some(c)) => (source, cible) = (s, c),
                    _ => {
                        echecs.push(format!(
                            "{chemin}, {} : la disposition des écrans a changé pendant le passage \
                             ({}) : avant {avant:?}, après {apres:?}",
                            trajet(source, cible),
                            if tour == 1 {
                                "un écran est parti"
                            } else {
                                "deux fois de suite"
                            }
                        ));
                        break;
                    }
                }
            }
        }
    }
    assert!(echecs.is_empty(), "{}", echecs.join("\n"));
}

/// Le rectangle rétabli d'une fenêtre sur `ecran`, compté depuis sa zone de travail.
fn normal_sur((_, ecran, travail, _): Ecran) -> RECT {
    let (dx, dy) = (travail.left - ecran.left, travail.top - ecran.top);
    RECT {
        left: travail.left + 100 - dx,
        top: travail.top + 100 - dy,
        right: travail.left + 700 - dx,
        bottom: travail.top + 500 - dy,
    }
}

/// Le trajet de `source` à `cible`, pour les messages d'échec.
fn trajet(source: Ecran, cible: Ecran) -> String {
    format!(
        "de {:?} ({} dpi) vers {:?} ({} dpi)",
        (source.1.left, source.1.top),
        source.3,
        (cible.1.left, cible.1.top),
        cible.3
    )
}

/// Un passage de [`chrome_agrandie_envoyee_sur_un_autre_ecran_y_prend_sa_place`] : une fenêtre
/// agrandie sur `source`, mise dans l'état de départ `chemin`, envoyée agrandie sur `cible`.
/// Rend ses écarts : la place prise sur `cible`, la dernière taille annoncée à winit, une
/// activation.
fn passage(source: Ecran, cible: Ecran, chemin: &str) -> Vec<String> {
    let mut ecarts = Vec::new();
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    masquer_par_dwm(hwnd);
    agrandir_sans_activer(hwnd, Some(normal_sur(source)));
    TAILLES_RECUES.with(|t| t.borrow_mut().clear());
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    match chemin {
        "depuis réduite" => {
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
        }
        "depuis rétablie" => {
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        }
        _ => {}
    }
    jamais_au_premier_plan(chemin);
    agrandir_sans_activer(hwnd, Some(normal_sur(cible)));
    let (mut r, mut client) = (RECT::default(), RECT::default());
    // SAFETY: fenêtre du fil courant ; rectangles locaux.
    unsafe {
        GetWindowRect(hwnd, &mut r).expect("rectangle");
        GetClientRect(hwnd, &mut client).expect("client");
    }
    // La zone de travail et le DPI de l'écran visé, relus juste avant de comparer : ceux de
    // l'énumération du début ont pu changer depuis.
    let visee = ecrans()
        .into_iter()
        .find(|e| e.0 == cible.0)
        .unwrap_or(cible);
    let (_, _, travail, dpi) = visee;
    let cadre = cadre_au_dpi(dpi);
    let attendue = (
        travail.left - cadre,
        travail.top - cadre,
        travail.right + cadre,
        travail.bottom + cadre,
    );
    let trajet = trajet(source, visee);
    let obtenue = (r.left, r.top, r.right, r.bottom);
    if !est_agrandie(hwnd) || obtenue != attendue {
        ecarts.push(format!(
            "{chemin}, {trajet} : {obtenue:?} (agrandie : {}) au lieu de {attendue:?}",
            est_agrandie(hwnd)
        ));
    }
    // winit (et Slint) ont entendu sa taille finale, agrandie, après le dernier changement
    // d'échelle : sinon Slint redemanderait la taille comptée à l'ancienne échelle.
    let tailles = TAILLES_RECUES.with(|t| std::mem::take(&mut *t.borrow_mut()));
    let derniere = tailles.last().copied().flatten();
    let annoncee = Some((SIZE_MAXIMIZED, client.right, client.bottom));
    if derniere != annoncee {
        ecarts.push(format!(
            "{chemin}, {trajet} : dernière taille annoncée {derniere:?} au lieu de {annoncee:?}"
        ));
    }
    if activee(hwnd) {
        ecarts.push(format!("{chemin}, {trajet} : fenêtre activée dans son fil"));
    }
    detruire(hwnd);
    drop(barre);
    ecarts
}

#[test]
fn chrome_barre_de_titre_rendue_au_client() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let notre = creer(CLASSE_FENETRE);
    let temoin = creer(AUTRE_CLASSE);
    // Haut du client et haut de la fenêtre, en coordonnées d'écran.
    let hauts = |hwnd: HWND| {
        let (mut fenetre, mut client) = (RECT::default(), POINT::default());
        // SAFETY: fenêtre du fil courant, structures locales.
        unsafe {
            GetWindowRect(hwnd, &mut fenetre).expect("rectangle");
            let _ = ClientToScreen(hwnd, &mut client);
        }
        (client.y, fenetre.top)
    };
    let (client, fenetre) = hauts(notre);
    assert_eq!(client, fenetre, "le client commence en haut de la fenêtre");
    let (client, fenetre) = hauts(temoin);
    assert!(
        client > fenetre,
        "la fenêtre témoin garde sa barre de Windows"
    );
    detruire(notre);
    detruire(temoin);
    drop(barre);
}

/// Traite les messages du fil jusqu'à ce que `fini` dise oui ; faux au bout de 5 s.
fn pomper_jusqu_a(fini: impl Fn() -> bool) -> bool {
    let fin = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !fini() {
        if std::time::Instant::now() > fin {
            return false;
        }
        let mut msg = MSG::default();
        // SAFETY: file de messages du fil courant ; chaque message va à sa fenêtre.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    true
}

#[test]
fn chrome_etat_des_barres_relu_sur_un_ouvrier_aux_changements_de_reglages() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let tray = HSTRING::from("TraySettings");
    // Un écran qui n'existe pas : une relecture l'efface. Elle se fait sur un ouvrier, qui
    // poste son résultat à la fenêtre.
    let relu = |msg: u32, lparam: isize| {
        *barre.barres_masquees.borrow_mut() = vec![(-7, Bord::Haut)];
        envoyer_avec(hwnd, msg, 0, lparam);
        pomper_jusqu_a(|| !barre.barres_masquees.borrow().contains(&(-7, Bord::Haut)))
    };
    // Les réglages de la barre des tâches, la zone de travail (lParam nul) et les écrans.
    assert!(relu(WM_SETTINGCHANGE, tray.as_ptr() as isize));
    assert!(relu(WM_SETTINGCHANGE, 0));
    assert!(relu(WM_DISPLAYCHANGE, 0));
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_une_autre_disposition_du_clavier_se_dit() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let dits = Rc::new(Cell::new(0));
    barre.au_changement_de_clavier(Box::new({
        let dits = Rc::clone(&dits);
        move || dits.set(dits.get() + 1)
    }));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(dits.get(), 0);
    envoyer_avec(hwnd, WM_INPUTLANGCHANGE, 0, 0);
    assert_eq!(dits.get(), 1);
    detruire(hwnd);
}

#[test]
fn chrome_le_mode_des_applis_se_dit_une_fois_et_jamais_a_winit() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let dits = Rc::new(Cell::new(0));
    barre.au_changement_de_mode(Box::new({
        let dits = Rc::clone(&dits);
        move || dits.set(dits.get() + 1)
    }));
    let hwnd = creer(CLASSE_FENETRE);
    let couleurs = HSTRING::from("ImmersiveColorSet");
    REGLAGES_RECUS.set(0);
    // Windows l'annonce par rafales à chaque changement de sa couleur d'accent.
    let rafale = || {
        for _ in 0..10 {
            envoyer_avec(hwnd, WM_SETTINGCHANGE, 0, couleurs.as_ptr() as isize);
        }
        dits.take()
    };
    assert_eq!(rafale(), 0, "la couleur d'accent");
    // Passée du clair au sombre depuis, ou l'inverse.
    let mode = barre.mode.get();
    let autre = ModeDesApplis {
        clair: !mode.clair,
        ..mode
    };
    barre.mode.set(autre);
    assert_eq!(rafale(), 1);
    assert_eq!(barre.mode.get(), mode);
    // Le contraste élevé n'est pas un thème.
    barre.mode.set(ModeDesApplis {
        contraste_eleve: !mode.contraste_eleve,
        ..mode
    });
    assert_eq!(rafale(), 0);
    assert_eq!(
        REGLAGES_RECUS.get(),
        0,
        "winit reposerait le thème de Windows"
    );
    detruire(hwnd);
}

/// La teinte du cadre, telle que DWM la tient.
fn cadre_sombre(hwnd: HWND) -> bool {
    let mut sombre = BOOL(0);
    // SAFETY: fenêtre valide, valeur locale à sa taille.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw mut sombre).cast(),
            size_of::<BOOL>() as u32,
        )
    }
    .expect("teinte du cadre");
    sombre.as_bool()
}

const NOIR: Habit = Habit {
    sombre: true,
    fond: 0x10_2030,
};
const BLANC: Habit = Habit {
    sombre: false,
    fond: 0xF1_F2F4,
};

#[test]
fn chrome_le_cadre_a_la_teinte_de_recif() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.habiller(NOIR);
    let hwnd = creer(CLASSE_FENETRE);
    let mode = ModeDesApplis {
        contraste_eleve: false,
        ..barre.mode.get()
    };
    if barre.mode.get() == mode {
        assert!(cadre_sombre(hwnd), "dès sa naissance");
    }
    assert!(!barre.a_une_image_d_avant(), "elle n'en a pas encore");
    barre.habiller(BLANC);
    assert!(!cadre_sombre(hwnd));
    assert!(barre.a_une_image_d_avant(), "dans l'autre thème");
    envoyer(hwnd, WM_PAINT, 0);
    assert!(!barre.a_une_image_d_avant());
    barre.habiller(BLANC);
    assert!(!barre.a_une_image_d_avant(), "rien n'a changé");
    // Avec le contraste élevé, le cadre est à Windows.
    barre.mode.set(ModeDesApplis {
        contraste_eleve: true,
        ..mode
    });
    barre.habiller(NOIR);
    assert!(!cadre_sombre(hwnd));
    detruire(hwnd);
}

#[test]
fn chrome_ce_qu_un_agrandissement_decouvre_a_le_fond_de_recif() {
    let bandes = |avant, apres| {
        decouvert(avant, apres).map(|b| b.map(|b| (b.left, b.top, b.right, b.bottom)))
    };
    let droite = Some((800, 0, 900, 700));
    let bas = Some((0, 600, 900, 700));
    assert_eq!(bandes((800, 600), (900, 700)), [droite, bas]);
    assert_eq!(bandes((800, 700), (900, 700)), [droite, None]);
    assert_eq!(bandes((900, 700), (800, 600)), [None, None]);
    assert_eq!(bandes((800, 600), (0, 0)), [None, None], "réduite");

    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.habiller(NOIR);
    // Masquée par DWM : rien ne paraît à l'écran.
    barre.naitre_discrete();
    let hwnd = creer(CLASSE_FENETRE);
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
    jamais_au_premier_plan("montrée masquée");
    let (largeur, hauteur) = barre.client.get();
    // SAFETY: fenêtre créée par ce fil.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            900,
            700,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .expect("SetWindowPos");
    let pixel = |x, y| {
        // SAFETY: contexte de notre fenêtre, rendu aussitôt.
        unsafe {
            let dc = GetDC(Some(hwnd));
            let lu = GetPixel(dc, x, y).0;
            ReleaseDC(Some(hwnd), dc);
            lu
        }
    };
    assert!(barre.client.get().0 > largeur && barre.client.get().1 > hauteur);
    // Un `COLORREF` : bleu, vert, rouge.
    assert_eq!(pixel(largeur + 5, 5), 0x30_2010, "à droite");
    assert_eq!(pixel(5, hauteur + 5), 0x30_2010, "en bas");
    detruire(hwnd);
}

/// Montrée au moment du changement, elle peut se cacher avant de s'être repeinte.
#[test]
fn chrome_montree_elle_garde_aussi_une_image_d_avant() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.habiller(NOIR);
    barre.naitre_discrete();
    let hwnd = creer(CLASSE_FENETRE);
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
    jamais_au_premier_plan("montrée masquée");
    barre.habiller(BLANC);
    assert!(barre.a_une_image_d_avant());
    envoyer(hwnd, WM_PAINT, 0);
    assert!(!barre.a_une_image_d_avant());
    detruire(hwnd);
}

/// Réduite, une fenêtre perd son image : à son retour, Windows y met sa couleur jusqu'à la prochaine. Le fond de
/// l'habit la remplace, et ne cache donc rien.
#[test]
fn chrome_retablie_une_fenetre_a_le_fond_de_recif_et_non_son_image() {
    const IMAGE: u32 = 0x45_67AB;
    for habit in [None, Some(NOIR)] {
        let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
        if let Some(habit) = habit {
            barre.habiller(habit);
        }
        barre.naitre_discrete();
        let hwnd = creer(CLASSE_FENETRE);
        let montrer = |comment| {
            // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
            let _ = unsafe { ShowWindow(hwnd, comment) };
            jamais_au_premier_plan("montrée masquée");
        };
        montrer(SW_SHOWNA);
        // SAFETY: contexte et pinceau à nous, rendus aussitôt.
        let pixel = unsafe {
            let dc = GetDC(Some(hwnd));
            let pinceau = CreateSolidBrush(windows::Win32::Foundation::COLORREF(IMAGE));
            let tout = RECT {
                right: 2000,
                bottom: 2000,
                ..Default::default()
            };
            FillRect(dc, &tout, pinceau);
            let _ = DeleteObject(pinceau.into());
            ReleaseDC(Some(hwnd), dc);
            || {
                let dc = GetDC(Some(hwnd));
                let lu = GetPixel(dc, 400, 300).0;
                ReleaseDC(Some(hwnd), dc);
                lu
            }
        };
        assert_eq!(pixel(), IMAGE);
        montrer(SW_SHOWMINNOACTIVE);
        montrer(SW_SHOWNOACTIVATE);
        match habit {
            None => assert_ne!(pixel(), IMAGE, "son image n'est plus là"),
            Some(_) => assert_eq!(pixel(), 0x30_2010, "le fond, tout de suite"),
        }
        detruire(hwnd);
    }
}

#[test]
fn chrome_une_couleur_d_accent_ne_fait_pas_recalculer_le_cadre() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let couleurs = HSTRING::from("ImmersiveColorSet");
    let cadres = |fait: &dyn Fn()| {
        CADRES_CALCULES.set(0);
        fait();
        CADRES_CALCULES.get()
    };
    let annoncer = || {
        envoyer_avec(hwnd, WM_SETTINGCHANGE, 0, couleurs.as_ptr() as isize);
    };
    // uxtheme répond à chaque annonce en demandant le calcul du cadre.
    assert_eq!(cadres(&annoncer), 0);
    // Demandé par un autre, ensuite, il a lieu.
    assert_eq!(cadres(&|| repositionner_le_cadre(hwnd)), 1);
    // Le mode des applis a changé : le cadre aussi.
    let mode = barre.mode.get();
    barre.mode.set(ModeDesApplis {
        clair: !mode.clair,
        ..mode
    });
    assert_ne!(cadres(&annoncer), 0);
    detruire(hwnd);
}

fn repositionner_le_cadre(hwnd: HWND) {
    let rien_d_autre = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: fenêtre créée par ce fil.
    unsafe { SetWindowPos(hwnd, None, 0, 0, 0, 0, rien_d_autre | SWP_FRAMECHANGED) }
        .expect("SetWindowPos");
    jamais_au_premier_plan("cadre recalculé");
}

#[test]
fn chrome_seuls_les_reglages_de_la_barre_relisent_les_barres() {
    let texte = |s: &HSTRING| LPARAM(s.as_ptr() as isize);
    // SAFETY (trois appels) : lParam nul, ou pointant une chaîne terminée par 0 vivante.
    unsafe {
        assert!(concerne_les_barres(texte(&HSTRING::from("TraySettings"))));
        assert!(concerne_les_barres(LPARAM(0)), "la zone de travail");
        // Les autres diffusions (thème, couleurs…) ne relisent rien.
        assert!(!concerne_les_barres(texte(&HSTRING::from(
            "ImmersiveColorSet"
        ))));
    }
}

#[test]
fn chrome_agrandie_recalcule_son_client_quand_le_retrait_change() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer_avec(CLASSE_FENETRE, WS_OVERLAPPEDWINDOW | WS_MAXIMIZE);
    // SAFETY: lecture de l'écran d'une fenêtre du fil courant.
    let ecran = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    let hauteur = || {
        let mut r = RECT::default();
        // SAFETY: fenêtre du fil courant, rectangle local.
        unsafe { GetClientRect(hwnd, &mut r) }.expect("client");
        r.bottom - r.top
    };
    poser_barres(&barre, hwnd, Vec::new());
    let plein = hauteur();
    // La barre du bas se masque : le client laisse 1 px, sans attendre un redimensionnement.
    poser_barres(&barre, hwnd, vec![(ecran, Bord::Bas)]);
    assert_eq!(hauteur(), plein - 1);
    poser_barres(&barre, hwnd, Vec::new());
    assert_eq!(hauteur(), plein);
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_rappel_a_la_creation_avec_la_fenetre() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let recue = Rc::new(Cell::new(0isize));
    barre.a_la_creation(Box::new({
        let recue = recue.clone();
        move |hwnd| recue.set(hwnd)
    }));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(recue.get(), hwnd.0 as isize);
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_rappels_du_deplacement_et_de_la_prochaine_peinture() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let deplacements = Rc::new(Cell::new(0));
    barre.apres_deplacement(Box::new({
        let deplacements = deplacements.clone();
        move || deplacements.set(deplacements.get() + 1)
    }));
    envoyer(hwnd, WM_EXITSIZEMOVE, 0);
    envoyer(hwnd, WM_EXITSIZEMOVE, 0);
    assert_eq!(deplacements.get(), 2, "à chaque déplacement terminé");

    let peintures = Rc::new(Cell::new(0));
    barre.apres_la_prochaine_peinture(Box::new({
        let peintures = peintures.clone();
        move || peintures.set(peintures.get() + 1)
    }));
    envoyer(hwnd, WM_PAINT, 0);
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(peintures.get(), 1, "une seule fois");
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_chronometre_chaque_peinture() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let mesures = Rc::new(RefCell::new(Vec::new()));
    barre.chronometrer_les_peintures(Box::new({
        let mesures = mesures.clone();
        move |debut, fin| mesures.borrow_mut().push((debut, fin))
    }));
    envoyer(hwnd, WM_PAINT, 0);
    envoyer(hwnd, WM_PAINT, 0);
    {
        let mesures = mesures.borrow();
        assert_eq!(mesures.len(), 2, "une mesure par peinture");
        assert!(mesures.iter().all(|(debut, fin)| fin >= debut));
        assert!(mesures[1].0 >= mesures[0].1, "dans l'ordre");
    }
    barre.ne_plus_chronometrer();
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(mesures.borrow().len(), 2, "plus rien une fois arrêté");
    detruire(hwnd);
    drop(barre);
}

/// Vrai si la fenêtre a quelque chose à repeindre.
fn a_repeindre(hwnd: HWND) -> bool {
    // SAFETY: simple lecture de la région à repeindre.
    unsafe { GetUpdateRect(hwnd, None, false) }.as_bool()
}

#[test]
fn chrome_pendant_une_boucle_modale_la_peinture_attend_sa_fin() {
    // Pendant le menu de Windows, winit ne peut pas dessiner : il redemanderait sans fin une
    // peinture, et la boucle du menu tournerait à vide sur un cœur. La procédure valide donc
    // la fenêtre sans la passer à winit, puis redemande sa peinture à la fin de la boucle.
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    // Une fenêtre cachée n'a rien à repeindre : montrée sans activation, masquée par DWM tout
    // l'essai, rien ne paraît à l'écran.
    masquer_par_dwm(hwnd);
    // SAFETY: fenêtre du fil courant, montrée sans activation.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    let peintures = Rc::new(Cell::new(0));
    barre.chronometrer_les_peintures(Box::new({
        let peintures = peintures.clone();
        move |_, _| peintures.set(peintures.get() + 1)
    }));
    // Sa première peinture, hors de toute boucle : elle va à winit, et la valide.
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(peintures.get(), 1);
    assert!(!a_repeindre(hwnd));
    let modale = BoucleModale::commencer();
    // SAFETY: notre fenêtre, invalidée entière.
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
    assert!(a_repeindre(hwnd), "la fenêtre a de quoi repeindre");
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(peintures.get(), 1, "winit ne voit pas la peinture");
    assert!(
        !a_repeindre(hwnd),
        "la fenêtre est validée : plus de WM_PAINT"
    );
    // Une boucle dans la boucle (une boîte modale ouverte par l'entrée choisie) : la peinture
    // n'est redemandée qu'à la fin de la dernière.
    drop(BoucleModale::commencer());
    assert!(!a_repeindre(hwnd), "la première boucle court toujours");
    drop(modale);
    assert!(a_repeindre(hwnd), "la peinture est redemandée à la fin");
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(peintures.get(), 2, "puis winit dessine");
    barre.ne_plus_chronometrer();
    detruire(hwnd);
    drop(barre);
    jamais_au_premier_plan("la boucle modale");
}

#[test]
fn chrome_pendant_une_boucle_modale_aucune_fenetre_du_fil_ne_dessine() {
    // Le menu de Windows montré par une fenêtre fait tourner sa boucle pour tout le fil : une
    // autre fenêtre de Récif qui passerait sa peinture à winit ferait aussi tourner la boucle à
    // vide. Sa peinture attend donc la fin, comme celle de la fenêtre du menu.
    let barre_menu = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let barre_autre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let menu = creer(CLASSE_FENETRE);
    let autre = creer(CLASSE_FENETRE);
    for fenetre in [menu, autre] {
        masquer_par_dwm(fenetre);
        // SAFETY: fenêtre du fil courant, montrée sans activation.
        let _ = unsafe { ShowWindow(fenetre, SW_SHOWNOACTIVATE) };
        envoyer(fenetre, WM_PAINT, 0);
        assert!(!a_repeindre(fenetre));
    }
    let peintures = Rc::new(Cell::new(0));
    barre_autre.chronometrer_les_peintures(Box::new({
        let peintures = peintures.clone();
        move |_, _| peintures.set(peintures.get() + 1)
    }));
    // Le menu de la première fenêtre.
    let modale = BoucleModale::commencer();
    // SAFETY: notre fenêtre, invalidée entière.
    let _ = unsafe { InvalidateRect(Some(autre), None, false) };
    envoyer(autre, WM_PAINT, 0);
    assert_eq!(
        peintures.get(),
        0,
        "winit ne voit pas la peinture de l'autre fenêtre"
    );
    assert!(!a_repeindre(autre), "elle est validée : plus de WM_PAINT");
    // Une fenêtre retenue puis détruite pendant la boucle sort de la liste.
    let barre_partie = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let partie = creer(CLASSE_FENETRE);
    envoyer(partie, WM_PAINT, 0);
    detruire(partie);
    drop(barre_partie);
    assert_eq!(
        super::PEINTURES_RETENUES.with(|retenues| retenues.borrow().clone()),
        [autre.0 as isize]
    );
    drop(modale);
    assert!(a_repeindre(autre), "sa peinture est redemandée à la fin");
    assert!(
        !a_repeindre(menu),
        "seule une fenêtre retenue est repeinte : celle du menu n'avait rien à peindre"
    );
    envoyer(autre, WM_PAINT, 0);
    assert_eq!(peintures.get(), 1, "puis winit dessine");
    barre_autre.ne_plus_chronometrer();
    for fenetre in [menu, autre] {
        detruire(fenetre);
    }
    drop((barre_menu, barre_autre));
    jamais_au_premier_plan("la boucle modale à deux fenêtres");
}

/// Un rappel qui compte ses appels.
fn compteur() -> (Rc<Cell<u32>>, Box<dyn Fn()>) {
    let appels = Rc::new(Cell::new(0));
    let rappel = Box::new({
        let appels = appels.clone();
        move || appels.set(appels.get() + 1)
    });
    (appels, rappel)
}

// Le `WM_CLIPBOARDUPDATE` que Windows envoie à chaque changement est remis ici à la main : le
// presse-papiers de l'utilisateur n'est jamais touché.

#[test]
fn chrome_presse_papiers_ecoute_de_la_creation_a_la_destruction() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let (changements, rappel) = compteur();
    barre.suivre_le_presse_papiers(rappel);
    let hwnd = creer(CLASSE_FENETRE);
    assert!(
        barre.ecoute.get(),
        "inscrite auprès de Windows à la création"
    );
    envoyer(hwnd, WM_CLIPBOARDUPDATE, 0);
    envoyer(hwnd, WM_CLIPBOARDUPDATE, 0);
    assert_eq!(changements.get(), 2, "à chaque changement");
    detruire(hwnd);
    assert!(!barre.ecoute.get(), "désinscrite avec la fenêtre");
    drop(barre);
}

#[test]
fn chrome_presse_papiers_suivi_apres_la_creation() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    assert!(!barre.ecoute.get(), "sans rappel, aucune écoute");
    envoyer(hwnd, WM_CLIPBOARDUPDATE, 0);
    let (changements, rappel) = compteur();
    barre.suivre_le_presse_papiers(rappel);
    assert!(barre.ecoute.get(), "fenêtre née : inscrite tout de suite");
    envoyer(hwnd, WM_CLIPBOARDUPDATE, 0);
    assert_eq!(changements.get(), 1);
    detruire(hwnd);
    assert!(!barre.ecoute.get());
    drop(barre);
}

/// Un hôte de dépôt qui refuse tout : la fenêtre d'essai, cachée, n'en reçoit jamais.
struct HoteMuet;

impl Hote for HoteMuet {
    fn entree(&self, _: Option<isize>) {}

    fn survol(&self, _: &IDataObject, _: i32, _: i32, _: Touches, _: EffetsDepot) -> EffetsDepot {
        EffetsDepot::AUCUN
    }

    fn sortie(&self) {}

    fn deposer(&self, _: &IDataObject, _: i32, _: i32, _: Touches, _: EffetsDepot) -> Issue {
        Issue::ParRecif(EffetsDepot::AUCUN)
    }
}

/// Vrai si Windows connaît déjà une cible de dépôt pour `hwnd` : une seconde inscription est
/// refusée (et retirée aussitôt si elle passe).
fn cible_inscrite(hwnd: HWND) -> bool {
    let autre = CibleDepot::nouvelle(None, Rc::new(HoteMuet));
    // SAFETY: fenêtre de ce fil, cible valide ; OLE est prêt (inscription de la barre).
    match unsafe { RegisterDragDrop(hwnd, &autre) } {
        Err(e) if e.code() == DRAGDROP_E_ALREADYREGISTERED => true,
        Ok(()) => {
            // SAFETY: l'inscription d'essai qui vient de réussir, sur la même fenêtre.
            unsafe { RevokeDragDrop(hwnd) }.unwrap();
            false
        }
        Err(e) => panic!("inscription d'essai : {e}"),
    }
}

#[test]
fn chrome_depots_acceptes_de_la_creation_a_la_destruction() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hote: Rc<dyn Hote> = Rc::new(HoteMuet);
    barre.accepter_les_depots(hote.clone());
    let hwnd = creer(CLASSE_FENETRE);
    assert!(barre.depots_inscrits.get(), "inscrite à la création");
    assert!(cible_inscrite(hwnd));
    assert!(
        Rc::strong_count(&hote) > 2,
        "la cible de Windows tient l'hôte"
    );
    detruire(hwnd);
    assert!(!barre.depots_inscrits.get(), "retirée avec la fenêtre");
    assert_eq!(
        Rc::strong_count(&hote),
        1,
        "Windows a lâché la cible, et la barre son hôte"
    );
    drop(barre);
}

#[test]
fn chrome_depots_acceptes_apres_la_creation() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    assert!(!barre.depots_inscrits.get(), "sans hôte, aucune cible");
    barre.accepter_les_depots(Rc::new(HoteMuet));
    assert!(
        barre.depots_inscrits.get(),
        "fenêtre née : inscrite tout de suite"
    );
    assert!(cible_inscrite(hwnd));
    detruire(hwnd);
    assert!(!barre.depots_inscrits.get());
    drop(barre);
}

// Le `WM_SETFOCUS` que Windows envoie quand la fenêtre reprend le clavier est remis ici à la
// main : la fenêtre d'essai, cachée, n'est jamais activée, et le clavier de l'utilisateur ne
// bouge pas (`DefWindowProc` ne fait rien de ces deux messages pour une fenêtre sans enfant).

#[test]
fn chrome_rappel_au_retour_du_clavier() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let (retours, rappel) = compteur();
    barre.au_retour_du_clavier(rappel);
    envoyer(hwnd, WM_SETFOCUS, 0);
    envoyer(hwnd, WM_KILLFOCUS, 0);
    assert_eq!(retours.get(), 1, "au retour du clavier, pas à son départ");
    envoyer(hwnd, WM_SETFOCUS, 0);
    assert_eq!(retours.get(), 2, "à chaque retour");
    jamais_au_premier_plan("clavier rendu à la main");
    detruire(hwnd);
    assert!(
        barre.retour_du_clavier.borrow().is_none(),
        "oublié avec la fenêtre"
    );
    drop(barre);
}

// Les `WM_SIZE` et `WM_SHOWWINDOW` viennent ici de Windows, à une fenêtre masquée par DWM tout
// l'essai : rien ne paraît à l'écran.

#[test]
fn visibilite_annoncee_par_la_fenetre() {
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let h = hwnd.0 as isize;
    masquer_par_dwm(hwnd);
    let recues = Rc::new(RefCell::new(Vec::new()));
    barre.a_la_visibilite(Box::new({
        let recues = recues.clone();
        move |oui| recues.borrow_mut().push(oui)
    }));
    let montrer = |commande| {
        // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
        let _ = unsafe { ShowWindow(hwnd, commande) };
        jamais_au_premier_plan("ShowWindow");
    };
    let derniere = || *recues.borrow().last().expect("visibilité annoncée");
    let a_la_taille = |largeur| {
        let rect = recif_core::place::Rect {
            gauche: 100,
            haut: 100,
            droite: 100 + largeur,
            bas: 700,
        };
        place::reprendre_sa_taille(h, &rect).expect("taille rendue");
        jamais_au_premier_plan("taille rendue");
    };

    // Cachée, rendue à une autre taille (la fin de la réserve) : Windows lui envoie `WM_SIZE`
    // `SIZE_RESTORED`, et elle reste invisible.
    a_la_taille(900);
    assert_eq!(*recues.borrow(), [false], "cachée, redimensionnée");
    montrer(SW_SHOWNOACTIVATE);
    assert!(derniere(), "montrée");
    montrer(SW_SHOWMINNOACTIVE);
    assert!(!derniere(), "réduite");
    montrer(SW_SHOWNOACTIVATE);
    assert!(derniere(), "rétablie");
    a_la_taille(1000);
    assert!(derniere(), "montrée, redimensionnée");

    // Le chemin de la réserve (`ranger`) : cachée, puis rendue à sa taille.
    montrer(SW_HIDE);
    assert!(!derniere(), "cachée");
    recues.borrow_mut().clear();
    a_la_taille(800);
    assert_eq!(*recues.borrow(), [false], "rangée, rendue à sa taille");
    // Montrée réduite depuis cachée : elle ne se voit pas davantage.
    montrer(SW_SHOWMINNOACTIVE);
    assert!(
        recues.borrow().iter().all(|oui| !oui),
        "montrée réduite : {:?}",
        recues.borrow()
    );
    // Les autres `WM_SIZE` (ici `SIZE_MAXSHOW`, envoyé à la main) n'annoncent rien.
    let avant = recues.borrow().len();
    envoyer_avec(hwnd, WM_SIZE, 3, (600 << 16) | 800);
    assert_eq!(recues.borrow().len(), avant, "SIZE_MAXSHOW ignoré");
    detruire(hwnd);
    assert!(
        barre.visibilite.borrow().is_none(),
        "oublié avec la fenêtre"
    );
    drop(barre);
}

#[test]
fn chrome_rappel_au_depart_du_clavier() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let (departs, rappel) = compteur();
    barre.au_depart_du_clavier(rappel);
    envoyer(hwnd, WM_SETFOCUS, 0);
    assert_eq!(departs.get(), 0, "pas au retour du clavier");
    envoyer(hwnd, WM_KILLFOCUS, 0);
    assert_eq!(departs.get(), 1, "au départ du clavier");
    envoyer(hwnd, WM_KILLFOCUS, 0);
    assert_eq!(departs.get(), 2, "à chaque départ");
    jamais_au_premier_plan("clavier rendu à la main");
    detruire(hwnd);
    assert!(
        barre.depart_du_clavier.borrow().is_none(),
        "oublié avec la fenêtre"
    );
    drop(barre);
}

#[test]
fn chrome_rappel_remplace_pendant_son_appel() {
    // Un rappel peut poser son remplaçant pendant qu'il est appelé : il ne l'est pas sous un
    // emprunt de sa cellule (sinon, panique « already borrowed » dans la procédure).
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let (changements, remplacant) = compteur();
    let remplacant = RefCell::new(Some(remplacant));
    let faible = Rc::downgrade(&barre);
    barre.suivre_le_presse_papiers(Box::new(move || {
        if let (Some(barre), Some(suivant)) = (faible.upgrade(), remplacant.borrow_mut().take()) {
            barre.suivre_le_presse_papiers(suivant);
        }
    }));
    envoyer(hwnd, WM_CLIPBOARDUPDATE, 0);
    assert_eq!(
        changements.get(),
        0,
        "le premier rappel a posé son remplaçant"
    );
    envoyer(hwnd, WM_CLIPBOARDUPDATE, 0);
    assert_eq!(
        changements.get(),
        1,
        "le remplaçant reçoit le changement suivant"
    );
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_agrandie_laisse_1_px_du_cote_de_la_barre_masquee() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    // Agrandie par son style, jamais montrée.
    let hwnd = creer_avec(CLASSE_FENETRE, WS_OVERLAPPEDWINDOW | WS_MAXIMIZE);
    assert!(est_agrandie(hwnd));
    // SAFETY: lecture de l'écran d'une fenêtre du fil courant.
    let ecran = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    let cadre = epaisseur_cadre(hwnd);
    // Le client que donne `WM_NCCALCSIZE` pour une fenêtre placée comme Windows l'agrandit.
    let client = || {
        let mut rect = RECT {
            left: -cadre,
            top: 40 - cadre,
            right: 1920 + cadre,
            bottom: 1080 + cadre,
        };
        // SAFETY: message envoyé à une fenêtre du fil courant ; `rect` vit pendant l'appel.
        unsafe {
            SendMessageW(
                hwnd,
                WM_NCCALCSIZE,
                Some(WPARAM(0)),
                Some(LPARAM(&mut rect as *mut RECT as isize)),
            )
        };
        rect
    };

    *barre.barres_masquees.borrow_mut() = Vec::new();
    let plein = client();
    assert_eq!(
        plein.top, 40,
        "le haut du client au haut de la zone de travail"
    );

    *barre.barres_masquees.borrow_mut() = vec![(ecran, Bord::Bas), (ecran, Bord::Gauche)];
    let avec = client();
    assert_eq!(avec.left, plein.left + 1);
    assert_eq!(avec.top, plein.top);
    assert_eq!(avec.right, plein.right);
    assert_eq!(avec.bottom, plein.bottom - 1);

    // Une barre masquée d'un autre écran ne change rien ici.
    *barre.barres_masquees.borrow_mut() = vec![(ecran ^ 1, Bord::Haut)];
    assert_eq!(client(), plein);

    detruire(hwnd);
    drop(barre);
}

/// Masquée par DWM (`DWMWA_CLOAKED` non nul), et ses styles étendus d'outil sans activation.
fn discretion(hwnd: HWND) -> (bool, bool) {
    let mut masquee = 0u32;
    // SAFETY: fenêtre du fil courant ; `masquee` vit pendant l'appel, à sa taille.
    let lu = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut masquee as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    assert!(lu.is_ok(), "DWMWA_CLOAKED lisible");
    // SAFETY: lecture du style de notre fenêtre.
    let etendu = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let outil = (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0;
    (masquee != 0, etendu & outil == outil)
}

/// Les drapeaux d'un `WM_WINDOWPOSCHANGING` de `flags` après la procédure.
fn drapeaux_apres(hwnd: HWND, flags: SET_WINDOW_POS_FLAGS) -> SET_WINDOW_POS_FLAGS {
    let mut pos = WINDOWPOS {
        hwnd,
        flags: flags | SWP_NOMOVE | SWP_NOSIZE,
        ..Default::default()
    };
    // SAFETY: message envoyé à une fenêtre du fil courant ; `pos` vit pendant l'appel.
    unsafe {
        SendMessageW(
            hwnd,
            WM_WINDOWPOSCHANGING,
            None,
            Some(LPARAM(&mut pos as *mut WINDOWPOS as isize)),
        )
    };
    pos.flags
}

#[test]
fn chrome_naissance_discrete_puis_fenetre_ordinaire() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.naitre_discrete();
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(
        discretion(hwnd),
        (true, true),
        "masquée et outil dès sa création"
    );
    // winit réécrit les styles étendus à chaque changement d'état : ils restent.
    // SAFETY: fenêtre du fil courant.
    unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, 0) };
    assert_eq!(discretion(hwnd), (true, true), "styles gardés");
    // Rien ne l'active : SW_SHOW et SW_MAXIMIZE passent par WM_WINDOWPOSCHANGING.
    assert!(drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));

    barre.sortir_de_la_discretion();
    assert_eq!(discretion(hwnd), (false, false), "une fenêtre ordinaire");
    assert!(!drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_redevenue_discrete_puis_fenetre_ordinaire() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(discretion(hwnd), (false, false), "née ordinaire");
    barre.redevenir_discrete();
    assert_eq!(discretion(hwnd), (true, true), "masquée et outil");
    // Comme à la naissance discrète : styles gardés, rien ne l'active.
    // SAFETY: fenêtre du fil courant.
    unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, 0) };
    assert_eq!(discretion(hwnd), (true, true), "styles gardés");
    assert!(drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));

    barre.sortir_de_la_discretion();
    assert_eq!(discretion(hwnd), (false, false), "de nouveau ordinaire");
    assert!(!drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));
    detruire(hwnd);
    // Sans fenêtre, rien ne se passe.
    barre.redevenir_discrete();
    drop(barre);
}

#[test]
fn chrome_agrandie_rapetissee_puis_rendue_garde_sa_place() {
    // La mise en réserve d'une fenêtre agrandie, comme l'appli la fait : cachée, rendue
    // discrète, rapetissée, montrée (`SW_SHOWNA`, là où winit fait `SW_SHOW`), repositionnée
    // telle quelle, cachée, rendue ordinaire puis à sa taille. Elle reste agrandie, à sa place,
    // et garde son rectangle rétabli. Rien ne l'active : le `SW_MAXIMIZE` que winit fait sur la
    // fenêtre montrée, qui l'active, est remplacé par deux repositionnements sans activation. Le
    // premier, sans taille ni place, recalcule le cadre : la borne de `WM_WINDOWPOSCHANGING` le
    // laisse passer sans le regarder, comme tout `SWP_NOSIZE`. Le second redemande sa taille
    // rapetissée, plus petite que sa place dans les deux sens : la borne la laisse telle quelle.
    // Une proposition d'au moins sa place est ramenée à la place
    // (`chrome_agrandie_ramenee_a_la_zone_de_travail_de_son_ecran`) ; le vrai `SW_MAXIMIZE` est
    // essayé à la main (`chrome_rapetissee_le_sw_maximize_de_winit_la_laisse_rapetissee`).
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let h = hwnd.0 as isize;
    // Masquée par DWM tout l'essai : rien ne paraît à l'écran.
    masquer_par_dwm(hwnd);
    let rect = || {
        let mut r = RECT::default();
        // SAFETY: fenêtre du fil courant, rectangle local.
        unsafe { GetWindowRect(hwnd, &mut r) }.expect("rectangle");
        (r.left, r.top, r.right, r.bottom)
    };
    let normal = || {
        let mut p = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: fenêtre du fil courant, structure locale à sa taille.
        unsafe { GetWindowPlacement(hwnd, &mut p) }.expect("placement");
        p.rcNormalPosition
    };
    let montrer = |commande| {
        // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
        let _ = unsafe { ShowWindow(hwnd, commande) };
        jamais_au_premier_plan("ShowWindow");
    };
    let retablie = rect();
    agrandir_sans_activer(hwnd, None);
    assert!(!activee(hwnd));
    let (agrandie, normal_avant, place_avant) = (rect(), normal(), place::lire_place(h));
    assert_ne!(agrandie, retablie);

    montrer(SW_HIDE);
    barre.redevenir_discrete();
    let avant = place::rapetisser(h).expect("rapetissée");
    jamais_au_premier_plan("rapetissée");
    let r = rect();
    assert_eq!(
        (avant.gauche, avant.haut, avant.droite, avant.bas),
        agrandie
    );
    assert_eq!(
        (r.2 - r.0, r.3 - r.1),
        (place::COTE_RAPETISSEE, place::COTE_RAPETISSEE)
    );
    montrer(SW_SHOWNA);
    let repositionner = |(x, y, droite, bas): (i32, i32, i32, i32), flags| {
        // SAFETY: fenêtre du fil courant ; ni ordre ni activation.
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                x,
                y,
                droite - x,
                bas - y,
                flags | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .expect("repositionnée");
        jamais_au_premier_plan("repositionnée");
    };
    repositionner(r, SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED);
    repositionner(r, SET_WINDOW_POS_FLAGS(0));
    assert!(!activee(hwnd));
    assert_eq!(rect(), r, "montrée, toujours rapetissée");
    montrer(SW_HIDE);
    barre.sortir_de_la_discretion();
    place::reprendre_sa_taille(h, &avant).expect("taille rendue");
    jamais_au_premier_plan("rendue à sa taille");

    assert_eq!(rect(), agrandie, "à sa place");
    assert!(est_agrandie(hwnd), "toujours agrandie");
    // SAFETY: lecture d'état d'une fenêtre du fil courant.
    assert!(
        !unsafe { IsWindowVisible(hwnd) }.as_bool(),
        "toujours cachée"
    );
    assert_eq!(normal(), normal_avant, "rectangle rétabli gardé");
    assert_eq!(place::lire_place(h), place_avant);
    // Rétablie, elle reprend son rectangle d'avant l'agrandissement.
    montrer(SW_SHOWNOACTIVATE);
    assert_eq!(rect(), retablie);
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_cadre_visible_au_pixel_sur_la_place_demandee() {
    // Sur chaque écran, à son DPI, une fenêtre posée par `poser_cachee_au_cadre_visible` a son
    // cadre visible (celui que DWM compose, sans le cadre de redimensionnement invisible)
    // exactement sur la place demandée, cachée puis montrée (R325). Le cadre invisible est plus
    // mince que le cadre de redimensionnement : DWM en montre une bordure.
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    for (_, _, travail, dpi) in ecrans() {
        let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
        let hwnd = creer(CLASSE_FENETRE);
        // Masquée par DWM tout l'essai : rien ne paraît à l'écran.
        masquer_par_dwm(hwnd);
        let compose = || {
            let mut r = RECT::default();
            // SAFETY: fenêtre du fil courant ; sortie locale, à sa taille.
            unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut r as *mut RECT as *mut c_void,
                    size_of::<RECT>() as u32,
                )
            }
            .expect("cadre de DWM");
            (r.left, r.top, r.right, r.bottom)
        };
        let visible = recif_core::place::Rect {
            gauche: travail.left + 40,
            haut: travail.top + 30,
            droite: travail.left + 40 + 700,
            bas: travail.top + 30 + 500,
        };
        let attendu = (visible.gauche, visible.haut, visible.droite, visible.bas);
        place::poser_cachee_au_cadre_visible(hwnd.0 as isize, &visible).expect("posée");
        assert_eq!(compose(), attendu, "cachée, {dpi} dpi");
        let mut fenetre = RECT::default();
        // SAFETY: fenêtre du fil courant, rectangle local.
        unsafe { GetWindowRect(hwnd, &mut fenetre) }.expect("rectangle");
        let invisible = visible.gauche - fenetre.left;
        assert!(
            (1..cadre_au_dpi(dpi)).contains(&invisible),
            "cadre invisible de {invisible} px à {dpi} dpi"
        );
        assert_eq!(fenetre.top, visible.haut, "rien d'invisible en haut");
        // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        jamais_au_premier_plan("montrée sans activation");
        assert_eq!(compose(), attendu, "montrée, {dpi} dpi");
        detruire(hwnd);
        drop(barre);
    }
}

#[test]
fn chrome_agrandie_reduite_rangee_hors_des_ecrans_puis_rendue_a_sa_place() {
    // Réduite, une fenêtre agrandie reçoit la taille d'une icône, plus petite que sa place dans
    // les deux sens : la borne de `WM_WINDOWPOSCHANGING` la laisse passer, et Windows la range
    // hors des écrans comme toute fenêtre réduite, au lieu de la reposer à sa place agrandie.
    // Rétablie, elle retrouve sa place agrandie. Rien ne l'active (`SW_SHOWMINNOACTIVE`, là où
    // `SW_MINIMIZE` activerait la fenêtre suivante).
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    // Masquée par DWM tout l'essai : rien ne paraît à l'écran.
    masquer_par_dwm(hwnd);
    let rect = || {
        let mut r = RECT::default();
        // SAFETY: fenêtre du fil courant, rectangle local.
        unsafe { GetWindowRect(hwnd, &mut r) }.expect("rectangle");
        (r.left, r.top, r.right, r.bottom)
    };
    agrandir_sans_activer(hwnd, None);
    let agrandie = rect();

    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
    jamais_au_premier_plan("agrandie réduite");
    // SAFETY: lecture d'état d'une fenêtre du fil courant.
    assert!(unsafe { IsIconic(hwnd) }.as_bool(), "réduite");
    let (x, y, droite, bas) = rect();
    assert_eq!((x, y), (-32_000, -32_000), "rangée hors des écrans");
    assert!(
        droite - x < agrandie.2 - agrandie.0 && bas - y < agrandie.3 - agrandie.1,
        "taille d'icône gardée"
    );

    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    jamais_au_premier_plan("rétablie agrandie");
    assert!(est_agrandie(hwnd), "rétablie agrandie");
    assert_eq!(rect(), agrandie, "à sa place agrandie");
    assert!(!activee(hwnd));
    detruire(hwnd);
    drop(barre);
}

/// Le lancement à la main de l'essai ci-dessous : il active sa fenêtre, et peut prendre le
/// premier plan du système.
///
/// ```text
/// cargo test -p recif-sys -j 1 --lib -- --ignored chrome_rapetissee_le_sw_maximize
/// ```
#[test]
#[ignore = "prend le premier plan : à lancer à la main"]
fn chrome_rapetissee_le_sw_maximize_de_winit_la_laisse_rapetissee() {
    // Le vrai `SW_MAXIMIZE` que winit fait sur la fenêtre de la réserve, montrée, agrandie et
    // rapetissée : il ne la rend pas à sa taille agrandie. Sans variante sans activation, il
    // active la fenêtre : hors de la suite, à lancer à la main quand personne ne travaille sur
    // le poste (voir `CLAUDE.md`).
    // SAFETY: réglage du fil du test, avant ses fenêtres (comme l'appli, PerMonitorV2).
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    masquer_par_dwm(hwnd);
    agrandir_sans_activer(hwnd, None);
    let rect = || {
        let mut r = RECT::default();
        // SAFETY: fenêtre du fil courant, rectangle local.
        unsafe { GetWindowRect(hwnd, &mut r) }.expect("rectangle");
        (r.left, r.top, r.right, r.bottom)
    };
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    barre.redevenir_discrete();
    place::rapetisser(hwnd.0 as isize).expect("rapetissée");
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
    let r = rect();
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
    assert_eq!(rect(), r, "toujours rapetissée");
    assert!(est_agrandie(hwnd), "toujours agrandie");
    // SAFETY: fenêtre du fil courant ; rend son état d'avant, sans erreur.
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_sans_naissance_discrete_rien_n_est_masque() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(discretion(hwnd), (false, false));
    assert!(!drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_voilee_jusqu_a_sa_premiere_peinture() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.voiler_jusqu_a_la_prochaine_peinture();
    let peinte = Rc::new(Cell::new(None));
    barre.apres_la_prochaine_peinture(Box::new({
        let peinte = peinte.clone();
        let barre = Rc::downgrade(&barre);
        // Le rappel de l'appli voit déjà la fenêtre démasquée.
        move || {
            peinte.set(
                barre
                    .upgrade()
                    .and_then(|b| b.hwnd())
                    .map(|h| discretion(HWND(h as *mut c_void))),
            )
        }
    }));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(
        discretion(hwnd),
        (true, false),
        "masquée, sans être un outil"
    );
    // Une fenêtre voilée s'active comme les autres.
    assert!(!drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(
        discretion(hwnd),
        (false, false),
        "démasquée après sa première image"
    );
    assert_eq!(peinte.get(), Some((false, false)));
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_naissance_discrete_place_posee_avant_les_styles_d_outil() {
    // Pour une fenêtre outil, `SetWindowPlacement` compte en coordonnées d'écran, et non depuis
    // la zone de travail : le rappel qui pose la place passe avant les styles d'outil. Le test
    // ne prouve rien sur un écran sans décalage de zone de travail : il en faut un, par exemple une
    // barre d'appli posée en haut.
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.naitre_discrete();
    let posee = Rc::new(Cell::new(None));
    barre.a_la_creation(Box::new({
        let posee = posee.clone();
        move |h| {
            let t = crate::place::ecran_de(h).expect("écran").travail;
            let rect = recif_core::place::Rect {
                gauche: t.gauche + 60,
                haut: t.haut + 30,
                droite: t.gauche + 60 + 700,
                bas: t.haut + 30 + 500,
            };
            crate::place::poser_cachee(h, &rect).expect("place posée");
            jamais_au_premier_plan("place posée à la naissance");
            posee.set(Some(rect));
        }
    }));
    let hwnd = creer(CLASSE_FENETRE);
    let mut reelle = RECT::default();
    // SAFETY: fenêtre du fil courant ; rectangle local.
    unsafe { GetWindowRect(hwnd, &mut reelle) }.expect("rectangle");
    let rect = posee.get().expect("rappel appelé");
    assert_eq!(
        (reelle.left, reelle.top, reelle.right, reelle.bottom),
        (rect.gauche, rect.haut, rect.droite, rect.bas)
    );
    assert_eq!(discretion(hwnd), (true, true), "toujours discrète");
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_redevenue_discrete_le_voile_ne_la_montre_plus() {
    // Fermée avant sa première peinture, une fenêtre voilée part en réserve : son voile ne doit
    // plus rien démasquer.
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.voiler_jusqu_a_la_prochaine_peinture();
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(discretion(hwnd), (true, false), "voilée");
    barre.redevenir_discrete();
    assert!(!barre.voilee.get(), "voile levé");
    assert_eq!(discretion(hwnd), (true, true), "toujours masquée");
    // Ni sa peinture ni la minuterie du voile ne la démasquent.
    envoyer(hwnd, WM_PAINT, 0);
    envoyer_avec(hwnd, WM_TIMER, super::vie::MINUTERIE_VOILE, 0);
    assert_eq!(discretion(hwnd), (true, true), "masquée jusqu'à sa sortie");
    barre.sortir_de_la_discretion();
    assert_eq!(discretion(hwnd), (false, false));
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_voilee_de_nouveau_jusqu_a_sa_prochaine_peinture() {
    // Rendue à sa taille pendant qu'elle était cachée, une fenêtre née se voile de nouveau avant
    // d'être montrée : masquée jusqu'à sa peinture suivante, sans changer d'activation.
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(discretion(hwnd), (false, false), "née sans voile");
    barre.voiler_jusqu_a_la_prochaine_peinture();
    assert!(barre.voilee.get());
    assert_eq!(
        discretion(hwnd),
        (true, false),
        "masquée, sans être un outil"
    );
    assert!(!drapeaux_apres(hwnd, SWP_SHOWWINDOW).contains(SWP_NOACTIVATE));
    envoyer(hwnd, WM_PAINT, 0);
    assert_eq!(
        discretion(hwnd),
        (false, false),
        "démasquée après son image"
    );
    assert!(!barre.voilee.get());
    // Sa minuterie est arrêtée : un WM_TIMER tardif ne change plus rien.
    envoyer_avec(hwnd, WM_TIMER, super::vie::MINUTERIE_VOILE, 0);
    assert_eq!(discretion(hwnd), (false, false));
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_voile_leve_au_bout_de_500_ms_sans_peinture() {
    // Une fenêtre cachée ne reçoit pas de WM_PAINT : sa minuterie lève le voile seule.
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    barre.voiler_jusqu_a_la_prochaine_peinture();
    let hwnd = creer(CLASSE_FENETRE);
    let debut = std::time::Instant::now();
    assert_eq!(discretion(hwnd), (true, false));
    let mut message = MSG::default();
    while discretion(hwnd).0 && debut.elapsed() < std::time::Duration::from_secs(2) {
        // SAFETY: message local, messages du fil du test.
        unsafe {
            while PeekMessageW(&mut message, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let leve = debut.elapsed();
    assert_eq!(discretion(hwnd), (false, false), "voile levé");
    assert!(
        leve >= std::time::Duration::from_millis(450),
        "levé trop tôt : {leve:?}"
    );
    detruire(hwnd);
    drop(barre);
}

#[test]
fn chrome_rappel_a_la_fin_de_la_session() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let appels = Rc::new(Cell::new(0));
    barre.a_la_fin_de_session(Box::new({
        let appels = appels.clone();
        move || appels.set(appels.get() + 1)
    }));
    let hwnd = creer(CLASSE_FENETRE);
    // La session ne se ferme pas (wParam faux) : rien.
    envoyer_avec(hwnd, WM_ENDSESSION, 0, 0);
    assert_eq!(appels.get(), 0);
    // Elle se ferme : le processus peut être tué dès le retour.
    envoyer_avec(hwnd, WM_ENDSESSION, 1, 0);
    assert_eq!(appels.get(), 1);
    detruire(hwnd);
    drop(barre);
}

/// La raison de la retenue telle que Windows la garde pour la fenêtre, s'il en a une.
fn raison_de_la_retenue(hwnd: HWND) -> Option<String> {
    let mut tampon = [0u16; 256];
    let mut taille = tampon.len() as u32;
    // SAFETY: notre fenêtre, sur son fil ; le tampon vit pendant l'appel.
    unsafe { ShutdownBlockReasonQuery(hwnd, Some(PWSTR(tampon.as_mut_ptr())), &mut taille) }
        .ok()?;
    let fin = tampon.iter().position(|&u| u == 0).unwrap_or(tampon.len());
    Some(String::from_utf16_lossy(&tampon[..fin]))
}

#[test]
fn chrome_fin_de_session_retenue_pendant_une_operation() {
    const CRITIQUE: isize = ENDSESSION_CRITICAL as isize;
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    // Posée avant la naissance : elle prend à la création.
    barre.retenir_la_fin_de_session(Some("Une copie est en cours."));
    let hwnd = creer(CLASSE_FENETRE);
    assert_eq!(
        raison_de_la_retenue(hwnd).as_deref(),
        Some("Une copie est en cours.")
    );
    assert_eq!(envoyer_avec(hwnd, WM_QUERYENDSESSION, 0, 0), 0, "retenue");
    assert_ne!(
        envoyer_avec(hwnd, WM_QUERYENDSESSION, 0, CRITIQUE),
        0,
        "une fermeture forcée ne se retient pas"
    );
    // Rendue : la fenêtre laisse partir la session, Windows n'a plus de raison.
    barre.retenir_la_fin_de_session(None);
    assert_ne!(envoyer_avec(hwnd, WM_QUERYENDSESSION, 0, 0), 0);
    assert_eq!(raison_de_la_retenue(hwnd), None);
    // Reposée la fenêtre née.
    barre.retenir_la_fin_de_session(Some("Un déplacement est en cours."));
    assert_eq!(envoyer_avec(hwnd, WM_QUERYENDSESSION, 0, 0), 0);
    barre.retenir_la_fin_de_session(None);
    detruire(hwnd);
    drop(barre);
}

/// Distribue les messages en attente du fil, une fois.
fn pomper() {
    let mut msg = MSG::default();
    // SAFETY: file de messages du fil courant ; chaque message va à sa fenêtre.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

#[test]
fn chrome_travail_fait_hors_des_rappels_une_fois() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let faits = Rc::new(RefCell::new(Vec::new()));
    let travail = |n: u32| -> Box<dyn FnOnce(bool)> {
        let faits = faits.clone();
        Box::new(move |hors_des_rappels| faits.borrow_mut().push((n, hors_des_rappels)))
    };
    // Fait au message posté à la fenêtre, que la boucle (celle de winit) lui distribue : pas
    // pendant l'appel, qui vient d'un rappel de Slint.
    barre.faire_hors_des_rappels(travail(1));
    barre.faire_hors_des_rappels(travail(2));
    assert!(faits.borrow().is_empty(), "rien avant le message");
    assert!(pomper_jusqu_a(|| faits.borrow().len() == 2));
    assert_eq!(*faits.borrow(), [(1, true), (2, true)], "dans l'ordre");

    // Pendant une boucle modale du shell (le menu de Windows, ouvert depuis un rappel de winit),
    // le message arrive dans un rappel : le travail attend la fin de la boucle.
    let modale = BoucleModale::commencer();
    barre.faire_hors_des_rappels(travail(3));
    pomper();
    assert_eq!(
        faits.borrow().len(),
        2,
        "le travail attend la fin de la boucle"
    );
    drop(modale);
    assert!(pomper_jusqu_a(|| faits.borrow().len() == 3));
    assert_eq!(faits.borrow()[2], (3, true));

    // La fenêtre détruite avant le message : le travail se fait sans elle, une fois.
    barre.faire_hors_des_rappels(travail(4));
    detruire(hwnd);
    assert_eq!(faits.borrow()[3], (4, false));
    pomper();
    // Sans fenêtre, aussitôt sans elle.
    barre.faire_hors_des_rappels(travail(5));
    assert_eq!(
        *faits.borrow(),
        [(1, true), (2, true), (3, true), (4, false), (5, false)]
    );
    drop(barre);
    jamais_au_premier_plan("les travaux hors des rappels");
}

#[test]
fn chrome_un_message_des_travaux_refuse_les_fait_sans_la_fenetre() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let vraie = barre.hwnd.get();
    // La poignée d'une fenêtre détruite : `PostMessageW` y échoue.
    let morte = creer(AUTRE_CLASSE);
    detruire(morte);
    let faits = Rc::new(RefCell::new(Vec::new()));
    let travail = |n: u32| -> Box<dyn FnOnce(bool)> {
        let faits = faits.clone();
        Box::new(move |hors_des_rappels| faits.borrow_mut().push((n, hors_des_rappels)))
    };

    // Retenu pendant une boucle modale, puis reposté à sa fin vers une fenêtre qui ne le
    // reçoit plus : le travail se fait sans elle, aussitôt.
    let modale = BoucleModale::commencer();
    barre.faire_hors_des_rappels(travail(1));
    assert!(pomper_jusqu_a(|| super::differe::retenues() == 1));
    assert!(faits.borrow().is_empty(), "retenu, pas fait");
    barre.hwnd.set(morte.0 as isize);
    drop(modale);
    assert_eq!(*faits.borrow(), [(1, false)]);
    assert_eq!(super::differe::retenues(), 0);

    // Posté tout de suite à la même fenêtre : refusé, il se fait sans elle, aussitôt.
    barre.faire_hors_des_rappels(travail(2));
    assert_eq!(*faits.borrow(), [(1, false), (2, false)]);
    assert!(barre.travaux.borrow().is_empty());

    barre.hwnd.set(vraie);
    detruire(hwnd);
    pomper();
    assert_eq!(faits.borrow().len(), 2, "chaque travail une fois");
    drop(barre);
    jamais_au_premier_plan("les travaux refusés");
}

/// Un glisser d'un fichier, depuis une page.
fn depart(droit: bool) -> Depart {
    Depart {
        chemins: vec![PathBuf::from(r"C:\Essai\a.txt")],
        droit,
        noms: Vec::new(),
        image: None,
        permis: EffetsDepot::SANS_DEPLACER,
    }
}

/// Ce que le faux glisseur a vu d'un glisser.
#[derive(Debug, Clone, PartialEq)]
struct Glisse {
    fenetre: isize,
    depart: Depart,
    /// Une boucle modale du shell en cours.
    modale: bool,
    /// Une peinture passée à la fenêtre pendant sa boucle, et le battement réveillé par elle.
    peinte: bool,
    reveille: bool,
    /// Deux battements passés.
    battue: bool,
}

thread_local! {
    /// Les peintures passées à la procédure de la fenêtre d'essai (winit), et les battements.
    static PEINTURES_VUES: Cell<u32> = const { Cell::new(0) };
    static BATTEMENTS: Cell<u32> = const { Cell::new(0) };
    /// Les glisser du faux glisseur, et la minuterie du battement pendant le dernier.
    static GLISSES: RefCell<Vec<Glisse>> = const { RefCell::new(Vec::new()) };
    static MINUTERIE_DU_BATTEMENT: Cell<usize> = const { Cell::new(0) };
}

/// Le glisseur des essais : au lieu de `SHDoDragDrop`, une boucle de messages comme celle
/// d'OLE, jusqu'à ce qu'une peinture de la fenêtre soit passée à sa procédure (winit dessine)
/// et que deux battements soient venus ; 5 s au plus (garde-fou, sans autre attente).
fn faux_glisseur(hwnd: isize, depart: &Depart) -> IssueDuGlisser {
    let fenetre = HWND(hwnd as *mut c_void);
    let modale = super::en_boucle_modale();
    let (peintures, battements) = (PEINTURES_VUES.get(), BATTEMENTS.get());
    let reveils = crate::glisser::reveils();
    if let Some((minuterie, _, _)) = crate::glisser::etat_du_battement() {
        MINUTERIE_DU_BATTEMENT.set(minuterie);
    }
    // SAFETY: notre fenêtre, invalidée entière.
    let _ = unsafe { InvalidateRect(Some(fenetre), None, false) };
    let peinte = || PEINTURES_VUES.get() > peintures;
    let battue = || BATTEMENTS.get() >= battements + 2;
    pomper_jusqu_a(|| peinte() && battue());
    let reveille = crate::glisser::reveils() > reveils;
    GLISSES.with(|g| {
        g.borrow_mut().push(Glisse {
            fenetre: hwnd,
            depart: depart.clone(),
            modale,
            peinte: peinte(),
            reveille,
            battue: battue(),
        });
    });
    Ok(Some(EffetsDepot::DEPLACEMENT))
}

/// Une horloge d'essai : chaque avancée compte un battement, et elle a toujours à faire tout de
/// suite (le battement revient au plus vite).
fn horloge_d_essai() -> crate::glisser::Horloge {
    crate::glisser::Horloge {
        avancer: Box::new(|| BATTEMENTS.set(BATTEMENTS.get() + 1)),
        prochaine: Box::new(|| Some(std::time::Duration::ZERO)),
    }
}

/// Une horloge qui n'a jamais rien à faire.
fn horloge_immobile() -> crate::glisser::Horloge {
    crate::glisser::Horloge {
        avancer: Box::new(|| {}),
        prochaine: Box::new(|| None),
    }
}

#[test]
fn chrome_le_glisser_part_hors_des_rappels_et_la_fenetre_y_dessine() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    // Montrée sans activation et masquée par DWM tout l'essai (une fenêtre cachée n'a rien à
    // repeindre) : rien ne paraît à l'écran.
    masquer_par_dwm(hwnd);
    // SAFETY: fenêtre du fil courant, montrée sans activation.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    envoyer(hwnd, WM_PAINT, 0);
    barre.chronometrer_les_peintures(Box::new(|_, _| {
        PEINTURES_VUES.set(PEINTURES_VUES.get() + 1);
    }));
    let issue = Rc::new(RefCell::new(None));
    crate::glisser::partir(
        &barre,
        depart(true),
        faux_glisseur,
        horloge_d_essai(),
        Box::new({
            let issue = issue.clone();
            move |rendue| *issue.borrow_mut() = Some(rendue)
        }),
    );
    assert!(
        GLISSES.with(|g| g.borrow().is_empty()),
        "rien avant le message"
    );
    assert!(pomper_jusqu_a(|| issue.borrow().is_some()));
    // Le glisseur a eu la fenêtre, les chemins, le bouton et les effets, hors de toute boucle modale du
    // shell : la peinture est passée à winit pendant sa boucle et a réveillé le battement, qui a
    // battu (les minuteries de Slint avancent).
    assert_eq!(
        GLISSES.with(|g| g.borrow().clone()),
        [Glisse {
            fenetre: hwnd.0 as isize,
            depart: depart(true),
            modale: false,
            peinte: true,
            reveille: true,
            battue: true,
        }]
    );
    let rendue = issue.borrow_mut().take().unwrap();
    assert_eq!(rendue.unwrap(), Some(EffetsDepot::DEPLACEMENT));
    // Le battement s'arrête avec le glisser : plus inscrit, et sa minuterie arrêtée.
    assert_eq!(crate::glisser::etat_du_battement(), None);
    let minuterie = MINUTERIE_DU_BATTEMENT.get();
    assert_ne!(minuterie, 0, "le battement battait pendant le glisser");
    // SAFETY: simple appel ; la minuterie est déjà arrêtée.
    assert!(
        unsafe { KillTimer(None, minuterie) }.is_err(),
        "la minuterie du battement est arrêtée"
    );
    barre.ne_plus_chronometrer();
    detruire(hwnd);
    drop(barre);
    jamais_au_premier_plan("le glisser");
}

thread_local! {
    /// La barre de l'essai de la fenêtre fermée pendant le glisser, tenue sans la retenir, et
    /// ce que le faux glisseur en a vu au retour de la destruction : vivante ou non.
    static BARRE_FAIBLE: RefCell<std::rc::Weak<BarreDeTitre>> =
        const { RefCell::new(std::rc::Weak::new()) };
    static VIVANTE_AU_RETOUR: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Le faux glisseur d'une fenêtre fermée pendant le glisser : la boucle d'OLE distribue sa
/// destruction (winit la poste quand l'appli lâche sa fenêtre, `WM_CLOSE` reçu pendant le
/// glisser), puis le glisser rend la main à la procédure de la fenêtre détruite.
fn glisseur_qui_ferme(hwnd: isize, _: &Depart) -> IssueDuGlisser {
    detruire(HWND(hwnd as *mut c_void));
    VIVANTE_AU_RETOUR.set(Some(
        BARRE_FAIBLE.with(|barre| barre.borrow().upgrade().is_some()),
    ));
    Ok(Some(EffetsDepot::AUCUN))
}

#[test]
fn chrome_la_barre_d_une_fenetre_fermee_pendant_le_glisser_vit_jusqu_a_son_retour() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    // Détruite par le faux glisseur.
    creer(CLASSE_FENETRE);
    BARRE_FAIBLE.with(|faible| *faible.borrow_mut() = Rc::downgrade(&barre));
    let issue = Rc::new(RefCell::new(None));
    crate::glisser::partir(
        &barre,
        depart(false),
        glisseur_qui_ferme,
        horloge_immobile(),
        Box::new({
            let issue = issue.clone();
            move |rendue| *issue.borrow_mut() = Some(rendue)
        }),
    );
    // L'appli a lâché sa fenêtre : la sous-classe tient la dernière référence de la barre, et
    // la destruction pendant le glisser la libère. La procédure, qui relit la barre au retour
    // du glisser, la tient jusque-là.
    drop(barre);
    assert!(pomper_jusqu_a(|| issue.borrow().is_some()));
    assert_eq!(
        VIVANTE_AU_RETOUR.get(),
        Some(true),
        "la barre est libérée pendant que sa procédure la tient encore"
    );
    assert_eq!(
        issue.borrow_mut().take().unwrap().unwrap(),
        Some(EffetsDepot::AUCUN)
    );
    assert!(
        BARRE_FAIBLE.with(|faible| faible.borrow().upgrade().is_none()),
        "la barre est libérée au retour de sa procédure"
    );
    jamais_au_premier_plan("la fenêtre fermée pendant le glisser");
}

#[test]
fn chrome_le_glisser_d_une_fenetre_partie_n_a_pas_lieu() {
    let barre = BarreDeTitre::preparer(ZonesTitre::default(), Box::new(|_, _| {}));
    let hwnd = creer(CLASSE_FENETRE);
    let issue = Rc::new(RefCell::new(None));
    crate::glisser::partir(
        &barre,
        depart(false),
        |_, _| panic!("le glisser n'a pas lieu"),
        horloge_immobile(),
        Box::new({
            let issue = issue.clone();
            move |rendue| *issue.borrow_mut() = Some(rendue)
        }),
    );
    detruire(hwnd);
    let rendue = issue.borrow_mut().take().expect("l'issue est rendue");
    assert!(rendue.is_err(), "{rendue:?}");
    drop(barre);
}
