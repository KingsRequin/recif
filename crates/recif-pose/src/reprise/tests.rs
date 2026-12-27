//! La coupure, partout : après chaque appel au disque de l'échange, du retour et de la reprise elle-même.

use std::fs;

use essais_par_regles::prelude::*;

use super::*;
use crate::coupure::{Accident, Fin, essayer};
use crate::essais::*;
use crate::veilleur::{Chute, Issue, poser, revenir};

const TOUTES: [Neuve; 6] = [
    Neuve::Tient,
    Neuve::MeurtAussitot,
    Neuve::MeurtApresAvoirParle,
    Neuve::NeDitRien,
    Neuve::NeDemarrePas,
    Neuve::SArreteProprement,
];

/// Chaque sorte de neuve sur son fil : ce sont des milliers d'échanges.
fn pour_chacune(essai: impl Fn(Neuve) + Sync) {
    std::thread::scope(|fils| {
        for neuve in TOUTES {
            let essai = &essai;
            fils.spawn(move || essai(neuve));
        }
    });
}

/// Un nombre d'appels qu'aucun geste n'atteint : au-delà, l'essai tournerait sans fin.
const SANS_FIN: usize = 400;

/// Un processus de cette session, qui ne vit plus.
fn mort() -> Processus {
    let moi = Processus::courant();
    Processus {
        ne: moi.ne + 1,
        ..moi
    }
}

fn inscrire_un_mort(lieux: &Lieux, mort: Processus) {
    let inscrit = epreuve::lire(lieux).unwrap();
    let ouverte = Some(mort);
    epreuve::ecrire(lieux, &Epreuve { ouverte, ..inscrit }).unwrap();
}

/// L'épreuve d'une version posée, où ce processus-ci est inscrit.
fn a_l_epreuve() -> Poste {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser(&poste.neuve(), &poste.lieux, &monde), Issue::Posee);
    epreuve::ecrire(
        &poste.lieux,
        &Epreuve {
            ouverte: None,
            ..epreuve::lire(&poste.lieux).unwrap()
        },
    )
    .unwrap();
    assert_eq!(reprendre(&poste.lieux), Reprise::Rien);
    poste
}

#[test]
fn reprise_incertaine_conserve_le_journal_et_la_sauvegarde() {
    use std::os::windows::fs::OpenOptionsExt;
    let poste = a_l_epreuve();
    let lieux = &poste.lieux;
    let pose = Pose {
        etape: veilleur::Etape::Echangee,
        version: version("0.2.0"),
        locale: false,
        neuve: disque::empreinte(&lieux.exe()).unwrap(),
        ancienne: Some(disque::empreinte(&lieux.precedent()).unwrap()),
        avant: Some(version("0.1.0")),
        retour: None,
    };
    disque::ecrire_json(&lieux.journal(), &pose).unwrap();
    let tenu = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(lieux.exe())
        .unwrap();
    assert_eq!(reprendre(lieux), Reprise::Rien);
    assert_eq!(Pose::lire(lieux).unwrap(), Some(pose.clone()));
    assert_eq!(poste.lu(&lieux.precedent()).unwrap(), ANCIEN);
    drop(tenu);
    assert_eq!(reprendre(lieux), Reprise::Finie(pose.version));
}

#[test]
fn reprise_incertaine_ne_deborde_pas_sur_un_compteur_sature() {
    let poste = a_l_epreuve();
    let lieux = &poste.lieux;
    let mut essai = epreuve::lire(lieux).unwrap();
    essai.chutes = u8::MAX;
    essai.ouverte = Some(mort());
    epreuve::ecrire(lieux, &essai).unwrap();
    assert_eq!(reprendre(lieux), Reprise::Revenir);
}

/// La session de Windows s'est fermée, ou le courant s'est coupé : ce n'est pas une chute, même à la première fenêtre.
#[test]
fn mort_avec_sa_session_n_est_pas_tombe() {
    let poste = a_l_epreuve();
    for _ in 0..CHUTES * 2 {
        epreuve::fenetre_montree(&poste.lieux).unwrap();
        // Né au siècle dernier.
        inscrire_un_mort(
            &poste.lieux,
            Processus {
                numero: 4,
                ne: 125_911_584_000_000_000,
            },
        );
        assert_eq!(reprendre(&poste.lieux), Reprise::Rien);
        let lue = epreuve::lire(&poste.lieux).unwrap();
        assert_eq!((lue.chutes, lue.fenetre), (0, Fenetre::Jamais));
    }
}

