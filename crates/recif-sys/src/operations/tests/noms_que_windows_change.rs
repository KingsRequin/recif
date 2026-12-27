//! « a » et « a. » côte à côte : Windows lit le second comme le premier dès que son chemin n'a pas `\\?\`.

use std::collections::BTreeMap;

use super::arret_en_route::mener;
use super::*;
use recif_core::chemin::chemin_exact;

#[derive(Clone, Copy, Debug)]
enum Nature {
    Fichier,
    Dossier,
    /// Un fichier ordinaire, dans le dossier au nom trompeur.
    Parent,
}

const NATURES: [Nature; 3] = [Nature::Fichier, Nature::Dossier, Nature::Parent];

/// Le vrai chemin, que Windows prend à la lettre.
fn vrai(chemin: &Path) -> PathBuf {
    chemin_exact(chemin)
}

/// Tout ce que contient `dossier`, sous son vrai nom, avec le contenu des fichiers.
fn etat(dossier: &Path) -> BTreeMap<String, String> {
    fn lire(dossier: &Path, sous: &str, vus: &mut BTreeMap<String, String>) {
        for element in fs::read_dir(dossier).unwrap() {
            let element = element.unwrap();
            let nom = format!(r"{sous}\{}", element.file_name().display());
            let sorte = element.file_type().unwrap();
            if sorte.is_symlink() {
                vus.insert(nom, "<lien>".to_owned());
            } else if sorte.is_dir() {
                vus.insert(nom.clone(), "<dossier>".to_owned());
                lire(&element.path(), &nom, vus);
            } else {
                vus.insert(nom, fs::read_to_string(element.path()).unwrap());
            }
        }
    }
    let mut vus = BTreeMap::new();
    lire(&vrai(dossier), "", &mut vus);
    vus
}

/// « a » et `nom` (« a. ») dans `p`, un dossier `ailleurs` et un fichier `ok.txt` ; rend le chemin ordinaire du second.
fn paire(t: &Essai, nature: Nature, nom: &str) -> PathBuf {
    let p = t.dossier("p");
    t.dossier("ailleurs");
    t.fichier("ok.txt", "ok");
    for (nom, contenu) in [("a", "le bon"), (nom, "le trompeur")] {
        let chemin = vrai(&p.join(nom));
        if let Nature::Fichier = nature {
            fs::write(chemin, contenu).unwrap();
        } else {
            fs::create_dir(&chemin).unwrap();
            fs::write(chemin.join("x.txt"), contenu).unwrap();
        }
    }
    match nature {
        Nature::Parent => p.join(nom).join("x.txt"),
        _ => p.join(nom),
    }
}

/// Chaque demande dont un chemin passe par `cible`, au départ ou à l'arrivée.
fn demandes(t: &Essai, cible: &Path) -> Vec<Demande> {
    let ailleurs = t.chemin("ailleurs");
    let ok = t.chemin("ok.txt");
    let seul = || vec![cible.to_path_buf()];
    vec![
        Demande::Corbeille { cibles: seul() },
        Demande::Supprimer { cibles: seul() },
        copier(seul(), &ailleurs),
        copier(seul(), cible.parent().unwrap()),
        copier(vec![ok.clone()], cible),
        Demande::Deplacer {
            sources: seul(),
            dossier: ailleurs.clone(),
        },
        Demande::Deplacer {
            sources: vec![ok.clone()],
            dossier: cible.to_path_buf(),
        },
        Demande::Renommer {
            chemin: cible.to_path_buf(),
            nom: "b".into(),
        },
        Demande::Creer {
            dossier: cible.to_path_buf(),
            nom: "neuf".into(),
            genre: Genre::Dossier,
        },
        Demande::Inverse(Inverse::Corbeille(seul())),
        Demande::Inverse(Inverse::Deplacer(vec![(
            cible.to_path_buf(),
            ailleurs.join("b"),
        )])),
        Demande::Inverse(Inverse::Deplacer(vec![(ok, cible.to_path_buf())])),
        Demande::Inverse(Inverse::Restaurer(vec![ALaCorbeille {
            origine: cible.to_path_buf(),
            dans_la_corbeille: ailleurs.join("$RABCDEF"),
        }])),
    ]
}

