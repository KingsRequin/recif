//! Maj+Suppr, la boîte de confirmation ouverte : ce qui finit avant la réponse compte comme si l'ordre
//! était parti au geste (R725). Sur de vrais fichiers factices, dont le contenu est lu à la fin.

use super::enchainees::{Tenu, abandons, tenu};
use super::*;

/// La boîte s'ouvre sur `cible`.
fn ouvrir(e: &mut Tenu, cible: &Path) -> u64 {
    (e.t.chantier()).reserver_la_suppression(FENETRE, vec![cible.to_owned()])
}

/// « Supprimer » ; rend les avis, tout fini.
fn confirmer(e: &mut Tenu, boite: u64) -> Vec<String> {
    let mut dits = avis(&e.t.chantier().confirmer_la_reserve(boite));
    dits.extend(e.finir());
    dits
}

/// `a\film.mkv` et le dossier `d`.
fn film() -> (Tenu, PathBuf, PathBuf) {
    let e = tenu();
    let film = e.t.fichier(r"a\film.mkv", "film");
    let d = e.t.dossier("d");
    (e, film, d)
}

#[test]
fn une_copie_arretee_boite_ouverte_garde_la_source() {
    let (mut e, film, d) = film();
    e.copier(&film, &d);
    let boite = ouvrir(&mut e, &film);
    e.t.chantier().arreter(1);
    e.la_premiere();
    assert!(!e.t.chantier().occupe(), "plus rien ne tourne");
    let dits = confirmer(&mut e, boite);
    assert_eq!(e.lire(r"a\film.mkv"), "film", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn une_copie_reussie_boite_ouverte_laisse_supprimer() {
    let (mut e, film, d) = film();
    e.copier(&film, &d);
    let boite = ouvrir(&mut e, &film);
    e.la_premiere();
    let dits = confirmer(&mut e, boite);
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert!(!film.exists());
    assert_eq!(e.lire(r"d\film.mkv"), "film");
}

#[test]
fn confirmee_pendant_la_copie_elle_l_attend() {
    for arretee in [true, false] {
        let (mut e, film, d) = film();
        e.copier(&film, &d);
        let boite = ouvrir(&mut e, &film);
        assert!(avis(&e.t.chantier().confirmer_la_reserve(boite)).is_empty());
        assert_eq!(e.parties(), 1, "la copie seule");
        if arretee {
            e.t.chantier().arreter(1);
        }
        let dits = e.finir();
        assert_eq!(film.exists(), arretee, "{dits:?}");
        assert_eq!(abandons(&dits), usize::from(arretee), "{dits:?}");
    }
}

#[test]
fn ce_qui_arrive_dans_la_cible_boite_ouverte_est_garde() {
    // L'envoi part avant la boîte, ou d'une autre fenêtre pendant qu'elle est ouverte.
    for avant in [true, false] {
        let (mut e, film, d) = film();
        if avant {
            e.deplacer(&film, &d);
        }
        let boite = ouvrir(&mut e, &d);
        if !avant {
            e.deplacer(&film, &d);
            assert_eq!(e.parties(), 1, "la boîte ne la retient pas");
        }
        e.la_premiere();
        let dits = confirmer(&mut e, boite);
        assert_eq!(e.lire(r"d\film.mkv"), "film", "{dits:?}");
        assert_eq!(abandons(&dits), 1, "{dits:?}");
    }
}

#[test]
fn un_collage_rate_boite_ouverte_garde_la_source() {
    let (mut e, film, d) = film();
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let _ = e.t.chantier().couper(FENETRE, vec![film.clone()]);
    let _ = e.t.chantier().coller(FENETRE, d);
    let boite = ouvrir(&mut e, &film);
    *e.t.banc.fictif.panne.borrow_mut() = Some(ErreurPressePapiers::Occupe);
    e.t.banc.fictif.finir_les_lectures();
    let _ = e.t.banc.au_repos();
    let dits = confirmer(&mut e, boite);
    assert_eq!(e.lire(r"a\film.mkv"), "film", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn un_collage_demande_boite_ouverte_puis_rate_garde_la_source() {
    let (mut e, film, d) = film();
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let _ = e.t.chantier().couper(FENETRE, vec![film.clone()]);
    let boite = ouvrir(&mut e, &film);
    let _ = e.t.chantier().coller(FENETRE, d);
    *e.t.banc.fictif.panne.borrow_mut() = Some(ErreurPressePapiers::Occupe);
    e.t.banc.fictif.finir_les_lectures();
    let _ = e.t.banc.au_repos();
    let dits = confirmer(&mut e, boite);
    assert_eq!(e.lire(r"a\film.mkv"), "film", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn un_collage_sans_rapport_demande_boite_ouverte_ne_change_rien() {
    let (mut e, film, d) = film();
    let autre = e.t.fichier(r"a\autre.txt", "autre");
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let _ = e.t.chantier().copier(FENETRE, vec![autre]);
    let boite = ouvrir(&mut e, &film);
    let _ = e.t.chantier().coller(FENETRE, d);
    e.t.banc.fictif.finir_les_lectures();
    let _ = e.t.banc.deja_la();
    e.t.chantier().arreter(2);
    e.la_premiere();
    let dits = confirmer(&mut e, boite);
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert!(!film.exists());
}

#[test]
fn un_collage_sans_rapport_boite_ouverte_ne_change_rien() {
    let (mut e, film, d) = film();
    let autre = e.t.fichier(r"a\autre.txt", "autre");
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let _ = e.t.chantier().copier(FENETRE, vec![autre]);
    let _ = e.t.chantier().coller(FENETRE, d);
    let boite = ouvrir(&mut e, &film);
    e.t.banc.fictif.finir_les_lectures();
    let _ = e.t.banc.deja_la();
    e.t.chantier().arreter(1);
    e.la_premiere();
    let dits = confirmer(&mut e, boite);
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert!(!film.exists());
}

#[test]
fn une_cible_remplacee_boite_ouverte_est_gardee() {
    // La copie a tout fait, mais un autre programme a mis un autre fichier sous le même nom.
    let (mut e, film, d) = film();
    e.copier(&film, &d);
    let boite = ouvrir(&mut e, &film);
    e.la_premiere();
    fs::rename(&film, e.t.chemin(r"a\parti.mkv")).unwrap();
    e.t.fichier(r"a\film.mkv", "autre");
    let dits = confirmer(&mut e, boite);
    assert_eq!(e.lire(r"a\film.mkv"), "autre", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn sans_operation_liee_une_cible_remplacee_est_gardee() {
    // Le fichier, puis le dossier qui le porte : la liste relue montre le même nom, et la boîte reste.
    for remplace in [r"a\film.mkv", "a"] {
        let (mut e, film, _) = film();
        let boite = ouvrir(&mut e, &film);
        fs::rename(e.t.chemin(remplace), e.t.chemin("parti")).unwrap();
        e.t.fichier(r"a\film.mkv", "autre");
        let dits = confirmer(&mut e, boite);
        assert_eq!(e.lire(r"a\film.mkv"), "autre", "{remplace} : {dits:?}");
        assert_eq!(abandons(&dits), 1, "{remplace} : {dits:?}");
    }
}

#[test]
fn sans_operation_liee_elle_attend_ses_temoins() {
    let (mut e, film, _) = film();
    e.t.banc.fictif.retenir_les_temoins.set(true);
    let boite = ouvrir(&mut e, &film);
    let _ = e.t.chantier().confirmer_la_reserve(boite);
    assert_eq!(e.parties(), 0, "sans témoins, rien ne part");
    e.t.banc.fictif.finir_les_temoins();
    let dits = e.finir();
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert!(!film.exists());
}

#[test]
fn renommee_boite_ouverte_la_cible_est_suivie() {
    let (mut e, film, _) = film();
    e.renommer(&film, "cinéma.mkv");
    let boite = ouvrir(&mut e, &film);
    e.la_premiere();
    let dits = confirmer(&mut e, boite);
    assert_eq!(dits, ["1 élément supprimé définitivement."]);
    assert!(noms(&e.t.chemin("a")).is_empty());
}

#[test]
fn ses_temoins_reviennent_apres_la_reponse() {
    let (mut e, film, d) = film();
    e.t.banc.fictif.retenir_les_temoins.set(true);
    e.copier(&film, &d);
    let boite = ouvrir(&mut e, &film);
    e.la_premiere();
    let _ = e.t.chantier().confirmer_la_reserve(boite);
    let _ = e.t.banc.deja_la();
    assert_eq!(e.parties(), 0, "sans témoins, rien ne part");
    e.t.banc.fictif.finir_les_temoins();
    let _ = e.t.banc.deja_la();
    assert_eq!(e.parties(), 1);
    e.finir();
    assert!(!film.exists());
}

#[test]
fn une_boite_ouverte_ne_retient_rien() {
    let (mut e, film, d) = film();
    let autre = e.t.fichier(r"a\autre.txt", "autre");
    e.copier(&film, &d);
    let boite = ouvrir(&mut e, &film);
    // Rien ne l'attend, pas même ce qui touche à sa cible.
    e.copier(&autre, &d);
    e.copier(&film, &e.t.dossier("e"));
    assert_eq!(e.parties(), 3);
    e.finir();
    assert!(
        !e.t.chantier().occupe(),
        "l'arrêt et Ctrl+Z ne l'attendent pas"
    );
    assert!(e.t.chantier().libelles_en_cours().is_empty());
    // « Annuler » : rien n'est supprimé, et la réponse ne vaut plus.
    e.t.chantier().rendre_la_reserve(boite);
    assert!(confirmer(&mut e, boite).is_empty());
    assert_eq!(e.lire(r"a\film.mkv"), "film");
}

#[test]
fn sans_operation_liee_elle_part_a_la_reponse() {
    let (mut e, film, _) = film();
    let boite = ouvrir(&mut e, &film);
    let _ = e.t.banc.deja_la();
    let _ = e.t.chantier().confirmer_la_reserve(boite);
    assert_eq!(e.parties(), 1);
    e.finir();
    assert!(!film.exists());
}
