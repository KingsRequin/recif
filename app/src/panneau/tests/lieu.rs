//! Ce que retient un pas de l'historique : corriger son chemin garde sa recherche et son choix.

use recif_core::requete::{Portee, Recherche};

use super::*;

/// Donne une recherche et un choix au pas actuel, et rend le lieu qu'il doit être une fois son
/// chemin devenu `chemin`.
fn completer_le_pas(p: &mut Panneau, chemin: PathBuf) -> Lieu {
    let lieu = Lieu {
        recherche: Some(Recherche {
            texte: "rapport".into(),
            portee: Portee::Partout,
            ..Recherche::default()
        }),
        choix: vec!["f.txt".into()],
        ..p.historique.actuel().unwrap().clone()
    };
    p.historique.remplacer_actuel(lieu.clone());
    Lieu { chemin, ..lieu }
}

#[test]
fn la_vraie_casse_du_chemin_garde_le_reste_du_lieu() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["Dossier"], &[]);
    let vrai = texte(&tmp.path().join("Dossier"));
    let (mut p, rx) = panneau();
    p.aller(Path::new(&vrai.to_string_lossy().to_lowercase()));
    let attendu = completer_le_pas(&mut p, vrai);
    attendre(&mut p, &rx);
    assert_eq!(p.historique.actuel(), Some(&attendu));
}

#[test]
fn un_dossier_deplace_garde_le_reste_de_chaque_lieu() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    remplir(&tmp.path().join("a"), &["sous"], &[]);
    let (a, z) = (texte(&tmp.path().join("a")), texte(tmp.path()).join("z"));
    let (mut p, rx) = panneau();
    p.aller(&a);
    attendre(&mut p, &rx);
    p.aller(&a.join("sous"));
    attendre(&mut p, &rx);
    // En partir retiendrait ce qu'il montre : le premier pas se complète sans y être.
    p.historique.precedent();
    let premier = completer_le_pas(&mut p, z.clone());
    p.historique.suivant();
    let second = completer_le_pas(&mut p, z.join("sous"));

    assert!(p.chemin_deplace(&a, &z));
    assert_eq!(p.historique.pas(), (&[premier, second][..], Some(1)));
}

#[test]
fn le_chemin_reel_pris_a_l_armement_garde_le_reste_du_lieu() {
    // Le dossier montré par `vue\a` est renommé, et `vue\b` est un autre dossier : sa surveillance,
    // en s'armant, y lit un autre chemin réel, et l'onglet prend celui du dossier renommé.
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["reel", "vue"], &[]);
    remplir(&tmp.path().join("reel"), &["a"], &[]);
    remplir(&tmp.path().join("vue"), &["b"], &[]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join(r"reel\a")));
    attendre(&mut p, &rx);
    p.corriger_le_chemin(texte(&tmp.path().join("vue")).join("a"));

    fs::rename(tmp.path().join(r"reel\a"), tmp.path().join(r"reel\b")).unwrap();
    let reel = texte(&tmp.path().join(r"reel\b"));
    let attendu = completer_le_pas(&mut p, reel.clone());
    p.verifier_chemin();
    attendre_que(&mut p, &rx, |p| p.emplacement() == reel && !p.lit_encore());
    assert_eq!(p.historique.actuel(), Some(&attendu));
}
