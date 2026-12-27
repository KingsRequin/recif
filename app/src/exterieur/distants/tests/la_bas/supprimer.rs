//! Supprimer définitivement, élément par élément.

use std::sync::Arc;

use recif_core::distant::{AEffacer, Original, Rapporte, Recense};

use super::*;
use crate::ailleurs::recensement::{Partie, recenser_les};

/// Ce que la question compterait maintenant.
fn compter(l: &Loin, de: &str, quoi: &[&str]) -> Arc<[Recense]> {
    let jeton = l.annulation.jeton();
    let mut session = l.faux.ouvrir(&l.hote, &jeton).unwrap();
    let parties = recenser_les(&mut *session, &chemin(de), &noms(quoi), &jeton).unwrap();
    parties.iter().flat_map(Partie::elements).collect()
}

fn effacer(l: &Loin, de: &str, quoi: &[&str], annonces: Arc<[Recense]>) -> Bilan {
    l.distante(DemandeDistante::Supprimer {
        de: l.lieu(de),
        noms: noms(quoi),
        quoi: AEffacer::Recenses(annonces),
    })
}

fn supprimer(l: &Loin, de: &str, quoi: &[&str]) -> Bilan {
    effacer(l, de, quoi, compter(l, de, quoi))
}

/// Un serveur, qui efface un fichier à la fois, puis un téléphone, qui les prend par lots ; avec le même dossier vide.
fn les_deux() -> [Loin; 2] {
    let telephone = Loin::telephone();
    telephone.faux.dossier(&telephone.hote, "/srv/app");
    [Loin::serveur(), telephone]
}

fn un_arbre() -> Loin {
    planter(Loin::serveur())
}

fn planter(l: Loin) -> Loin {
    l.fichier("/srv/app/d/a", "a");
    l.fichier("/srv/app/d/e/b", "b");
    l.fichier("/srv/app/c", "c");
    l.fichier("/srv/garde/x", "x");
    l.faux.lien(&l.hote, "/srv/app/d/lien", "/srv/garde");
    l
}

#[test]
fn un_dossier_part_sans_ce_que_visent_ses_liens() {
    for l in les_deux() {
        let l = planter(l);
        let bilan = supprimer(&l, "/srv/app", &["d", "c"]);
        assert_eq!(l.dans("/srv/app"), [""; 0], "{bilan:?}");
        assert_eq!(l.contenu("/srv/garde/x").as_deref(), Some("x"));
        assert_eq!(distant(&bilan).supprimes, 6);
        assert!(distant(&bilan).est_sans_defaut());
        assert_eq!(bilan.faite, None);
    }
}

/// Le nombre est le même, pas les éléments : rien ne part. Un élément de moins, si.
#[test]
fn seul_ce_qui_a_ete_compte_part() {
    let l = un_arbre();
    let annonces = compter(&l, "/srv/app", &["c", "d"]);
    l.faux.oter(&l.hote, "/srv/app/d/a");
    l.fichier("/srv/app/d/neuf", "x");
    let avant = l.tout();
    let bilan = effacer(&l, "/srv/app", &["c", "d"], Arc::clone(&annonces));
    assert_eq!(l.tout(), avant);
    let fait = distant(&bilan);
    assert_eq!((fait.supprimes, fait.restes.len()), (0, 2));
    // `d/a` est parti sans nous.
    assert_eq!(affiches(&fait.entames), ["/srv/app/d"]);
    assert!(
        bilan.erreurs[0].contains("rien n'a été supprimé"),
        "{bilan:?}"
    );
    // Devenu un dossier, ce n'est plus le même.
    l.faux.oter(&l.hote, "/srv/app/d/neuf");
    l.faux.oter(&l.hote, "/srv/app/c");
    l.faux.dossier(&l.hote, "/srv/app/c");
    let bilan = effacer(&l, "/srv/app", &["c", "d"], Arc::clone(&annonces));
    assert_eq!(distant(&bilan).supprimes, 0);
    l.faux.oter(&l.hote, "/srv/app/c");
    let bilan = effacer(&l, "/srv/app", &["c", "d"], annonces);
    assert_eq!(
        (distant(&bilan).supprimes, l.dans("/srv/app").len()),
        (4, 0)
    );
}

