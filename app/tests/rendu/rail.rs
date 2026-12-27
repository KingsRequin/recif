//! La barre latérale en rail (R804 à R806) : Ctrl+B et son bouton, ce qui reçoit un dépôt, et
//! l'infobulle à sa droite.
//!
//! À 1280 × 800, repliée, elle a 56 px : ses six favoris vont de 46 à 262 px, un par 36 px, ses deux pages de
//! 275 à 347 px, « Nouvelle page » jusqu'à 383 px, les Récents puis la corbeille de 396 à 468 px,
//! ses trois disques de 481 à 589 px. La carte commence à 64 px ; à 220, la barre dépliée.

use super::apercu::rendre_les_medias;
use super::double::coin::blocs_du_titre;
use super::*;

const ETROITE: (u32, u32) = (1280, 800);
/// Le pointeur sur le vide de la liste.
const LOIN: &str = "{ survol = [900.0, 700.0] }";
/// Le cadre d'une carte (`Balise.trait`), et celui du panneau actif à deux panneaux.
const CADRES: [u32; 2] = [0x26292E, 0x7A828D];

fn rendre(essai: &Essai, nom: &str, taille: (u32, u32), gestes: &[&str]) -> (Image, String) {
    let contenu = format!("{PHOTOS_ET_NOTES}gestes = [{}]", gestes.join(", "));
    let scenario = essai.scenario_de(nom, taille, &contenu);
    let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
    rendu.reussi();
    // Le journal de l'essai est ouvert en ajout : la fin est à ce rendu.
    let debut = rendu.journal.rfind("Rendu de ").unwrap();
    (Image::lire(&rendu.image), rendu.journal[debut..].to_owned())
}

/// Vrai si la barre est repliée, faux si elle est dépliée : le bord gauche de la carte le dit.
#[track_caller]
fn repliee(image: &Image) -> bool {
    let carte_a = |x| CADRES.contains(&image.pixel(x, 300));
    assert!(carte_a(64) != carte_a(220), "ni rail ni barre");
    carte_a(64)
}

#[test]
fn le_rail_suit_la_largeur_de_la_fenetre() {
    let essai = Essai::nouveau();
    let a = |taille, gestes: &[&str]| rendre(&essai, "largeur", taille, gestes).0;
    let (etroite, large) = (a((1399, 800), &[LOIN]), a((1400, 800), &[LOIN]));
    assert!(repliee(&etroite) && !repliee(&large));
    // La fenêtre passe de l'une à l'autre : rien ne reste de la première.
    for (depart, taille, attendue) in [
        ((1399, 800), "{ taille = [1400.0, 800.0] }", &large),
        ((1400, 800), "{ taille = [1399.0, 800.0] }", &etroite),
    ] {
        let vue = a(depart, &[LOIN, taille]);
        assert!(vue.pixels == attendue.pixels, "de {depart:?} : {taille}");
    }
    // À deux panneaux, elle se replie plus tôt.
    let f10 = r#"{ touche = "F10" }"#;
    assert!(repliee(&a((1799, 800), &[f10])));
    assert!(!repliee(&a((1799, 800), &[f10, f10])));
}

