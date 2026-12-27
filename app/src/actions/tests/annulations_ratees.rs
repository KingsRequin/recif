//! Un Ctrl+Z qui ne ramène rien : il se retente une fois, puis laisse la place aux annulations plus
//! anciennes.

use super::enchainees::verrou;
use super::*;

const COPIE: &str = "la copie de 1 élément";
const SUPPRESSION: &str = "la suppression de 1 élément";
const ABSENT: &str = "« x » : Le périphérique n'est pas prêt.";
const RATE: &str = "1 élément n'a pas pu être annulé : « x » : Le périphérique n'est pas prêt.";
const ABANDON: &str = "Cette annulation est abandonnée.";

/// Une suppression, puis une copie de `x` vers une clé.
fn copie_sur_une_cle() -> Banc {
    let mut b = simule();
    let vieux = vec![PathBuf::from(r"C:\d\vieux.txt")];
    let _ = b.chantier.supprimer(FENETRE, vieux, false);
    b.au_repos();
    let cle = PathBuf::from(r"C:\cle");
    let envoi = depot(vec![PathBuf::from(r"C:\a\x")], cle, EffetsDepot::COPIE);
    let _ = b.chantier.deposer(envoi);
    b.au_repos();
    assert_eq!(b.chantier.annulable().as_deref(), Some(COPIE));
    b
}

/// La copie est encore toute sur la clé.
fn encore_la() -> Bilan {
    Bilan {
        restes: vec![PathBuf::from(r"C:\cle\x")],
        ..Bilan::default()
    }
}

fn echec() -> Bilan {
    Bilan {
        erreurs: vec![ABSENT.to_owned()],
        ..encore_la()
    }
}

fn arret() -> Bilan {
    Bilan {
        annulee: true,
        ..encore_la()
    }
}

/// Ctrl+Z, qui finit sur `bilan` : son avis, et ce que le Ctrl+Z suivant défera.
fn ctrl_z(b: &mut Banc, bilan: Bilan) -> (String, Option<String>) {
    b.fictif.bilans.borrow_mut().push_back(bilan);
    let _ = b.chantier.annuler(FENETRE);
    let dit = avis(&b.au_repos()).concat();
    (dit, b.chantier.annulable())
}

fn et(dit: &str, reste: &str) -> (String, Option<String>) {
    (dit.to_owned(), Some(reste.to_owned()))
}

#[test]
fn un_disque_absent_ne_bloque_pas_les_annulations_plus_anciennes() {
    let mut b = copie_sur_une_cle();
    assert_eq!(ctrl_z(&mut b, echec()), et(RATE, COPIE));
    let abandon = format!("{RATE} {ABANDON}");
    assert_eq!(ctrl_z(&mut b, echec()), et(&abandon, SUPPRESSION));
    let _ = b.chantier.annuler(FENETRE);
    let annule = format!("Annulé : {SUPPRESSION}.");
    assert_eq!(avis(&b.au_repos()), [annule]);
    assert_eq!(b.chantier.annulable(), None);
}

#[test]
fn un_ctrl_z_ignore_deux_fois_est_abandonne() {
    let mut b = copie_sur_une_cle();
    let ignore = || Bilan {
        sautes: 1,
        ..encore_la()
    };
    let reprend = "Tout n'est pas annulé : Ctrl+Z reprend le reste.";
    assert_eq!(ctrl_z(&mut b, ignore()), et(reprend, COPIE));
    let abandon = format!("Rien n'a été annulé. {ABANDON}");
    assert_eq!(ctrl_z(&mut b, ignore()), et(&abandon, SUPPRESSION));
}

#[test]
fn un_progres_redonne_un_essai() {
    let mut b = copie_sur_une_cle();
    let avance = || Bilan {
        avance: true,
        ..echec()
    };
    assert_eq!(ctrl_z(&mut b, echec()).1.as_deref(), Some(COPIE));
    assert_eq!(ctrl_z(&mut b, avance()), et(RATE, COPIE));
    assert_eq!(ctrl_z(&mut b, echec()), et(RATE, COPIE));
    assert_eq!(ctrl_z(&mut b, echec()).1.as_deref(), Some(SUPPRESSION));
}

