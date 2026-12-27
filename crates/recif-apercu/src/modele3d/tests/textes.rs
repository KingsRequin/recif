//! Les STL, binaires ou en texte, et les OBJ.

use super::*;

fn stl_en_texte(triangles: &[[[f32; 3]; 3]]) -> String {
    let mut texte = "solid vertex d'essai\r\n".to_owned();
    for triangle in triangles {
        texte += "  facet normal 0 0 0\r\n    outer loop\r\n";
        for [x, y, z] in triangle {
            texte += &format!("      vertex {x:e} {y} {z}\r\n");
        }
        texte += "    endloop\r\n  endfacet\r\n";
    }
    texte + "endsolid\r\n"
}

#[test]
fn stl_binaire_et_ascii() {
    let boite = boite([20.0, 10.0, 5.0]);
    for (octets, format) in [
        (stl("cube", &boite), "STL binaire"),
        (stl_en_texte(&boite).into_bytes(), "STL texte"),
    ] {
        let lu = lu("cube.STL", &octets).expect(format);
        assert_eq!((lu.triangles.len(), lu.sommets.len()), (12, 8), "{format}");
        assert_eq!(dimensions(&lu), [20.0, 10.0, 5.0], "{format}");
        assert_eq!((lu.format, lu.haut), (format, Haut::Z));
        assert_eq!(lu.unite, None);
    }
}

#[test]
fn un_stl_binaire_peut_commencer_par_solid() {
    let octets = stl("solid exporte par un logiciel", &boite([1.0; 3]));
    let lu = lu("a.stl", &octets).unwrap();
    assert_eq!((lu.format, lu.triangles.len()), ("STL binaire", 12));
}

#[test]
fn des_octets_en_trop_ne_genent_pas_un_stl_binaire() {
    for entete in ["solid exporte par un logiciel", "cube"] {
        let mut octets = stl(entete, &boite([1.0; 3]));
        octets.extend(b"fin\r\n");
        let lu = lu("a.stl", &octets).expect(entete);
        assert_eq!((lu.format, lu.triangles.len()), ("STL binaire", 12));
    }
}

#[test]
fn un_stl_en_texte_s_ecrit_de_plusieurs_facons() {
    let texte = stl_en_texte(&boite([2.0, 1.0, 1.0]));
    for texte in [
        texte.to_uppercase(),
        format!("\u{feff}{texte}"),
        format!("\u{feff}\r\n  {}", texte.to_uppercase()),
    ] {
        let lu = lu("a.stl", texte.as_bytes()).unwrap();
        assert_eq!((lu.format, lu.triangles.len()), ("STL texte", 12));
        assert_eq!(dimensions(&lu), [2.0, 1.0, 1.0]);
    }
    // Un texte quelconque n'est pas un modèle « trop lourd ».
    assert_eq!(echec("a.stl", &[b'a'; 300]), Echec::Illisible);
}

#[test]
fn modele_casse_dit_illisible() {
    assert_eq!(echec("x.stl", &[7; 50]), Echec::Illisible);
    let entier = stl("cube", &boite([1.0; 3]));
    assert_eq!(
        echec("x.stl", &entier[..entier.len() - 1]),
        Echec::Illisible
    );
    // Tronqué, il ne se prend pas pour un texte.
    let solid = stl("solid", &boite([1.0; 3]));
    assert_eq!(echec("x.stl", &solid[..300]), Echec::Illisible);
}

#[test]
fn modele_trop_gros_dit_trop_gros() {
    let mut entete = vec![b' '; 80];
    entete.extend(3_000_000_u32.to_le_bytes());
    assert_eq!(echec("x.stl", &entete), Echec::TropGros);
}