fn phrase(nom: &str) -> String {
    format!("Windows ne sait pas nommer cet élément : {}", citer(nom))
}

#[test]
fn un_nom_que_windows_change_n_agit_jamais_sur_son_voisin() {
    for nature in NATURES {
        for nom in ["a.", "a "] {
            let t = essai();
            let cible = paire(&t, nature, nom);
            let avant = etat(&t.racine);
            for demande in demandes(&t, &cible) {
                let quoi = format!("{nature:?} {demande:?}");
                let bilan = t.faire_en(Conflit::Fusionner, demande);
                assert_eq!(etat(&t.racine), avant, "{quoi}");
                assert_eq!(bilan.erreurs, [phrase(nom)], "{quoi}");
                assert_eq!(bilan.faite, None, "{quoi}");
            }
        }
    }
}

/// La boîte des doublons envoie à la corbeille ou rien : le même refus.
#[test]
fn un_doublon_que_windows_change_ne_jette_pas_son_voisin() {
    for nature in NATURES {
        for nom in ["a.", "a "] {
            let t = essai();
            let cibles = vec![paire(&t, nature, nom)];
            let avant = etat(&t.racine);
            let options = Options {
                corbeille_ou_rien: true,
                ..t.options()
            };
            let bilan = mener(Demande::Corbeille { cibles }, options, Reglages::default());
            t.ramasseur.garder(&bilan);
            assert_eq!(etat(&t.racine), avant, "{nature:?} {nom:?}");
            assert_eq!((bilan.erreurs, bilan.faite), (vec![phrase(nom)], None));
        }
    }
}

/// Taper « a. » ne vise pas « a ».
#[test]
fn un_nom_que_windows_change_ne_s_ecrit_pas() {
    let t = essai();
    paire(&t, Nature::Fichier, "a.");
    let avant = etat(&t.racine);
    let ok = t.chemin("ok.txt");
    for demande in [
        Demande::Renommer {
            chemin: ok.clone(),
            nom: "neuf.".into(),
        },
        Demande::Creer {
            dossier: t.chemin("p"),
            nom: "neuf.".into(),
            genre: Genre::FichierTexte,
        },
        Demande::Inverse(Inverse::Deplacer(vec![(ok, t.chemin(r"loin\neuf."))])),
    ] {
        let quoi = format!("{demande:?}");
        let bilan = t.faire(demande);
        assert_eq!(etat(&t.racine), avant, "{quoi}");
        assert_eq!(bilan.erreurs, [phrase("neuf.")], "{quoi}");
    }
}

/// Les autres éléments d'une même demande se font.
#[test]
fn un_nom_que_windows_change_ne_retient_que_lui() {
    let t = essai();
    let cible = paire(&t, Nature::Dossier, "a.");
    let bilan = t.faire(copier(
        vec![cible.clone(), t.chemin("ok.txt")],
        &t.chemin("ailleurs"),
    ));
    assert_eq!(bilan.erreurs, [phrase("a.")]);
    assert_eq!(
        etat(&t.chemin("ailleurs")),
        BTreeMap::from([(r"\ok.txt".to_owned(), "ok".to_owned())])
    );
}

