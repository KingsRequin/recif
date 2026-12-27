//! Le chantier et la corbeille : quand elle se vide, et ce que promet encore Ctrl+Z.

use recif_sys::corbeille::{Bilan as Compte, Racine};

use super::*;
use crate::actions::Montre;
use crate::actions::chantier::{CORBEILLE_OCCUPEE, Origine, Promesse, Sinon, Vidage};
use crate::ouvriers::corbeille::AVider;

const JETE: &str = r"C:\$Recycle.Bin\S-1\$RAAAAAA.txt";

/// `C:\`, avec deux éléments de dix octets.
fn fausse(b: &Banc, dossier: &Path) -> Racine {
    let fausse = &b.fictif.fausse_corbeille;
    let racine = fausse.poser_un_disque(Path::new(r"C:\"), dossier).unwrap();
    for _ in 0..2 {
        let fiche = recif_core::corbeille::Fiche {
            origine: r"C:\a\x.txt".into(),
            supprime_ms: 1_700_000_000_000,
            taille: 10,
        };
        fausse
            .jeter(&racine, &fiche, |ou| fs::write(ou, "x"))
            .unwrap();
    }
    racine
}

fn tout(racine: &Racine) -> Vidage {
    let attendu = Compte {
        nombre: 2,
        taille: 20,
    };
    Vidage {
        fenetre: FENETRE,
        disques: vec![AVider {
            racine: racine.clone(),
            attendu,
        }],
    }
}

fn promesse(suites: &[Suite]) -> (Promesse, Sinon) {
    let promesses = suites.iter().filter_map(|s| match s {
        Suite::Promesse {
            promesse, sinon, ..
        } => Some((*promesse, sinon.clone())),
        _ => None,
    });
    let promesses: Vec<_> = promesses.collect();
    assert_eq!(promesses.len(), 1, "{suites:?}");
    promesses[0].clone()
}

fn jeter(b: &mut Banc, quoi: &str) -> Vec<Suite> {
    let dossier = Origine::de(FENETRE, Montre::Dossier);
    let mut suites = b.chantier.supprimer(dossier, vec![quoi.into()], false);
    suites.extend(b.au_repos());
    suites
}

#[test]
fn une_promesse_tient_jusqu_au_geste_suivant_ou_au_vidage() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = simule();
    let racine = fausse(&b, tmp.path());
    let suites = jeter(&mut b, r"C:\a\x");
    let (premiere, sinon) = promesse(&suites);
    let dit = avis(&suites);
    assert!(dit[0].contains("Ctrl+Z"), "{dit:?}");
    assert!(!sinon.lu_dans(None).contains("Ctrl+Z"));
    assert!(b.chantier.tient(&premiere));
    // Un geste d'après passe devant ; défait, la première redevient la prochaine.
    let (seconde, _) = promesse(&jeter(&mut b, r"C:\a\y"));
    assert!(b.chantier.tient(&seconde) && !b.chantier.tient(&premiere));
    let _ = b.chantier.annuler(FENETRE);
    let _ = b.au_repos();
    assert!(b.chantier.tient(&premiere));
    // La corbeille vidée, plus rien ne s'en reprend.
    let _ = b.chantier.vider_la_corbeille(tout(&racine));
    assert_eq!(
        avis(&b.au_repos())[0],
        "Corbeille vidée : 2 éléments supprimés définitivement (20 o)."
    );
    assert!(!b.chantier.tient(&premiere));
    // Ce qui s'y met ensuite se reprend.
    let (apres, _) = promesse(&jeter(&mut b, r"C:\a\z"));
    assert!(b.chantier.tient(&apres));
}

/// Une autre fenêtre efface pour de bon, dans la corbeille, ce que l'avis de la première promet de reprendre.
#[test]
fn une_promesse_se_rompt_quand_l_element_est_efface_pour_de_bon() {
    let mut b = simule();
    let (premiere, _) = promesse(&jeter(&mut b, r"C:\a\x"));
    let effacer = |b: &mut Banc, jete: &str| {
        let origine = Origine::de(FENETRE + 1, Montre::Corbeille);
        let reserve = (b.chantier).reserver_la_suppression(origine, vec![jete.into()]);
        let _ = b.chantier.confirmer_la_reserve(reserve);
        b.au_repos_de_toutes();
    };
    effacer(&mut b, r"C:\$Recycle.Bin\Fictif\$R7");
    assert!(b.chantier.tient(&premiere), "un autre élément");
    effacer(&mut b, r"C:\$RECYCLE.BIN\Fictif\$R0");
    assert!(!b.chantier.tient(&premiere));
}

/// Jeter, restaurer, Ctrl+Z (il y retourne, sous un autre nom), Ctrl+Z : il revient.
#[test]
fn ctrl_z_deux_fois_apres_une_restauration_le_ramene() {
    let mut b = simule();
    let _ = jeter(&mut b, r"C:\a\x");
    let element = |jete: &str| ALaCorbeille {
        origine: r"C:\a\x".into(),
        dans_la_corbeille: jete.into(),
    };
    let premier = element(r"C:\$Recycle.Bin\Fictif\$R0");
    let _ = b.chantier.restaurer(FENETRE, vec![premier]);
    let _ = b.au_repos();
    let nouveau = element(r"C:\$Recycle.Bin\Fictif\$RNEUF");
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: Some(Faite::Corbeille {
            elements: vec![nouveau.clone()],
        }),
        avance: true,
        ..Bilan::default()
    });
    for _ in 0..2 {
        let _ = b.chantier.annuler(FENETRE);
        let _ = b.au_repos();
    }
    assert_eq!(
        b.fictif.demandes.borrow().last(),
        Some(&Demande::Inverse(Inverse::Restaurer(vec![nouveau])))
    );
}