/// En fond, elle a tout tenu, des jours durant ; la fenêtre la tue.
#[test]
fn tombee_a_sa_premiere_fenetre_elle_rend_la_place() {
    let poste = a_l_epreuve();
    let lieux = &poste.lieux;
    assert!(epreuve::eprouvee(lieux).unwrap());
    assert!(!epreuve::eprouvee(lieux).unwrap(), "une seule fois");
    // L'échange est fini, mais celle d'avant reste.
    assert!(epreuve::est_finie(lieux));
    assert_eq!(poste.lu(&lieux.precedent()).unwrap(), ANCIEN);
    // Tomber en fond ne compte plus.
    for _ in 0..CHUTES * 2 {
        inscrire_un_mort(lieux, mort());
        assert_eq!(reprendre(lieux), Reprise::Rien);
    }
    // Une fenêtre fermée aussitôt, ou un arrêt voulu, n'a rien prouvé.
    epreuve::fenetre_montree(lieux).unwrap();
    epreuve::fenetre_cachee(lieux).unwrap();
    assert_eq!(epreuve::lire(lieux).unwrap().fenetre, Fenetre::Jamais);
    epreuve::fenetre_montree(lieux).unwrap();
    epreuve::finie_proprement(lieux).unwrap();
    assert_eq!(reprendre(lieux), Reprise::Rien);
    epreuve::fenetre_montree(lieux).unwrap();
    inscrire_un_mort(lieux, mort());
    assert_eq!(reprendre(lieux), Reprise::Revenir);
    assert_eq!(demarrer(&poste), ANCIEN);
    assert!(epreuve::est_refusee(lieux, version("0.2.0")));
}

/// L'arrêt voulu s'écrit du fil de l'interface, la fenêtre d'un ouvrier : l'un n'efface pas ce que l'autre a écrit.
#[test]
fn un_arret_voulu_n_est_jamais_oublie() {
    let poste = a_l_epreuve();
    let lieux = &poste.lieux;
    let inscrite = epreuve::lire(lieux).unwrap();
    for tour in 0..300 {
        epreuve::ecrire(lieux, &inscrite).unwrap();
        std::thread::scope(|fils| {
            fils.spawn(|| epreuve::fenetre_montree(lieux).unwrap());
            fils.spawn(|| epreuve::finie_proprement(lieux).unwrap());
        });
        let lue = epreuve::lire(lieux).unwrap();
        assert_eq!(
            (lue.ouverte, lue.fenetre),
            (None, Fenetre::Jamais),
            "{tour}"
        );
    }
}

/// Dans un ordre ou dans l'autre, il faut les dix minutes et la fenêtre.
#[test]
fn vecue_et_vue_elle_est_la_pour_de_bon() {
    for fenetre_d_abord in [true, false] {
        let poste = a_l_epreuve();
        let lieux = &poste.lieux;
        let voir = || {
            epreuve::fenetre_montree(lieux).unwrap();
            assert!(epreuve::fenetre_tenue(lieux).unwrap());
        };
        if fenetre_d_abord {
            voir();
        }
        assert!(epreuve::eprouvee(lieux).unwrap());
        assert_eq!(disque::present(&lieux.epreuve()), !fenetre_d_abord);
        if !fenetre_d_abord {
            voir();
        }
        assert!(!disque::present(&lieux.epreuve()));
        assert!(!disque::present(&lieux.etat_garde()));
        assert!(disque::present(&lieux.precedent()));
    }
}

/// Ce que fait Windows au départ suivant : il lance `recif.exe`, quel qu'il soit. Rend le Récif qui tourne à la fin.
fn demarrer(poste: &Poste) -> String {
    let mut exe = poste.exe();
    assert!(
        [ANCIEN, NEUF].contains(&&*exe),
        "recif.exe n'est pas entier : {exe:?}"
    );
    match reprendre(&poste.lieux) {
        Reprise::Rien | Reprise::Finie(_) | Reprise::Defaite(_) => {}
        Reprise::Sortir => panic!("il n'y a pas de veilleur : personne ne lancerait Récif"),
        Reprise::Revenir => {
            let monde = MondeFictif::nouveau(poste, Neuve::Tient);
            let issue = revenir(&poste.lieux, &monde, Chute::TropDeChutes);
            assert_eq!(issue, Issue::Revenue(Chute::TropDeChutes, true));
            exe = monde.qui_tourne().unwrap();
        }
    }
    assert_eq!(exe, poste.exe());
    exe
}