#[test]
fn ctrl_b_replie_la_barre_de_cette_fenetre_seule() {
    let essai = Essai::nouveau();
    let a = |gestes: &[&str]| rendre(&essai, "ctrl-b", ETROITE, gestes).0;
    let rail = a(&[LOIN]);
    let depliee = a(&[LOIN, DEPLIER]);
    assert!(repliee(&rail) && !repliee(&depliee));
    let deux_fois = a(&[LOIN, DEPLIER, DEPLIER]);
    assert!(deux_fois.pixels == rail.pixels, "Ctrl+B deux fois");
    // Tenue, la touche n'agit qu'une fois.
    let tenue = r#"{ touche = "b", ctrl = true, repetitions = 3 }"#;
    assert!(!repliee(&a(&[tenue])), "Ctrl+B tenu");
    // Depuis un champ aussi.
    let recherche = r#"{ touche = "f", ctrl = true }"#;
    assert!(!repliee(&a(&[recherche, DEPLIER])), "depuis la recherche");
    // Une autre fenêtre garde sa barre, et celle-ci la sienne.
    let autre = r#"{ fenetre = "autre" }"#;
    assert!(repliee(&a(&[DEPLIER, autre])), "l'autre fenêtre");
    let retour = a(&[DEPLIER, autre, r#"{ fenetre = "premiere" }"#]);
    assert!(!repliee(&retour), "la première");
    // Fermée puis rouverte, une fenêtre recommence.
    let rouverte = a(&[DEPLIER, r#"{ fenetre = "rouverte" }"#]);
    assert!(repliee(&rouverte), "rouverte");
}

#[test]
fn ctrl_b_ferme_le_menu_et_garde_le_nom_en_cours() {
    let essai = Essai::nouveau();
    let a = |nom, gestes: &[&str]| rendre(&essai, nom, ETROITE, gestes).0;
    let menu = r#"{ clic = [600.0, 600.0], bouton = "droit" }"#;
    let ferme = a("replier-menu", &[menu, DEPLIER, LOIN]);
    assert!(
        ferme.pixels == a("replier-menu", &[DEPLIER, LOIN]).pixels,
        "le menu est resté"
    );
    let nommer = r#"{ choisir = "notes.txt" }, { touche = "F2" }, { saisie = "autre" }"#;
    let suite = r#"{ saisie = "2" }"#;
    let avant = a("replier-nom", &[DEPLIER, nommer, suite]);
    let pendant = a("replier-nom", &[nommer, DEPLIER, suite]);
    assert!(pendant.pixels == avant.pixels, "le champ n'a pas suivi");
}

#[test]
fn la_bande_annonce_le_bouton_de_la_barre() {
    let essai = Essai::nouveau();
    let a = |gestes: &[&str]| rendre(&essai, "bouton", ETROITE, gestes);
    let (rail, journal) = a(&[LOIN]);
    assert_eq!(blocs_du_titre(&journal)[0], (12.0, 44.0), "centré");
    let (depliee, journal) = a(&[DEPLIER, LOIN]);
    assert_eq!(blocs_du_titre(&journal)[0], (10.0, 42.0), "à 10 px");
    // Le bouton fait comme Ctrl+B, dans les deux sens.
    let clic = "{ clic = [28.0, 20.0] }";
    assert!(a(&[clic, LOIN]).0.pixels == depliee.pixels, "un clic");
    assert!(a(&[clic, clic, LOIN]).0.pixels == rail.pixels, "deux clics");
}

#[test]
fn replier_ne_relit_pas_l_apercu() {
    let essai = Essai::avec_apercu();
    // De 1399 à 1400 px, la barre se déplie et l'aperçu garde sa largeur.
    for (nom, geste) in [
        ("relire-ctrl-b", DEPLIER),
        ("relire-taille", "{ taille = [1400.0, 800.0] }"),
    ] {
        let rendu = rendre_les_medias(
            &essai,
            nom,
            (1399, 800),
            &[("photo.jpg", "photo.jpg")],
            &format!(r#"{{ choisir = "photo.jpg" }}, {geste}"#),
        );
        assert!(!repliee(&Image::lire(&rendu.image)), "{nom}");
        let debut = rendu.journal.rfind("Rendu de ").unwrap();
        let lectures = rendu.journal[debut..].matches("aperçu : image « photo.jpg » lue en ");
        assert_eq!(lectures.count(), 1, "{nom} :\n{}", rendu.journal);
    }
}

#[test]
fn un_depot_va_au_disque_du_rail() {
    let essai = Essai::nouveau();
    // Ce point est au disque E: du rail (553 à 589 px), au disque D: de la barre dépliée.
    let depot = "{ depot = [28.0, 578.0] }";
    for (gestes, disque) in [
        (vec![depot], 'E'),
        (vec![DEPLIER, depot], 'D'),
        (vec![DEPLIER, DEPLIER, depot], 'E'),
    ] {
        let (_, journal) = rendre(&essai, "depot-rail", ETROITE, &gestes);
        let vues = operations(&journal);
        let vers = format!(r#"dossier: "{disque}:\\""#);
        assert!(
            vues.len() == 1 && vues[0].contains(&vers),
            "{vers} : {vues:?}"
        );
    }
}

#[test]
fn un_clic_sur_une_page_du_rail_l_ouvre() {
    let essai = Essai::nouveau();
    // Projets de 275 à 311 px, Jeux de 311 à 347 px.
    let onglets = |gestes: &[&str]| {
        let (_, journal) = rendre(&essai, "page-rail", ETROITE, gestes);
        let onglets = journal.lines().filter_map(|l| l.split_once("Onglet "));
        onglets.map(|(_, o)| o.to_owned()).collect::<Vec<_>>()
    };
    let vus = onglets(&["{ clic = [28.0, 329.0] }"]);
    assert_eq!(vus, ["1 (montré) : page Jeux"]);
    let milieu = r#"{ clic = [28.0, 293.0], bouton = "milieu" }"#;
    let vus = onglets(&["{ clic = [28.0, 329.0] }", milieu]);
    assert_eq!(vus, ["1 : page Jeux", "2 (montré) : page Projets"]);
}

#[test]
fn l_infobulle_du_rail_parait_a_sa_droite() {
    let essai = Essai::nouveau();
    let survol = |y: u32| format!("{{ survol = [28.0, {y}.0] }}");
    let attendre = |ms: u32| format!("{{ attendre = {ms} }}");
    let a = |gestes: &[&str]| rendre(&essai, "bulle", ETROITE, gestes).0;
    // À droite du rail, à hauteur du disque D:, puis du disque E:.
    let bulle = |image: &Image, y: u32| image.zone(y - 10, y + 10, 57, 130);
    let sans = a(&[LOIN]);
    let vue = a(&[&survol(535), &attendre(600)]);
    assert!(bulle(&vue, 535) != bulle(&sans, 535), "aucune bulle");
    assert!(
        vue.zone(590, 800, 0, 1280) == sans.zone(590, 800, 0, 1280),
        "la bulle est sous le rail"
    );
    // « Nouvelle page » a la sienne, à sa hauteur.
    let nouvelle = a(&[&survol(365), &attendre(600)]);
    assert!(bulle(&nouvelle, 365) != bulle(&sans, 365), "Nouvelle page");
    // Sur le disque voisin, elle attend de nouveau, puis se met à sa hauteur.
    let voisin = [&survol(535), &attendre(600), &survol(571)].map(|g| g.to_owned());
    let voisin: Vec<&str> = voisin.iter().map(String::as_str).collect();
    let court = [&voisin[..], &["{ attendre = 300 }"]].concat();
    let long = [&voisin[..], &["{ attendre = 600 }"]].concat();
    let muet = "animations = false\n";
    let sans_horloge = |gestes: &[&str]| {
        let contenu = format!("{muet}{PHOTOS_ET_NOTES}gestes = [{}]", gestes.join(", "));
        essai.image(&essai.scenario_de("bulle", ETROITE, &contenu), "bulle.png")
    };
    assert!(
        bulle(&sans_horloge(&court), 571) == bulle(&sans, 571),
        "trop tôt"
    );
    let long = sans_horloge(&long);
    assert!(
        bulle(&long, 571) != bulle(&sans, 571),
        "pas de seconde bulle"
    );
    assert!(
        bulle(&long, 535) == bulle(&sans, 535),
        "la première est restée"
    );
}

#[test]
fn aucun_minuteur_ne_reste_arme_apres_une_infobulle() {
    let essai = Essai::nouveau();
    let (vite, lent) = ("{ attendre = 100 }", "{ attendre = 600 }");
    let (d, e) = ("{ survol = [28.0, 535.0] }", "{ survol = [28.0, 571.0] }");
    let au_repos = |gestes: &[&str]| {
        let (_, journal) = rendre(&essai, "repos", ETROITE, gestes);
        assert!(
            !journal.contains("un minuteur reste armé"),
            "{gestes:?} :\n{journal}"
        );
    };
    // Dans le rail : la bulle montrée puis quittée, quittée trop tôt, passée d'un disque à l'autre.
    au_repos(&[d, lent, LOIN]);
    au_repos(&[d, vite, LOIN]);
    au_repos(&[d, lent, e, vite, LOIN]);
    au_repos(&[d, lent]);
    au_repos(&[d, lent, DEPLIER, LOIN]);
    // Les autres infobulles : celle de Slint (le bouton du haut, un disque de la barre dépliée) et
    // celle de la barre du bas.
    au_repos(&["{ survol = [28.0, 20.0] }", lent, LOIN]);
    au_repos(&[DEPLIER, "{ survol = [28.0, 568.0] }", lent, LOIN]);
    au_repos(&["{ survol = [246.0, 771.0] }", lent, LOIN]);
}

#[test]
fn l_infobulle_du_rail_cache_la_video_qu_elle_croise() {
    // 650 × 820 : l'aperçu est en bas, à partir de 500 px. Douze disques, à partir de 481 px :
    // la corbeille, de 432 à 468 px, est au-dessus de lui, le neuvième disque, de 769 à 805 px, à sa hauteur.
    let essai = Essai::avec_apercu().detaille();
    let recouvert = |nom: &str, gestes: &str| {
        let contenu = format!("disques = 12\n{PHOTOS_ET_NOTES}gestes = [{gestes}]");
        let rendu = essai.rendre(
            &essai.scenario_de(nom, (650, 820), &contenu),
            &format!("{nom}.png"),
            &[],
        );
        rendu.reussi();
        let debut = rendu.journal.rfind("Rendu de ").unwrap();
        let lignes = rendu.journal[debut..].lines();
        lignes
            .filter(|l| l.contains("aperçu recouvert : "))
            .map(|l| l.ends_with("oui"))
            .collect::<Vec<_>>()
    };
    let bulle = |y: u32| format!("{{ survol = [28.0, {y}.0] }}, {{ attendre = 600 }}");
    let bas = bulle(787);
    assert_eq!(recouvert("bulle-haute", &bulle(450)), [false; 0]);
    assert_eq!(recouvert("bulle-basse", &bas), [true]);
    let partie = format!("{bas}, {{ survol = [400.0, 200.0] }}");
    assert_eq!(recouvert("bulle-partie", &partie), [true, false]);
}
