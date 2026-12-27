//! Le panneau actif se voit, l'inactif s'éteint, et l'aperçu dit duquel il parle.

use super::*;
use crate::apercu::ECRAN_SOMBRE;

const TAB: &str = r#"{ touche = "Tab" }"#;
const LIGNE_4: u32 = 227;
/// Le pointeur hors des panneaux : aucune ligne survolée.
const LOIN: &str = "{ survol = [1066.0, 300.0] }";
const CADRE_ACTIF: u32 = 0x7A828D;
const TRAIT: u32 = 0x26292E;
const VOYANT: u32 = 0xE8ECF2;
const VOYANT_ETEINT: u32 = 0x454A52;
const SELECTION: u32 = 0x282B31;
const SELECTION_REPOS: u32 = 0x22252A;
/// Le bord gauche de chaque carte.
const BORDS: [u32; 2] = [220, 1098];

/// Vrai si des pixels du rectangle ont une couleur, pas un gris.
fn colore(image: &Image, (haut, bas): (u32, u32), (gauche, droite): (u32, u32)) -> bool {
    image
        .zone(haut, bas, gauche, droite)
        .chunks(3)
        .any(|p| p.iter().max().unwrap() - p.iter().min().unwrap() > 40)
}

/// [`FICHIERS`], puis ce média à la quatrième ligne.
fn avec_le_media(nom: &str) -> String {
    let medias = concat!(env!("CARGO_MANIFEST_DIR"), "/../outils/rendus/medias");
    let medias = medias.replace('\\', "/");
    format!("{FICHIERS}medias = [{{ nom = \"{nom}\", source = \"{medias}/{nom}\" }}]\n")
}

/// Le nombre de pixels de cette couleur sur une ligne de pixels.
fn compte(image: &Image, y: u32, (gauche, droite): (u32, u32), couleur: u32) -> usize {
    (gauche..droite)
        .filter(|&x| image.pixel(x, y) == couleur)
        .count()
}

#[test]
fn le_panneau_inactif_perd_ses_couleurs() {
    let essai = Essai::nouveau();
    // `notes.txt` choisi de chaque côté.
    let choix = [F10, &clic(DROITE, LIGNE_3), &clic(GAUCHE, LIGNE_3), LOIN].join(", ");
    for (actif, gestes) in [(0, vec![&choix[..]]), (1, vec![&choix[..], TAB])] {
        let (image, journal) = rendu(&essai, "couleurs", &gestes);
        assert_eq!(
            onglets(&journal)[actif].0,
            [PREMIER_ACTIF, SECOND_ACTIF][actif]
        );
        for (rang, bord) in BORDS.into_iter().enumerate() {
            let ici = rang == actif;
            let ou = format!("panneau {rang}, actif {actif}");
            let cadre = if ici { CADRE_ACTIF } else { TRAIT };
            assert_eq!(image.pixel(bord, 500), cadre, "le cadre, {ou}");
            // Le picto du document, le disque du chemin, puis les assistants au bout de l'adresse.
            let picto = colore(&image, (LIGNE_3 - 10, LIGNE_3 + 10), (bord + 10, bord + 40));
            assert_eq!(picto, ici, "le picto de famille, {ou}");
            for (nom, gauche) in [("Claude Code", 597), ("Codex", 723)] {
                let bouton = colore(&image, (50, 80), (bord + gauche, bord + gauche + 80));
                assert_eq!(bouton, ici, "{nom}, {ou}");
            }
            let fond = if ici { SELECTION } else { SELECTION_REPOS };
            assert_eq!(image.pixel(bord + 350, LIGNE_3), fond, "la ligne, {ou}");
            let voyant = |couleur| compte(&image, 10, (bord + 9, bord + 220), couleur);
            assert_eq!(voyant(VOYANT) > 10, ici, "le voyant, {ou}");
            assert_eq!(voyant(VOYANT_ETEINT) > 10, !ici, "le voyant éteint, {ou}");
        }
    }
    // En simple, rien ne s'éteint, et le cadre reste le trait fin.
    let (image, _) = rendu(&essai, "couleurs", &[&clic(GAUCHE, LIGNE_3), LOIN]);
    assert_eq!(image.pixel(220, 500), TRAIT);
    assert!(colore(&image, (LIGNE_3 - 10, LIGNE_3 + 10), (230, 260)));
    assert!(compte(&image, 10, (229, 440), VOYANT) > 10);
}