/// Sur une clé USB ou un partage, Ctrl+Z effacerait pour de bon au lieu de remettre à la corbeille.
#[test]
fn une_restauration_sans_retour_ne_promet_pas_ctrl_z() {
    for (sans_retour, promet) in [(false, true), (true, false)] {
        let mut b = simule();
        let element = ALaCorbeille {
            origine: r"E:\x".into(),
            dans_la_corbeille: JETE.into(),
        };
        let paires = vec![(PathBuf::from(JETE), element.origine.clone())];
        b.fictif.bilans.borrow_mut().push_back(Bilan {
            faite: Some(Faite::Restauration { paires }),
            avance: true,
            sans_retour,
            ..Bilan::default()
        });
        let _ = b.chantier.restaurer(FENETRE, vec![element]);
        let suites = b.au_repos();
        assert!(avis(&suites)[0].starts_with("1 élément restauré."));
        assert_eq!(avis(&suites)[0].contains("Ctrl+Z"), promet);
        let promesses = suites
            .iter()
            .filter(|s| matches!(s, Suite::Promesse { .. }));
        assert_eq!(promesses.count(), usize::from(promet));
    }
}

#[test]
fn un_arret_dit_combien_sont_faits_et_combien_restent() {
    let jetes = || -> Vec<PathBuf> {
        let nom = |n| format!(r"C:\$Recycle.Bin\S-1\$R{n}.txt").into();
        (0..5).map(nom).collect()
    };
    let arrete = |faite| Bilan {
        annulee: true,
        avance: true,
        faite,
        restes: jetes()[3..].to_vec(),
        ..Bilan::default()
    };
    let mut b = simule();
    b.fictif.bilans.borrow_mut().push_back(arrete(None));
    let origine = Origine::de(FENETRE, Montre::Corbeille);
    let reserve = b.chantier.reserver_la_suppression(origine, jetes());
    let _ = b.chantier.confirmer_la_reserve(reserve);
    assert_eq!(
        avis(&b.au_repos()),
        ["Suppression arrêtée : 3 éléments supprimés définitivement, 2 encore là."]
    );
    let element = |jete: &PathBuf| ALaCorbeille {
        origine: r"C:\a\x".into(),
        dans_la_corbeille: jete.clone(),
    };
    let partis = jetes().into_iter().take(3);
    let faite = Faite::Restauration {
        paires: partis.map(|j| (j, r"C:\a\x".into())).collect(),
    };
    b.fictif.bilans.borrow_mut().push_back(arrete(Some(faite)));
    let elements = jetes().iter().map(element).collect();
    let _ = b.chantier.restaurer(FENETRE, elements);
    assert_eq!(
        avis(&b.au_repos()),
        ["Restauration arrêtée : 3 éléments restaurés, 2 encore à la corbeille."]
    );
}

/// Un essai qui oublie le ramasseur laisserait ses fichiers dans la vraie corbeille. La cible n'existe pas :
/// sans le garde-fou, rien n'y irait non plus.
#[test]
#[should_panic(expected = "sans ramasseur")]
fn sans_ramasseur_rien_ne_va_a_la_vraie_corbeille() {
    let tmp = tempfile::tempdir().unwrap();
    let absent = tmp.path().join("absent.txt");
    let mut b = banc(Rc::new(Fictif::dans(tmp.path().to_path_buf())));
    let _ = b.chantier.supprimer(FENETRE, vec![absent], false);
    b.au_repos();
}