#[test]
fn un_dossier_de_premier_niveau_ne_se_supprime_pas() {
    let l = un_arbre();
    let avant = l.tout();
    for (de, nom) in [("/", "srv"), ("/", "root")] {
        let bilan = effacer(&l, de, &[nom], Arc::default());
        assert!(bilan.erreurs[0].contains("premier niveau"), "{bilan:?}");
    }
    let t = Loin::telephone();
    let bilan = effacer(&t, "/", &["sdcard"], Arc::default());
    assert!(bilan.erreurs[0].contains("premier niveau"), "{bilan:?}");
    assert_eq!(l.tout(), avant);
}

/// Un refus en route : ce qui reste se dit, et les autres partent.
#[test]
fn un_refus_laisse_le_reste_et_le_dit() {
    for l in les_deux() {
        let l = planter(l);
        l.faux.proteger(&l.hote, "/srv/app/d/e");
        let bilan = supprimer(&l, "/srv/app", &["d", "c"]);
        assert!(l.contenu("/srv/app/d/e/b").is_some());
        assert_eq!(l.contenu("/srv/app/c"), None);
        let fait = distant(&bilan);
        assert_eq!(affiches(&fait.restes), ["/srv/app/d"]);
        assert_eq!(fait.supprimes, 6 - l.dans("/srv/app").len());
        assert!(bilan.erreurs[0].contains("refuse l'accès"), "{bilan:?}");
    }
}

/// La liaison se perd : le premier élément en suspens se relit, et n'est ni dit parti, ni dit resté, tant qu'on ne sait pas.
#[test]
fn une_suppression_perdue_se_relit() {
    let cas = [(false, true), (true, true), (true, false)];
    let cas = cas.into_iter().flat_map(|cas| les_deux().map(|l| (cas, l)));
    for ((parti, revient), l) in cas {
        l.fichier("/srv/app/a", "a");
        l.faux
            .pendant(&l.hote, Geste::SupprimerFichier, move |faux| {
                let hote = faux.gestes()[0].0.clone();
                if parti {
                    faux.oter(&hote, "/srv/app/a");
                }
                if !revient {
                    faux.fermer(&hote, Some(Panne::Injoignable));
                }
            });
        l.faux
            .rater(&l.hote, Geste::SupprimerFichier, Panne::Coupee);
        let bilan = supprimer(&l, "/srv/app", &["a"]);
        let fait = distant(&bilan);
        let attendu = match (parti, revient) {
            (_, false) => (0, 1, 0),
            (true, _) => (1, 0, 0),
            (false, _) => (0, 0, 1),
        };
        assert_eq!(
            (fait.supprimes, fait.incertains, fait.restes.len()),
            attendu
        );
    }
}

fn dater(fichier: &Path, date: i64) {
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(date as u64);
    let fichier = fs::File::options().write(true).open(fichier).unwrap();
    fichier.set_modified(date).unwrap();
}

/// Une copie sur ce PC, et son original.
fn rapporte(l: &Loin, nom: &str) -> Rapporte {
    l.fichier(&format!("/srv/app/{nom}"), "x");
    let original = Original {
        chemin: chemin(format!("/srv/app/{nom}")),
        taille: 1,
        modifie: Some(DATE),
    };
    let copie = l.poser(&nom.replace('/', "-"), "x");
    dater(&copie, DATE);
    Rapporte { original, copie }
}

fn effacer_les_originaux(
    l: &Loin,
    quoi: &[&str],
    fichiers: Vec<Rapporte>,
    dossiers: &[&str],
) -> Bilan {
    let dossiers = dossiers.iter().map(|d| chemin(format!("/srv/app/{d}")));
    let dossiers = dossiers.collect();
    l.distante(DemandeDistante::Supprimer {
        de: l.lieu("/srv/app"),
        noms: noms(quoi),
        quoi: AEffacer::Originaux { fichiers, dossiers },
    })
}

