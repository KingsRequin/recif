//! Un son joué par mpv, vers `ao=null`.

use super::*;

/// Il se renomme et se supprime pendant qu'il joue, joue jusqu'au bout, et repart du début.
#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_un_son_joue_se_renomme_se_supprime_et_repart() {
    use EvenementLecteur::*;
    let dossier = tempfile::tempdir().unwrap();
    let son = dossier.path().join("été.mp3");
    fs::copy(media("chanson.mp3"), &son).unwrap();
    let (lecteur, recus) = lecteur(None);
    lecteur.charger(&son, 1);
    lecteur.son(true);
    let avance = |e| matches!(e, Position { secondes, .. } if secondes > 0.0);
    attendre(&recus, 1, "la lecture", avance);
    assert_eq!(lue(&lecteur, c"mute").as_deref(), Some("no"));
    let renomme = dossier.path().join("renommé.mp3");
    fs::rename(&son, &renomme).expect("il se renomme");
    fs::remove_file(&renomme).expect("il se supprime");
    lecteur.chercher(3.5);
    attendre(&recus, 1, "Fin", |e| e == Fin);
    lecteur.chercher(0.0);
    lecteur.pause(false);
    let debut = |e| matches!(e, Position { secondes, .. } if secondes > 0.0 && secondes < 2.0);
    attendre(&recus, 1, "le début, à nouveau", debut);
    drop(lecteur);
    dossier.close().expect("mpv lâché, le dossier part");
}