/// Une seule opération qui la touche la garde, en cours ou en attente ; les autres non.
#[test]
fn elle_ne_se_vide_pas_tant_qu_une_operation_la_touche() {
    let tmp = tempfile::tempdir().unwrap();
    let dossier = || PathBuf::from(r"C:\d");
    let la_touchent = [
        Demande::Corbeille {
            cibles: vec![r"C:\a\x".into()],
        },
        Demande::Supprimer {
            cibles: vec![JETE.into()],
        },
        Demande::Copier {
            sources: vec![JETE.into()],
            dossier: dossier(),
        },
        Demande::Deplacer {
            sources: vec![JETE.into()],
            dossier: dossier(),
        },
    ];
    let sans_elle = Demande::Copier {
        sources: vec![r"C:\a\x".into()],
        dossier: dossier(),
    };
    for (demande, refuse) in
        (la_touchent.into_iter().map(|d| (d, true))).chain([(sans_elle, false)])
    {
        let mut b = simule();
        let racine = fausse(&b, tmp.path());
        b.fictif.retenir.set(true);
        let _ = match demande.clone() {
            Demande::Corbeille { cibles } => b.chantier.supprimer(FENETRE, cibles, false),
            Demande::Supprimer { cibles } => {
                let origine = Origine::de(FENETRE, Montre::Corbeille);
                let reserve = b.chantier.reserver_la_suppression(origine, cibles);
                b.chantier.confirmer_la_reserve(reserve)
            }
            Demande::Copier { sources, dossier } => {
                b.chantier
                    .deposer(depot(sources, dossier, EffetsDepot::COPIE))
            }
            Demande::Deplacer { sources, dossier } => {
                b.chantier
                    .deposer(depot(sources, dossier, EffetsDepot::DEPLACEMENT))
            }
            autre => unreachable!("{autre:?}"),
        };
        assert_eq!(b.chantier.touche_la_corbeille(), refuse, "{demande:?}");
        let suites = b.chantier.vider_la_corbeille(tout(&racine));
        assert_eq!(avis(&suites) == [CORBEILLE_OCCUPEE], refuse, "{demande:?}");
        // Une copie relève d'abord ses témoins : elle n'est peut-être pas encore partie.
        b.fictif.retenir.set(false);
        b.fictif.finir();
        let _ = b.au_repos();
        let vidages = b.fictif.fausse_corbeille.vidages().len();
        assert_eq!(vidages, usize::from(!refuse), "{demande:?}");
        fs::remove_dir_all(&racine.dossier).unwrap();
    }
}

/// Jetés, restaurés, puis rejetés par Ctrl+Z : l'interface attend pendant que le journal les suit un à un.
#[test]
fn quatre_mille_rejetes_se_suivent_vite() {
    let mut b = simule();
    let nombre = 4_000;
    let origine = |i: usize| PathBuf::from(format!(r"C:\Photos\Été\IMG_{i:06}.jpg"));
    let elements = |nom: &str| -> Vec<ALaCorbeille> {
        let element = |i| ALaCorbeille {
            origine: origine(i),
            dans_la_corbeille: format!(r"C:\$Recycle.Bin\Fictif\$R{nom}{i:06}.jpg").into(),
        };
        (0..nombre).map(element).collect()
    };
    let corbeille = |nom| Bilan {
        faite: Some(Faite::Corbeille {
            elements: elements(nom),
        }),
        avance: true,
        ..Bilan::default()
    };
    b.fictif.bilans.borrow_mut().push_back(corbeille("A"));
    let _ = b
        .chantier
        .supprimer(FENETRE, (0..nombre).map(origine).collect(), false);
    let _ = b.au_repos();
    let _ = b.chantier.restaurer(FENETRE, elements("A"));
    let _ = b.au_repos();
    b.fictif.bilans.borrow_mut().push_back(corbeille("B"));
    let _ = b.chantier.annuler(FENETRE);
    let debut = Instant::now();
    let _ = b.au_repos();
    let duree = debut.elapsed();
    let _ = b.chantier.annuler(FENETRE);
    let _ = b.au_repos();
    assert!(
        b.fictif.demandes.borrow().last()
            == Some(&Demande::Inverse(Inverse::Restaurer(elements("B")))),
        "les nouveaux noms"
    );
    assert!(duree < Duration::from_secs(3), "{duree:?}");
}
