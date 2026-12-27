//! Un partage qui ne répond plus (R2224), et la surveillance qui y retient les parents.

use std::rc::Rc;

use recif_core::groupes::Jour;

use super::*;
use crate::exterieur::Muet;
use crate::jour;
use crate::panneau::muet::Gardee;

/// Le fictif de cet essai, et l'heure fixée à 14:32.
fn fictif(racine: &Path) -> Rc<Fictif> {
    let fictif = Rc::new(Fictif::dans(racine.to_path_buf()));
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    jour::fixer(Jour {
        annee: 2026,
        mois: 5,
        jour: 4,
    });
    fictif
}

#[test]
fn un_partage_muet_garde_sa_liste() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["d"], &["a.txt", "b.txt"]);
    let dossier = texte(tmp.path());
    let fictif = fictif(&dossier);
    let (mut p, rx) = panneau();
    p.aller(&dossier);
    attendre(&mut p, &rx);
    assert_eq!(p.gardee(), None);
    p.choisir(|s, entrees| s.cliquer(entrees, 1, Modificateurs::default()));

    fictif
        .muet
        .replace(Some(Muet::sans_reponse(dossier.clone())));
    p.actualiser();
    attendre(&mut p, &rx);
    assert_eq!(
        p.gardee(),
        Some(Gardee {
            lu_a: Some("14:32")
        })
    );
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["d", "a.txt", "b.txt"]);
    assert_eq!(p.contenu().selection.bilan().0, 1, "le choix reste");
    assert!(!p.lit_encore());

    // Il répond de nouveau.
    fictif.muet.take();
    remplir(&dossier, &[], &["c.txt"]);
    p.actualiser();
    attendre(&mut p, &rx);
    assert_eq!(p.gardee(), None);
    assert_eq!(noms(&p), ["d", "a.txt", "b.txt", "c.txt"]);
}

#[test]
fn un_partage_muet_jamais_lu_le_dit_a_la_place_de_la_liste() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["muet"], &["a.txt"]);
    let dossier = texte(tmp.path());
    let muet = dossier.join("muet");
    let fictif = fictif(&dossier);
    fictif.muet.replace(Some(Muet::sans_reponse(muet.clone())));
    let (mut p, rx) = panneau();
    p.aller(&dossier);
    attendre(&mut p, &rx);
    // Ce qui s'est lu du dossier d'avant n'est pas à lui.
    p.aller(&muet);
    attendre(&mut p, &rx);
    assert_eq!(p.erreur, Some(ErreurListe::NeRepondPas));
    assert_eq!((p.gardee(), noms(&p).len()), (None, 0));
}

#[test]
fn une_premiere_lecture_interrompue_garde_son_debut() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    let generation = p.generation;
    loop {
        match rx.recv_timeout(Duration::from_secs(30)).unwrap() {
            Lecture::Fin { .. } => break,
            autre => p.recevoir(autre),
        };
    }
    p.recevoir(Lecture::Fin {
        generation,
        resultat: Err(ErreurListe::NeRepondPas),
        bilan: None,
    });
    assert_eq!(p.gardee(), Some(Gardee { lu_a: None }));
    assert_eq!(noms(&p), ["a.txt"]);
    assert!(
        !p.est_lu(),
        "la comparaison ne la prend pas pour tout le dossier"
    );
}

/// Reçoit la fin de la lecture ; la surveillance retient les parents si `retient`.
fn attendre_surveille(p: &mut Panneau, rx: &Receiver<Lecture>, retient: bool) {
    loop {
        let mut lecture = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        if let (Lecture::Surveillance { garde, .. }, true) = (&mut lecture, retient) {
            garde.retenir_les_parents();
        }
        let fin = matches!(lecture, Lecture::Fin { .. });
        p.recevoir(lecture);
        if fin {
            return;
        }
    }
}

#[test]
fn un_onglet_cache_ne_retient_pas_les_parents() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre_surveille(&mut p, &rx, true);
    assert!(p.surveille());
    p.se_montrer(false);
    assert!(!p.surveille(), "lâchée avec l'onglet");
    assert_eq!(noms(&p), ["a.txt"]);

    remplir(tmp.path(), &[], &["b.txt"]);
    p.se_montrer(true);
    attendre_surveille(&mut p, &rx, true);
    assert!(p.surveille());
    assert_eq!(noms(&p), ["a.txt", "b.txt"], "ce qui a changé entre-temps");

    // Caché pendant sa lecture : lâchée dès qu'elle arrive.
    p.actualiser();
    p.se_montrer(false);
    attendre_surveille(&mut p, &rx, true);
    assert!(!p.surveille());
}

#[test]
fn un_onglet_cache_garde_une_surveillance_qui_ne_retient_rien() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre_surveille(&mut p, &rx, false);
    let generation = p.generation;
    p.se_montrer(false);
    p.se_montrer(true);
    assert!(p.surveille());
    assert_eq!(p.generation, generation, "rien ne se relit");
}

/// Une salve arrive, et le partage se tait avant d'en dire les éléments.
#[test]
fn un_silence_pendant_une_salve_n_enleve_aucune_ligne() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt"]);
    let dossier = texte(tmp.path());
    let fictif = fictif(&dossier);
    let (mut p, rx) = panneau();
    p.aller(&dossier);
    attendre(&mut p, &rx);

    let salve = |p: &Panneau, changements| Lecture::Changements {
        generation: p.suivi.generation(),
        changements,
        lus: HashMap::new(),
    };
    fictif
        .muet
        .replace(Some(Muet::sans_reponse(dossier.clone())));
    let muette = salve(
        &p,
        vec![Changement::Modifie("a.txt".into()), Changement::ARelire],
    );
    p.recevoir(muette);
    assert_eq!(noms(&p), ["a.txt", "b.txt"]);
    attendre(&mut p, &rx);
    assert!(p.gardee().is_some());
    assert_eq!(noms(&p), ["a.txt", "b.txt"]);

    // La salve suivante dit qu'il parle de nouveau, pas ce qu'elle a manqué.
    fictif.muet.take();
    fs::write(dossier.join("c.txt"), b"x").unwrap();
    let suivante = salve(&p, vec![Changement::Modifie("a.txt".into())]);
    p.recevoir(suivante);
    assert_eq!(noms(&p), ["a.txt", "b.txt"]);
    attendre(&mut p, &rx);
    assert_eq!(p.gardee(), None);
    assert_eq!(noms(&p), ["a.txt", "b.txt", "c.txt"]);
}

#[test]
fn une_liste_gardee_ne_recoit_ni_ne_se_renomme_ni_ne_se_compare() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["d"], &["a.txt"]);
    let dossier = texte(tmp.path());
    let fictif = fictif(&dossier);
    let (mut p, rx) = panneau();
    p.aller(&dossier);
    attendre(&mut p, &rx);
    assert!(p.peut_recevoir() && p.arrivee(Some(0)).is_some());
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));
    assert!(p.commencer_renommage().is_some());

    fictif
        .muet
        .replace(Some(Muet::sans_reponse(dossier.clone())));
    p.relire();
    attendre(&mut p, &rx);
    assert_eq!(p.renommage(), None);
    assert!(!p.peut_recevoir());
    assert_eq!((p.arrivee(None), p.arrivee(Some(0))), (None, None));
    assert_eq!(p.dossier_entier(), None);

    // Caché, l'onglet attend d'être montré.
    fictif.muet.take();
    p.se_montrer(false);
    p.reessayer();
    assert!(!p.lit_encore());
    p.se_montrer(true);
    attendre(&mut p, &rx);
    assert!(p.gardee().is_none() && p.peut_recevoir());
}