/// Un lot se prépare en entier : il ne commence pas.
#[test]
fn un_lot_qui_en_contient_un_ne_commence_pas() {
    let t = essai();
    let cible = paire(&t, Nature::Fichier, "a.");
    let avant = etat(&t.racine);
    let ok = t.chemin("ok.txt");
    let paires = vec![
        (ok.clone(), t.chemin("neuf")),
        (cible.clone(), t.chemin("b")),
    ];
    for demande in [
        Demande::RenommerEnLot {
            paires: paires.clone(),
        },
        Demande::RenommerEnLot {
            paires: vec![(ok, cible)],
        },
        Demande::Inverse(Inverse::RenommerEnLot { paires }),
    ] {
        let quoi = format!("{demande:?}");
        let departs = departs(&demande);
        let bilan = t.faire(demande);
        let raison = format!("Windows ne sait pas nommer {}", citer("a."));
        // L'avis dit que rien n'a été fait, d'après ces restes (`avis.rs`).
        assert_eq!(bilan.erreurs, [raison]);
        assert_eq!((&bilan.restes, bilan.avance), (&departs, false), "{quoi}");
        assert_eq!(
            (bilan.erreurs.len(), etat(&t.racine)),
            (1, avant.clone()),
            "{quoi}"
        );
    }
}

/// Le shell le prend pour ce qu'il est, un fichier : rien ne le retient.
#[test]
fn un_nom_d_appareil_reste_permis() {
    let t = essai();
    let nul = t.chemin("nul.txt");
    fs::write(vrai(&nul), "nul").unwrap();
    let bilan = t.faire(copier(vec![nul.clone()], &t.dossier("ailleurs")));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(etat(&t.chemin("ailleurs"))[r"\nul.txt"], "nul");
    let bilan = t.faire(Demande::Supprimer { cibles: vec![nul] });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(
        etat(&t.racine).into_keys().collect::<Vec<_>>(),
        [r"\ailleurs", r"\ailleurs\nul.txt"]
    );
}

/// L'élément au nom trompeur, avec ou sans `\\?\` : son identité, sa taille et sa trace, jamais celles du voisin.
#[test]
fn ce_qui_se_lit_est_le_vrai_element() {
    use crate::liste::{Relu, relire};
    use crate::surveillance::{Temoin, identite_de};
    for nature in NATURES {
        let t = essai();
        let cible = paire(&t, nature, "a.");
        let entier = vrai(&cible);
        assert!(identite_de(&cible).is_some());
        assert_eq!(identite_de(&cible), identite_de(&entier), "{nature:?}");
        assert_eq!(Temoin::de(&cible), Temoin::de(&entier), "{nature:?}");
        assert_eq!(trace::trace(&cible), trace::trace(&entier), "{nature:?}");
        let Relu::La(lu) = relire(&cible) else {
            panic!("{nature:?} : pas là");
        };
        assert_eq!(lu.nom, cible.file_name().unwrap());
        // Parti, il ne se confond pas avec celui qui reste.
        match nature {
            Nature::Dossier => fs::remove_dir_all(&entier).unwrap(),
            _ => fs::remove_file(&entier).unwrap(),
        }
        assert_eq!(identite_de(&cible), None, "{nature:?}");
        assert_eq!(trace::trace(&cible), None, "{nature:?}");
        assert!(trace::disparu(&cible), "{nature:?}");
    }
}

/// Le contenu de « p » est pris élément par élément par Windows, qui y lirait « a » pour « a. ».
fn refus_du_contenu(nom: &str) -> String {
    let (p, nom) = (citer("p"), citer(nom));
    format!("{p} contient {nom}, que Windows ne sait pas nommer")
}

#[test]
fn un_dossier_qui_en_contient_un_ne_se_copie_pas_a_moitie() {
    for nature in NATURES {
        for nom in ["a.", "a "] {
            let t = essai();
            paire(&t, nature, nom);
            let avant = etat(&t.racine);
            let p = t.chemin("p");
            for dossier in [t.chemin("ailleurs"), t.racine.clone()] {
                let bilan = t.faire_en(Conflit::Fusionner, copier(vec![p.clone()], &dossier));
                assert_eq!(etat(&t.racine), avant, "{nature:?} {nom}");
                assert_eq!(bilan.erreurs, [refus_du_contenu(nom)]);
                assert_eq!(bilan.faite, None);
            }
            // Lui seul est refusé.
            let sources = vec![p, t.chemin("ok.txt")];
            let bilan = t.faire(copier(sources, &t.chemin("ailleurs")));
            assert_eq!(bilan.erreurs.len(), 1);
            let arrive = BTreeMap::from([(r"\ok.txt".to_owned(), "ok".to_owned())]);
            assert_eq!(etat(&t.chemin("ailleurs")), arrive);
        }
    }
}

