use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    GetPixel, HGDIOBJ, ScreenToClient, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CWP_ALL, CWP_SKIPDISABLED, ChildWindowFromPointEx, GA_PARENT, GWL_STYLE, GetAncestor,
    GetWindowRect, IsWindow, IsWindowVisible, SendMessageW, WS_VISIBLE,
};

use super::*;
use crate::essais::{ParentCache, jamais_au_premier_plan};

fn enfant(parent: &ParentCache) -> FenetreEnfant {
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).expect("fenêtre enfant");
    jamais_au_premier_plan("création");
    enfant
}

/// Le style « visible » de la fenêtre elle-même : sous un parent caché, `IsWindowVisible` dit
/// toujours faux.
fn style_visible(e: &FenetreEnfant) -> bool {
    // SAFETY: simple lecture.
    let style = unsafe { GetWindowLongPtrW(e.hwnd, GWL_STYLE) } as u32;
    style & WS_VISIBLE.0 != 0
}

/// La couleur dont `enfant` peint son fond.
fn couleur_peinte(enfant: &FenetreEnfant) -> u32 {
    // SAFETY: un contexte et une image en mémoire, faits et défaits ici.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let entete = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 4,
                biHeight: 4,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let image =
            CreateDIBSection(Some(dc), &entete, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let avant = SelectObject(dc, HGDIOBJ(image.0));
        SendMessageW(
            enfant.hwnd,
            WM_ERASEBKGND,
            Some(WPARAM(dc.0 as usize)),
            None,
        );
        let couleur = GetPixel(dc, 3, 3).0;
        SelectObject(dc, avant);
        let _ = DeleteObject(image.into());
        let _ = DeleteDC(dc);
        couleur
    }
}

#[test]
fn enfant_place_et_cache() {
    let parent = ParentCache::nouveau();
    let enfant = enfant(&parent);
    // SAFETY: simples lectures de fenêtres du test.
    unsafe {
        assert_eq!(
            GetAncestor(enfant.hwnd, GA_PARENT).0 as isize,
            parent.hwnd()
        );
    }
    assert!(!style_visible(&enfant), "cachée au départ");
    enfant.placer(10, 20, 300, 200);
    jamais_au_premier_plan("placement");
    assert!(!style_visible(&enfant), "placer ne montre pas");
    let mut r = RECT::default();
    // SAFETY: structures locales ; fenêtres vivantes.
    let coin = unsafe {
        GetWindowRect(enfant.hwnd, &mut r).unwrap();
        let mut coin = POINT {
            x: r.left,
            y: r.top,
        };
        assert!(ScreenToClient(HWND(parent.hwnd() as *mut c_void), &mut coin).as_bool());
        coin
    };
    assert_eq!(
        (coin.x, coin.y, r.right - r.left, r.bottom - r.top),
        (10, 20, 300, 200)
    );
    enfant.montrer(true);
    jamais_au_premier_plan("affichage");
    assert!(style_visible(&enfant));
    enfant.montrer(false);
    assert!(!style_visible(&enfant));
    // SAFETY: simple lecture.
    assert!(!unsafe { IsWindowVisible(enfant.hwnd) }.as_bool());
}

#[test]
fn son_fond_a_la_couleur_donnee() {
    let parent = ParentCache::nouveau();
    // Trois composantes différentes : un rouge et un bleu échangés se verraient.
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0012_3456).unwrap();
    enfant.placer(0, 0, 4, 4);
    assert_eq!(couleur_peinte(&enfant), 0x0056_3412, "COLORREF : 0xBBVVRR");
    enfant.poser_le_fond(0x00AB_CDEF);
    assert_eq!(couleur_peinte(&enfant), 0x00EF_CDAB, "un autre thème");
}

#[test]
fn detruite_au_lacher_ou_avec_son_parent() {
    let parent = ParentCache::nouveau();
    let seule = enfant(&parent);
    let hwnd = seule.hwnd;
    drop(seule);
    // SAFETY: simple lecture.
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());

    let orpheline = enfant(&parent);
    drop(parent);
    // SAFETY: simple lecture.
    assert!(!unsafe { IsWindow(Some(orpheline.hwnd)) }.as_bool());
    assert!(
        !orpheline.etat.vivante.get(),
        "elle sait qu'elle n'est plus"
    );
    // Sans effet, ni ici ni à son lâcher : son numéro n'est plus à elle.
    orpheline.placer(1, 1, 1, 1);
    orpheline.montrer(true);
}

#[test]
fn un_parent_qui_n_existe_pas_est_une_erreur() {
    assert!(FenetreEnfant::creer(0x7FFF_FFF0, 0).is_err());
}

#[test]
fn la_souris_passe_a_travers() {
    // Un point de l'enfant est au parent, même là où elle porte la fenêtre d'un autre.
    let parent = ParentCache::nouveau();
    let enfant = enfant(&parent);
    enfant.placer(10, 20, 300, 200);
    enfant.montrer(true);
    let hwnd = HWND(parent.hwnd() as *mut c_void);
    // SAFETY: simple lecture de fenêtres du test.
    let dessous =
        |drapeaux| unsafe { ChildWindowFromPointEx(hwnd, POINT { x: 100, y: 100 }, drapeaux) };
    assert_eq!(dessous(CWP_ALL), enfant.hwnd, "elle est bien là");
    assert_eq!(dessous(CWP_SKIPDISABLED), hwnd, "la souris va au parent");
}

#[test]
fn le_clavier_ne_se_reprend_que_devant() {
    let (recif, word, enfant) = (1, 2, 3);
    assert!(est_a_reprendre(recif, recif, enfant), "Excel l'a pris");
    assert!(est_a_reprendre(recif, recif, 0));
    assert!(!est_a_reprendre(recif, recif, recif), "elle l'a déjà");
    assert!(!est_a_reprendre(recif, word, word), "un document s'ouvre");
    assert!(!est_a_reprendre(recif, word, enfant));
    assert!(!est_a_reprendre(recif, 0, 0), "aucune devant");

    // La fenêtre de l'essai n'est jamais devant : rien ne bouge.
    let parent = ParentCache::nouveau();
    reprendre_le_clavier(parent.hwnd());
    assert!(!a_le_clavier(parent.hwnd()));
    jamais_au_premier_plan("reprise du clavier");
}