/// Après un départ, tout est fini ou défait, et l'état va avec la version.
fn tout_est_net(poste: &Poste, quoi: &str) {
    let exe = demarrer(poste);
    rien_ne_traine(poste);
    let etat = poste.lu(&poste.etat()).unwrap();
    if exe == ANCIEN {
        assert_eq!(etat, ETAT_D_AVANT, "{quoi}");
    }
    assert!(
        [ETAT_D_AVANT, ETAT_NEUF].contains(&&*etat),
        "{quoi} : {etat:?}"
    );
    if let Some(gardee) = poste.lu(&poste.lieux.precedent()) {
        assert_eq!(gardee, ANCIEN, "{quoi}");
    }
    let lecteur = poste.lieux.programme.join("libmpv-0123456789ab.dll");
    if exe == NEUF {
        assert_eq!(poste.lu(&lecteur).unwrap(), "neuf lecteur", "{quoi}");
    }
    // Le départ d'après n'a plus rien à faire.
    assert_eq!(demarrer(poste), exe, "{quoi}");
}

/// Par la commande de l'essai : combien d'arrêts ont été simulés, pour savoir qu'il y en a eu.
fn couper_partout(neuve: Neuve) -> (usize, usize) {
    let (mut premiers, mut seconds) = (0, 0);
    for quand in 0..SANS_FIN {
        // Une première fois pour chercher où couper la reprise, puis une fois par endroit.
        for encore in 0..SANS_FIN {
            let poste = Poste::installe();
            let prete = poste.neuve();
            let monde = MondeFictif::nouveau(&poste, neuve);
            let fin = essayer(quand, Accident::Arret, || {
                poser(&prete, &poste.lieux, &monde)
            });
            if let Fin::Entiere(_, appels) = fin {
                assert!(appels <= quand);
                return (premiers, seconds);
            }
            let quoi = format!("{neuve:?}, coupé à {quand} puis à {encore}");
            let reprise = essayer(encore, Accident::Arret, || demarrer(&poste));
            tout_est_net(&poste, &quoi);
            if let Fin::Entiere(..) = reprise {
                premiers += 1;
                break;
            }
            seconds += 1;
        }
    }
    panic!("l'échange n'a pas de fin");
}

#[test]
fn coupe_apres_chaque_ecriture_recif_existe_et_se_lance() {
    pour_chacune(|neuve| {
        let (premiers, seconds) = couper_partout(neuve);
        println!("{neuve:?} : {premiers} arrêts de l'échange, {seconds} de la reprise");
        // Celle qui ne démarre pas s'arrête avant l'échange.
        let voulus = match neuve {
            Neuve::NeDemarrePas => (10, 1),
            _ => (50, 100),
        };
        assert!(premiers >= voulus.0 && seconds >= voulus.1, "{neuve:?}");
    });
}

/// Une erreur de Windows, une seule, à chaque appel : disque plein, accès refusé, fichier tenu. Jamais sans Récif.
#[test]
fn une_erreur_n_importe_ou_laisse_un_recif_qui_tourne() {
    pour_chacune(|neuve| {
        for code in [112, 5, 32] {
            for quand in 0.. {
                let poste = Poste::installe();
                let prete = poste.neuve();
                let monde = MondeFictif::nouveau(&poste, neuve);
                let erreur = Accident::Erreur(code);
                let fin = essayer(quand, erreur, || poser(&prete, &poste.lieux, &monde));
                let Fin::Entiere(issue, appels) = fin else {
                    unreachable!("aucun arrêt n'est demandé");
                };
                let quoi = format!("{neuve:?}, erreur {code} à {quand} : {issue:?}");
                assert!([ANCIEN, NEUF].contains(&&*poste.exe()), "{quoi}");
                if neuve != Neuve::SArreteProprement {
                    let jamais_arrete = monde.nes.borrow().is_empty() && monde.tourne.get();
                    assert!(jamais_arrete || monde.qui_tourne().is_some(), "{quoi}");
                }
                if let Issue::PasMaintenant(_) = issue {
                    assert_eq!(poste.exe(), ANCIEN, "{quoi}");
                }
                // `recif.exe` seul repart ; ce qui n'a pas pu se noter ou s'effacer se règle là.
                let exe = demarrer(&poste);
                assert!([ANCIEN, NEUF].contains(&&*exe), "{quoi}");
                rien_ne_traine(&poste);
                if appels <= quand {
                    break;
                }
            }
        }
    });
}

