//! Le dessin d'un modèle.

use recif_core::image::ImageRgba;

use super::*;

/// `Balise.modele-3d` (app/ui/theme.slint), en sombre puis en clair.
const SOMBRE: Teintes = Teintes {
    matiere: [0xAC, 0xC8, 0x32],
};
const CLAIR: Teintes = Teintes {
    matiere: [0x6D, 0x81, 0x03],
};

fn pose(lacet_deg: f32, tangage_deg: f32) -> Pose {
    Pose {
        lacet_deg,
        tangage_deg,
        zoom: 1.0,
    }
}

fn vue(maillage: &Maillage, pose: Pose, finesse: Finesse, teintes: Teintes) -> ImageRgba {
    dessiner(maillage, pose, (200, 200), finesse, teintes, &jeton()).unwrap()
}

fn nette(maillage: &Maillage, lacet: f32, tangage: f32) -> ImageRgba {
    vue(maillage, pose(lacet, tangage), Finesse::Nette, SOMBRE)
}

/// Là où il n'y a rien : ce qui est dessous s'y voit.
const VIDE: [u8; 4] = [0; 4];

fn pixel(image: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
    image.pixels.as_chunks::<4>().0[(y * image.largeur + x) as usize]
}

/// Les pixels de l'image que le modèle touche : leur boîte (gauche, haut, droite, bas).
fn encre(image: &ImageRgba) -> (u32, u32, u32, u32) {
    let mut boite = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..image.hauteur {
        for x in 0..image.largeur {
            if pixel(image, x, y) != VIDE {
                boite = (
                    boite.0.min(x),
                    boite.1.min(y),
                    boite.2.max(x),
                    boite.3.max(y),
                );
            }
        }
    }
    boite
}

fn cube() -> Maillage {
    lu("a.stl", &stl("", &boite([10.0; 3]))).unwrap()
}

/// Un OBJ (Y vers le haut) : `sommets`, puis `faces`.
fn obj(texte: &str) -> Maillage {
    lu("a.obj", texte.as_bytes()).unwrap()
}

#[test]
fn rendu_centre_et_ombre() {
    let image = nette(&cube(), 30.0, 20.0);
    assert_eq!((image.largeur, image.hauteur), (200, 200));
    assert_eq!(pixel(&image, 100, 100)[3], 255, "opaque");
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(pixel(&image, x, y), VIDE);
    }
    // Le dessus, et les deux côtés de l'arête la plus proche.
    let faces = [(100, 45), (60, 120), (140, 120)].map(|(x, y)| pixel(&image, x, y));
    assert!(faces.iter().all(|&f| f != VIDE), "{faces:?}");
    assert!(faces[0] != faces[1] && faces[1] != faces[2] && faces[0] != faces[2]);
    // Centré dans son cadre, sans en toucher le bord.
    let (gauche, haut, droite, bas) = encre(&image);
    assert!(gauche.abs_diff(199 - droite) <= 1, "{gauche} et {droite}");
    assert!(haut.abs_diff(199 - bas) <= 1, "{haut} et {bas}");
    assert!(gauche > 0 && haut > 0);
}

/// Un bord se mêle à ce qui est dessous, quel qu'il soit : la couleur y est celle de la matière, à la mesure de ce qu'il
/// couvre.
#[test]
fn les_bords_se_melent_a_ce_qui_est_dessous() {
    let blanc = Teintes { matiere: [255; 3] };
    let image = vue(&cube(), pose(30.0, 20.0), Finesse::Nette, blanc);
    let pixels = image.pixels.as_chunks::<4>().0;
    let bords = pixels.iter().filter(|p| (1..255).contains(&p[3]));
    assert!(bords.clone().count() > 50);
    // Prémultipliée : jamais plus que ce qui est couvert, et au moins la clarté d'une face à l'ombre.
    for &[r, v, b, a] in bords {
        assert!(r == v && v == b && r <= a && r >= a / 2, "{r} sur {a}");
    }
}

#[test]
fn rendu_3d_annule() {
    let annule = dessiner(
        &cube(),
        pose(30.0, 20.0),
        (200, 200),
        Finesse::Nette,
        SOMBRE,
        &jeton_perime(),
    );
    assert_eq!(annule.err(), Some(Echec::Annule));
}

#[test]
fn le_modele_suit_le_pointeur() {
    // Un grand socle, et un clou devant, vers nous : Z dans un OBJ.
    let texte = "v -9 -9 0\nv 9 -9 0\nv 9 9 0\nv -9 9 0\nf 1 2 3 4\n\
                 v -1 -1 9\nv 1 -1 9\nv 0 1 9\nf 5 6 7\n";
    let clou = obj(texte);
    // Presque de profil, le socle et le clou sont chacun d'un côté : on compte ce que chaque moitié
    // de l'image en montre.
    let encre = |image: &ImageRgba, moitie: fn(u32, u32) -> bool| {
        let points = (0..200).flat_map(|x| (0..200).map(move |y| (x, y)));
        let encre = points.filter(|&(x, y)| moitie(x, y) && pixel(image, x, y) != VIDE);
        encre.count()
    };
    // Vers la droite, le devant part à droite.
    let tourne = nette(&clou, 80.0, 0.0);
    let (gauche, droite) = (
        encre(&tourne, |x, _| x < 100),
        encre(&tourne, |x, _| x >= 100),
    );
    assert!(gauche > 3 * droite && droite > 0, "{gauche} et {droite}");
    // Vers le bas, le devant descend.
    let penche = nette(&clou, 0.0, 80.0);
    let (haut, bas) = (
        encre(&penche, |_, y| y < 100),
        encre(&penche, |_, y| y >= 100),
    );
    assert!(haut > 3 * bas && bas > 0, "{haut} et {bas}");
}

