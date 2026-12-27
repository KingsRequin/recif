//! Chaque sortie de la porte, sur un monde qui n'ouvre rien.

use std::cell::Cell;

use super::*;
use crate::monde::faux::Faux;

const RECIF: Option<&str> = Some(r"C:\Récif\recif.exe");
const CORBEILLE: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
const CE_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
const PANNEAU: &str = "::{26EE0668-A00A-44D7-9371-BEB064C98683}";

const APPLI: &str = r"::{4234D49B-0245-4DF3-B780-3893943456E1}\jeu";

/// Récif tourne, et montre ce qu'on lui demande.
fn vivant() -> Faux {
    Faux {
        dossiers: vec![r"C:\a b", r"D:\", r"C:\Téléchargements", r"\\?\C:\long"],
        fichiers: vec![r"C:\a b\jeu.exe", r"C:\a b\archive.ZIP"],
        objets: vec![
            (
                "shell:Downloads",
                r"C:\Téléchargements",
                Some(r"C:\Téléchargements"),
            ),
            ("shell:RecycleBinFolder", CORBEILLE, None),
            ("shell:MyComputerFolder", CE_PC, None),
            (PANNEAU, PANNEAU, None),
            (
                r"shell:Downloads\x.exe",
                r"C:\a b\jeu.exe",
                Some(r"C:\a b\jeu.exe"),
            ),
            (
                r"::{374DE290-123F-4565-9164-39C4925E467B}\C:\a b\jeu.exe",
                r"C:\a b\jeu.exe",
                Some(r"C:\a b\jeu.exe"),
            ),
            (r"shell:AppsFolder\jeu", APPLI, None),
        ],
        applis: vec![APPLI],
        instance: Some(Issue::Montre),
        recif: RECIF,
        ..Faux::default()
    }
}

#[track_caller]
fn fait(monde: &Faux, objet: &str, attendus: &[&str]) {
    assert!(ouvrir(monde, Some(OsStr::new(objet))), "{objet}");
    assert_eq!(monde.faits.take(), attendus, "{objet}");
    assert_eq!(monde.fenetres.take(), 1, "{objet}");
}

#[test]
fn les_dossiers_d_un_disque_vont_a_recif() {
    for dossier in [r"C:\a b", r"D:\", r"\\?\C:\long"] {
        fait(
            &vivant(),
            dossier,
            &[
                &format!("demande {dossier} 1s"),
                &format!("attend {dossier}"),
            ],
        );
    }
    fait(
        &vivant(),
        "shell:Downloads",
        &[
            r"demande C:\Téléchargements 1s",
            r"attend C:\Téléchargements",
        ],
    );
    // Un disque qui se réveille : Récif sait l'attendre.
    let monde = Faux {
        muets: vec![r"E:\lent"],
        ..vivant()
    };
    fait(
        &monde,
        r"E:\lent",
        &[r"demande E:\lent 1s", r"attend E:\lent"],
    );
}

#[test]
fn la_corbeille_et_ce_pc_vont_a_recif() {
    let basse = CORBEILLE.to_lowercase();
    let prefixe = format!("shell:{CORBEILLE}");
    for objet in [CORBEILLE, &basse, &prefixe, "shell:RecycleBinFolder"] {
        fait(&vivant(), objet, &["demande Corbeille 1s"]);
    }
    for objet in [CE_PC, "shell:MyComputerFolder"] {
        fait(&vivant(), objet, &["demande Depart 1s"]);
    }
}

/// « Afficher dans le dossier » : le dossier se montre d'abord, l'élément se choisit après.
#[test]
fn l_element_nomme_ensuite_se_choisit() {
    let monde = Faux {
        choix: Some("x.txt"),
        ..vivant()
    };
    let suite = [
        r"demande C:\a b 1s",
        r"attend C:\a b",
        r"choisit x.txt dans C:\a b",
    ];
    fait(&monde, r"C:\a b", &suite);
    // Rien ne s'attend dans la corbeille, ni quand l'Explorateur a ouvert le dossier.
    fait(&monde, CORBEILLE, &["demande Corbeille 1s"]);
    let monde = Faux {
        instance: Some(Issue::Muette),
        ..monde
    };
    fait(&monde, r"C:\a b", &[r"demande C:\a b 1s", r"cle C:\a b"]);
}

#[test]
fn le_reste_va_a_l_explorateur() {
    for objet in [
        PANNEAU,
        "search-ms:query=a&crumb=b",
        r"\\serveur\partage",
        r"\\?\UNC\serveur\partage",
        r"C:\a b\archive.ZIP",
        r"C:\parti",
    ] {
        fait(&vivant(), objet, &[&format!("cle {objet}")]);
    }
    // Un programme se lancerait, même nommé par le shell ; un nom trompeur ouvrirait le voisin ; le reste ne dit rien.
    for objet in [
        r"C:\a b\jeu.exe",
        r"shell:Downloads\x.exe",
        r"::{374DE290-123F-4565-9164-39C4925E467B}\C:\a b\jeu.exe",
        r"shell:AppsFolder\jeu",
        "shell:inconnu",
        r"C:\a b ",
        "/select,C:\\a",
        "a b",
        "D:",
    ] {
        fait(&vivant(), objet, &["cle (rien)"]);
    }
    let monde = vivant();
    assert!(ouvrir(&monde, None));
    assert_eq!(monde.faits.take(), ["cle (rien)"]);
}

#[test]
fn figee_recif_laisse_la_place_une_seule_fois() {
    let monde = || Faux {
        instance: Some(Issue::Muette),
        ..vivant()
    };
    fait(&monde(), r"C:\a b", &[r"demande C:\a b 1s", r"cle C:\a b"]);
    fait(
        &monde(),
        CE_PC,
        &["demande Depart 1s", &format!("cle {CE_PC}")],
    );
}

#[test]
fn absente_recif_se_lance() {
    let absent = |neuve, pannes| Faux {
        instance: None,
        neuve,
        pannes,
        ..vivant()
    };
    let debut = [r"demande C:\a b 1s", "recif --fond", r"demande C:\a b 5s"];
    let montre = [&debut[..], &[r"attend C:\a b"]].concat();
    fait(&absent(Some(Issue::Montre), vec![]), r"C:\a b", &montre);
    // Il ne naît pas à temps, ou ne se lance pas.
    for neuve in [None, Some(Issue::Muette), Some(Issue::Incomprise)] {
        let suite = [&debut[..], &[r"cle C:\a b"]].concat();
        fait(&absent(neuve, vec![]), r"C:\a b", &suite);
    }
    let suite = [&debut[..2], &[r"cle C:\a b"]].concat();
    fait(&absent(None, vec!["recif"]), r"C:\a b", &suite);
}

#[test]
fn un_recif_d_avant_recoit_le_dossier_a_son_lancement() {
    let ancien = |recif, pannes| Faux {
        instance: Some(Issue::Incomprise),
        recif,
        pannes,
        ..vivant()
    };
    let monde = ancien(RECIF, vec![]);
    fait(&monde, r"C:\a b", &[r"demande C:\a b 1s", r"recif C:\a b"]);
    fait(
        &monde,
        CORBEILLE,
        &["demande Corbeille 1s", &format!("cle {CORBEILLE}")],
    );
    let suite = [r"demande C:\a b 1s", r"recif C:\a b", r"cle C:\a b"];
    fait(&ancien(RECIF, vec!["recif"]), r"C:\a b", &suite);
    fait(
        &ancien(None, vec![]),
        r"C:\a b",
        &[r"demande C:\a b 1s", r"cle C:\a b"],
    );
}

#[test]
fn pendant_une_installation_rien_n_est_demande_a_recif() {
    let monde = Faux {
        installation: true,
        instance: None,
        ..vivant()
    };
    fait(&monde, r"C:\a b", &[r"cle C:\a b"]);
}

#[test]
fn recif_parti_les_cles_se_rendent_avant_tout() {
    let parti = |pannes| Faux {
        instance: None,
        recif: None,
        pannes,
        ..vivant()
    };
    let monde = parti(vec![]);
    assert!(ouvrir(&monde, Some(OsStr::new(r"C:\a b"))));
    let faits = monde.faits.take();
    assert_eq!(faits[..3], [r"demande C:\a b 1s", "rendre", r"cle C:\a b"]);
    assert!(faits.len() == 4 && faits[3].contains("introuvable"));
    // Les clés ne se rendent pas : le dossier s'ouvre quand même, et le secours se dit.
    let monde = parti(vec!["rendre"]);
    assert!(ouvrir(&monde, Some(OsStr::new(r"C:\a b"))));
    let faits = monde.faits.take();
    assert_eq!(faits[..3], [r"demande C:\a b 1s", "rendre", r"cle C:\a b"]);
    let secours = r#"-File "C:\Local\Recif\rendre-windows.ps1""#;
    assert!(faits[3].contains(secours), "{faits:?}");
}

#[test]
fn un_moyen_en_panne_laisse_la_place_au_suivant() {
    let monde = Faux {
        pannes: vec!["cle"],
        ..vivant()
    };
    let objet = format!("explorateur {PANNEAU}");
    fait(&monde, PANNEAU, &[&format!("cle {PANNEAU}"), &objet]);
}

/// Le même objet rouvert à la suite, vite ou non : l'interrupteur reste allumé, quoi que fasse l'Explorateur.
#[test]
fn des_gestes_nerveux_n_eteignent_jamais_l_interrupteur() {
    let cas = |pannes, instance, installation| Faux {
        pannes,
        instance: Some(instance),
        installation,
        ..vivant()
    };
    for apres in [80, 400, 2_000, 20_000] {
        for objet in [PANNEAU, r"C:\a b", r"C:\a b\jeu.exe", CE_PC] {
            for monde in [
                cas(vec![], Issue::Montre, false),
                // Récif figé, puis une installation en cours.
                cas(vec![], Issue::Muette, false),
                cas(vec![], Issue::Montre, true),
                cas(vec!["cle"], Issue::Muette, false),
            ] {
                for geste in 1..=30 {
                    assert!(monde.encore(apres, OsStr::new(objet)));
                    let faits = monde.faits.take();
                    let dit = format!("{objet}, geste {geste} : {faits:?}");
                    assert_eq!(monde.fenetres.take(), 1, "{dit}");
                    assert!(!faits.iter().any(|fait| fait == "rendre"), "{dit}");
                    // Récif retrouvé, il reprend ses dossiers aussitôt.
                    if objet == r"C:\a b" && !monde.installation {
                        assert!(faits[0].starts_with("demande"), "{dit}");
                    }
                }
            }
        }
    }
}

/// Après le dernier moyen, il se répète ; les clés se rendent au cinquième retour.
#[test]
fn les_cles_se_rendent_apres_cinq_retours() {
    let monde = Faux {
        renvois: vec!["cle", "explorateur"],
        tour: 200,
        ..vivant()
    };
    ouvrir(&monde, Some(OsStr::new(PANNEAU)));
    let gestes: Vec<_> = monde.faits.take();
    let gestes: Vec<_> = gestes
        .iter()
        .map(|fait| fait.split(' ').next().unwrap())
        .collect();
    let mut attendus = vec!["cle"];
    attendus.extend(["explorateur"; 4]);
    attendus.extend(["rendre", "explorateur", "boîte"]);
    assert_eq!(gestes, attendus);
}

#[test]
fn un_explorateur_qui_ne_repond_pas_n_en_ouvre_pas_deux() {
    let muet = io::ErrorKind::TimedOut;
    for (suite, ouvert) in [(Ok(()), true), (Err(muet), false)] {
        let monde = Faux {
            lente: Some(suite),
            ..vivant()
        };
        assert_eq!(ouvrir(&monde, Some(OsStr::new(PANNEAU))), ouvert);
        let faits = monde.faits.take();
        assert_eq!(faits[0], format!("cle {PANNEAU}"));
        assert!(faits[1].contains("ne répond pas"), "{faits:?}");
        // La porte ne finit pas avant lui : l'ouverture se perdrait.
        assert_eq!(faits[2..], ["attend la clé"]);
        assert_eq!(monde.fenetres.get(), u32::from(ouvert));
    }
    // Il finit par refuser : rien ne s'ouvrira plus par là.
    let monde = Faux {
        lente: Some(Err(io::ErrorKind::Other)),
        ..vivant()
    };
    assert!(ouvrir(&monde, Some(OsStr::new(PANNEAU))));
    assert_eq!(
        monde.faits.take()[2..],
        ["attend la clé", &format!("explorateur {PANNEAU}")]
    );
}

/// L'inscription a pris la demande d'une autre appli, et le dossier n'est plus à l'écran : il se rouvre.
#[test]
fn un_choix_que_recif_ne_prend_pas_rouvre_le_dossier() {
    let monde = |refus, apres_un_refus| Faux {
        choix: Some("x.txt"),
        refus: Cell::new(refus),
        apres_un_refus: Cell::new(apres_un_refus),
        neuve: Some(Issue::Montre),
        ..vivant()
    };
    let debut = [
        r"demande C:\a b 1s",
        r"attend C:\a b",
        r"choisit x.txt dans C:\a b",
        r"demande C:\a b 1s",
    ];
    let suivi = |suite: &[&'static str]| [&debut[..], suite].concat();
    let choisit = r"choisit x.txt dans C:\a b";
    fait(&monde(1, None), r"C:\a b", &suivi(&[choisit]));
    // Récif ne répond plus, ou s'est arrêté entre-temps.
    let muette = monde(1, Some(Some(Issue::Muette)));
    fait(&muette, r"C:\a b", &suivi(&[r"cle C:\a b"]));
    let relance = ["recif --fond", r"demande C:\a b 5s", choisit];
    fait(&monde(1, Some(None)), r"C:\a b", &suivi(&relance));
    // Refusé encore, le dossier est au moins rouvert.
    let deux = monde(2, None);
    assert!(ouvrir(&deux, Some(OsStr::new(r"C:\a b"))));
    assert_eq!(deux.faits.take(), suivi(&[choisit]));
}

/// Le shell muet, rien ne dit que cet objet se montre ; mais Windows ne donne à la porte que ce qu'il tient pour un dossier.
#[test]
fn un_shell_muet_n_ouvre_pas_autre_chose() {
    let monde = Faux {
        shell_muet: true,
        ..vivant()
    };
    fait(&monde, PANNEAU, &[&format!("cle {PANNEAU}")]);
    fait(&monde, "shell:Downloads", &["cle shell:Downloads"]);
}

#[test]
fn une_panique_ouvre_l_explorateur() {
    let panique = |paniques| Faux {
        paniques,
        ..vivant()
    };
    let suite = [r"demande C:\a b 1s", r"cle C:\a b"];
    fait(&panique(vec!["demande"]), r"C:\a b", &suite);
    // Rendre panique aussi : l'Explorateur, sans rien lui dire.
    let suite = [r"demande C:\a b 1s", r"cle C:\a b", "explorateur (rien)"];
    fait(&panique(vec!["demande", "cle"]), r"C:\a b", &suite);
    // Le dossier déjà montré, rien d'autre ne s'ouvre.
    let suite = [r"demande C:\a b 1s", r"attend C:\a b"];
    fait(&panique(vec!["attend"]), r"C:\a b", &suite);
}

/// Tous les croisements de ce qui échoue et de ce que Windows renvoie : la porte finit, par une fenêtre ou par une boîte
/// qui dit le secours, et jamais par une fenêtre de trop.
#[test]
fn une_boucle_finit_toujours() {
    let sous_ensembles = |noms: &[&'static str]| -> Vec<Vec<&'static str>> {
        let de = |bits: usize| (0..noms.len()).filter(move |rang| bits >> rang & 1 == 1);
        let tous = 0..1 << noms.len();
        tous.map(|bits| de(bits).map(|rang| noms[rang]).collect())
            .collect()
    };
    let mut essais = 0;
    for pannes in sous_ensembles(&["cle", "explorateur", "marquer", "rendre"]) {
        for renvois in sous_ensembles(&["cle", "explorateur"]) {
            for instance in [None, Some(Issue::Muette), Some(Issue::Incomprise)] {
                for recif in [None, RECIF] {
                    for objet in [
                        Some(PANNEAU),
                        Some(r"C:\a b"),
                        Some("shell:Downloads"),
                        None,
                    ] {
                        // Des tours vifs, puis lents, l'utilisateur immobile ou qui ne lâche pas la souris.
                        for (tour, agite) in
                            [(200, false), (200, true), (8_000, false), (40_000, true)]
                        {
                            let monde = Faux {
                                tour,
                                agite,
                                pannes: pannes.clone(),
                                renvois: renvois.clone(),
                                instance,
                                recif,
                                ..vivant()
                            };
                            ouvrir(&monde, objet.map(OsStr::new));
                            let faits = monde.faits.take();
                            let cas = format!(
                                "{pannes:?} {renvois:?} {instance:?} {recif:?} {objet:?} {tour} {agite}"
                            );
                            let secours = faits.iter().any(|fait| fait.starts_with("boîte"));
                            match monde.fenetres.get() {
                                0 => assert!(secours, "{cas} : {faits:#?}"),
                                1 => {}
                                n => panic!("{cas} : {n} fenêtres, {faits:#?}"),
                            }
                            // Sans panne des clés ni de l'Explorateur, une fenêtre s'ouvre à coup sûr.
                            if !pannes.contains(&"rendre") && !pannes.contains(&"explorateur") {
                                assert_eq!(monde.fenetres.get(), 1, "{cas} : {faits:#?}");
                            }
                            essais += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(essais, 16 * 4 * 3 * 2 * 4 * 4);
}
