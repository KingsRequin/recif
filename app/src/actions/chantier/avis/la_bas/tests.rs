use std::borrow::Cow;

use recif_core::citation::sans_delimiteurs;
use recif_core::distant::{AEffacer, Alias, Manquant, SiPris};

use super::*;

fn lieu(chemin: &str) -> LieuDistant {
    LieuDistant {
        hote: Hote::Serveur(Alias::new("alpha").unwrap()),
        chemin: CheminDistant::new(chemin).unwrap(),
    }
}

fn nom(nom: &str) -> NomDistant {
    NomDistant::new(nom).unwrap()
}

fn manque(chemin: &str, defaut: Defaut, raison: &'static str) -> Manquant {
    Manquant {
        chemin: chemin.to_owned(),
        defaut,
        raison: Cow::Borrowed(raison),
    }
}

fn demandes() -> [DemandeDistante; 5] {
    let ici = lieu("/srv/app");
    [
        DemandeDistante::Envoyer {
            sources: vec!["x".into()],
            vers: ici.clone(),
            si_pris: SiPris::default(),
            cites: Vec::new(),
            attendus: Vec::new(),
            recreer: false,
            nuage_accepte: false,
        },
        DemandeDistante::Creer {
            dans: ici.clone(),
            nom: nom("x"),
            dossier: true,
        },
        DemandeDistante::Renommer {
            dans: ici.clone(),
            nom: nom("x"),
            nouveau: nom("y"),
        },
        DemandeDistante::Deplacer {
            de: ici.clone(),
            noms: vec![nom("x")],
            vers: lieu("/srv/autre").chemin,
        },
        DemandeDistante::Supprimer {
            de: ici,
            noms: vec![nom("x")],
            quoi: AEffacer::default(),
        },
    ]
}

fn dit(demande: DemandeDistante, bilan: &Bilan) -> String {
    let dit = dire(&Demande::Distante(demande), bilan, false);
    sans_delimiteurs(&dit.unwrap_or_default())
}

/// Réussi, raté, perdu : la phrase de chaque geste. Aucune ne parle d'une corbeille, ni ne propose Ctrl+Z.
#[test]
fn chaque_fin_a_sa_phrase() {
    let reussis = [
        "1 élément copié dans « app ».",
        "",
        "",
        "1 élément déplacé dans « autre ».",
        "1 élément supprimé définitivement.",
    ];
    let rates = [
        "Rien n'a été copié. 1 élément n'a pas pu être copié : « x », ce lieu en refuse l'accès.",
        "« x » n'a pas été créé : ce lieu en refuse l'accès.",
        "« x » n'a pas été renommé : ce lieu en refuse l'accès.",
        "Rien n'a été déplacé. 1 élément n'a pas pu être déplacé : « x », ce lieu en refuse l'accès.",
        "Rien n'a été supprimé. 1 élément n'a pas pu être supprimé : « x », ce lieu en refuse l'accès.",
    ];
    let perdus = [
        "À vérifier : « x », Récif ne sait pas.",
        "« x » : Récif ne sait pas.",
        "« x » : Récif ne sait pas.",
        "À vérifier : « x », Récif ne sait pas.",
        "À vérifier : « x », Récif ne sait pas.",
    ];
    for (rang, demande) in demandes().into_iter().enumerate() {
        let reussi = Bilan {
            avance: true,
            distant: Some(BilanDistant {
                crees: vec![lieu("/srv/app/x")],
                supprimes: 1,
                ..BilanDistant::default()
            }),
            ..Bilan::default()
        };
        let avec = |defaut, raison| {
            let manquants = vec![manque("x", defaut, raison)];
            Bilan {
                distant: Some(BilanDistant {
                    rates: usize::from(defaut == Defaut::Rate),
                    incertains: usize::from(defaut == Defaut::Incertain),
                    restes: vec![lieu("/srv/app/x")],
                    manquants: manquants.into(),
                    ..BilanDistant::default()
                }),
                ..Bilan::default()
            }
        };
        let rate = avec(Defaut::Rate, "Ce lieu en refuse l'accès.");
        let perdu = avec(Defaut::Incertain, "Récif ne sait pas.");
        let dits = [&reussi, &rate, &perdu].map(|bilan| dit(demande.clone(), bilan));
        assert_eq!(dits, [reussis[rang], rates[rang], perdus[rang]]);
        for dit in dits {
            assert!(!dit.contains("orbeille") && !dit.contains("Ctrl"), "{dit}");
        }
        assert_eq!(
            [&reussi, &rate, &perdu].map(est_a_garder),
            [false, true, true]
        );
    }
}

/// L'arrêt est tombé pendant un effacement : rien ne prouve que tout le reste est encore là.
#[test]
fn un_arret_incertain_n_affirme_rien_du_reste() {
    let [.., supprimer] = demandes();
    for (incertains, affirme) in [(0, true), (1, false)] {
        let manquants = vec![manque("x", Defaut::Incertain, "Récif ne sait pas."); incertains];
        let bilan = Bilan {
            annulee: true,
            avance: true,
            distant: Some(BilanDistant {
                supprimes: 5,
                incertains,
                restes: vec![lieu("/srv/app/x")],
                manquants: manquants.into(),
                ..BilanDistant::default()
            }),
            ..Bilan::default()
        };
        let dit = dit(supprimer.clone(), &bilan);
        assert_eq!(dit.contains("Le reste est encore là"), affirme, "{dit}");
        assert_eq!(dit.contains("À vérifier"), !affirme, "{dit}");
    }
}

#[test]
fn une_suppression_dit_ce_qui_est_parti() {
    let [.., supprimer] = demandes();
    let bilan = |supprimes, annulee, reste| Bilan {
        annulee,
        avance: supprimes > 0,
        distant: Some(BilanDistant {
            supprimes,
            restes: if reste {
                vec![lieu("/srv/app/x")]
            } else {
                Vec::new()
            },
            ..BilanDistant::default()
        }),
        ..Bilan::default()
    };
    let dit = |bilan| dit(supprimer.clone(), &bilan);
    assert_eq!(
        dit(bilan(214, false, false)),
        "214 éléments supprimés définitivement, contenu des dossiers compris."
    );
    assert_eq!(
        dit(bilan(1, true, true)),
        "Suppression arrêtée : 1 élément supprimé définitivement. Le reste est encore là."
    );
    assert_eq!(
        dit(bilan(0, true, true)),
        "Suppression arrêtée : rien n'a été supprimé."
    );
    assert!(!est_a_garder(&bilan(0, true, false)));
    assert!(est_a_garder(&bilan(1, true, true)));
}

/// Le serveur accepte un nom que Windows refuse : l'avis prévient.
#[test]
fn un_nom_etranger_previent() {
    let bilan = Bilan {
        distant: Some(BilanDistant {
            crees: vec![lieu("/srv/app/a:b")],
            ..BilanDistant::default()
        }),
        ..Bilan::default()
    };
    let renommer = DemandeDistante::Renommer {
        dans: lieu("/srv/app"),
        nom: nom("a"),
        nouveau: nom("a:b"),
    };
    assert!(dit(renommer, &bilan).starts_with("Windows n'accepte pas « a:b »"));
}