/// D'un bloc, tout arrive : rien à refuser.
#[test]
fn un_dossier_qui_en_contient_un_se_deplace_sur_son_disque() {
    for nature in NATURES {
        let t = essai();
        paire(&t, nature, "a.");
        let avant = etat(&t.chemin("p"));
        let bilan = t.faire(Demande::Deplacer {
            sources: vec![t.chemin("p")],
            dossier: t.chemin("ailleurs"),
        });
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert_eq!(etat(&t.chemin(r"ailleurs\p")), avant);
        let bilan = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert_eq!(etat(&t.chemin("p")), avant);
        // Son dossier d'arrivée a disparu : il se recrée, sur le même disque.
        let vers = t.chemin(r"disparu\encore\p");
        let retour = Inverse::Deplacer(vec![(t.chemin("p"), vers.clone())]);
        let bilan = t.faire(Demande::Inverse(retour));
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert_eq!(etat(&vers), avant);
    }
}

#[test]
fn ni_avec_fusion_ni_vers_un_autre_disque() {
    let t = essai();
    paire(&t, Nature::Dossier, "a.");
    t.dossier(r"ailleurs\p");
    let avant = etat(&t.racine);
    let p = t.chemin("p");
    let refuse = |dossier: &Path| {
        let demandes = [
            Demande::Deplacer {
                sources: vec![p.clone()],
                dossier: dossier.to_path_buf(),
            },
            Demande::Inverse(Inverse::Deplacer(vec![(p.clone(), dossier.join("p"))])),
        ];
        for demande in demandes {
            let options = Options {
                racine: Some(dossier.to_path_buf()),
                en_deux: HashSet::from([CleDeChemin::de(dossier.join("p"))]),
                ..t.options()
            };
            let bilan = arret_en_route::mener(demande, options, Reglages::default());
            assert_eq!(bilan.erreurs, [refus_du_contenu("a.")]);
            assert_eq!(etat(&t.racine), avant);
        }
    };
    refuse(&t.chemin("ailleurs"));
    match arret_en_route::autre_volume(&t) {
        Some(ailleurs) => {
            refuse(ailleurs.path());
            assert_eq!(etat(ailleurs.path()), BTreeMap::new());
        }
        None => eprintln!("un seul volume ici : rien à essayer"),
    }
}

