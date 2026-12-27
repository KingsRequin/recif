//! `jeux.json`, d'un lancement à l'autre.

use std::fs;

use super::*;

#[test]
fn une_premiere_reponse_ne_s_ecrit_pas() {
    let b = Banc::nouveau();
    charger(Some(b.fichier()), true);
    b.poser(&["1"]);
    b.demander(Toujours).unwrap();
    b.tourner();
    b.fictif.jeux.retenir.set(true);
    b.demander(Toujours).unwrap();
    b.tarder(&["9"]);
    assert_eq!(ids(), ["1", "9"]);
    // Récif s'arrête là : la recherche ne finira pas.
    lacher();
    charger(Some(b.fichier()), true);
    assert_eq!(presences(), [("1".to_owned(), Presence::Presente)]);
}

#[test]
fn le_releve_se_retrouve_au_lancement_suivant_et_se_refait() {
    let b = Banc::nouveau();
    charger(Some(b.fichier()), true);
    b.poser(&["1"]);
    b.demander(SiVieux).unwrap();
    b.tourner();
    let avant = avec(Releve::clone);
    lacher();
    assert!(ids().is_empty());
    charger(Some(b.fichier()), true);
    assert_eq!(avec(Releve::clone), avant);
    assert!(est_vieux(), "fait par une autre session");
}

#[test]
fn un_fichier_abime_se_refait_sans_copie() {
    let b = Banc::nouveau();
    fs::write(b.fichier(), "\0\0\0").unwrap();
    charger(Some(b.fichier()), true);
    assert!(ids().is_empty());
    b.poser(&["1"]);
    b.demander(SiVieux).unwrap();
    b.tourner();
    lacher();
    charger(Some(b.fichier()), true);
    assert_eq!(ids(), ["1"]);
    assert_eq!(fs::read_dir(b.dossier.path()).unwrap().count(), 1);
}

#[test]
fn une_instance_d_essai_n_ecrit_rien() {
    let b = Banc::nouveau();
    charger(Some(b.fichier()), false);
    b.poser(&["1"]);
    b.demander(SiVieux).unwrap();
    b.tourner();
    lacher();
    assert!(!b.fichier().exists());
}