#[test]
fn trois_chutes_et_la_version_est_refusee() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser(&poste.neuve(), &poste.lieux, &monde), Issue::Posee);
    let lieux = &poste.lieux;
    // Chaque départ s'inscrit ; mort, il laisse son nom.
    let tomber = || inscrire_un_mort(lieux, mort());
    for chutes in 1..CHUTES {
        tomber();
        assert_eq!(reprendre(lieux), Reprise::Rien);
        assert_eq!(epreuve::lire(lieux).unwrap().chutes, chutes);
        // Un second lancement, pendant que le premier vit, n'est pas une chute.
        assert_eq!(reprendre(lieux), Reprise::Rien);
        assert_eq!(epreuve::lire(lieux).unwrap().chutes, chutes);
    }
    // Un arrêt voulu n'en est pas une non plus.
    epreuve::finie_proprement(lieux).unwrap();
    assert_eq!(reprendre(lieux), Reprise::Rien);
    assert_eq!(epreuve::lire(lieux).unwrap().chutes, CHUTES - 1);
    tomber();
    assert_eq!(reprendre(lieux), Reprise::Revenir);
    assert_eq!(demarrer(&poste), ANCIEN);
    assert!(epreuve::est_refusee(lieux, version("0.2.0")));
    assert_eq!(poste.lu(&poste.etat()).unwrap(), ETAT_D_AVANT);
    tout_est_net(&poste, "après le retour");
}

#[test]
fn apres_dix_minutes_l_epreuve_est_finie_et_le_menage_fait() {
    let poste = Poste::installe();
    let lieux = Lieux {
        actuelle: version("0.2.0"),
        ..poste.lieux.clone()
    };
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    // Une à nous, dont personne ne se sert plus, et une que l'utilisateur a mise sous un nom à nous.
    let perimee = lieux.programme.join("perimee");
    fs::write(&perimee, "plus vieux encore").unwrap();
    let empreinte = disque::empreinte(&perimee).unwrap();
    let nom = format!("libmpv-{}", &empreinte[..12]);
    fs::rename(&perimee, lieux.programme.join(format!("{nom}.dll"))).unwrap();
    // Les licences de chacune : elles restent ou partent avec elle.
    for dll in [&nom, "libmpv-2", "libmpv-0123456789ab"] {
        let textes = format!("{dll}-licences.txt");
        fs::write(lieux.programme.join(textes), "ses licences").unwrap();
    }
    fs::write(lieux.programme.join("libmpv-2.dll"), "la sienne").unwrap();
    fs::write(
        lieux.programme.join("libmpv-perso.dll"),
        "pas un nom de Récif",
    )
    .unwrap();
    for vieille in ["0.0.8", "0.0.9"] {
        fs::create_dir_all(lieux.compagnons(version(vieille))).unwrap();
    }
    fs::write(
        lieux.programme.join("recif.exe-1234.old"),
        "un vieux script",
    )
    .unwrap();
    fs::create_dir_all(lieux.telechargee(version("0.2.0"))).unwrap();
    fs::create_dir_all(lieux.telechargee(version("0.3.0"))).unwrap();
    assert_eq!(poser(&poste.neuve(), &poste.lieux, &monde), Issue::Posee);
    // Un autre Récif que celui qui est inscrit n'a rien prouvé.
    assert!(!epreuve::eprouvee(&lieux).unwrap());
    epreuve::finie_proprement(&lieux).unwrap();
    let inscrit = epreuve::lire(&lieux).unwrap();
    // Revenue à 0.0.8, puis passée à celle-ci : c'est elle, et non la plus récente, qu'il faut garder.
    epreuve::ecrire(
        &lieux,
        &Epreuve {
            ouverte: None,
            avant: Some(version("0.0.8")),
            ..inscrit
        },
    )
    .unwrap();
    assert_eq!(reprendre(&lieux), Reprise::Rien);
    epreuve::fenetre_montree(&lieux).unwrap();
    assert!(epreuve::fenetre_tenue(&lieux).unwrap());
    assert!(epreuve::eprouvee(&lieux).unwrap());
    assert!(!epreuve::en_cours(&lieux) && !disque::present(&lieux.etat_garde()));
    let mut restent = disque::noms(&lieux.programme);
    restent.sort();
    let attendus = [
        "compagnons",
        "libmpv-0123456789ab-licences.txt",
        "libmpv-0123456789ab.dll",
        "libmpv-2-licences.txt",
        "libmpv-2.dll",
        "libmpv-aaaaaaaaaaaa.dll",
        "libmpv-perso.dll",
        "recif.exe",
        "recif.exe.precedent",
    ];
    assert_eq!(restent, attendus);
    let mut compagnons = disque::noms(&lieux.programme.join("compagnons"));
    compagnons.sort();
    assert_eq!(compagnons, ["0.0.8", "0.2.0"]);
    assert!(!lieux.telechargee(version("0.2.0")).exists());
    assert!(
        lieux.telechargee(version("0.3.0")).exists(),
        "la suivante est peut-être prête"
    );
    assert!(!epreuve::eprouvee(&lieux).unwrap());
}

