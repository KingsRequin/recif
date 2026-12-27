//! Ce que chaque demande suit, et comment.

mod regles;

use recif_core::annulation::{ALaCorbeille, Entree, Journal, inverse};

use super::*;

fn p(nom: &str) -> PathBuf {
    PathBuf::from(r"C:\Essai").join(nom)
}

fn paires(noms: &[(&str, &str)]) -> Vec<(PathBuf, PathBuf)> {
    noms.iter()
        .map(|(avant, apres)| (p(avant), p(apres)))
        .collect()
}

fn bilan(faite: Faite, paires: &[(PathBuf, PathBuf)]) -> Bilan {
    Bilan {
        faite: Some(faite),
        crees: paires.iter().map(|(_, apres)| apres.clone()).collect(),
        ..Bilan::default()
    }
}

fn renommes(noms: &[(&str, &str)]) -> Suivi {
    let paires = paires(noms);
    let faite = Faite::RenommageEnLot {
        paires: paires.clone(),
    };
    Suivi::de(&Nature::Renommage, &bilan(faite, &paires))
}

const DEPLACEMENT: Nature = Nature::Transfert {
    deplacement: true,
    colles: None,
    fin: None,
    apres_le_glisse: false,
    d_ailleurs: false,
};

fn deplaces(noms: &[(&str, &str)]) -> Suivi {
    let paires = paires(noms);
    let faite = Faite::Deplacement {
        paires: paires.clone(),
    };
    Suivi::de(&DEPLACEMENT, &bilan(faite, &paires))
}

fn lot(noms: &[(&str, &str)]) -> Demande {
    Demande::RenommerEnLot {
        paires: paires(noms),
    }
}

/// `demande`, après `suivi`, devient `attendue`.
#[track_caller]
fn devient(suivi: &Suivi, mut demande: Demande, attendue: Demande) {
    let change = demande != attendue;
    assert_eq!(suivi.rebaser(&mut demande), change);
    assert_eq!(demande, attendue);
}

/// `x` devient `y` pendant que le lot attend : `w` prend le nom demandé, que `x` vient de libérer.
#[test]
fn un_lot_garde_les_noms_demandes() {
    let demande = lot(&[("x", "z"), ("w", "x")]);
    let attendue = lot(&[("y", "z"), ("w", "x")]);
    devient(&renommes(&[("x", "y")]), demande, attendue);
}

/// Un élément parti ailleurs s'y renomme : son nouveau nom ne le ramène pas d'où il vient.
#[test]
fn un_lot_renomme_chacun_la_ou_il_est() {
    devient(
        &deplaces(&[(r"d\x", r"e\x")]),
        lot(&[(r"d\x", r"d\w"), (r"d\w", r"d\x")]),
        lot(&[(r"e\x", r"e\w"), (r"d\w", r"d\x")]),
    );
}

#[test]
fn un_lot_suit_un_echange_de_noms() {
    devient(
        &renommes(&[("a", "b"), ("b", "a")]),
        lot(&[("a", "1"), ("b", "2")]),
        lot(&[("b", "1"), ("a", "2")]),
    );
}

#[test]
fn une_archive_prend_le_nom_qui_vient_de_se_liberer() {
    let demande = |source: &str| Demande::Compresser {
        sources: vec![p("a.txt"), p(source)],
        archive: p("a.zip"),
    };
    let vieux = [("a.zip", "vieux.zip")];
    devient(&renommes(&vieux), demande("a.zip"), demande("vieux.zip"));
    let ailleurs = [("a.zip", r"d\a.zip")];
    devient(&deplaces(&ailleurs), demande("a.zip"), demande(r"d\a.zip"));
}

