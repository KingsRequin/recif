//! Les essais des modèles 3D : chaque modèle est écrit par son test dans un dossier temporaire. Un
//! module par format, et un pour le dessin ; ce fichier porte ce qu'ils partagent.

mod glb;
mod mesures;
mod rendu;
mod textes;
mod troismf;

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use super::*;

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

fn jeton_perime() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(2)), 1)
}

/// Écrit `octets` dans un fichier `nom`, et le lit.
fn lu(nom: &str, octets: &[u8]) -> Result<Maillage, Echec> {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(nom);
    std::fs::write(&chemin, octets).unwrap();
    let lu = lire_modele(&chemin, &jeton());
    // Le fichier est lâché : il se supprime.
    std::fs::remove_file(&chemin).unwrap();
    lu
}

fn echec(nom: &str, octets: &[u8]) -> Echec {
    match lu(nom, octets) {
        Err(echec) => echec,
        Ok(maillage) => panic!("{nom} ne devait pas se lire : {maillage:?}"),
    }
}

/// Les huit coins d'une boîte de ces côtés, un coin à l'origine.
fn coins([l, p, h]: [f32; 3]) -> Vec<[f32; 3]> {
    (0..8)
        .map(|i| {
            let cote = |bit: u32, cote: f32| if i & bit != 0 { cote } else { 0.0 };
            [cote(1, l), cote(2, p), cote(4, h)]
        })
        .collect()
}

/// Les douze triangles d'une boîte, vus du dehors.
const FACES: [[u32; 3]; 12] = [
    [0, 2, 1],
    [1, 2, 3],
    [4, 5, 6],
    [5, 7, 6],
    [0, 1, 4],
    [1, 5, 4],
    [2, 6, 3],
    [3, 6, 7],
    [0, 4, 2],
    [2, 4, 6],
    [1, 3, 5],
    [3, 7, 5],
];

/// Un STL binaire de ces triangles.
fn stl(entete: &str, triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut octets = entete.as_bytes().to_vec();
    octets.resize(80, b' ');
    octets.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        octets.extend([0; 12]);
        octets.extend(triangle.iter().flatten().flat_map(|c| c.to_le_bytes()));
        octets.extend([0; 2]);
    }
    octets
}

fn boite(cotes: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let coins = coins(cotes);
    FACES.map(|f| f.map(|i| coins[i as usize])).to_vec()
}

#[test]
fn une_extension_sans_lecteur_garde_sa_fiche() {
    assert_eq!(echec("a.ply", b"ply\n"), Echec::SansLecteur);
    assert_eq!(echec("a.stl", b""), Echec::Vide);
}

#[test]
fn une_lecture_perimee_s_annule() {
    let dossier = tempfile::tempdir().unwrap();
    for (nom, octets) in [
        ("a.stl", stl("", &boite([1.0; 3]))),
        ("a.obj", b"v 0 0 0\n".to_vec()),
        ("a.glb", b"glTF".to_vec()),
        ("a.3mf", b"PK".to_vec()),
    ] {
        let chemin = dossier.path().join(nom);
        std::fs::write(&chemin, octets).unwrap();
        let lu = lire_modele(&chemin, &jeton_perime());
        assert_eq!(lu.err(), Some(Echec::Annule), "{nom}");
    }
}