/// Pendant l'échange, un Récif lancé par l'utilisateur ne touche à rien ; pendant un retour, il laisse la place.
#[test]
fn pendant_que_le_veilleur_vit_personne_d_autre_ne_repare() {
    let poste = Poste::installe();
    let lieux = &poste.lieux;
    let vus = std::cell::RefCell::new(Vec::new());
    // Un autre fil : le verrou y est celui d'un autre.
    let regarder = || vus.borrow_mut().push(reprendre(lieux));
    let monde = MondeFictif {
        entre_temps: Some(&regarder),
        ..MondeFictif::nouveau(&poste, Neuve::MeurtApresAvoirParle)
    };
    assert_eq!(
        poser(&poste.neuve(), lieux, &monde),
        Issue::Revenue(Chute::Morte(0xC000_0005), true)
    );
    assert!(vus.borrow().len() > 10);
    assert!(
        vus.borrow().iter().all(|vu| *vu == Reprise::Rien),
        "{:?}",
        vus.borrow()
    );

    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
    let coupes = (0..SANS_FIN).find(|&quand| {
        let poste = Poste::installe();
        let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
        essayer(quand, Accident::Arret, || {
            poser(&poste.neuve(), &poste.lieux, &monde)
        });
        Pose::lire(&poste.lieux)
            .unwrap()
            .is_some_and(|pose| pose.retour.is_some())
    });
    let prete = poste.neuve();
    essayer(coupes.unwrap(), Accident::Arret, || {
        poser(&prete, &poste.lieux, &monde)
    });
    let verrou = Verrou::prendre(&poste.lieux).unwrap();
    assert_eq!(reprendre(&poste.lieux), Reprise::Sortir);
    drop(verrou);
    assert_eq!(demarrer(&poste), ANCIEN);
}

/// Un retour demandé, coupé juste avant d'être fini, n'accuse pas la version : on ne l'écarte que comme on l'a demandé.
#[test]
fn un_retour_demande_puis_coupe_ne_refuse_pas_la_version() {
    let mut finis = 0;
    for quand in 0..SANS_FIN {
        let poste = Poste::installe();
        let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
        assert_eq!(poser(&poste.neuve(), &poste.lieux, &monde), Issue::Posee);
        let fin = essayer(quand, Accident::Arret, || {
            revenir(&poste.lieux, &monde, Chute::Demandee)
        });
        demarrer(&poste);
        assert!(
            !epreuve::est_refusee(&poste.lieux, version("0.2.0")),
            "{quand}"
        );
        finis += usize::from(poste.exe() == ANCIEN);
        if let Fin::Entiere(..) = fin {
            assert!(finis > 10, "{finis}");
            return;
        }
    }
    panic!("le retour n'a pas de fin");
}