/// Seuls ceux qui sont encore les mêmes, et dont la copie est toujours là, partent ; puis les dossiers que cela vide.
#[test]
fn les_originaux_changes_ou_sans_copie_restent() {
    for l in les_deux() {
        let fichiers =
            ["d/a", "d/e/b", "f/c", "g/sans", "g/court", "g/reecrit"].map(|nom| rapporte(&l, nom));
        l.fichier("/srv/app/f/neuf", "x");
        l.fichier("/srv/app/d/a", "changé");
        fs::remove_file(&fichiers[3].copie).unwrap();
        fs::write(&fichiers[4].copie, "").unwrap();
        // De la même taille : seule sa date le dit.
        fs::write(&fichiers[5].copie, "y").unwrap();
        // Un disque en FAT n'a que des dates paires.
        dater(&fichiers[2].copie, DATE + 1);
        let dossiers = ["d", "d/e", "f", "g"];
        let bilan = effacer_les_originaux(&l, &["d", "f", "g"], fichiers.into(), &dossiers);
        let restent = [
            "d/",
            "d/a",
            "f/",
            "f/neuf",
            "g/",
            "g/court",
            "g/reecrit",
            "g/sans",
        ];
        assert_eq!(l.dans("/srv/app"), restent);
        let fait = distant(&bilan);
        // `d/e/b`, `f/c`, puis `d/e`.
        assert_eq!((fait.supprimes, fait.rates), (3, 4), "{bilan:?}");
        assert_eq!(affiches(&fait.entames), ["/srv/app/d", "/srv/app/f"]);
    }
}

/// Un dossier vide né depuis la copie n'est pas un original : il reste, avec celui qui le porte.
#[test]
fn un_dossier_ne_depuis_la_copie_reste() {
    let l = Loin::serveur();
    let fichiers = vec![rapporte(&l, "d/a")];
    l.faux.dossier(&l.hote, "/srv/app/d/vide");
    l.faux.dossier(&l.hote, "/srv/app/d/neuf");
    let bilan = effacer_les_originaux(&l, &["d"], fichiers, &["d", "d/vide"]);
    assert_eq!(l.dans("/srv/app"), ["d/", "d/neuf/"], "{bilan:?}");
    assert_eq!(distant(&bilan).rates, 0);
}

/// Un dossier de la copie qui refuse de partir le dit.
#[test]
fn un_dossier_original_refuse_se_dit() {
    let l = Loin::serveur();
    let fichiers = vec![rapporte(&l, "d/a")];
    (l.faux).rater(&l.hote, Geste::SupprimerDossierVide, Panne::DroitRefuse);
    let bilan = effacer_les_originaux(&l, &["d"], fichiers, &["d"]);
    assert_eq!(l.dans("/srv/app"), ["d/"]);
    assert_eq!(manques(&bilan), [("d".to_owned(), Defaut::Rate)]);
}

#[test]
fn arreter_garde_le_reste() {
    for l in les_deux() {
        let l = planter(l);
        let annulation = l.annulation.clone();
        (l.faux).pendant(&l.hote, Geste::SupprimerFichier, move |_| {
            annulation.annuler()
        });
        let bilan = supprimer(&l, "/srv/app", &["d", "c"]);
        assert!(bilan.annulee && bilan.erreurs.is_empty(), "{bilan:?}");
        assert_eq!(
            affiches(&distant(&bilan).restes),
            ["/srv/app/d", "/srv/app/c"]
        );
        assert_eq!(distant(&bilan).supprimes, 1);
    }
}

