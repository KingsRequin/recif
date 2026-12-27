//! Agir sur des résultats : chaque cible se relit avant l'opération, à sa place dans l'ordre. Sur de vrais
//! fichiers factices, dont le contenu est lu à la fin.

use super::super::chantier::ARenommer;
use super::enchainees::{Tenu, abandons, tenu};
use super::*;

fn corbeille(cibles: &[&PathBuf]) -> Demande {
    Demande::Corbeille {
        cibles: cibles.iter().map(|&c| c.clone()).collect(),
    }
}

fn agir(e: &mut Tenu, demande: Demande) {
    assert!(avis(&e.t.chantier().agir_sur_des_resultats(FENETRE, demande)).is_empty());
}

/// Tout finit ; rend les suites.
fn suites(e: &mut Tenu) -> Vec<Suite> {
    e.t.banc.fictif.retenir.set(false);
    e.t.banc.fictif.finir();
    e.t.banc.au_repos()
}

fn disparus(suites: &[Suite]) -> Vec<PathBuf> {
    let disparus = suites.iter().filter_map(|s| match s {
        Suite::Disparus { chemins } => Some(chemins.clone()),
        _ => None,
    });
    disparus.flatten().collect()
}

fn renommer(e: &mut Tenu, chemin: &Path, nom: &str) {
    let voulu = ARenommer {
        origine: FENETRE.into(),
        chemin: chemin.to_owned(),
        nom: nom.into(),
        resultat: true,
    };
    let _ = e.t.chantier().renommer_l_element(voulu);
}

#[test]
fn une_cible_disparue_quitte_la_demande_et_l_avis_le_dit() {
    let mut e = tenu();
    let (a, b) = (e.t.fichier(r"a\x.txt", "a"), e.t.fichier(r"b\x.txt", "b"));
    fs::remove_file(&a).unwrap();
    agir(&mut e, corbeille(&[&a, &b]));
    let suites = suites(&mut e);
    assert_eq!(
        avis(&suites),
        ["1 élément mis à la corbeille. Ctrl+Z pour annuler. 1 élément n'existe plus."]
    );
    assert_eq!(disparus(&suites), [a, b.clone()], "l'absent, puis l'effacé");
    assert_eq!(e.t.dans_la_corbeille(), BTreeSet::from([b]));
}

#[test]
fn sans_aucune_cible_rien_ne_part() {
    let mut e = tenu();
    let d = e.t.dossier("d");
    let (a, b) = (e.t.chemin(r"a\x.txt"), e.t.chemin(r"b\x.txt"));
    let sources = vec![a.clone(), b.clone()];
    for demande in [
        corbeille(&[&a, &b]),
        Demande::Copier {
            sources: sources.clone(),
            dossier: d.clone(),
        },
        Demande::Deplacer {
            sources,
            dossier: d,
        },
    ] {
        agir(&mut e, demande);
        assert_eq!(avis(&suites(&mut e)), ["2 éléments n'existent plus."]);
    }
    renommer(&mut e, &a, "y.txt");
    assert_eq!(avis(&suites(&mut e)), ["1 élément n'existe plus."]);
    assert!(!e.t.chantier().occupe());
    assert_eq!(e.t.chantier().annulable(), None);
}

#[test]
fn des_homonymes_ne_se_confondent_pas() {
    let mut e = tenu();
    let d = e.t.dossier("d");
    let (a, b) = (e.t.fichier(r"a\x.txt", "a"), e.t.fichier(r"b\x.txt", "b"));
    let sources = vec![a.clone(), b];
    agir(
        &mut e,
        Demande::Copier {
            sources,
            dossier: d.clone(),
        },
    );
    let _ = suites(&mut e);
    assert_eq!(noms(&d).len(), 2, "aucun n'a pris la place de l'autre");
    agir(&mut e, corbeille(&[&a]));
    let _ = suites(&mut e);
    assert_eq!(e.t.dans_la_corbeille(), BTreeSet::from([a]));
    assert_eq!(e.lire(r"b\x.txt"), "b");
    // Ctrl+Z la rend, et la recherche saura quel chemin relire.
    let _ = e.t.chantier().annuler(FENETRE);
    let rendus = suites(&mut e);
    assert_eq!(e.lire(r"a\x.txt"), "a");
    let origine = e.t.chemin(r"a\x.txt");
    assert!(
        rendus
            .iter()
            .any(|s| { matches!(s, Suite::Touches { chemins } if chemins.contains(&origine)) })
    );
}

