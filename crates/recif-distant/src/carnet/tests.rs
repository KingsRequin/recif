use recif_core::distant::{Alias, NomDistant, nom_provisoire};

use super::*;

fn hote(alias: &str) -> Hote {
    Hote::Serveur(Alias::new(alias).unwrap())
}

fn chemin(dossier: &str, marque: u64) -> CheminDistant {
    let dossier = CheminDistant::new(dossier).unwrap();
    dossier.joindre(&nom_provisoire(marque))
}

#[test]
fn une_note_vit_tant_que_le_provisoire_est_la() {
    let ici = tempfile::tempdir().unwrap();
    let fichier = ici.path().join("ailleurs.json");
    let carnet = || Arc::new(Carnet::nouveau(fichier.clone()));
    let (a, b, d) = (
        chemin("/d", 1),
        chemin("/d", 2),
        CheminDistant::new("/d").unwrap(),
    );

    let premier = carnet();
    let mut suivi = Suivi::nouveau(premier.clone(), hote("alpha"));
    // Rien à noter : aucun fichier.
    suivi.rayer(&a);
    assert!(!fichier.exists());
    suivi.noter(&a);
    suivi.noter(&b);
    // Déjà sur le disque, avant tout envoi : un autre Récif les lirait.
    let suivant = carnet();
    let autre = Suivi::nouveau(suivant, hote("alpha"));
    assert_eq!(autre.laisses(&d), [a.clone(), b.clone()]);
    // En cours : personne d'autre n'y touche.
    let voisin = Suivi::nouveau(premier.clone(), hote("alpha"));
    assert!(voisin.laisses(&d).is_empty());

    suivi.rayer(&a);
    drop(suivi);
    assert_eq!(voisin.laisses(&d), std::slice::from_ref(&b));
    // Ni un autre hôte, ni un autre dossier.
    let ailleurs = Suivi::nouveau(premier.clone(), hote("beta"));
    assert!(ailleurs.laisses(&d).is_empty());
    assert!(voisin.laisses(&CheminDistant::racine()).is_empty());

    let mut voisin = voisin;
    voisin.rayer(&b);
    assert!(!fichier.exists());
}

#[test]
fn un_carnet_abime_est_mis_de_cote() {
    let ici = tempfile::tempdir().unwrap();
    let fichier = ici.path().join("ailleurs.json");
    fs::write(&fichier, "pas du json").unwrap();
    let mut suivi = Suivi::nouveau(Arc::new(Carnet::nouveau(fichier.clone())), hote("alpha"));
    let a = chemin("/d", 1);
    suivi.noter(&a);
    let copie = fs::read_to_string(ici.path().join("ailleurs.json.bak")).unwrap();
    assert_eq!(copie, "pas du json");
    assert!(fs::read_to_string(&fichier).unwrap().contains("alpha"));
}

/// Retouché à la main, le carnet ne fait effacer que des provisoires.
#[test]
fn un_nom_ordinaire_au_carnet_ne_compte_pas() {
    let ici = tempfile::tempdir().unwrap();
    let fichier = ici.path().join("ailleurs.json");
    let nom = NomDistant::new("photo.jpg").unwrap();
    let dossier = CheminDistant::new("/d").unwrap();
    let lieu = LieuDistant {
        hote: hote("alpha"),
        chemin: dossier.joindre(&nom),
    };
    ecrire_json(&fichier, &vec![lieu]).unwrap();
    let suivi = Suivi::nouveau(Arc::new(Carnet::nouveau(fichier)), hote("alpha"));
    assert!(suivi.laisses(&dossier).is_empty());
}

/// Sans carnet, rien ne se note : c'est le cas des essais, et d'un compte sans dossier de données.
#[test]
fn sans_carnet_rien_ne_se_note() {
    let mut suivi = Suivi::default();
    suivi.noter(&chemin("/d", 1));
    assert!(suivi.laisses(&CheminDistant::new("/d").unwrap()).is_empty());
}

/// Plusieurs d'un coup : le même carnet que l'un après l'autre.
#[test]
fn plusieurs_se_notent_et_se_rayent_ensemble() {
    let ici = tempfile::tempdir().unwrap();
    let fichier = ici.path().join("ailleurs.json");
    let mut suivi = Suivi::nouveau(Arc::new(Carnet::nouveau(fichier.clone())), hote("alpha"));
    let tous: Vec<_> = (0..5).map(|marque| chemin("/d", marque)).collect();
    suivi.noter_tous(&tous);
    let relire = || {
        let carnet = Arc::new(Carnet::nouveau(fichier.clone()));
        Suivi::nouveau(carnet, hote("alpha")).laisses(&CheminDistant::new("/d").unwrap())
    };
    assert_eq!(relire(), tous);
    suivi.rayer_tous(&tous[1..]);
    assert_eq!(relire(), tous[..1]);
    suivi.rayer_tous(&tous);
    assert!(!fichier.exists());
}
