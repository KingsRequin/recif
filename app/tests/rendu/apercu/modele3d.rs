//! Un modèle 3D dans l'aperçu (R287) : aux couleurs du thème, tourné par un glisser sans relire le
//! fichier, plus grand en grand, et rien ne se dessine quand rien ne change.

use super::texte::{Dossier, ECHAP, ESPACE, choisir, lectures};
use super::*;

/// Le média du panneau à 1920 × 1030 (sept lignes d'infos), et celui de la vue en grand : haut, bas,
/// gauche, droite.
const PANNEAU: (u32, u32, u32, u32) = (101, 763, 1391, 1889);
const EN_GRAND: (u32, u32, u32, u32) = (40, 1014, 64, 1848);

/// Un glisser vers la droite et vers le haut, puis le bouton relâché : l'image est nette.
const TOURNER: &str = "{ appui = [1600, 400] }, { survol = [1660, 370] }, { clic = [1660, 370] }";

fn essai() -> Dossier {
    let grue = include_bytes!("../../../../outils/rendus/medias/grue.glb");
    Dossier::nouveau(&[("grue.glb", grue)])
}

/// Combien d'images du modèle se sont dessinées.
fn vues(journal: &str) -> usize {
    let vue = "vue du modèle 3D « grue.glb » lue";
    journal.lines().filter(|l| l.contains(vue)).count()
}

/// Les pixels de `zone` qui ne sont pas du fond.
fn encre(image: &Image, (haut, bas, gauche, droite): (u32, u32, u32, u32)) -> usize {
    let fond = image.pixel(gauche + 2, haut + 2);
    let points = (haut..bas).flat_map(|y| (gauche..droite).map(move |x| (x, y)));
    points.filter(|&(x, y)| image.pixel(x, y) != fond).count()
}

#[test]
fn le_modele_a_les_couleurs_du_theme() {
    for (theme, ecran) in [("sombre", ECRAN_SOMBRE), ("clair", 0xFF_FFFF)] {
        let (image, journal) = essai().rendre_avec(&[&choisir("grue.glb")], &["--theme", theme]);
        let (haut, bas, gauche, droite) = PANNEAU;
        for (x, y) in [(gauche, haut), (droite - 1, haut), (gauche, bas - 1)] {
            assert_eq!(image.pixel(x, y), ecran, "{theme} : {x}, {y}");
        }
        // Toute la matière est d'un vert anis plus ou moins sombre : ni gris, ni bleu.
        for y in haut..bas {
            for x in gauche..droite {
                let couleur = image.pixel(x, y);
                let [_, r, v, b] = couleur.to_be_bytes();
                assert!(
                    couleur == ecran || (v >= r && r >= b),
                    "{theme} : {couleur:06X}"
                );
            }
        }
        assert!(encre(&image, PANNEAU) > 5_000, "{theme}");
        assert_eq!((lectures(&journal, "grue.glb"), vues(&journal)), (2, 1));
    }
}

/// Le thème change sous lui : il se redessine, sans que son fichier se relise.
#[test]
fn le_modele_montre_suit_le_theme() {
    let choix = choisir("grue.glb");
    let (haut, bas, gauche, droite) = PANNEAU;
    let zone = |image: &Image| image.zone(haut, bas, gauche, droite);
    for (de, vers) in [("sombre", "clair"), ("clair", "sombre")] {
        let (attendue, _) = essai().rendre_avec(&[&choix], &["--theme", vers]);
        let change = format!("{{ theme = \"{vers}\" }}");
        let (image, journal) = essai().rendre_avec(&[&choix, &change], &["--theme", de]);
        assert!(zone(&image) == zone(&attendue), "de {de} à {vers}");
        let relu = lectures(&journal, "grue.glb") - vues(&journal);
        assert_eq!((relu, vues(&journal)), (1, 2), "{journal}");
    }
}

#[test]
fn un_glisser_tourne_le_modele_sans_le_relire() {
    let choix = choisir("grue.glb");
    let (avant, _) = essai().rendre(&[&choix]);
    let (tourne, journal) = essai().rendre(&[&choix, TOURNER]);
    let (haut, bas, gauche, droite) = PANNEAU;
    let zone = |image: &Image| image.zone(haut, bas, gauche, droite);
    assert_ne!(zone(&avant), zone(&tourne));
    // Une seule lecture du fichier ; le reste, des images.
    assert_eq!(
        lectures(&journal, "grue.glb") - vues(&journal),
        1,
        "{journal}"
    );
    // En grand puis revenu, le même angle, au pixel près ; le double-clic rend le départ.
    let (revenu, _) = essai().rendre(&[&choix, TOURNER, ESPACE, ECHAP]);
    assert_eq!(zone(&revenu), zone(&tourne));
    let double = "{ clic = [1500, 300] }, { clic = [1500, 300] }";
    let (remis, _) = essai().rendre(&[&choix, TOURNER, "{ survol = [1500, 300] }", double]);
    assert_eq!(zone(&remis), zone(&avant));
}

#[test]
fn le_modele_est_plus_grand_en_grand() {
    let choix = choisir("grue.glb");
    let (panneau, _) = essai().rendre(&[&choix]);
    let (grand, journal) = essai().rendre(&[&choix, ESPACE]);
    assert!(encre(&grand, EN_GRAND) > 2 * encre(&panneau, PANNEAU));
    assert_eq!(vues(&journal), 2, "{journal}");
}

#[test]
fn rien_ne_se_dessine_au_repos() {
    let survols = "{ survol = [1600, 400] }, { survol = [1650, 450] }, { survol = [700, 500] }";
    let (_, journal) = essai().rendre(&[&choisir("grue.glb"), survols]);
    assert_eq!(vues(&journal), 1, "{journal}");
}

/// Une boule de 320 000 triangles, en STL binaire : plus de 33 ms à dessiner nette, en debug.
fn boule() -> Vec<u8> {
    const TOURS: u32 = 400;
    let point = |i: u32, j: u32| {
        let pas = std::f32::consts::PI / TOURS as f32;
        let (haut, tour) = (i as f32 * pas, 2.0 * j as f32 * pas);
        [haut.sin() * tour.cos(), haut.sin() * tour.sin(), haut.cos()]
    };
    let mut stl = vec![0; 80];
    stl.extend((2 * TOURS * TOURS).to_le_bytes());
    for i in 0..TOURS {
        for j in 0..TOURS {
            let [a, b, c, d] = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            for triangle in [[a, b, c], [a, c, d]] {
                stl.extend([0; 12]);
                for (i, j) in triangle {
                    stl.extend(point(i, j).iter().flat_map(|v| v.to_le_bytes()));
                }
                stl.extend([0; 2]);
            }
        }
    }
    stl
}

#[test]
fn un_modele_tenu_se_rend_de_meme_sur_un_poste_lent() {
    // L'appli ne lisse plus un modèle tenu quand son image nette a pris plus de 33 ms. Le rendu,
    // lui, ne dépend pas du temps qui passe : tenue ou lâchée, la même image, nette.
    let boule = boule();
    let choix = choisir("boule.stl");
    let tenir = "{ appui = [1600, 400] }, { survol = [1660, 370] }";
    let rendre = |geste| Dossier::nouveau(&[("boule.stl", &boule)]).rendre(&[&choix, geste]);
    let (tenue, journal) = rendre(tenir);
    let (lachee, _) = rendre(TOURNER);
    let (haut, bas, gauche, droite) = PANNEAU;
    let zone = |image: &Image| image.zone(haut, bas, gauche, droite);
    assert!(zone(&tenue) == zone(&lachee), "{journal}");
}