/// Le nom demandé reste, le dossier est suivi, d'aussi haut qu'il change.
#[test]
fn un_dossier_parent_emmene_le_lot_et_l_archive() {
    let compresser = |source: &str, archive: &str| Demande::Compresser {
        sources: vec![p(source)],
        archive: p(archive),
    };
    for (suivi, vers) in [
        (renommes(&[("d", "e")]), "e"),
        (deplaces(&[("d", r"f\d")]), r"f\d"),
    ] {
        let la = |chemin: &str| format!(r"{vers}\{chemin}");
        devient(
            &suivi,
            lot(&[(r"d\x", r"d\y"), (r"d\s\x", r"d\s\y")]),
            lot(&[(&la("x"), &la("y")), (&la(r"s\x"), &la(r"s\y"))]),
        );
        devient(
            &suivi,
            compresser(r"d\x", r"d\x.zip"),
            compresser(&la("x"), &la("x.zip")),
        );
    }
}

/// L'élément à restaurer n'est pas celui qui portait son nom : seul son dossier l'emmène.
#[test]
fn une_restauration_revient_dans_son_dossier() {
    let restaurer = |origine: &str| {
        Demande::Inverse(Inverse::Restaurer(vec![ALaCorbeille {
            origine: p(origine),
            dans_la_corbeille: PathBuf::from(r"C:\$Recycle.Bin\S\$R1.txt"),
        }]))
    };
    for suivre in [renommes, deplaces] {
        let homonyme = suivre(&[(r"d\x", r"e\y")]);
        devient(&homonyme, restaurer(r"d\x"), restaurer(r"d\x"));
        let dossier = suivre(&[("d", r"f\e")]);
        devient(&dossier, restaurer(r"d\x"), restaurer(r"f\e\x"));
    }
}

#[test]
fn une_suppression_ne_suit_qu_un_renommage() {
    for supprimer in [
        |c: &str| Demande::Corbeille { cibles: vec![p(c)] },
        |c: &str| Demande::Supprimer { cibles: vec![p(c)] },
    ] {
        let noms = [("d", "e")];
        devient(&renommes(&noms), supprimer(r"d\x"), supprimer(r"e\x"));
        devient(&deplaces(&noms), supprimer(r"d\x"), supprimer(r"d\x"));
        // Ctrl+Z rend le nom, ou ramène d'ailleurs : la même différence.
        let defaire = |faite: Faite| {
            let mut journal = Journal::default();
            journal.noter(1, faite.clone());
            let Some((rang, Entree::Operation(a_annuler))) = journal.retirer() else {
                unreachable!()
            };
            let Inverse::Deplacer(paires) = inverse(&faite) else {
                unreachable!()
            };
            let nature = Nature::Inverse { rang, a_annuler };
            let faite = Faite::Deplacement {
                paires: paires.clone(),
            };
            Suivi::de(&nature, &bilan(faite, &paires))
        };
        let renommage = Faite::Renommage {
            avant: p("e"),
            apres: p("d"),
        };
        let deplacement = Faite::Deplacement {
            paires: paires(&[("e", "d")]),
        };
        devient(&defaire(renommage), supprimer(r"d\x"), supprimer(r"e\x"));
        devient(&defaire(deplacement), supprimer(r"d\x"), supprimer(r"d\x"));
    }
}

/// Une restauration emmène ce qui vise encore l'élément dans la corbeille.
#[test]
fn une_restauration_est_suivie() {
    let [jete, autre] =
        ["$R1.txt", "$R2.txt"].map(|nom| Path::new(r"C:\$Recycle.Bin\S-1-5-21-1").join(nom));
    let paires = vec![(jete.clone(), p("x.txt"))];
    let faite = Faite::Restauration {
        paires: paires.clone(),
    };
    let suivi = Suivi::de(&Nature::Restauration, &bilan(faite, &paires));
    let copier = |source: PathBuf| Demande::Copier {
        sources: vec![source],
        dossier: p("d"),
    };
    devient(&suivi, copier(jete.clone()), copier(p("x.txt")));
    // Le moteur refuse un lot mêlé : l'autre, encore jeté, se déplace quand même.
    let deplacer = || Demande::Deplacer {
        sources: vec![jete.clone(), autre.clone()],
        dossier: p("d"),
    };
    devient(&suivi, deplacer(), deplacer());
}