#[test]
fn une_vignette_garde_ses_couleurs_dans_l_inactif() {
    let essai = Essai::nouveau();
    let contenu = avec_le_media("photo.jpg");
    let rendre = |gestes: &[&str]| rendu_de(&essai, "vignette", LARGE, &contenu, gestes).0;
    let (allume, eteint) = (rendre(&[F10, LOIN]), rendre(&[F10, TAB, LOIN]));
    // Quatrième ligne : sa vignette, dans son liseré.
    let vignette = |i: &Image| i.zone(217, 237, 236, 256);
    assert!(colore(&eteint, (217, 237), (236, 256)), "pas de vignette");
    assert!(vignette(&allume) == vignette(&eteint), "elle s'est éteinte");
}

#[test]
fn les_actions_du_bas_ne_sont_que_dans_l_actif() {
    let essai = Essai::nouveau();
    let vide = |image: &Image, bord: u32| {
        let zone = image.zone(986, 1018, bord + 6, bord + 356);
        let [r, v, b] = [0x16, 0x17, 0x1A];
        zone.chunks(3).all(|p| p == [r, v, b])
    };
    for (actif, gestes) in [(0, vec![F10, LOIN]), (1, vec![F10, TAB, LOIN])] {
        let (image, _) = rendu(&essai, "barres", &gestes);
        assert!(!vide(&image, BORDS[actif]), "rien dans l'actif {actif}");
        assert!(
            vide(&image, BORDS[1 - actif]),
            "des actions en face de {actif}"
        );
        // L'état et le choix de la vue sont les mêmes de part et d'autre.
        let droite = |bord: u32| image.zone(986, 1018, bord + 560, bord + 812);
        assert!(
            droite(BORDS[0]) == droite(BORDS[1]),
            "l'état, actif {actif}"
        );
    }
    // Là où étaient les actions, un clic ne fait que prendre le panneau.
    let (image, journal) = rendu(&essai, "barres", &[F10, &clic(1098 + 24, 1002), LOIN]);
    assert_eq!(onglets(&journal)[1].0, SECOND_ACTIF, "{journal}");
    assert!(operations(&journal).is_empty(), "{journal}");
    let (tab, _) = rendu(&essai, "barres", &[F10, TAB, LOIN]);
    assert!(cartes(&image) == cartes(&tab), "le clic a fait autre chose");
}

/// La carte de l'aperçu sous sa tête, à droite : la hauteur de la ligne d'origine.
fn origine(image: &Image, haut: u32) -> Vec<u8> {
    image.zone(haut, haut + 31, 1456, 1910)
}

#[test]
fn la_ligne_d_origine_suit_l_actif() {
    let essai = Essai::avec_apercu();
    let choisir = r#"{ choisir = "notes.txt" }"#;
    let empiler = r#"{ touche = "F10", ctrl = true }"#;
    let rendre = |gestes: &[&str]| rendu(&essai, "origine", gestes).0;
    // Sous la tête (41 à 87), sur le boîtier ; en simple, l'écran du média y commence.
    let simple = rendre(&[choisir, LOIN]);
    assert_eq!(simple.pixel(1890, 100), ECRAN_SOMBRE);
    let face = clic(1000, LIGNE_3);
    let gauche = rendre(&[choisir, F10, LOIN]);
    let droite = rendre(&[choisir, F10, &face, LOIN]);
    let haut = rendre(&[choisir, F10, empiler, LOIN]);
    let bas = rendre(&[choisir, F10, empiler, TAB, choisir, LOIN]);
    for image in [&gauche, &droite, &haut, &bas] {
        assert_eq!(image.pixel(1890, 100), BOITIER_SOMBRE, "pas de ligne");
        assert_eq!(image.pixel(1890, 118), TRAIT, "pas de trait dessous");
        assert_eq!(image.pixel(1890, 125), ECRAN_SOMBRE, "plus de 32 px");
    }
    let lignes = [&gauche, &droite, &haut, &bas].map(|i| origine(i, 87));
    for (i, une) in lignes.iter().enumerate() {
        for autre in &lignes[..i] {
            assert!(une != autre, "deux panneaux ont la même ligne ({i})");
        }
    }
    let retour = rendre(&[choisir, F10, &face, TAB, LOIN]);
    assert!(origine(&retour, 87) == lignes[0], "elle n'est pas revenue");
}

