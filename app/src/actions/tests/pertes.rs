//! Une suppression qui a dû attendre ne part que si tout s'est passé comme prévu (R685) : ce qu'elle
//! attendait a tout fait, n'a rien mis chez elle, et ses cibles sont encore les mêmes éléments. Sur de
//! vrais fichiers factices, dont le contenu est lu à la fin.

use super::enchainees::{Tenu, abandons, tenu, verrou};
use super::*;

/// F8 de `x.txt` et `y.txt` vers `b`, fini ; puis Ctrl+Z, tenu.
fn deplaces_puis_ctrl_z() -> (Tenu, PathBuf) {
    let mut e = tenu();
    e.t.banc.fictif.retenir.set(false);
    let sources = vec![e.t.fichier(r"a\x.txt", "x"), e.t.fichier(r"a\y.txt", "y")];
    let b = e.t.dossier("b");
    let envoi = depot(sources, b.clone(), EffetsDepot::DEPLACEMENT);
    let _ = e.t.chantier().deposer(envoi);
    e.finir();
    assert_eq!(noms(&b), ensemble(["x.txt", "y.txt"]));
    e.t.banc.fictif.retenir.set(true);
    let _ = e.t.chantier().annuler(FENETRE);
    assert_eq!(e.parties(), 1, "le retour, tenu");
    (e, b)
}

/// Les contenus des fichiers de `a` et de `b`.
fn contenus(e: &Tenu) -> BTreeSet<String> {
    let dossiers = [e.t.chemin("a"), e.t.chemin("b")].into_iter();
    dossiers
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .map(|f| fs::read_to_string(f.unwrap().path()).unwrap())
        .collect()
}

fn deux(a: &str, b: &str) -> BTreeSet<String> {
    [a, b].map(String::from).into()
}

// --- 1. Ctrl+Z qui ne ramène pas tout ---

#[test]
fn un_ctrl_z_arrete_retient_la_suppression_du_dossier() {
    for definitif in [true, false] {
        let (mut e, b) = deplaces_puis_ctrl_z();
        e.supprimer(&b, definitif);
        e.t.chantier().arreter(2);
        let dits = e.finir();
        assert_eq!(contenus(&e), deux("x", "y"), "{dits:?}");
        assert_eq!(abandons(&dits), 1, "{dits:?}");
    }
}