#[test]
fn les_triangles_sans_place_s_en_vont() {
    let bon = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let avec = |c: f32| [[c, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let perdus = [avec(f32::NAN), avec(f32::INFINITY), bon, avec(f32::NAN)];
    let lu = lu("a.stl", &stl("", &perdus)).unwrap();
    assert_eq!(lu.triangles.len(), 1);
    assert_eq!(dimensions(&lu), [1.0, 1.0, 0.0]);
    // Rien, rien de fini, ou un seul point : pas de surface.
    let point = [[3.0, 4.0, 5.0]; 3];
    for triangles in [vec![], vec![avec(f32::NAN)], vec![point; 4]] {
        assert_eq!(echec("a.stl", &stl("", &triangles)), Echec::SansSurface);
    }
    assert_eq!(echec("a.stl", b"solid a\nendsolid a\n"), Echec::SansSurface);
}

#[test]
fn les_plus_grands_nombres_gardent_une_sphere() {
    let grand = f32::MAX / 4.0;
    let triangle = [[-grand, 0.0, 0.0], [grand, 0.0, 0.0], [0.0, grand, 1.0]];
    let lu = lu("a.stl", &stl("", &[triangle])).unwrap();
    assert!(lu.rayon.is_finite() && lu.rayon > 0.0);
}

#[test]
fn obj_polygones_en_triangles() {
    let texte = "# un carré\nmtllib absent.mtl\nv 0 0 0\nv 4 0 0 1.0\nv 4 3 0\nv 0 3 0\n\
                 vt 0 0\nvn 0 0 1\nusemtl rien\nf 1 2 3 4\n";
    let carre = lu("a.obj", texte.as_bytes()).unwrap();
    assert_eq!((carre.triangles.len(), carre.sommets.len()), (2, 4));
    assert_eq!(dimensions(&carre), [4.0, 3.0, 0.0]);
    assert_eq!((carre.format, carre.haut), ("OBJ", Haut::Y));
    // La même face, écrite autrement.
    for face in [
        "f -4 -3 -2 -1",
        "f 1/1 2/1 3/1 4/1",
        "f 1//1 2//1 3//1 4//1",
        "f 1/1/1 2/1/1 3/1/1 4/1/1",
        "f 1 2 \\\n  3 4",
        "f 1 2 \\\r\n3 4",
        "  f\t1  2 3 4  ",
        "f 1 2 3 4 # le dessus",
        "f 1 2 3 4#5",
    ] {
        let texte = format!("v 0 0 0\nv 4 0 0\nv 4 3 0\nv 0 3 0\n{face}");
        let lu = lu("a.obj", texte.as_bytes()).expect(face);
        assert_eq!(lu.triangles, carre.triangles, "{face:?}");
    }
}

#[test]
fn obj_aux_indices_hors_bornes() {
    let sommets = "v 0 0 0\nv 4 0 0\nv 4 3 0\nv x 3 0\n";
    for face in [
        "f 1 2 9",
        "f 0 1 2",
        "f -9 1 2",
        "f 1 2",
        "f",
        "f 1 2 4",
        "f 1 2 99999999999999999999",
        "f 1 2 4294967296",
        "f a b c",
    ] {
        let seule = format!("{sommets}{face}\n");
        assert_eq!(
            echec("a.obj", seule.as_bytes()),
            Echec::SansSurface,
            "{face}"
        );
        let suivie = format!("{sommets}{face}\nf 1 2 3\n");
        let lu = lu("a.obj", suivie.as_bytes()).unwrap();
        assert_eq!(lu.triangles, [[0, 1, 2]], "{face}");
    }
    // Des sommets sans face.
    assert_eq!(echec("a.obj", sommets.as_bytes()), Echec::SansSurface);
}

#[test]
fn un_repere_geographique_garde_sa_precision() {
    // À 1e7, deux `f32` voisins sont à 1 l'un de l'autre.
    let texte = "v 10000000.25 45000000.5 3\nv 10000000.75 45000000.5 3\n\
                 v 10000000.25 45000000.625 3\nf 1 2 3\n";
    let lu = lu("a.obj", texte.as_bytes()).unwrap();
    assert_eq!(dimensions(&lu), [0.5, 0.125, 0.0]);
}

#[test]
fn l_obj_d_un_compilateur_garde_sa_fiche() {
    // L'en-tête COFF d'un x64 : 0x8664, puis des nombres pleins de zéros.
    let mut coff = vec![0x64, 0x86, 3, 0, 0, 0, 0, 0];
    coff.resize(600, 0);
    assert_eq!(echec("main.obj", &coff), Echec::SansLecteur);
}

#[test]
fn une_ligne_sans_fin_s_arrete() {
    assert_eq!(echec("a.obj", &vec![b'f'; 3 << 20]), Echec::TropGros);
}
