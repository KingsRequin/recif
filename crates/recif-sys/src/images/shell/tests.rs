//! La conversion des pixels que rend le shell.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::E_FAIL;

use super::*;

#[test]
fn un_fichier_du_nuage_ne_se_demande_qu_au_cache() {
    let voies = [SIIGBF_THUMBNAILONLY];
    let cache = vec![SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY];
    assert_eq!(voies_permises(&voies, true), cache);
    assert_eq!(voies_permises(&voies, false), voies);
    // « Hors ligne », et les deux attributs des nuages (rappel à l'ouverture, à la lecture).
    for nuage in [0x1000, 0x4_0000, 0x40_0000] {
        assert!(attr::dans_le_nuage(nuage | 0x20));
    }
    assert!(!attr::dans_le_nuage(0x20));
}

#[test]
fn une_vignette_trop_petite_se_calcule_sauf_dans_le_nuage() {
    let cache = SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY;
    // Ce que le cache a, ce que le calcul rend, le nuage : la largeur rendue et ce qui s'est demandé.
    let essai = |en_cache: Option<u32>, calculee: Option<u32>, nuage| {
        let voies = RefCell::new(Vec::new());
        let rendue = vignette_par(
            66,
            || nuage,
            |voie| {
                voies.borrow_mut().push(voie);
                let largeur = if voie == cache { en_cache } else { calculee };
                largeur.map(|largeur| ImageRgba {
                    largeur,
                    hauteur: 1,
                    pixels: vec![0; largeur as usize * 4],
                })
            },
        );
        (rendue.map(|image| image.largeur), voies.into_inner())
    };
    let deux = vec![cache, SIIGBF_THUMBNAILONLY];
    assert_eq!(essai(Some(66), Some(66), false), (Some(66), vec![cache]));
    assert_eq!(essai(Some(48), Some(66), false), (Some(66), deux.clone()));
    assert_eq!(essai(None, Some(66), false), (Some(66), deux.clone()));
    assert_eq!(essai(Some(48), None, false), (Some(48), deux));
    assert_eq!(essai(Some(48), Some(66), true), (Some(48), vec![cache]));
    assert_eq!(essai(None, Some(66), true), (None, vec![cache]));
}

#[test]
fn une_image_que_windows_extrait_deja_se_redemande() {
    let essais = Cell::new(0);
    let demander = || {
        essais.set(essais.get() + 1);
        if essais.get() < 3 {
            Err(E_PENDING.into())
        } else {
            Ok("l'image")
        }
    };
    assert_eq!(quand_elle_arrive(demander), Some("l'image"));
    assert_eq!(essais.get(), 3);
    // Toute autre erreur est une réponse.
    essais.set(0);
    let refuser = || -> windows::core::Result<()> {
        essais.set(essais.get() + 1);
        Err(E_FAIL.into())
    };
    assert_eq!(quand_elle_arrive(refuser), None);
    assert_eq!(essais.get(), 1);
}

#[test]
fn image_entierement_nulle_est_vide() {
    // Un PNG entièrement transparent : ni alpha ni couleur. Pas de rectangle noir.
    assert_eq!(bgra_vers_rgba_premultiplie(vec![0; 16]), None);
}

#[test]
fn pixels_sans_alpha_mais_colores_deviennent_opaques() {
    // Un pixel noir parmi des pixels colorés est un vrai noir, opaque comme les autres.
    let pixels = vec![10, 20, 30, 0, 200, 100, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        bgra_vers_rgba_premultiplie(pixels),
        Some(vec![30, 20, 10, 255, 0, 100, 200, 255, 0, 0, 0, 255])
    );
}

#[test]
fn pixels_non_premultiplies_sont_premultiplies() {
    // Le premier pixel a une composante au-dessus de son alpha.
    let pixels = vec![255, 0, 0, 128, 100, 50, 200, 255, 0, 0, 0, 0];
    assert_eq!(
        bgra_vers_rgba_premultiplie(pixels),
        Some(vec![0, 0, 128, 128, 200, 50, 100, 255, 0, 0, 0, 0])
    );
}

#[test]
fn pixels_deja_premultiplies_gardent_leurs_valeurs() {
    let pixels = vec![64, 32, 16, 128, 0, 0, 0, 0, 255, 255, 255, 255];
    assert_eq!(
        bgra_vers_rgba_premultiplie(pixels),
        Some(vec![16, 32, 64, 128, 0, 0, 0, 0, 255, 255, 255, 255])
    );
}

#[test]
fn une_jaquette_couvre_son_cadre_si_elle_est_debout() {
    const CADRE: (u32, u32) = (168, 252);
    // Ses proportions, plus grande ou un peu plus petite : le cadre.
    assert_eq!(taille_de_la_jaquette((600, 900), CADRE), CADRE);
    assert_eq!(taille_de_la_jaquette((100, 150), CADRE), CADRE);
    // Un peu plus large, ou plus étroite : elle déborde, et se rogne.
    assert_eq!(taille_de_la_jaquette((300, 400), CADRE), (189, 252));
    assert_eq!(taille_de_la_jaquette((200, 400), CADRE), (168, 336));
    // Carrée ou couchée, elle tient dedans, entière.
    assert_eq!(taille_de_la_jaquette((400, 400), CADRE), (168, 168));
    assert_eq!(taille_de_la_jaquette((920, 430), CADRE), (168, 79));
    // Jamais plus que doublée.
    assert_eq!(taille_de_la_jaquette((60, 90), CADRE), (120, 180));
    assert_eq!(taille_de_la_jaquette((32, 32), CADRE), (64, 64));
}

#[test]
fn une_image_se_rogne_en_son_milieu() {
    let pixels = |valeurs: &[u8]| valeurs.iter().flat_map(|&v| [v; 4]).collect::<Vec<u8>>();
    let image = ImageRgba {
        largeur: 4,
        hauteur: 3,
        pixels: pixels(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    };
    let rognee = rogner(image.clone(), (2, 1));
    assert_eq!((rognee.largeur, rognee.hauteur), (2, 1));
    assert_eq!(rognee.pixels, pixels(&[5, 6]));
    assert_eq!(rogner(image.clone(), (9, 9)), image);
}

#[test]
fn une_affiche_prend_la_taille_voulue_sans_se_deformer() {
    // Les mêmes proportions, à l'arrondi près : la taille exacte.
    assert_eq!(taille_de_l_affiche((256, 144), (507, 285)), (507, 285));
    assert_eq!(taille_de_l_affiche((1280, 720), (507, 285)), (507, 285));
    // D'autres : dedans, entière.
    assert_eq!(taille_de_l_affiche((200, 200), (600, 300)), (300, 300));
    assert_eq!(taille_de_l_affiche((100, 1), (50, 50)), (50, 1));
}

/// Le shell rendrait l'image de « a.txt ».
#[test]
fn un_nom_que_windows_change_n_a_pas_l_image_de_son_voisin() {
    let _com = ComSta::initialiser();
    let dossier = tempfile::tempdir().unwrap();
    let voisin = dossier.path().join("a.txt");
    std::fs::write(&voisin, "x").unwrap();
    let icone = |chemin: &Path| image_du_shell(chemin, 32, &[SIIGBF_ICONONLY]);
    assert!(icone(&voisin).is_some());
    assert!(icone(&dossier.path().join("a.txt.")).is_none());
}