/// Un téléphone prend les voisins par seize : autant de coupures au même moment, et chacun est relu.
#[test]
fn plusieurs_doutes_se_jugent_chacun() {
    use recif_distant::Efface;
    for originaux in [false, true] {
        let [_, l] = les_deux();
        let noms = ["a", "b", "c", "d"];
        let rapportes = noms.map(|nom| rapporte(&l, nom));
        let hote = l.hote.clone();
        l.faux.mener_la_suppression(&l.hote, move |faux, chemins| {
            assert_eq!(chemins.len(), 4);
            // Demandés tous les quatre, faits pour deux.
            for chemin in &chemins[..2] {
                faux.oter(&hote, chemin.octets());
            }
            let sorts = [&[Efface::Parti][..], &[Efface::Incertain; 3]].concat();
            (sorts, Err(Panne::Coupee))
        });
        let bilan = match originaux {
            true => effacer_les_originaux(&l, &noms, rapportes.into(), &[]),
            false => supprimer(&l, "/srv/app", &noms),
        };
        let fait = distant(&bilan);
        assert_eq!((fait.supprimes, fait.incertains), (2, 0), "{bilan:?}");
        assert_eq!(l.dans("/srv/app"), ["c", "d"]);
        assert_eq!(affiches(&fait.restes), ["/srv/app/c", "/srv/app/d"]);
        let dits = distant(&bilan).manquants.iter();
        assert!(
            dits.clone().all(|m| m.raison.contains("il reste")),
            "{bilan:?}"
        );
    }
}

/// Une copie qui disparaît pendant qu'un lot part : ce qui la suit la voit manquer, et l'original reste.
#[test]
fn une_copie_perdue_en_route_garde_son_original() {
    let [_, l] = les_deux();
    let noms: Vec<_> = (0..20).map(|rang| format!("{rang:02}")).collect();
    let rapportes: Vec<_> = noms.iter().map(|nom| rapporte(&l, nom)).collect();
    let copie = rapportes[17].copie.clone();
    (l.faux).pendant(&l.hote, Geste::SupprimerFichier, move |_| {
        fs::remove_file(copie).unwrap();
    });
    let cites: Vec<_> = noms.iter().map(String::as_str).collect();
    let bilan = effacer_les_originaux(&l, &cites, rapportes, &[]);
    assert_eq!(l.dans("/srv/app"), ["17"], "{bilan:?}");
    assert_eq!(distant(&bilan).supprimes, 19);
}

/// Dans un dossier, un lot peut en voir refuser plusieurs : tous se disent, avec ou sans doute à côté.
#[test]
fn chaque_refus_d_un_lot_se_dit() {
    use recif_distant::Efface::{Incertain, Parti, Refuse};
    for doute in [false, true] {
        let [_, l] = les_deux();
        for nom in ["a", "b", "c", "e"] {
            l.fichier(&format!("/srv/app/d/{nom}"), "x");
        }
        l.faux.mener_la_suppression(&l.hote, move |_, chemins| {
            assert_eq!(chemins.len(), 4);
            let (premier, fait) = match doute {
                true => (Incertain, Err(Panne::Incertaine)),
                false => (Parti, Ok(())),
            };
            let refuses = [Refuse(Panne::DroitRefuse), Refuse(Panne::PasUnFichier)];
            ([&[premier, Parti][..], &refuses].concat(), fait)
        });
        let bilan = supprimer(&l, "/srv/app", &["d"]);
        let erreurs = bilan.erreurs.join(" ");
        for dit in ["refuse l'accès", "ce n'est pas un fichier"] {
            assert!(erreurs.contains(dit), "{dit} : {bilan:?}");
        }
    }
}

/// Parti de là-bas sans nous, l'original n'y est plus : sa copie est peut-être la seule.
#[test]
fn un_original_deja_parti_compte_comme_entame() {
    for l in les_deux() {
        let fichiers = ["a", "b"].map(|nom| rapporte(&l, nom));
        l.faux.oter(&l.hote, "/srv/app/b");
        let bilan = effacer_les_originaux(&l, &["a", "b"], fichiers.into(), &[]);
        let fait = distant(&bilan);
        assert_eq!(fait.supprimes, 1);
        assert_eq!(affiches(&fait.entames), ["/srv/app/a", "/srv/app/b"]);
    }
}

/// De même s'il est parti avec son dossier : il ne se dit pas resté.
#[test]
fn un_original_parti_avec_son_dossier_compte_comme_entame() {
    for l in les_deux() {
        let fichiers = ["b", "d/a", "d/e/c"].map(|nom| rapporte(&l, nom));
        l.faux.oter(&l.hote, "/srv/app/d");
        let bilan = effacer_les_originaux(&l, &["b", "d"], fichiers.into(), &["d", "d/e"]);
        let fait = distant(&bilan);
        assert_eq!((fait.supprimes, fait.rates), (1, 0), "{bilan:?}");
        assert_eq!(affiches(&fait.entames), ["/srv/app/b", "/srv/app/d"]);
        assert!(fait.restes.is_empty() && bilan.erreurs.is_empty());
    }
}