#[test]
fn un_ctrl_z_qui_laisse_un_fichier_retient_la_suppression_du_dossier() {
    let (mut e, b) = deplaces_puis_ctrl_z();
    let tenue = verrou(&b.join("y.txt"));
    e.supprimer(&b, true);
    let mut dits = e.la_premiere();
    drop(tenue);
    dits.extend(e.finir());
    assert_eq!(contenus(&e), deux("x", "y"), "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn un_ctrl_z_qui_a_tout_ramene_laisse_partir_la_suppression() {
    let (mut e, b) = deplaces_puis_ctrl_z();
    e.supprimer(&b, true);
    let dits = e.finir();
    assert_eq!(abandons(&dits), 0, "{dits:?}");
    assert!(!b.exists());
    assert_eq!(contenus(&e), deux("x", "y"));
}

#[test]
fn chaque_inverse_arrete_retient_la_suppression() {
    // Ctrl+Z d'une copie (corbeille), d'un renommage (déplacement), d'une mise à la corbeille
    // (restauration) : arrêté, ce qui l'attendait ne part pas.
    for cas in ["copie", "renommage", "corbeille"] {
        let mut e = tenu();
        e.t.banc.fictif.retenir.set(false);
        let x = e.t.fichier(r"a\x.txt", "x");
        let b = e.t.dossier("b");
        match cas {
            "copie" => e.copier(&x, &b),
            "renommage" => e.renommer(&x, "z.txt"),
            _ => e.supprimer(&x, false),
        }
        e.finir();
        e.t.banc.fictif.retenir.set(true);
        let _ = e.t.chantier().annuler(FENETRE);
        let cible = if cas == "copie" { b } else { e.t.chemin("a") };
        e.supprimer(&cible, true);
        e.t.chantier().arreter(2);
        let dits = e.finir();
        assert_eq!(abandons(&dits), 1, "{cas} : {dits:?}");
        assert!(cible.exists(), "{cas}");
    }
}

// --- 2. Un envoi qui met quelque chose dans la cible ---

#[test]
fn un_fichier_remplace_pendant_l_attente_n_est_pas_supprime() {
    for definitif in [true, false] {
        for effet in [EffetsDepot::DEPLACEMENT, EffetsDepot::COPIE] {
            let mut e = tenu();
            e.t.banc.fictif.remplacer.set(true);
            let sources = vec![
                e.t.fichier(r"a\gros", "gros"),
                e.t.fichier(r"a\x.txt", "nouveau"),
            ];
            let ancien = e.t.fichier(r"b\x.txt", "ancien");
            let envoi = depot(sources, e.t.chemin("b"), effet);
            let _ = e.t.chantier().deposer(envoi);
            // Demandée pendant que l'envoi est en cours.
            e.supprimer(&ancien, definitif);
            let dits = e.finir();
            assert_eq!(e.lire(r"b\x.txt"), "nouveau", "{dits:?}");
            assert_eq!(e.lire(r"b\gros"), "gros");
            assert_eq!(abandons(&dits), 1, "{dits:?}");
        }
    }
}

#[test]
fn un_remplacant_de_meme_date_et_de_meme_taille_n_est_pas_supprime() {
    // Rien ne le distingue de l'ancien, sauf l'envoi lui-même.
    let mut e = tenu();
    e.t.banc.fictif.remplacer.set(true);
    let nouveau = e.t.fichier(r"a\x.txt", "neuf");
    let ancien = e.t.fichier(r"b\x.txt", "vieu");
    let date = fs::metadata(&nouveau).unwrap().modified().unwrap();
    let ouvert = fs::File::options().write(true).open(&ancien).unwrap();
    ouvert.set_modified(date).unwrap();
    drop(ouvert);
    e.copier(&nouveau, &e.t.chemin("b"));
    e.supprimer(&ancien, true);
    let dits = e.finir();
    assert_eq!(e.lire(r"b\x.txt"), "neuf", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn le_dossier_qui_recoit_n_est_pas_supprime_avec_ce_qui_arrive() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let b = e.t.dossier("b");
    e.deplacer(&x, &b);
    e.supprimer(&b, true);
    let dits = e.finir();
    assert_eq!(e.lire(r"b\x.txt"), "x", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

// --- 3. Un collage qui n'aboutit pas ---

#[test]
fn un_collage_qui_n_aboutit_pas_retient_la_suppression() {
    for cas in ["occupé", "refusé", "vide"] {
        let mut e = tenu();
        e.t.banc.fictif.retenir_les_lectures.set(true);
        let x = e.t.fichier(r"a\x.txt", "x");
        let d = e.t.dossier("d");
        let _ = e.t.chantier().couper(FENETRE, vec![x.clone()]);
        // Coupé puis collé au même endroit : refusé.
        let ou = if cas == "refusé" { e.t.chemin("a") } else { d };
        let _ = e.t.chantier().coller(FENETRE, ou);
        e.supprimer(&x, true);
        match cas {
            "occupé" => *e.t.banc.fictif.panne.borrow_mut() = Some(ErreurPressePapiers::Occupe),
            "vide" => *e.t.banc.fictif.presse_papiers.borrow_mut() = None,
            _ => {}
        }
        e.t.banc.fictif.finir_les_lectures();
        let dits = e.finir();
        assert!(x.exists(), "{cas} : {dits:?}");
        assert_eq!(e.lire(r"a\x.txt"), "x");
        assert_eq!(abandons(&dits), 1, "{cas} : {dits:?}");
    }
}

#[test]
fn un_renommage_fini_pendant_la_lecture_est_suivi_par_le_collage() {
    let mut e = tenu();
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    let _ = e.t.chantier().copier(FENETRE, vec![x.clone()]);
    e.renommer(&x, "y.txt");
    e.renommer(&d, "e");
    let _ = e.t.chantier().coller(FENETRE, d);
    e.supprimer(&x, true);
    // Les deux renommages finissent avant la lecture.
    e.t.banc.fictif.finir();
    while !e.t.chantier().libelles_en_cours()[0].contains("suppression") {
        let nouvelle = e.t.banc.reception.recv_timeout(GARDE_FOU).unwrap();
        let _ = e.t.banc.chantier.recevoir(nouvelle);
    }
    e.t.banc.fictif.finir_les_lectures();
    let dits = e.finir();
    assert_eq!(e.lire(r"e\y.txt"), "x", "{dits:?}");
    assert!(noms(&e.t.chemin("a")).is_empty(), "{dits:?}");
    assert_eq!(noms(&e.t.racine), ensemble(["a", "e"]));
}

#[test]
fn tout_arreter_arrete_aussi_un_collage_en_lecture() {
    let mut e = tenu();
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    let _ = e.t.chantier().couper(FENETRE, vec![x]);
    let _ = e.t.chantier().coller(FENETRE, d.clone());
    e.t.chantier().tout_arreter();
    e.t.banc.fictif.finir_les_lectures();
    let dits = e.finir();
    assert!(noms(&d).is_empty(), "{dits:?}");
    assert_eq!(e.lire(r"a\x.txt"), "x");
}

// --- La cible n'est plus le même élément ---

#[test]
fn un_autre_programme_a_remplace_la_cible_pendant_l_attente() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.copier(&x, &d);
    e.supprimer(&x, true);
    e.la_premiere();
    // La copie est finie, la suppression partie mais tenue : un autre fichier prend le nom.
    assert_eq!(e.parties(), 1);
    fs::rename(&x, e.t.chemin(r"a\parti.txt")).unwrap();
    e.t.fichier(r"a\x.txt", "autre");
    let dits = e.finir();
    assert_eq!(e.lire(r"a\x.txt"), "autre", "{dits:?}");
    assert_eq!(e.lire(r"a\parti.txt"), "x");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn la_suppression_d_un_element_qui_n_est_pas_la_ne_guette_pas_son_nom() {
    // `y.txt` n'existe pas encore au moment du geste.
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    e.renommer(&x, "y.txt");
    e.supprimer(&e.t.chemin(r"a\y.txt"), true);
    let dits = e.finir();
    assert_eq!(e.lire(r"a\y.txt"), "x", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn une_suppression_sans_attente_part_tout_de_suite() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    e.supprimer(&x, true);
    assert_eq!(e.parties(), 1);
    e.finir();
    assert!(!x.exists());
}

// --- Les témoins reviennent en retard ---

#[test]
fn des_temoins_revenus_apres_la_fin_de_l_operation_attendue() {
    let mut e = tenu();
    e.t.banc.fictif.retenir_les_temoins.set(true);
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.copier(&x, &d);
    e.supprimer(&x, true);
    e.la_premiere();
    let _ = e.t.banc.deja_la();
    assert_eq!(e.parties(), 0, "la copie est finie, les témoins manquent");
    assert!(x.exists() && e.t.chantier().occupe());
    e.t.banc.fictif.finir_les_temoins();
    let _ = e.t.banc.deja_la();
    assert_eq!(e.parties(), 1);
    let dits = e.finir();
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert!(!x.exists());
    assert_eq!(e.lire(r"d\x.txt"), "x");
}

#[test]
fn arretee_pendant_qu_elle_attend_ses_temoins() {
    let mut e = tenu();
    e.t.banc.fictif.retenir_les_temoins.set(true);
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.copier(&x, &d);
    e.supprimer(&x, true);
    e.la_premiere();
    e.t.chantier().arreter(2);
    let dits = avis(&e.t.banc.au_repos());
    assert_eq!(dits, ["Suppression arrêtée : rien n'a été supprimé."]);
    // Revenus après la fin, ils ne font rien.
    e.t.banc.fictif.finir_les_temoins();
    assert!(avis(&e.t.banc.deja_la()).is_empty());
    assert_eq!(e.parties(), 0);
    assert!(x.exists() && !e.t.chantier().occupe());
}