/// Un journal qui n'est pas de nous, ou un `recif.exe` posé à la main pendant l'échange : on n'insiste pas.
#[test]
fn un_journal_insense_s_en_va() {
    for contenu in ["", "{}", "null", r#"{"etape":"Envolee"}"#] {
        let poste = Poste::installe();
        fs::create_dir(&poste.lieux.maj).unwrap();
        fs::write(poste.lieux.journal(), contenu).unwrap();
        fs::write(poste.lieux.neuf(), "un morceau").unwrap();
        tout_est_net(&poste, contenu);
    }
}

#[test]
fn la_version_d_avant_ne_sait_pas_poser_celle_ci_reste() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser(&poste.neuve(), &poste.lieux, &monde), Issue::Posee);
    let inscrit = epreuve::lire(&poste.lieux).unwrap();
    let chutes = CHUTES;
    epreuve::ecrire(
        &poste.lieux,
        &Epreuve {
            chutes,
            ouverte: None,
            ..inscrit
        },
    )
    .unwrap();
    assert_eq!(reprendre(&poste.lieux), Reprise::Revenir);
    rester(&poste.lieux);
    assert_eq!(demarrer(&poste), NEUF);
    rien_ne_traine(&poste);
}

/// Ce qui arrive à une installation, dans n'importe quel ordre.
#[derive(Clone, Debug)]
enum Geste {
    Poser(Neuve, Option<(usize, Accident)>),
    Revenir(Option<(usize, Accident)>),
    Demarrer(Option<usize>),
    /// Celui qui tournait tombe.
    Tomber,
}

fn accident() -> impl Strategy<Value = Option<(usize, Accident)>> {
    let quoi = prop_oneof![
        3 => Just(Accident::Arret),
        1 => prop_oneof![Just(112), Just(5), Just(32), Just(1117)].prop_map(Accident::Erreur),
    ];
    proptest::option::weighted(0.8, (0usize..90, quoi))
}

fn geste() -> impl Strategy<Value = Geste> {
    prop_oneof![
        4 => (proptest::sample::select(TOUTES.to_vec()), accident()).prop_map(|(n, a)| Geste::Poser(n, a)),
        1 => accident().prop_map(Geste::Revenir),
        3 => proptest::option::of(0usize..30).prop_map(Geste::Demarrer),
        1 => Just(Geste::Tomber),
    ]
}

proptest! {
    #![proptest_config(reglages(120))]

    #[test]
    fn quoi_qu_il_arrive_recif_est_entier_et_un_depart_calme_remet_tout_au_net(gestes in vec(geste(), 1..8)) {
        let poste = Poste::installe();
        let prete = poste.neuve();
        for geste in gestes {
            match geste {
                Geste::Poser(neuve, accident) => {
                    let monde = MondeFictif::nouveau(&poste, neuve);
                    let (quand, quoi) = accident.unwrap_or((usize::MAX, Accident::Arret));
                    essayer(quand, quoi, || poser(&prete, &poste.lieux, &monde));
                }
                Geste::Revenir(accident) => {
                    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
                    let (quand, quoi) = accident.unwrap_or((usize::MAX, Accident::Arret));
                    essayer(quand, quoi, || revenir(&poste.lieux, &monde, Chute::Demandee));
                }
                Geste::Demarrer(coupe) => {
                    essayer(coupe.unwrap_or(usize::MAX), Accident::Arret, || reprendre(&poste.lieux));
                }
                Geste::Tomber => {
                    if let Some(inscrit) = epreuve::lire(&poste.lieux) {
                        let ouverte = Some(mort());
                        epreuve::ecrire(&poste.lieux, &Epreuve { ouverte, ..inscrit }).unwrap();
                    }
                }
            }
            let exe = poste.exe();
            prop_assert!([ANCIEN, NEUF].contains(&&*exe), "{exe:?}");
            if let Some(gardee) = poste.lu(&poste.lieux.precedent()) {
                prop_assert!([ANCIEN, NEUF].contains(&&*gardee), "{gardee:?}");
            }
        }
        if reprendre(&poste.lieux) == Reprise::Revenir {
            let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
            revenir(&poste.lieux, &monde, Chute::TropDeChutes);
            prop_assert!(monde.qui_tourne().is_some(), "personne ne tourne");
        }
        prop_assert_ne!(reprendre(&poste.lieux), Reprise::Revenir);
        rien_ne_traine(&poste);
    }
}