#[test]
fn le_haut_du_fichier_est_en_haut() {
    // Une colonne de 2 × 2 × 20 : debout en Z dans un STL, en Y dans un OBJ.
    let stl = lu("a.stl", &stl("", &boite([2.0, 2.0, 20.0]))).unwrap();
    let mut texte: String = coins([2.0, 20.0, 2.0])
        .iter()
        .map(|[x, y, z]| format!("v {x} {y} {z}\n"))
        .collect();
    texte.extend(FACES.map(|[a, b, c]| format!("f {} {} {}\n", a + 1, b + 1, c + 1)));
    for debout in [stl, obj(&texte)] {
        let (gauche, haut, droite, bas) = encre(&nette(&debout, 30.0, 20.0));
        assert!(bas - haut > 4 * (droite - gauche), "{debout:?}");
    }
}

#[test]
fn une_face_se_voit_des_deux_cotes() {
    let mut envers = boite([10.0; 3]);
    for triangle in &mut envers {
        triangle.swap(1, 2);
    }
    let envers = lu("a.stl", &stl("", &envers)).unwrap();
    let (a, b) = (nette(&cube(), 30.0, 20.0), nette(&envers, 30.0, 20.0));
    assert!(a.pixels == b.pixels);
}

#[test]
fn un_maillage_dense_n_a_pas_de_trou() {
    // Une plaque en 120 × 120 cases, vue de face, puis de biais : rien du fond dedans.
    let n = 120;
    let point = |x: usize, y: usize| [x as f32, 0.0, y as f32];
    let mut triangles = Vec::new();
    for x in 0..n {
        for y in 0..n {
            let (a, b) = (point(x, y), point(x + 1, y + 1));
            triangles.push([a, point(x + 1, y), b]);
            triangles.push([a, b, point(x, y + 1)]);
        }
    }
    let plaque = lu("a.stl", &stl("", &triangles)).unwrap();
    for finesse in [Finesse::Nette, Finesse::Rapide] {
        for lacet in [0.0, 33.0] {
            let image = vue(&plaque, pose(lacet, 0.0), finesse, SOMBRE);
            let (gauche, haut, droite, bas) = encre(&image);
            assert!(droite - gauche > 100 && bas - haut > 100);
            let dedans = pixel(&image, 100, 100);
            for y in haut + 2..bas - 1 {
                for x in gauche + 2..droite - 1 {
                    assert_eq!(pixel(&image, x, y), dedans, "{x}, {y} à {lacet}°");
                }
            }
        }
    }
}

#[test]
fn les_bords_sont_lisses_au_repos() {
    let teintes = |finesse| {
        let image = vue(&cube(), pose(30.0, 20.0), finesse, SOMBRE);
        let pixels = image.pixels.as_chunks::<4>().0.iter().copied();
        pixels.collect::<std::collections::HashSet<_>>().len()
    };
    // Le fond et trois faces ; les bords fondus en ajoutent.
    assert_eq!(teintes(Finesse::Rapide), 4);
    assert!(teintes(Finesse::Nette) > 20);
}

/// La luminance relative d'une couleur (WCAG).
fn luminance(couleur: [u8; 3]) -> f64 {
    let lin = couleur.map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]
}

#[test]
fn aucune_face_ne_se_confond_avec_l_ecran() {
    // Une plaque seule, sous tous les angles : une seule teinte à la fois.
    let plaque = obj("v 0 0 0\nv 9 0 0\nv 9 9 0\nv 0 9 0\nf 1 2 3 4\n");
    // Avec `Balise.ecran`, sur lequel elle se pose.
    for (teintes, ecran) in [(SOMBRE, [0x10, 0x11, 0x13]), (CLAIR, [0xFF; 3])] {
        for lacet in (0..360).step_by(15) {
            for tangage in (-75..=75).step_by(15) {
                if lacet % 180 == 90 && tangage == 0 {
                    continue; // De profil, elle n'a plus d'épaisseur.
                }
                let pose = pose(lacet as f32, tangage as f32);
                let image = vue(&plaque, pose, Finesse::Rapide, teintes);
                let [r, v, b, _] = pixel(&image, 100, 100);
                let face = [r, v, b];
                if lacet % 180 == 90 {
                    continue; // Au bord de l'épaisseur nulle.
                }
                let (a, b) = (luminance(face), luminance(ecran));
                let contraste = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contraste >= 3.0, "{face:?} à {pose:?} : {contraste:.2}");
            }
        }
    }
}

#[test]
fn le_zoom_agrandit_autour_du_centre() {
    let petit = lu("a.stl", &stl("", &boite([10.0; 3]))).unwrap();
    let large = |zoom| {
        let pose = Pose {
            zoom,
            ..pose(0.0, 0.0)
        };
        let image = vue(&petit, pose, Finesse::Nette, SOMBRE);
        let (gauche, _, droite, _) = encre(&image);
        droite - gauche + 1
    };
    assert!(large(1.5).abs_diff(large(1.0) * 3 / 2) <= 2);
    // Plus grand que le cadre, il en sort sans rien casser.
    assert_eq!(large(8.0), 200);
}

#[test]
fn un_cadre_vide_ou_etroit_ne_casse_rien() {
    for cadre in [(0, 0), (0, 50), (1, 1), (3, 900), (900, 3)] {
        for finesse in [Finesse::Nette, Finesse::Rapide] {
            let image = dessiner(&cube(), pose(1.0, 1.0), cadre, finesse, SOMBRE, &jeton());
            let image = image.unwrap();
            assert_eq!(image.pixels.len(), (cadre.0 * cadre.1 * 4) as usize);
        }
    }
}