/// Seul « p » disparaît, ou il en reste et cela se dit. Pas d'essai par la corbeille : Windows ne sait pas en
/// effacer « a. », qui resterait dans celle de l'utilisateur.
#[test]
fn effacer_un_dossier_qui_en_contient_un_ne_touche_que_lui() {
    for nature in NATURES {
        let t = essai();
        paire(&t, nature, "a.");
        t.fichier(r"a\x.txt", "dehors");
        let cibles = vec![t.chemin("p")];
        let bilan = t.faire(Demande::Supprimer { cibles });
        let mut reste = etat(&t.racine);
        reste.retain(|nom, _| nom != r"\p" && !nom.starts_with(r"\p\"));
        let attendu = [
            (r"\a", "<dossier>"),
            (r"\a\x.txt", "dehors"),
            (r"\ailleurs", "<dossier>"),
            (r"\ok.txt", "ok"),
        ];
        let attendu = attendu.map(|(nom, contenu)| (nom.to_owned(), contenu.to_owned()));
        assert_eq!(reste, BTreeMap::from(attendu), "{nature:?}");
        let parti = trace::trace(&t.chemin("p")).is_none();
        let encore = format!(
            "{} contient encore {}, que Windows ne sait pas nommer",
            citer("p"),
            citer("a.")
        );
        let attendu: &[String] = if parti { &[] } else { &[encore] };
        assert_eq!(bilan.erreurs, attendu, "{nature:?}");
    }
}

/// Un fichier occupé se dit aussi.
#[test]
fn effacer_un_tel_dossier_dit_aussi_le_fichier_occupe() {
    let t = essai();
    paire(&t, Nature::Fichier, "a.");
    let tenue = arret_en_route::tenir(&t.fichier(r"p\tenu.txt", "tenu"));
    let bilan = t.faire(Demande::Supprimer {
        cibles: vec![t.chemin("p")],
    });
    drop(tenue);
    let dits = |nom: &str| {
        bilan
            .erreurs
            .iter()
            .filter(|e| e.contains(&citer(nom)))
            .count()
    };
    assert_eq!(
        (dits("tenu.txt"), dits("a."), dits("a")),
        (1, 1, 0),
        "{bilan:?}"
    );
}

#[test]
fn arretee_pendant_le_parcours_une_copie_le_dit() {
    let t = essai();
    paire(&t, Nature::Dossier, "a.");
    let annulation = Annulation::new();
    annulation.annuler();
    let (envoi, reception) = mpsc::channel();
    let rappel = Box::new(move |a| drop(envoi.send(a)));
    let sources = vec![t.chemin("ok.txt"), t.chemin("p")];
    let demande = copier(sources, &t.chemin("ailleurs"));
    lancer(demande, t.options(), annulation, rappel).unwrap();
    let bilan = t.attendre_fin(&reception);
    assert!(bilan.annulee && bilan.erreurs.is_empty(), "{bilan:?}");
    assert_eq!(etat(&t.chemin("ailleurs")), BTreeMap::new());
}

/// Windows copie le contenu de la cible d'une jonction, pas le lien.
#[test]
fn une_jonction_vers_un_tel_dossier_ne_se_copie_pas() {
    for nature in NATURES {
        let t = essai();
        paire(&t, nature, "a.");
        let lien = t.chemin(r"liens\p");
        t.dossier("liens");
        crate::essais::jonction(&lien, &t.chemin("p"));
        let avant = etat(&t.racine);
        let bilan = t.faire(copier(vec![lien.clone()], &t.chemin("ailleurs")));
        assert_eq!(etat(&t.racine), avant, "{nature:?}");
        assert_eq!(bilan.erreurs, [refus_du_contenu("a.")]);
        // Déplacée sur son disque, elle reste un lien.
        let bilan = t.faire(Demande::Deplacer {
            sources: vec![lien],
            dossier: t.chemin("ailleurs"),
        });
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        let arrive = BTreeMap::from([(r"\p".to_owned(), "<lien>".to_owned())]);
        assert_eq!(etat(&t.chemin("ailleurs")), arrive);
    }
}

/// Le second « p » se fond dans le premier, arrivé juste avant lui.
#[test]
fn deux_dossiers_de_meme_nom_deplaces_ensemble() {
    for nature in NATURES {
        for un_par_un in [false, true] {
            let t = essai();
            paire(&t, nature, "a.");
            t.fichier(r"autre\p\b.txt", "b");
            let avant = etat(&t.chemin("p"));
            let sources = vec![t.chemin(r"autre\p"), t.chemin("p")];
            let ailleurs = t.chemin("ailleurs");
            let vers = ailleurs.join("p");
            let bilan = t.faire_en(
                Conflit::Fusionner,
                match un_par_un {
                    true => Demande::Inverse(Inverse::Deplacer(
                        sources.into_iter().map(|s| (s, vers.clone())).collect(),
                    )),
                    false => Demande::Deplacer {
                        sources,
                        dossier: ailleurs.clone(),
                    },
                },
            );
            assert_eq!(etat(&t.chemin("p")), avant, "{nature:?} {bilan:?}");
            assert_eq!(bilan.erreurs, [refus_du_contenu("a.")]);
            let arrive = [(r"\p", "<dossier>"), (r"\p\b.txt", "b")];
            let arrive = arrive.map(|(nom, contenu)| (nom.to_owned(), contenu.to_owned()));
            assert_eq!(etat(&ailleurs), BTreeMap::from(arrive));
        }
    }
}
