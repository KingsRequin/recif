//! Des mesures, avec `du_theme::combien_coute_un_changement_de_theme` : à lancer
//! seules et à la main, en `--release`. L'image se dessine en mémoire ; son envoi à l'écran n'est pas compté.

use std::hint::black_box;

use recif_core::raccourcis::{Commande, Portee};
use recif_sys::clavier::touche_du_signe;
use recif_ui::{Boites, FenetrePrincipale, GenreBoite, LicencesUi, ReglagesUi};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model, SharedString};

use super::du_theme::Toile;
use super::session::Banc;
use super::*;
use crate::exterieur::{self, Exterieur};
use crate::incidents::boucle_d_essai;
use crate::raccourcis::{self, Frappe};

const PLEIN_ECRAN: (u32, u32) = (1920, 1030);

/// Ctrl+virgule, par la vraie voie des touches : ouvre la page de réglages, ou la ferme.
fn ctrl_virgule(ui: &FenetrePrincipale) {
    let ctrl = SharedString::from(Key::Control);
    let virgule = SharedString::from(",");
    for evenement in [
        WindowEvent::KeyPressed { text: ctrl.clone() },
        WindowEvent::KeyPressed {
            text: virgule.clone(),
        },
        WindowEvent::KeyReleased { text: virgule },
        WindowEvent::KeyReleased { text: ctrl },
    ] {
        ui.window().dispatch_event(evenement);
    }
}

fn ouverte(ui: &FenetrePrincipale) -> bool {
    ui.global::<Boites>().get_ouverte()
}

/// Le temps passe jusqu'à ce que plus rien ne se redessine.
fn calmer(b: &Banc, toile: &mut Toile) {
    for _ in 0..100 {
        b.vivre(Duration::from_secs(1));
        if toile.dessiner().is_none() {
            return;
        }
    }
    panic!("la fenêtre se redessine sans fin");
}

/// Une fenêtre au repos.
fn au_repos() -> (Banc, FenetrePrincipale, Toile) {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    let mut toile = Toile::derniere(PLEIN_ECRAN);
    calmer(&b, &mut toile);
    let ui = b.fenetre();
    (b, ui, toile)
}

/// Le repos se mesure pour de bon sur une vraie fenêtre (`outils/mesurer-repos.ps1 -Reglages`) ; ici, rien ne le trouble.
#[test]
fn la_page_de_reglages_ouverte_ne_redessine_rien() {
    let _boucle = boucle_d_essai::tenir();
    let (b, ui, mut toile) = au_repos();
    ctrl_virgule(&ui);
    calmer(&b, &mut toile);
    assert!(ouverte(&ui));
    for seconde in 0..60 {
        b.passer(Duration::from_secs(1));
        assert_eq!(toile.dessiner(), None, "à {seconde} s");
    }
}

/// De la touche à la première image de la page, sur chaque rubrique : elle rouvre sur la dernière montrée.
#[test]
#[ignore = "une mesure"]
fn combien_coute_l_ouverture_des_reglages() {
    let _boucle = boucle_d_essai::tenir();
    let (b, ui, mut toile) = au_repos();
    ctrl_virgule(&ui);
    let page = ui.global::<ReglagesUi>();
    let rubriques: Vec<_> = page.get_rubriques().iter().map(|r| r.libelle).collect();
    for (rang, rubrique) in rubriques.iter().enumerate() {
        page.invoke_aller(rang as i32);
        for _ in 0..5 {
            ctrl_virgule(&ui);
            calmer(&b, &mut toile);
            assert!(!ouverte(&ui));
            let debut = Instant::now();
            ctrl_virgule(&ui);
            b.passer(Duration::from_millis(1));
            let posee = debut.elapsed();
            let refait = toile.dessiner().unwrap();
            let montree = debut.elapsed();
            assert!(ouverte(&ui) && page.get_rubrique() == rang as i32);
            eprintln!(
                "{rubrique} : posée en {posee:.1?}, dessinée en {montree:.1?} ({:.0} % de la fenêtre)",
                refait * 100.0
            );
            calmer(&b, &mut toile);
        }
    }
}

/// Du clic sur « Lire » à la première image des licences, puis au bout du texte. RECIF_LICENCES : le chemin de
/// LICENCES-TIERCES.md.
#[test]
#[ignore = "une mesure"]
fn combien_coute_la_lecture_des_licences() {
    let _boucle = boucle_d_essai::tenir();
    let (b, ui, mut toile) = au_repos();
    let chemin = std::env::var_os("RECIF_LICENCES").expect("RECIF_LICENCES");
    let texte = std::fs::read_to_string(chemin).unwrap().leak();
    exterieur::avec(Exterieur::fictif)
        .unwrap()
        .licences
        .set(Some(texte));
    ctrl_virgule(&ui);
    let page = ui.global::<ReglagesUi>();
    page.invoke_aller(page.get_rubriques().row_count() as i32 - 1);
    calmer(&b, &mut toile);
    let lire = page.get_lignes().row_count() as i32 - 1;
    for _ in 0..5 {
        let debut = Instant::now();
        page.invoke_faire(lire, 0);
        b.passer(Duration::from_millis(1));
        toile.dessiner().unwrap();
        let montree = debut.elapsed();
        assert_eq!(ui.global::<Boites>().get_genre(), GenreBoite::Licences);
        calmer(&b, &mut toile);
        let nombre = ui.global::<LicencesUi>().get_lignes().row_count();
        let debut = Instant::now();
        let text = SharedString::from(Key::End);
        ui.window().dispatch_event(WindowEvent::KeyPressed { text });
        toile.dessiner().unwrap();
        eprintln!(
            "{nombre} lignes : montrées en {montree:.1?}, la fin en {:.1?}",
            debut.elapsed()
        );
        let text = SharedString::from(Key::Escape);
        ui.window().dispatch_event(WindowEvent::KeyPressed { text });
        calmer(&b, &mut toile);
    }
}

/// De la frappe à sa commande, la disposition du clavier demandée à Windows comprise.
#[test]
#[ignore = "une mesure"]
fn combien_coute_une_touche_reconnue() {
    const FOIS: u32 = 100_000;
    let f7 = SharedString::from(Key::F7);
    let frappe = |texte, ctrl| Frappe {
        texte,
        ctrl,
        maj: false,
        alt: false,
    };
    for (nom, frappe, attendue) in [
        ("une lettre", frappe("e", false), None),
        ("Ctrl+T", frappe("t", true), Some(Commande::NouvelOnglet)),
        ("F7", frappe(&f7, false), Some(Commande::CopierEnFace)),
        ("Ctrl+J, à personne", frappe("j", true), None),
    ] {
        let reconnue =
            || black_box(frappe).commande(&raccourcis::en_cours(), Portee::Liste, touche_du_signe);
        // La table se fait à la première.
        assert_eq!(reconnue(), attendue, "{nom}");
        let debut = Instant::now();
        for _ in 0..FOIS {
            black_box(reconnue());
        }
        eprintln!("{nom} : {:.2?}", debut.elapsed() / FOIS);
    }
}
