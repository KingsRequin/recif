//! Les pages d'un PDF dans l'aperçu (R280, dessin G) : du papier blanc dans les deux thèmes, la
//! molette dans le panneau et en grand, un seul document ouvert, la place gardée.

use super::texte::{Dossier, ECHAP, ESPACE, MOLETTE, choisir, defile, lectures, zone};
use super::*;

/// Le média du panneau à 1920 × 1030 (sept lignes d'infos), et celui de la vue en grand, sans les
/// 8 px de la poignée : haut, bas, gauche, droite.
const PANNEAU: (u32, u32, u32, u32) = (101, 763, 1391, 1889);
const EN_GRAND: (u32, u32, u32, u32) = (40, 1014, 64, 1848);

const PAPIER: u32 = 0xFF_FFFF;
/// Le bandeau en tête de chaque page du rapport.
const BANDEAU: u32 = 0x21_D4C4;

fn rapport() -> Vec<u8> {
    include_bytes!("../../../../outils/rendus/medias/rapport.pdf").to_vec()
}

/// Le rapport, ses bandeaux d'une autre couleur, et un peu plus lourd : le geste `remplace` attend
/// que la taille change dans la liste.
fn autre_rapport() -> Vec<u8> {
    let mut octets = rapport();
    let (avant, apres) = (b"0.13 0.83 0.77 rg", b"0.77 0.13 0.13 rg");
    for i in 0..octets.len() - avant.len() {
        if octets[i..].starts_with(avant) {
            octets[i..i + avant.len()].copy_from_slice(apres);
        }
    }
    octets.extend([b'\n'; 500]);
    octets
}

fn essai() -> Dossier {
    Dossier::nouveau(&[("a.pdf", rapport())])
}

#[test]
fn une_page_est_du_papier_dans_les_deux_themes() {
    let dossier = essai();
    for theme in ["sombre", "clair"] {
        let (image, _) = dossier.rendre_avec(&[&choisir("a.pdf")], &["--theme", theme]);
        // Le bandeau, puis la marge gauche de la feuille, son liseré sauté.
        let (haut, _, gauche, droite) = PANNEAU;
        assert_eq!(image.pixel(gauche + 250, haut + 8), BANDEAU, "{theme}");
        assert_eq!(image.pixel(gauche + 10, haut + 300), PAPIER, "{theme}");
        assert_eq!(image.pixel(droite - 3, haut + 300), PAPIER, "{theme}");
    }
}

#[test]
fn un_pdf_defile_a_la_molette_dans_le_panneau_et_en_grand() {
    let choix = choisir("a.pdf");
    let dossier = essai();
    let (haut, _) = dossier.rendre(&[&choix]);
    let (bas, _) = dossier.rendre(&[&choix, MOLETTE]);
    assert!(defile(&haut, &bas, PANNEAU), "dans le panneau");
    let (haut, _) = dossier.rendre(&[&choix, ESPACE]);
    let (bas, _) = dossier.rendre(&[&choix, ESPACE, MOLETTE]);
    assert!(defile(&haut, &bas, EN_GRAND), "en grand");
}

#[test]
fn les_pages_se_suivent_a_douze_pixels() {
    // Le bas de la première page A4 (499 × 706), puis la deuxième, en paysage.
    let (image, _) = essai().rendre(&[&choisir("a.pdf"), "{ molette = [1600, 400, -300] }"]);
    let (haut, bas, gauche, _) = PANNEAU;
    let fond: Vec<u32> = (haut..bas)
        .filter(|&y| image.pixel(gauche + 10, y) == ECRAN_SOMBRE)
        .collect();
    let premier = haut + 706 - 300;
    assert_eq!(fond, (premier..premier + 12).collect::<Vec<_>>());
    // Le liseré de la feuille, entre son papier et le fond.
    assert_eq!(image.pixel(gauche + 10, premier - 1), TRAIT_NET_SOMBRE);
}

#[test]
fn un_pdf_ne_s_ouvre_qu_une_fois_et_garde_sa_place() {
    let choix = choisir("a.pdf");
    let (attendue, _) = essai().rendre(&[&choix, MOLETTE]);
    let (image, journal) = essai().rendre(&[&choix, MOLETTE, ESPACE, ECHAP]);
    let ouvertures = journal
        .lines()
        .filter(|l| l.contains("aperçu : PDF « a.pdf » lu en "));
    assert_eq!(ouvertures.count(), 1, "{journal}");
    assert_eq!(attendue.pixel(PANNEAU.2 + 10, PANNEAU.0 + 100), PAPIER);
    assert!(zone(&image, PANNEAU) == zone(&attendue, PANNEAU));
}

#[test]
fn un_pdf_modifie_se_relit_a_la_meme_place() {
    let dossier = Dossier::nouveau(&[("a.pdf", rapport()), ("b.pdf", autre_rapport())]);
    let loin = "{ molette = [1600, 400, -600] }";
    let remplace = "{ remplace = ['a.pdf', 'b.pdf'] }";
    let (avant, _) = dossier.rendre(&[&choisir("a.pdf"), loin]);
    let (image, _) = dossier.rendre(&[&choisir("a.pdf"), loin, remplace]);
    let (attendue, _) = dossier.rendre(&[&choisir("b.pdf"), loin]);
    assert!(zone(&image, PANNEAU) == zone(&attendue, PANNEAU));
    assert!(zone(&image, PANNEAU) != zone(&avant, PANNEAU));
}

#[test]
fn un_pdf_protege_le_dit() {
    let protege = include_bytes!("../../../../crates/recif-apercu/tests/donnees/protege.pdf");
    let (image, journal) = Dossier::nouveau(&[("a.pdf", protege)]).rendre(&[&choisir("a.pdf")]);
    assert_eq!(lectures(&journal, "a.pdf"), 1, "{journal}");
    assert!(journal.to_lowercase().contains("protégé"), "{journal}");
    let (haut, bas, gauche, droite) = PANNEAU;
    assert!((haut..bas).all(|y| (gauche..droite).all(|x| image.pixel(x, y) != PAPIER)));
}