/// La relecture tient la place de la suppression : ce qui est demandé après l'attend, et Ctrl+Z aussi.
#[test]
fn ce_qui_suit_une_relecture_l_attend() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let d = e.t.dossier("d");
    e.t.banc.fictif.retenir_les_relectures.set(true);
    let demande = Demande::Copier {
        sources: vec![x.clone()],
        dossier: d,
    };
    agir(&mut e, demande);
    e.supprimer(&x, true);
    assert_eq!(e.parties(), 0);
    assert!(e.t.chantier().occupe());
    assert_eq!(
        avis(&e.t.chantier().annuler(FENETRE)),
        ["Une opération est en cours : Ctrl+Z après sa fin."]
    );
    e.t.banc.fictif.finir_les_relectures(true);
    let _ = e.t.banc.deja_la();
    assert_eq!(e.parties(), 1, "la copie seule");
    let dits = e.finir();
    assert_eq!(abandons(&dits), 0, "{dits:?}");
    assert_eq!(e.lire(r"d\x.txt"), "x");
    assert!(!x.exists());
}

/// Refusé, le geste n'a pas eu lieu : la suppression définitive demandée après lui comptait dessus, et
/// s'abandonne, comme après un collage refusé.
#[test]
fn un_refus_abandonne_les_suppressions_qui_le_suivent() {
    for refus in ["transfert", "absent", "nom pris"] {
        let mut e = tenu();
        let x = e.t.fichier(r"a\x.txt", "x");
        e.t.fichier(r"a\y.txt", "y");
        let (dedans, parti) = (e.t.dossier(r"a\dedans"), e.t.chemin(r"a\parti.txt"));
        e.t.banc.fictif.retenir_les_relectures.set(true);
        match refus {
            "transfert" => {
                let sources = vec![e.t.chemin("a")];
                agir(
                    &mut e,
                    Demande::Deplacer {
                        sources,
                        dossier: dedans,
                    },
                );
            }
            "absent" => agir(&mut e, corbeille(&[&parti])),
            _ => renommer(&mut e, &x, "y.txt"),
        }
        e.supprimer(&x, true);
        e.t.banc.fictif.finir_les_relectures(true);
        let mut dits = avis(&e.t.banc.deja_la());
        dits.extend(e.finir());
        assert_eq!(abandons(&dits), 1, "{refus} : {dits:?}");
        assert_eq!(e.lire(r"a\x.txt"), "x", "{refus}");
    }
}

/// Un renommage encore en cours change les chemins : son élément n'est pas dit disparu.
#[test]
fn une_cible_renommee_pendant_la_relecture_est_suivie() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    e.renommer(&x, "y.txt");
    e.t.banc.fictif.retenir_les_relectures.set(true);
    e.t.banc.fictif.finir();
    e.t.banc.fictif.retenir.set(false);
    // Le renommage est fait sur le disque, pas encore connu.
    while x.exists() {
        std::thread::yield_now();
    }
    agir(&mut e, corbeille(&[&x]));
    while e.t.chantier().libelles_en_cours().len() == 2 {
        let nouvelle = e.t.banc.reception.recv_timeout(GARDE_FOU).unwrap();
        let _ = e.t.banc.chantier.recevoir(nouvelle);
    }
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = avis(&e.t.banc.au_repos());
    assert_eq!(dits, ["1 élément mis à la corbeille. Ctrl+Z pour annuler."]);
    assert_eq!(
        e.t.dans_la_corbeille(),
        BTreeSet::from([e.t.chemin(r"a\y.txt")])
    );
}