#[test]
fn des_arrets_repetes_ne_perdent_jamais_l_annulation() {
    let mut b = copie_sur_une_cle();
    for _ in 0..5 {
        assert_eq!(ctrl_z(&mut b, arret()).1.as_deref(), Some(COPIE));
    }
    // Même après un échec : un arrêt n'est ni un second échec, ni un progrès.
    assert_eq!(ctrl_z(&mut b, echec()).1.as_deref(), Some(COPIE));
    for _ in 0..5 {
        assert_eq!(ctrl_z(&mut b, arret()).1.as_deref(), Some(COPIE));
    }
    assert_eq!(ctrl_z(&mut b, echec()).1.as_deref(), Some(SUPPRESSION));
}

#[test]
fn un_ctrl_z_qui_ne_commence_pas_deux_fois_est_abandonne() {
    let mut b = copie_sur_une_cle();
    b.fictif.refuser.set(true);
    let refus = "L'opération n'a pas pu commencer (fil d'opération refusé (essai)).";
    let mut essayer = || {
        let _ = b.chantier.annuler(FENETRE);
        let dit = avis(&b.au_repos()).concat();
        (dit, b.chantier.annulable())
    };
    assert_eq!(essayer(), et(refus, COPIE));
    assert_eq!(essayer(), et(&format!("{refus} {ABANDON}"), SUPPRESSION));
}

/// `x` et `y` déplacés de `a` vers `b`, après une création dans `c` ; `y` est tenu.
fn deplaces_dont_un_tenu() -> (SurDisque, fs::File) {
    let mut t = sur_disque();
    let sources = vec![t.fichier(r"a\x.txt", "x"), t.fichier(r"a\y.txt", "y")];
    let c = t.dossier("c");
    let _ = t
        .chantier()
        .creer(FENETRE, c, Genre::Dossier, "Neuf".into());
    t.banc.au_repos();
    let envoi = depot(sources, t.dossier("b"), EffetsDepot::DEPLACEMENT);
    let _ = t.chantier().deposer(envoi);
    t.banc.au_repos();
    let tenu = verrou(&t.chemin(r"b\y.txt"));
    (t, tenu)
}

fn annuler(t: &mut SurDisque) -> String {
    let _ = t.chantier().annuler(FENETRE);
    avis(&t.banc.au_repos()).concat()
}

#[test]
fn un_fichier_verrouille_puis_libere_revient() {
    let (mut t, tenu) = deplaces_dont_un_tenu();
    // `x` revient : un progrès. `y` a donc encore deux essais.
    for _ in 0..2 {
        let dit = annuler(&mut t);
        assert!(dit.starts_with("1 élément n'a pas pu être annulé"), "{dit}");
        assert!(!dit.contains(ABANDON), "{dit}");
        assert_eq!(noms(&t.chemin("a")), ensemble(["x.txt"]));
    }
    drop(tenu);
    assert_eq!(annuler(&mut t), "Annulé : le déplacement de 1 élément.");
    assert_eq!(noms(&t.chemin("a")), ensemble(["x.txt", "y.txt"]));
}

#[test]
fn un_fichier_toujours_verrouille_laisse_annuler_ce_qui_precede() {
    let (mut t, tenu) = deplaces_dont_un_tenu();
    annuler(&mut t);
    annuler(&mut t);
    let dit = annuler(&mut t);
    assert!(dit.ends_with(ABANDON), "{dit}");
    assert_eq!(noms(&t.chemin("c")), ensemble(["Neuf"]));
    annuler(&mut t);
    assert!(noms(&t.chemin("c")).is_empty(), "la création est défaite");
    drop(tenu);
    assert_eq!(noms(&t.chemin("b")), ensemble(["y.txt"]), "y n'a pas bougé");
}

#[test]
fn un_dossier_renomme_dont_le_nom_est_repris_reste_ou_il_est() {
    let mut t = sur_disque();
    t.fichier(r"Photos\ancienne.jpg", "ancienne");
    let photos = t.chemin("Photos");
    let _ = (t.chantier()).renommer(FENETRE, photos, "Photos 2025".into());
    t.banc.au_repos();
    t.fichier(r"Photos\neuve.jpg", "neuve");
    let dit = format!(
        "1 élément n'a pas pu être annulé : un autre {} a pris sa place, {} reste où il est.",
        citer("Photos"),
        citer("Photos 2025")
    );
    assert_eq!(annuler(&mut t), dit);
    assert_eq!(annuler(&mut t), format!("{dit} {ABANDON}"));
    assert_eq!(noms(&t.chemin("Photos")), ensemble(["neuve.jpg"]));
    assert_eq!(noms(&t.chemin("Photos 2025")), ensemble(["ancienne.jpg"]));
}
