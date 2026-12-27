//! L'échantillon d'une police dans l'aperçu (R282) : de la couleur du texte dans les deux thèmes,
//! plus grand en grand, redessiné une fois quand la largeur change et jamais pour la hauteur.

use super::texte::{Dossier, ESPACE, choisir, lectures};
use super::*;

/// Le média du panneau à 1920 × 1030 (huit lignes d'infos), et celui de la vue en grand : haut,
/// bas, gauche, droite.
const PANNEAU: (u32, u32, u32, u32) = (101, 730, 1391, 1897);
const EN_GRAND: (u32, u32, u32, u32) = (40, 1014, 64, 1856);

/// `Balise.texte` (app/ui/theme.slint), en sombre puis en clair.
const TEXTE_SOMBRE: u32 = 0xE1E5EA;
const TEXTE_CLAIR: u32 = 0x1B1D21;

fn essai() -> Dossier {
    let police = include_bytes!("../../../polices/KingsRequin-Bold.ttf");
    Dossier::nouveau(&[("a.ttf", police)])
}

/// La couleur la plus fréquente de `zone`, son fond mis à part.
fn encre(image: &Image, (haut, bas, gauche, droite): (u32, u32, u32, u32)) -> Option<u32> {
    let fond = image.pixel(droite - 1, bas - 1);
    let mut comptes = std::collections::HashMap::new();
    for y in haut..bas {
        for x in gauche..droite {
            *comptes.entry(image.pixel(x, y)).or_insert(0) += 1;
        }
    }
    comptes.remove(&fond);
    comptes.into_iter().max_by_key(|&(_, n)| n).map(|(c, _)| c)
}

#[test]
fn l_echantillon_a_la_couleur_du_texte() {
    let dossier = essai();
    for (theme, texte) in [("sombre", TEXTE_SOMBRE), ("clair", TEXTE_CLAIR)] {
        let (image, _) = dossier.rendre_avec(&[&choisir("a.ttf")], &["--theme", theme]);
        assert_eq!(encre(&image, PANNEAU), Some(texte), "{theme}");
    }
}

#[test]
fn l_echantillon_est_plus_grand_en_grand() {
    let hauteurs = |gestes: &[&str], (haut, bas, gauche, droite): (u32, u32, u32, u32)| {
        // Un dossier par rendu : le journal d'un dossier garde ses rendus précédents.
        let (image, journal) = essai().rendre(gestes);
        let bandes = bandes(&image, (gauche, droite), (haut, bas));
        let hauteurs: Vec<u32> = bandes.iter().map(|(h, b)| b - h).collect();
        (hauteurs, lectures(&journal, "a.ttf"))
    };
    let choix = choisir("a.ttf");
    let (panneau, lues) = hauteurs(&[&choix], PANNEAU);
    assert_eq!((panneau.len(), lues), (5, 1), "{panneau:?}");
    let (grand, lues) = hauteurs(&[&choix, ESPACE], EN_GRAND);
    assert_eq!((grand.len(), lues), (5, 2), "{grand:?}");
    assert!(grand[0] * 2 > panneau[0] * 3, "{panneau:?} {grand:?}");
}

#[test]
fn une_autre_hauteur_ne_redessine_pas_l_echantillon() {
    let (_, journal) = essai().rendre(&[&choisir("a.ttf"), "{ taille = [1920, 900] }"]);
    assert_eq!(lectures(&journal, "a.ttf"), 1, "{journal}");
}