#[test]
fn un_nom_pris_dans_le_vrai_dossier_est_refuse() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    e.t.fichier(r"a\y.txt", "y");
    renommer(&mut e, &x, "Y.txt");
    let refus = suites(&mut e);
    let attendu = Suite::NomPris {
        fenetre: FENETRE,
        chemin: x.clone(),
        nom: "Y.txt".into(),
    };
    assert!(refus.contains(&attendu), "{refus:?}");
    assert_eq!(
        (e.lire(r"a\x.txt"), e.lire(r"a\y.txt")),
        ("x".into(), "y".into())
    );
    // Changer la seule casse est permis, et un nom libre aussi.
    renommer(&mut e, &x, "X.txt");
    assert!(avis(&suites(&mut e)).is_empty());
    assert_eq!(noms(&e.t.chemin("a")), ensemble(["X.txt", "y.txt"]));
    renommer(&mut e, &x, "z.txt");
    assert!(avis(&suites(&mut e)).is_empty());
    assert_eq!(noms(&e.t.chemin("a")), ensemble(["z.txt", "y.txt"]));
}

/// La boîte ne s'ouvre qu'après la relecture (`Liaison::demander_la_suppression`), qui n'est plus là pour
/// voir la suite : la cible remplacée pendant qu'elle est ouverte reste, par les seuls témoins de la
/// réserve (R955).
#[test]
fn une_cible_remplacee_pendant_la_boite_reste() {
    let mut e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let boite =
        e.t.chantier()
            .reserver_la_suppression(FENETRE, vec![x.clone()]);
    fs::remove_file(&x).unwrap();
    e.t.fichier(r"a\x.txt", "un autre, plus long");
    let _ = e.t.chantier().confirmer_la_reserve(boite);
    let dits = e.finir();
    assert_eq!(abandons(&dits), 1, "{dits:?}");
    assert_eq!(e.lire(r"a\x.txt"), "un autre, plus long");
}

#[test]
fn les_absents_quittent_le_presse_papiers() {
    for coupes in [false, true] {
        let mut e = tenu();
        let (a, b) = (e.t.chemin(r"a\x.txt"), e.t.fichier(r"b\x.txt", "b"));
        let poses = vec![a.clone(), b.clone()];
        let mut dits = e.t.chantier().poser_des_resultats(FENETRE, poses, coupes);
        dits.extend(e.t.banc.deja_la());
        let dernier = avis(&dits).pop().unwrap();
        assert!(dernier.starts_with("1 élément co"), "{dernier}");
        assert!(dernier.ends_with(" 1 élément n'existe plus."), "{dernier}");
        assert_eq!(disparus(&dits), std::slice::from_ref(&a));
        let fichiers = e.t.banc.fictif.presse_papiers.borrow().clone().unwrap();
        assert_eq!(
            (fichiers.chemins, fichiers.coupes),
            (vec![b.clone()], coupes)
        );
        assert_eq!(e.t.chantier().est_coupe(&b), coupes);
        assert!(!e.t.chantier().est_coupe(&a));
    }
}

#[test]
fn une_relecture_tardive_ne_reprend_pas_le_presse_papiers() {
    let mut e = tenu();
    let (a, b) = (e.t.chemin(r"a\x.txt"), e.t.fichier(r"b\x.txt", "b"));
    e.t.banc.fictif.retenir_les_relectures.set(true);
    let poses = vec![a, b.clone()];
    let _ = e.t.chantier().poser_des_resultats(FENETRE, poses, true);
    let _ = e.t.chantier().copier(FENETRE, vec![b.clone()]);
    e.t.banc.fictif.finir_les_relectures(true);
    assert!(e.t.banc.deja_la().is_empty());
    let fichiers = e.t.banc.fictif.presse_papiers.borrow().clone().unwrap();
    assert_eq!((fichiers.chemins, fichiers.coupes), (vec![b], false));
}