/// Un fichier ou un lien a pris la place de son dossier : à ce chemin, il n'est plus, et rien ne dit s'il est ailleurs. Un dossier qui
/// ne se lit pas, lui, ne dit rien de tel.
#[test]
fn un_original_dont_le_dossier_est_remplace_est_en_doute() {
    for par in ["fichier", "lien", "interdit"] {
        for l in les_deux() {
            let fichiers = ["d/a", "d/b"].map(|nom| rapporte(&l, nom));
            match par {
                "interdit" => l.faux.interdire(&l.hote, "/srv/app/d"),
                "lien" => {
                    l.faux.oter(&l.hote, "/srv/app/d");
                    l.faux.lien(&l.hote, "/srv/app/d", "/srv/parti");
                }
                _ => {
                    l.faux.oter(&l.hote, "/srv/app/d");
                    l.fichier("/srv/app/d", "x");
                }
            }
            let bilan = effacer_les_originaux(&l, &["d"], fichiers.into(), &[]);
            let fait = distant(&bilan);
            assert_eq!((fait.supprimes, fait.rates), (0, 2), "{par} : {bilan:?}");
            let attendus: &[&str] = match par {
                "interdit" => &[],
                _ => &["/srv/app/d"],
            };
            assert_eq!(affiches(&fait.entames), attendus, "{par} : {bilan:?}");
            assert_eq!(affiches(&fait.entames_en_doute), attendus);
            for manquant in fait.manquants.iter() {
                assert!(!manquant.raison.contains("il reste"), "{manquant:?}");
            }
        }
    }
}

/// Partis entre la question et l'effacement : le recensement ne les trouve plus, mais leurs copies sont peut-être les seules. Même
/// si rien ne part, et même s'il s'arrête à un voisin qui ne se lit pas.
#[test]
fn ce_que_le_recensement_ne_trouve_plus_compte_comme_entame() {
    for (l, illisible) in les_deux().into_iter().zip([false, true]) {
        for nom in ["a", "b", "d/x", "d/y"] {
            l.fichier(&format!("/srv/app/{nom}"), "x");
        }
        let noms = ["a", "b", "d"];
        let annonces = compter(&l, "/srv/app", &noms);
        l.faux.oter(&l.hote, "/srv/app/a");
        l.faux.oter(&l.hote, "/srv/app/d/x");
        match illisible {
            true => l.faux.interdire(&l.hote, "/srv/app/d"),
            false => l.fichier("/srv/app/d/neuf", "x"),
        }
        let bilan = effacer(&l, "/srv/app", &noms, annonces);
        let fait = distant(&bilan);
        let entames: &[_] = match illisible {
            true => &["/srv/app/a"],
            false => &["/srv/app/a", "/srv/app/d"],
        };
        assert_eq!(affiches(&fait.entames), entames, "{bilan:?}");
        assert_eq!(affiches(&fait.restes), ["/srv/app/b", "/srv/app/d"]);
        assert_eq!(fait.supprimes, 0);
    }
}

/// Perdu en route, puis relu présent : il reste, Récif le sait, et les suivants ont leur tour, dossiers compris.
#[test]
fn un_doute_releve_n_arrete_pas_la_suite() {
    for l in les_deux() {
        for nom in ["a", "b", "d/x", "d/y", "e/z"] {
            l.fichier(&format!("/srv/app/{nom}"), "x");
        }
        // `a`, puis `d/y` après `b`.
        for coupe in [true, false, true] {
            l.faux
                .pendant(&l.hote, Geste::SupprimerFichier, move |faux| {
                    if coupe {
                        let hote = faux.gestes()[0].0.clone();
                        faux.rater(&hote, Geste::SupprimerFichier, Panne::Coupee);
                    }
                });
        }
        let bilan = supprimer(&l, "/srv/app", &["a", "b", "d", "e"]);
        let fait = distant(&bilan);
        assert_eq!(l.dans("/srv/app"), ["a", "d/", "d/x", "d/y"], "{bilan:?}");
        assert_eq!((fait.rates, fait.incertains), (2, 0), "{bilan:?}");
        for manquant in fait.manquants.iter() {
            assert!(manquant.raison.contains("il reste"), "{manquant:?}");
        }
    }
}