#[test]
fn changer_de_panneau_ne_relit_rien() {
    let essai = Essai::avec_apercu().detaille();
    let contenu = avec_le_media("photo.jpg");
    let lire = |gestes: &[&str]| {
        let (_, journal) = rendu_de(&essai, "relire", LARGE, &contenu, gestes);
        assert_eq!(onglets(&journal)[0].0, PREMIER_ACTIF, "{journal}");
        let lignes = |quoi: &str| journal.lines().filter(|l| l.contains(quoi)).count();
        (lignes("« photo.jpg » lue"), lignes("Lecture de "))
    };
    // La place du média compte la ligne d'origine dès la demande : une seule lecture de l'image,
    // et une de chaque liste.
    let choisir = r#"{ choisir = "photo.jpg" }"#;
    assert_eq!(lire(&[F10, choisir]), (1, 2));
    // Choisie aussi en face (une lecture de plus : l'aperçu y a d'abord montré que rien ne l'était),
    // elle reste à l'écran d'un panneau à l'autre.
    let en_face = clic(1000, LIGNE_4);
    assert_eq!(lire(&[F10, choisir, &en_face, TAB]), (2, 2));
    assert_eq!(lire(&[F10, choisir, &en_face, TAB, TAB, TAB]), (2, 2));
}

#[test]
fn sous_la_ligne_d_origine_l_image_est_a_ses_pixels() {
    let essai = Essai::avec_apercu();
    let contenu = avec_le_media("portrait.jpg");
    // Une image plus haute que large, seule entre les marges du média (de 14 px).
    let image = |hauteur: u32, haut: u32, gestes: &[&str]| {
        let (image, _) = rendu_de(&essai, "pixels", (1920, hauteur), &contenu, gestes);
        let gauche = if gestes.contains(&F10) { 1460 } else { 1384 };
        let lignes = haut + 14..haut + 200;
        let dessinee = |&x: &u32| lignes.clone().any(|y| image.pixel(x, y) != ECRAN_SOMBRE);
        let colonnes: Vec<u32> = (gauche..1905).filter(dessinee).collect();
        let (debut, fin) = (colonnes[0], *colonnes.last().unwrap() + 1);
        assert!(fin - debut > 60, "de {debut} à {fin}");
        (
            fin - debut,
            image.zone(lignes.start, lignes.end, debut, fin),
        )
    };
    // 32 px de plus pour la ligne : le même média qu'en simple, donc les mêmes pixels.
    let choisir = r#"{ choisir = "portrait.jpg" }"#;
    let simple = image(668, 87, &[choisir, LOIN]);
    assert!(
        image(700, 119, &[F10, choisir, LOIN]) == simple,
        "l'image est retaillée"
    );
}

#[test]
fn une_operation_ne_bouge_pas_la_barre_de_l_inactif() {
    let essai = Essai::avec_apercu();
    // Aperçu ouvert, les cartes font 581 px : l'opération fait passer la barre sur deux rangées.
    let bords = [220, 865];
    let copie = r#"{ operation = "Copie de 1 240 éléments", genre = "copie", part = 0.45 }"#;
    let haut = |image: &Image, bord: u32| {
        let trait_du_haut = |&y: &u32| image.pixel(bord + 290, y) == TRAIT;
        (900..1015).rev().find(trait_du_haut).expect("une barre")
    };
    let rendre = |gestes: &[&str]| rendu(&essai, "barre-en-copie", gestes).0;
    let avant = rendre(&[F10, LOIN]);
    let pendant = rendre(&[F10, copie, LOIN]);
    let en_face = rendre(&[F10, copie, TAB, LOIN]);
    assert!(
        haut(&pendant, bords[0]) < haut(&avant, bords[0]),
        "une seule rangée : l'essai ne montre rien"
    );
    for image in [&pendant, &en_face] {
        assert_eq!(haut(image, bords[0]), haut(image, bords[1]));
    }
    // « Arrêter » n'est ni montré ni vivant dans l'inactif.
    let croix = |bord: u32| (990, 1010, bord + 154, bord + 174);
    let voit = |(haut, bas, gauche, droite)| pendant.zone(haut, bas, gauche, droite);
    let vide = voit((990, 1010, bords[1] + 400, bords[1] + 420));
    assert!(voit(croix(bords[0])) != vide, "la croix de l'actif");
    assert!(voit(croix(bords[1])) == vide, "la croix de l'inactif");
    let sur_la_croix = format!("{{ survol = [{}.0, 1000.0] }}", bords[1] + 164);
    let survolee = rendre(&[F10, copie, &sur_la_croix]);
    assert!(survolee.pixels == pendant.pixels, "elle répond encore");
}

#[test]
fn sans_les_effets_d_animation_l_image_change_d_un_coup() {
    let essai = Essai::nouveau();
    let choix = clic(GAUCHE, LIGNE_3);
    let gestes = [&choix[..], F10, LOIN, TAB];
    let (attendue, _) = rendu(&essai, "effets", &gestes);
    // L'horloge ne bouge plus après Tab : ce qui glisserait encore se verrait.
    let sans = format!("animations = false\n{FICHIERS}");
    let (image, _) = rendu_de(&essai, "effets", LARGE, &sans, &gestes);
    assert!(image.pixels == attendue.pixels, "elle glisse encore");
}
