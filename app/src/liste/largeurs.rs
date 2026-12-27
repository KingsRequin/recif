//! Ce qu'un texte prend de place, mesuré dans la police de l'interface : Slint ne le dit pas à qui construit
//! une ligne.

use std::sync::LazyLock;

use owned_ttf_parser::Face;
use recif_apercu::vectoriel::KINGSREQUIN;
use recif_core::citation::abreges_par_le_milieu;

/// `Balise.t-petit`.
const TAILLE_PETITE: f32 = 12.0;
/// Slint coupe un texte à qui il manque une fraction de pixel.
const MARGE: f32 = 1.0;

/// La graisse des textes courants (`default-font-weight` de `fenetre.slint`).
pub(super) static POLICE: LazyLock<Option<Face<'static>>> =
    LazyLock::new(|| Face::parse(KINGSREQUIN, 0).ok());

/// La largeur de `texte`, écrit en petit : la somme de ses lettres, que l'approche de certaines ne fait que
/// réduire. Une lettre que la police n'a pas compte pour un carré.
fn largeur(texte: &str) -> f32 {
    let Some(police) = &*POLICE else {
        return 0.0;
    };
    let avance = |c| police.glyph_hor_advance(police.glyph_index(c)?);
    let carre = police.units_per_em();
    let unites: u32 = (texte.chars())
        .map(|c| u32::from(avance(c).unwrap_or(carre)))
        .sum();
    unites as f32 * TAILLE_PETITE / f32::from(carre)
}

/// Le dossier `chemin`, écrit en petit dans `place` : entier s'il y tient, sinon abrégé entre son disque et
/// son dernier dossier (« C:\Tra…\Notes »), que rien ne sépare de « … ».
pub(super) fn dossier_ajuste(chemin: &str, place: f32) -> String {
    let tient = |texte: &str| largeur(texte) + MARGE <= place;
    if tient(chemin) {
        return chemin.to_owned();
    }
    let mut formes = abreges_par_le_milieu(chemin);
    let tiennent = formes.partition_point(|forme| tient(forme));
    formes.swap_remove(tiennent.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEMIN: &str = r"C:\Atelier\Outils\Vieux essais\Radio";

    #[test]
    fn le_debut_abrege_touche_le_dernier_dossier() {
        let entier = largeur(CHEMIN) + MARGE;
        assert_eq!(dossier_ajuste(CHEMIN, entier), CHEMIN);
        let mut avant = usize::MAX;
        for place in (0..entier as i32).rev() {
            let place = place as f32;
            let montre = dossier_ajuste(CHEMIN, place);
            assert!(montre.starts_with(r"C:\"), "{montre}");
            assert!(montre.ends_with(r"…\Radio"), "{montre}");
            let court = montre == r"C:\…\Radio";
            assert!(court || largeur(&montre) <= place, "{montre} dans {place}");
            assert!(montre.len() <= avant, "{montre} dans {place}");
            avant = montre.len();
        }
        assert_eq!(dossier_ajuste(CHEMIN, 0.0), r"C:\…\Radio");
    }

    #[test]
    fn un_texte_se_mesure_dans_la_police_de_l_interface() {
        assert!(largeur("m") > largeur("i") && largeur("i") > 0.0);
        assert_eq!(largeur("海"), TAILLE_PETITE);
        assert_eq!(largeur(""), 0.0);
    }
}