/// Une panne avant `rm` : aucun du lot n'a eu son tour, et chacun se dit et se compte.
#[test]
fn une_panne_avant_l_effacement_nomme_tout_le_lot() {
    for originaux in [false, true] {
        let [_, l] = les_deux();
        let noms = ["a", "b", "c"];
        let rapportes = noms.map(|nom| rapporte(&l, nom));
        l.faux.mener_la_suppression(&l.hote, |_, chemins| {
            let sorts = vec![recif_distant::Efface::PasTente; chemins.len()];
            (sorts, Err(Panne::DroitRefuse))
        });
        let bilan = match originaux {
            true => effacer_les_originaux(&l, &noms, rapportes.into(), &[]),
            false => supprimer(&l, "/srv/app", &noms),
        };
        let attendus = noms.map(|nom| (nom.to_owned(), Defaut::Rate));
        assert_eq!(manques(&bilan), attendus, "{bilan:?}");
        assert_eq!(distant(&bilan).rates, 3);
    }
}

/// Un lot de seize perdu d'un coup n'est qu'une coupure : ce qui le suit a son tour.
#[test]
fn un_lot_entier_perdu_n_arrete_pas_la_suite() {
    let [_, l] = les_deux();
    let noms: Vec<_> = (0..20).map(|rang| format!("{rang:02}")).collect();
    for nom in &noms {
        l.fichier(&format!("/srv/app/{nom}"), "x");
    }
    l.faux.mener_la_suppression(&l.hote, |_, chemins| {
        let sorts = vec![recif_distant::Efface::Incertain; chemins.len()];
        (sorts, Err(Panne::Incertaine))
    });
    let cites: Vec<_> = noms.iter().map(String::as_str).collect();
    let bilan = supprimer(&l, "/srv/app", &cites);
    assert_eq!(l.dans("/srv/app"), noms[..16], "{bilan:?}");
    let fait = distant(&bilan);
    assert_eq!((fait.supprimes, fait.rates, fait.incertains), (4, 16, 0));
}

/// Un hôte qui se coupe à chaque effacement ne se rouvre pas sans fin.
#[test]
fn trop_de_coupures_arretent_la_suppression() {
    for l in les_deux() {
        let noms: Vec<_> = (0..20).map(|rang| format!("{rang:02}")).collect();
        for nom in &noms {
            l.fichier(&format!("/srv/app/{nom}"), "x");
            l.faux
                .rater(&l.hote, Geste::SupprimerFichier, Panne::Coupee);
        }
        let cites: Vec<_> = noms.iter().map(String::as_str).collect();
        let bilan = supprimer(&l, "/srv/app", &cites);
        let fait = distant(&bilan);
        assert_eq!((fait.rates, fait.restes.len()), (3, 20), "{bilan:?}");
        assert!(bilan.erreurs[2].contains("coupée trop souvent"));
    }
}

/// Arrêté pendant qu'ils partaient, et rien ne se relit : chacun est en doute, et compte comme entamé.
#[test]
fn des_originaux_en_doute_apres_un_arret_sont_entames() {
    use recif_distant::Efface;
    let [_, l] = les_deux();
    let fichiers = ["a", "b"].map(|nom| rapporte(&l, nom));
    let annulation = l.annulation.clone();
    l.faux.mener_la_suppression(&l.hote, move |_, chemins| {
        annulation.annuler();
        let sorts = vec![Efface::Incertain; chemins.len()];
        (sorts, Err(Panne::Incertaine))
    });
    let bilan = effacer_les_originaux(&l, &["a", "b"], fichiers.into(), &[]);
    let fait = distant(&bilan);
    assert_eq!((fait.supprimes, fait.incertains), (0, 2));
    assert_eq!(affiches(&fait.entames), ["/srv/app/a", "/srv/app/b"]);
}
