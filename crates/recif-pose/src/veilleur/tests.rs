use std::cell::Cell;
use std::fs;
use std::time::SystemTime;

use super::*;
use crate::essais::*;
use crate::reprise::{Reprise, reprendre};

fn poser_sur(poste: &Poste, monde: &MondeFictif) -> Issue {
    poser(&poste.neuve(), &poste.lieux, monde)
}

#[test]
fn la_neuve_prend_la_place_et_celle_d_avant_se_garde() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    let lieux = &poste.lieux;
    assert_eq!(poste.exe(), NEUF);
    assert_eq!(poste.lu(&lieux.precedent()).unwrap(), ANCIEN);
    assert_eq!(monde.qui_tourne().unwrap(), NEUF);
    // Chacune a son lecteur ; la porte attend dans les compagnons.
    for lecteur in ["libmpv-aaaaaaaaaaaa.dll", "libmpv-0123456789ab.dll"] {
        assert!(disque::present(&lieux.programme.join(lecteur)), "{lecteur}");
    }
    let porte = lieux.compagnons(version("0.2.0")).join("recif-porte.exe");
    assert_eq!(poste.lu(&porte).unwrap(), "porte");
    assert_eq!(epreuve::avis(lieux), Some(Avis::MisAJour(version("0.2.0"))));
    assert!(epreuve::en_cours(lieux), "la suite de l'épreuve est à elle");
    assert!(!disque::present(
        &poste.racine.path().join("porte/installation.txt")
    ));
    rien_ne_traine(&poste);
}

/// Le lien avec Windows attend que la version soit là pour de bon.
#[test]
fn de_l_echange_a_la_fin_des_dix_minutes_l_epreuve_n_est_pas_finie() {
    let poste = Poste::installe();
    assert!(epreuve::est_finie(&poste.lieux));
    let vus = Cell::new(0);
    let entre_temps = || {
        assert!(!epreuve::est_finie(&poste.lieux));
        vus.set(vus.get() + 1);
    };
    let monde = MondeFictif {
        entre_temps: Some(&entre_temps),
        ..MondeFictif::nouveau(&poste, Neuve::Tient)
    };
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert!(vus.get() > 100, "l'attente a été regardée");
    assert!(!epreuve::est_finie(&poste.lieux));
}

/// Moins de 5 s sans Récif : aucune copie de programme ne se fait une fois qu'il est arrêté.
#[test]
fn recif_ne_s_arrete_qu_une_fois_tout_copie() {
    let poste = Poste::installe();
    let monde = MondeFictif {
        refuse_l_arret: true,
        ..MondeFictif::nouveau(&poste, Neuve::Tient)
    };
    // `lancer` et `sait_demarrer` du monde vérifient le reste ; ici, l'arrêt refusé fige le moment d'avant.
    assert_eq!(
        poser_sur(&poste, &monde),
        Issue::PasMaintenant(Empechement::Arret("une opération".into()))
    );
    assert!(monde.nes.borrow().is_empty() && monde.tourne.get());
    assert_eq!(poste.lu(&poste.lieux.precedent()).unwrap(), ANCIEN);
    assert!(disque::present(
        &poste.lieux.programme.join("libmpv-0123456789ab.dll")
    ));
    assert_eq!(
        (poste.exe(), epreuve::avis(&poste.lieux)),
        (ANCIEN.into(), None)
    );
    rien_ne_traine(&poste);
}

/// Elles rendent la place toutes les trois ; seule celle qui a vécu est malade, et refusée.
#[test]
fn celle_qui_meurt_pendant_l_epreuve_rend_la_place_et_l_etat() {
    for (neuve, chute, malade) in [
        (Neuve::MeurtAussitot, Chute::NeDemarrePas, false),
        (Neuve::MeurtApresAvoirParle, Chute::Morte(0xC000_0005), true),
        (Neuve::NeDitRien, Chute::Muette, false),
    ] {
        let poste = Poste::installe();
        let monde = MondeFictif::nouveau(&poste, neuve);
        assert_eq!(
            poser_sur(&poste, &monde),
            Issue::Revenue(chute, true),
            "{neuve:?}"
        );
        assert_eq!(poste.exe(), ANCIEN);
        assert_eq!(poste.lu(&poste.etat()).unwrap(), ETAT_D_AVANT, "{neuve:?}");
        assert_eq!(monde.qui_tourne().unwrap(), ANCIEN);
        let neuve = version("0.2.0");
        assert_eq!(epreuve::est_refusee(&poste.lieux, neuve), malade);
        assert_eq!(
            epreuve::essais_rates(&poste.lieux, neuve),
            u8::from(!malade)
        );
        let avis = epreuve::avis(&poste.lieux).unwrap();
        assert_eq!(avis == Avis::Refusee(neuve), malade, "{avis:?}");
        rien_ne_traine(&poste);
        assert_eq!(reprendre(&poste.lieux), Reprise::Rien);
    }
}

/// Un nombre borné de fois, de plus en plus tard ; puis seulement si l'utilisateur le demande.
#[test]
fn une_version_qui_n_y_est_pour_rien_se_retente_un_peu() {
    const HEURE: u64 = 60 * 60;
    let poste = Poste::installe();
    let (lieux, neuve) = (&poste.lieux, version("0.2.0"));
    let peut = |heures: u64| {
        let quand = SystemTime::now() + Duration::from_secs(heures * HEURE + 1);
        epreuve::peut_s_essayer(lieux, neuve, quand)
    };
    assert!(peut(0));
    for (rates, attente) in [(1, Some(1)), (2, Some(24)), (3, None)] {
        let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
        let issue = Issue::Revenue(Chute::NeDemarrePas, true);
        assert_eq!(poser_sur(&poste, &monde), issue);
        assert_eq!(epreuve::essais_rates(lieux, neuve), rates);
        let Some(Avis::Empechee(_, dit)) = epreuve::avis(lieux) else {
            panic!("rien n'est dit");
        };
        assert_eq!(
            dit.ends_with(". Récif réessaiera"),
            attente.is_some(),
            "{dit}"
        );
        assert!(!peut(attente.map_or(24 * 365, |heures| heures - 1)));
        assert!(attente.is_none_or(peut));
        assert!(!epreuve::est_refusee(lieux, neuve));
    }
    // La suivante a sa chance.
    assert!(epreuve::peut_s_essayer(
        lieux,
        version("0.3.0"),
        SystemTime::now()
    ));
    // Posée enfin, tout s'oublie.
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert_eq!(epreuve::essais_rates(lieux, neuve), 0);
}

/// Un autre Récif devance l'enfant du veilleur, qui sort content : on attend que celui-là parle.
#[test]
fn un_recif_ouvert_avant_celui_du_veilleur_n_est_pas_une_chute() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
    // Il ne parle jamais : rien ne l'arrête, et la version d'avant attend le prochain départ.
    monde.autre_apres_la_neuve.set(true);
    let issue = poser_sur(&poste, &monde);
    assert_eq!(issue, Issue::RetourEnAttente(Chute::Muette));
    assert!(monde.passe.get() >= NAISSANCE && !monde.est_libre());
    assert_eq!(monde.nes.borrow().len(), 1, "rien d'autre ne se lance");
    assert_eq!(poste.exe(), NEUF);
    // Au départ suivant, elle revient, et la neuve n'est pas refusée.
    monde.autre_ouvert.set(false);
    assert_eq!(reprendre(&poste.lieux), Reprise::Revenir);
    let issue = revenir(&poste.lieux, &monde, Chute::TropDeChutes);
    assert_eq!(issue, Issue::Revenue(Chute::TropDeChutes, true));
    assert_eq!(poste.exe(), ANCIEN);
    assert!(!epreuve::est_refusee(&poste.lieux, version("0.2.0")));
    assert_eq!(epreuve::essais_rates(&poste.lieux, version("0.2.0")), 1);
}

/// Récif a mis longtemps à s'arrêter : ce qui prend sa place est toujours ce qui a été vérifié.
#[test]
fn change_pendant_l_arret_le_programme_ne_se_pose_pas() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    monde.abime_a_l_arret.set(true);
    let issue = Issue::PasMaintenant(Empechement::Abimee);
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert_eq!(monde.qui_tourne().unwrap(), ANCIEN);
    rien_ne_traine(&poste);
}

/// Un manifeste signé autour d'un autre programme se reposerait sans fin.
#[test]
fn un_programme_d_une_autre_version_ne_se_pose_pas() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let mut prete = poste.neuve();
    let windows = std::env::var_os("SystemRoot").unwrap();
    let autre = std::path::Path::new(&windows).join("System32/notepad.exe");
    fs::copy(autre, &prete.fichiers[0].source).unwrap();
    prete.fichiers[0].empreinte = None;
    let issue = Issue::PasMaintenant(Empechement::AutreVersion);
    assert_eq!(poser(&prete, &poste.lieux, &monde), issue);
    assert_eq!(poste.exe(), ANCIEN);
    assert_eq!(epreuve::essais_rates(&poste.lieux, prete.version), 1);
}

/// L'accès refusé ne parle du dossier que si rien ne peut y naître.
#[test]
fn un_acces_refuse_n_est_pas_toujours_le_dossier() {
    let poste = Poste::installe();
    let refuse = std::io::Error::from_raw_os_error(5);
    let dans = |dossier: &std::path::Path| Empechement::d_ecriture(&refuse, dossier);
    assert_eq!(dans(&poste.lieux.programme), Empechement::Tenu);
    let absent = poste.racine.path().join("absent");
    assert_eq!(dans(&absent), Empechement::SansEcriture);
    assert_eq!(disque::noms(&poste.lieux.programme).len(), 2);
}

/// La fermeture de Windows tue aussi celle qu'on essaie de démarrer.
#[test]
fn la_session_qui_se_ferme_pendant_la_preparation_n_accuse_personne() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::NeDemarrePas);
    monde.session_finit.set(true);
    let issue = Issue::PasMaintenant(Empechement::Fermeture);
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert_eq!(epreuve::essais_rates(&poste.lieux, version("0.2.0")), 0);
    assert_eq!(epreuve::avis(&poste.lieux), None);
}

/// La version gardée est la dernière où une fenêtre a tenu, pas une qui n'a vécu qu'en fond.
#[test]
fn une_version_sans_fenetre_ne_remplace_pas_celle_d_avant() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert!(!epreuve::est_sure(&poste.lieux));
    garder_l_ancienne(&poste.lieux).unwrap();
    assert_eq!(poste.lu(&poste.lieux.precedent()).unwrap(), ANCIEN);
    // L'épreuve finie, elle se garde.
    epreuve::ecrire(
        &poste.lieux,
        &epreuve::Epreuve {
            fenetre: Fenetre::Tenue,
            ..epreuve::lire(&poste.lieux).unwrap()
        },
    )
    .unwrap();
    garder_l_ancienne(&poste.lieux).unwrap();
    assert_eq!(poste.lu(&poste.lieux.precedent()).unwrap(), NEUF);
}

#[test]
fn celle_qui_ne_demarre_pas_ne_prend_jamais_la_place() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::NeDemarrePas);
    let issue = Issue::PasMaintenant(Empechement::NeDemarrePas);
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert_eq!(poste.exe(), ANCIEN);
    assert!(
        monde.nes.borrow().is_empty() && monde.tourne.get(),
        "Récif n'a pas été arrêté"
    );
    assert!(!epreuve::est_refusee(&poste.lieux, version("0.2.0")));
    assert_eq!(epreuve::essais_rates(&poste.lieux, version("0.2.0")), 1);
    rien_ne_traine(&poste);
}

#[test]
fn arretee_pendant_l_epreuve_elle_reste() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::SArreteProprement);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert_eq!(poste.exe(), NEUF);
    let suite = epreuve::lire(&poste.lieux).unwrap();
    assert_eq!(
        (suite.chutes, suite.ouverte),
        (0, None),
        "ce n'est pas une chute"
    );
}

/// La fermeture de Windows tue la neuve : elle n'y est pour rien.
#[test]
fn la_session_qui_se_ferme_n_accuse_personne() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
    monde.session_finit.set(true);
    assert_eq!(poser_sur(&poste, &monde), Issue::Interrompue);
    assert_eq!(poste.exe(), NEUF);
    assert_eq!(reprendre(&poste.lieux), Reprise::Finie(version("0.2.0")));
    assert!(!epreuve::est_refusee(&poste.lieux, version("0.2.0")));
    rien_ne_traine(&poste);
}

/// Une 0.1.5 a vécu ses dix minutes en fond, sans fenêtre : celle d'avant se garde, avec son état.
fn sans_fenetre() -> Poste {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    let lue = epreuve::lire(&poste.lieux).unwrap();
    let vecue = Epreuve {
        ouverte: None,
        vecue: true,
        ..lue
    };
    epreuve::ecrire(&poste.lieux, &vecue).unwrap();
    fs::write(poste.lieux.exe(), ENTRE_DEUX).unwrap();
    fs::write(poste.etat(), "l'état de la 0.1.5").unwrap();
    poste
}

/// Rien de ce qui permet de revenir n'a bougé.
#[track_caller]
fn on_peut_encore_revenir(poste: &Poste) {
    let lieux = &poste.lieux;
    let lue = epreuve::lire(lieux).expect("l'épreuve est effacée");
    assert_eq!((lue.vecue, lue.etat, lue.chutes), (true, true, 0));
    assert!(!epreuve::est_sure(lieux));
    assert_eq!(poste.lu(&lieux.precedent()).unwrap(), ANCIEN);
    let etat = poste.lu(&lieux.etat_garde().join("etat.json"));
    assert_eq!(etat.unwrap(), ETAT_D_AVANT);
}

/// Récif rouvert, téléchargement abîmé, fichier tenu : la version installée n'en devient pas sûre (R3193).
#[test]
fn un_echange_qui_renonce_laisse_l_epreuve_de_l_installee() {
    use std::os::windows::fs::OpenOptionsExt;
    for cause in ["ouvert", "abîmé", "tenu"] {
        let poste = sans_fenetre();
        let monde = MondeFictif {
            refuse_l_arret: cause == "ouvert",
            abime_a_l_arret: Cell::new(cause == "abîmé"),
            ..MondeFictif::nouveau(&poste, Neuve::Tient)
        };
        let _tenu = (cause == "tenu").then(|| {
            let mut lecture = fs::OpenOptions::new();
            lecture.read(true).share_mode(1);
            lecture.open(poste.lieux.exe()).unwrap()
        });
        let issue = poser_sur(&poste, &monde);
        assert!(
            matches!(issue, Issue::PasMaintenant(_)),
            "{cause} : {issue:?}"
        );
        assert_eq!(poste.exe(), ENTRE_DEUX);
        on_peut_encore_revenir(&poste);
        rien_ne_traine(&poste);
    }
}

/// De même s'il est coupé avant que `recif.exe` change.
#[test]
fn un_echange_coupe_trop_tot_laisse_l_epreuve_de_l_installee() {
    use crate::coupure::{Accident, Fin, essayer};
    let mut coupes = 0;
    for quand in 0..400 {
        let poste = sans_fenetre();
        let prete = poste.neuve();
        let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
        let fin = essayer(quand, Accident::Arret, || {
            poser(&prete, &poste.lieux, &monde)
        });
        if poste.exe() == ENTRE_DEUX {
            assert_ne!(reprendre(&poste.lieux), Reprise::Revenir);
            on_peut_encore_revenir(&poste);
            rien_ne_traine(&poste);
            coupes += 1;
        }
        if let Fin::Entiere(issue, _) = fin {
            assert_eq!(issue, Issue::Posee);
            assert!(coupes > 10, "{coupes}");
            return;
        }
    }
    panic!("l'échange n'a pas de fin");
}

/// L'état rendu est celui de la version qui revient, et non celui de la 0.1.5.
#[test]
fn celle_qui_revient_a_son_etat() {
    let poste = sans_fenetre();
    let monde = MondeFictif::nouveau(&poste, Neuve::MeurtApresAvoirParle);
    let issue = poser_sur(&poste, &monde);
    assert!(matches!(issue, Issue::Revenue(Chute::Morte(_), true)));
    assert_eq!(poste.exe(), ANCIEN);
    assert_eq!(poste.lu(&poste.etat()).unwrap(), ETAT_D_AVANT);
}

/// La 0.1.5 n'a pas remplacé la 0.1.0 : c'est de celle-ci que les compagnons restent, une fois la 0.2.0 là pour de bon.
#[test]
fn les_compagnons_de_celle_ou_revenir_restent() {
    let mut poste = sans_fenetre();
    let [ancienne, entre_deux, neuve] = ["0.1.0", "0.1.5", "0.2.0"].map(version);
    for version in [ancienne, entre_deux] {
        fs::create_dir_all(poste.lieux.compagnons(version)).unwrap();
    }
    poste.lieux.actuelle = entre_deux;
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    drop(monde);
    poste.lieux.actuelle = neuve;
    let lieux = &poste.lieux;
    assert_eq!(poste.lu(&lieux.precedent()).unwrap(), ANCIEN);
    let lue = epreuve::lire(lieux).unwrap();
    assert_eq!(lue.avant, Some(ancienne));
    let ouverte = Some(Processus::courant());
    epreuve::ecrire(lieux, &Epreuve { ouverte, ..lue }).unwrap();
    assert!(epreuve::eprouvee(lieux).unwrap());
    epreuve::fenetre_montree(lieux).unwrap();
    assert!(epreuve::fenetre_tenue(lieux).unwrap());
    let restent = [ancienne, entre_deux, neuve].map(|v| lieux.compagnons(v).is_dir());
    assert_eq!(restent, [true, false, true]);
}

/// `epreuve.json` tenu un instant : dans le doute, la version installée ne remplace pas celle d'avant.
#[test]
fn une_epreuve_illisible_ne_rend_pas_sure() {
    use std::os::windows::fs::OpenOptionsExt;
    let poste = sans_fenetre();
    let tenue = (fs::OpenOptions::new().read(true).share_mode(0))
        .open(poste.lieux.epreuve())
        .unwrap();
    assert!(!epreuve::est_sure(&poste.lieux));
    assert!(epreuve::en_cours(&poste.lieux));
    garder_l_ancienne(&poste.lieux).unwrap();
    assert_eq!(poste.lu(&poste.lieux.precedent()).unwrap(), ANCIEN);
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let issue = Issue::PasMaintenant(Empechement::Tenu);
    assert_eq!(poser_sur(&poste, &monde), issue);
    drop(tenue);
    on_peut_encore_revenir(&poste);
}

#[test]
fn un_fichier_change_pendant_l_attente_ne_se_lance_pas() {
    use std::os::windows::fs::OpenOptionsExt;
    let poste = Poste::installe();
    let fichier = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(poste.lieux.exe())
        .unwrap();
    let tenu = std::cell::RefCell::new(Some(fichier));
    let changer = || {
        if tenu.borrow_mut().take().is_some() {
            fs::write(poste.lieux.neuf(), ENTRE_DEUX).unwrap();
        }
    };
    let monde = MondeFictif {
        entre_temps: Some(&changer),
        ..MondeFictif::nouveau(&poste, Neuve::Tient)
    };
    assert_eq!(
        poser_sur(&poste, &monde),
        Issue::PasMaintenant(Empechement::Abimee)
    );
    assert_eq!(poste.exe(), ANCIEN);
    assert_eq!(monde.qui_tourne().unwrap(), ANCIEN);
}

/// Un antivirus lâche le fichier au deuxième essai.
#[test]
fn un_fichier_tenu_un_instant_n_arrete_rien() {
    let poste = Poste::installe();
    let tenu = std::cell::RefCell::new(Some(fs::File::open(poste.lieux.exe()).unwrap()));
    let lacher = || {
        tenu.borrow_mut().take();
    };
    let monde = MondeFictif {
        entre_temps: Some(&lacher),
        ..MondeFictif::nouveau(&poste, Neuve::Tient)
    };
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
}

#[test]
fn un_fichier_tenu_sans_fin_garde_l_ancienne_et_la_relance() {
    use std::os::windows::fs::OpenOptionsExt;
    let poste = Poste::installe();
    // Lisible, mais ni remplaçable ni renommable.
    let tenu = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(poste.lieux.exe())
        .unwrap();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(
        poser_sur(&poste, &monde),
        Issue::PasMaintenant(Empechement::Tenu)
    );
    assert_eq!(monde.qui_tourne().unwrap(), ANCIEN);
    assert_eq!(monde.passe.get(), ESSAIS.iter().sum::<Duration>());
    assert!(
        !epreuve::est_refusee(&poste.lieux, version("0.2.0")),
        "elle réessaiera"
    );
    assert!(matches!(
        epreuve::avis(&poste.lieux),
        Some(Avis::Empechee(..))
    ));
    rien_ne_traine(&poste);
    drop(tenu);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
}

/// Mise en quarantaine : avant l'échange, puis après.
#[test]
fn la_neuve_en_quarantaine_laisse_l_ancienne() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let prete = poste.neuve();
    fs::remove_file(&prete.fichiers[0].source).unwrap();
    let issue = Issue::PasMaintenant(Empechement::Antivirus);
    assert_eq!(poser(&prete, &poste.lieux, &monde), issue);
    assert!(monde.tourne.get() && monde.nes.borrow().is_empty());
    rien_ne_traine(&poste);

    let exe = poste.lieux.exe();
    let enlever = || {
        if fs::read_to_string(&exe).is_ok_and(|contenu| contenu == NEUF) {
            fs::remove_file(&exe).unwrap();
        }
    };
    let monde = MondeFictif {
        entre_temps: Some(&enlever),
        ..MondeFictif::nouveau(&poste, Neuve::MeurtAussitot)
    };
    assert!(matches!(poser_sur(&poste, &monde), Issue::Revenue(_, true)));
    assert_eq!(poste.exe(), ANCIEN);
    // Même si elle avait parlé avant de disparaître.
    let monde = MondeFictif {
        entre_temps: Some(&enlever),
        ..MondeFictif::nouveau(&poste, Neuve::MeurtApresAvoirParle)
    };
    let issue = Issue::Revenue(Chute::Morte(0xC000_0005), true);
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert!(!epreuve::est_refusee(&poste.lieux, version("0.2.0")));
}

#[test]
fn un_telechargement_abime_ne_se_pose_pas() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let prete = poste.neuve();
    for fichier in &prete.fichiers {
        let bon = fs::read(&fichier.source).unwrap();
        let mut change = bon.clone();
        change[0] ^= 1;
        fs::write(&fichier.source, change).unwrap();
        let issue = Issue::PasMaintenant(Empechement::Abimee);
        assert_eq!(
            poser(&prete, &poste.lieux, &monde),
            issue,
            "{}",
            fichier.nom
        );
        assert_eq!(poste.exe(), ANCIEN);
        rien_ne_traine(&poste);
        fs::write(&fichier.source, bon).unwrap();
    }
    assert!(monde.tourne.get() && monde.nes.borrow().is_empty());
}

/// Le lecteur que l'utilisateur a mis à la place du nôtre reste (R3009).
#[test]
fn le_lecteur_remplace_par_l_utilisateur_reste() {
    let poste = Poste::installe();
    let sien = poste.lieux.programme.join("libmpv-0123456789ab.dll");
    fs::write(&sien, "le sien").unwrap();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert_eq!(poste.lu(&sien).unwrap(), "le sien");
}

#[test]
fn une_premiere_installation_n_a_nulle_part_ou_revenir() {
    let poste = Poste::vide();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert_eq!(poste.exe(), NEUF);
    assert!(!disque::present(&poste.lieux.precedent()));

    let poste = Poste::vide();
    let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
    let issue = Issue::SansRetour(Chute::NeDemarrePas);
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert_eq!(poste.exe(), NEUF);
    rien_ne_traine(&poste);
}

/// `install.ps1` pose deux fois la même compilation : la version d'avant reste celle d'avant.
#[test]
fn reposer_la_meme_garde_la_version_d_avant() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let prete = Prete {
        locale: true,
        ..poste.neuve()
    };
    for _ in 0..2 {
        assert_eq!(poser(&prete, &poste.lieux, &monde), Issue::Posee);
        assert_eq!(poste.lu(&poste.lieux.precedent()).unwrap(), ANCIEN);
    }
    // Compilée ici, elle ne se refuse jamais : la suivante aura le même numéro.
    let monde = MondeFictif::nouveau(&poste, Neuve::MeurtAussitot);
    assert!(matches!(
        poser(&prete, &poste.lieux, &monde),
        Issue::Revenue(_, true)
    ));
    assert!(!epreuve::est_refusee(&poste.lieux, prete.version));
}

#[test]
fn retour_incertain_ne_coupe_pas_le_programme_en_cours() {
    use std::os::windows::fs::OpenOptionsExt;
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    for chemin in [poste.lieux.precedent(), poste.lieux.exe()] {
        let _tenu = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(chemin)
            .unwrap();
        assert!(matches!(
            revenir(&poste.lieux, &monde, Chute::Demandee),
            Issue::PasMaintenant(_)
        ));
        assert!(monde.tourne.get());
    }
    assert_eq!(
        revenir(&poste.lieux, &monde, Chute::Demandee),
        Issue::Revenue(Chute::Demandee, true)
    );
}

#[test]
fn le_retour_demande_remet_celle_d_avant() {
    let poste = Poste::installe();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
    assert_eq!(
        revenir(&poste.lieux, &monde, Chute::Demandee),
        Issue::Revenue(Chute::Demandee, true)
    );
    assert_eq!(poste.exe(), ANCIEN);
    assert_eq!(poste.lu(&poste.etat()).unwrap(), ETAT_D_AVANT);
    rien_ne_traine(&poste);
    // La recherche suivante ne le défera pas ; un clic, si.
    let (lieux, neuve) = (&poste.lieux, version("0.2.0"));
    let dans_un_an = SystemTime::now() + Duration::from_secs(365 * 24 * 60 * 60);
    assert!(!epreuve::peut_s_essayer(lieux, neuve, dans_un_an));
    assert!(!epreuve::est_refusee(lieux, neuve));
    // Revenu, il n'y a plus d'autre version : Récif est relancé, tel quel.
    let issue = revenir(&poste.lieux, &monde, Chute::Demandee);
    assert_eq!(issue, Issue::SansRetour(Chute::Demandee));
    assert_eq!(
        (poste.exe(), monde.qui_tourne()),
        (ANCIEN.into(), Some(ANCIEN.into()))
    );
}

/// Tenu par un autre programme, `recif.exe` reste celui qui tombe ; celui d'avant tourne à côté, et le départ suivant
/// recommence.
#[test]
fn un_retour_empeche_se_finit_au_depart_suivant() {
    use std::os::windows::fs::OpenOptionsExt;
    let poste = Poste::installe();
    let tenu = std::cell::RefCell::new(None);
    let exe = poste.lieux.exe();
    let tenir = || {
        if fs::read_to_string(&exe).is_ok_and(|contenu| contenu == NEUF) {
            tenu.borrow_mut().get_or_insert_with(|| {
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(&exe)
                    .unwrap()
            });
        }
    };
    let monde = MondeFictif {
        entre_temps: Some(&tenir),
        ..MondeFictif::nouveau(&poste, Neuve::MeurtApresAvoirParle)
    };
    let issue = Issue::RetourEnAttente(Chute::Morte(0xC000_0005));
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert_eq!(
        (poste.exe(), monde.qui_tourne()),
        (NEUF.into(), Some(ANCIEN.into()))
    );
    drop(tenu.take());
    assert_eq!(reprendre(&poste.lieux), Reprise::Revenir);
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let issue = revenir(&poste.lieux, &monde, Chute::TropDeChutes);
    assert_eq!(issue, Issue::Revenue(Chute::TropDeChutes, true));
    assert_eq!(poste.exe(), ANCIEN);
    assert!(epreuve::est_refusee(&poste.lieux, version("0.2.0")));
    rien_ne_traine(&poste);
}

#[test]
fn deux_veilleurs_ne_se_marchent_pas_dessus() {
    let poste = Poste::installe();
    let verrou = Verrou::prendre(&poste.lieux).unwrap();
    let monde = MondeFictif::nouveau(&poste, Neuve::Tient);
    let issue = Issue::PasMaintenant(Empechement::DejaEnCours);
    assert_eq!(poser_sur(&poste, &monde), issue);
    assert_eq!(revenir(&poste.lieux, &monde, Chute::Demandee), issue);
    assert!(monde.tourne.get());
    drop(verrou);
    assert_eq!(poser_sur(&poste, &monde), Issue::Posee);
}

/// La porte lit cette marque : elle est là quand Récif ne l'est pas, et celle d'un script n'est ni remplacée ni ôtée.
#[test]
fn la_porte_sait_que_recif_se_remplace() {
    let poste = Poste::installe();
    let marque = poste.racine.path().join("porte/installation.txt");
    let pose = Marque::poser(marque.parent().unwrap()).unwrap();
    let Processus { numero, ne } = Processus::courant();
    assert_eq!(poste.lu(&marque).unwrap(), format!("{numero} {ne}"));
    assert!(
        Marque::poser(marque.parent().unwrap()).is_none(),
        "celle d'un vivant"
    );
    drop(pose);
    assert!(!disque::present(&marque));
    fs::write(&marque, format!("{numero} {}", ne - 1)).unwrap();
    assert!(
        Marque::poser(marque.parent().unwrap()).is_some(),
        "celle d'un mort"
    );
    assert!(Marque::poser(&poste.racine.path().join("absente")).is_none());
}

#[test]
fn rien_de_ce_qui_se_dit_ne_porte_un_chemin() {
    for neuve in [
        Neuve::Tient,
        Neuve::MeurtAussitot,
        Neuve::NeDitRien,
        Neuve::NeDemarrePas,
    ] {
        let poste = Poste::installe();
        let monde = MondeFictif::nouveau(&poste, neuve);
        poser_sur(&poste, &monde);
        for dit in monde.dits.borrow().iter() {
            assert!(!dit.contains('\\') && !dit.contains(":/"), "{dit}");
        }
        assert!(!monde.dits.borrow().is_empty());
    }
}

/// Sans le droit d'écrire, réessayer n'y changera rien : l'avis envoie télécharger, et s'arrête là.
#[test]
fn sans_droit_d_ecrire_rien_ne_promet_de_reessayer() {
    let poste = Poste::installe();
    let neuve = version("0.2.0");
    fs::create_dir_all(&poste.lieux.maj).unwrap();
    for _ in 0..4 {
        noter_l_empechement(&poste.lieux, neuve, &Empechement::SansEcriture);
        let dit = Empechement::SansEcriture.en_clair().to_owned();
        let avis = epreuve::avis(&poste.lieux);
        assert_eq!(avis, Some(Avis::Empechee(neuve, dit)));
    }
}

/// Rien de technique à l'écran : ni mot du métier, ni ce que Windows a répondu.
#[test]
fn tout_ce_qui_rate_se_dit_simplement() {
    use crate::manifeste::Refus;
    use crate::source::Panne;
    let detail = || "Accès refusé. (os error 5)".to_owned();
    let neuve = version("0.2.0");
    let refus = [
        Refus::Signature,
        Refus::Illisible("champ inconnu"),
        Refus::PasPlusRecente(neuve),
        Refus::Etiquette(neuve),
        Refus::Fichier("recif.exe".into()),
    ];
    let pannes = [
        Panne::RienDeNeuf,
        Panne::DejaRefusee(neuve),
        Panne::DisquePlein(1),
        Panne::Reseau(detail()),
        Panne::Absent,
        Panne::Disque(detail()),
    ];
    let pannes = pannes.into_iter().chain(refus.map(Panne::Refusee));
    let empechements = [
        Empechement::DejaEnCours,
        Empechement::Arret(detail()),
        Empechement::SansEcriture,
        Empechement::DisquePlein,
        Empechement::Tenu,
        Empechement::Antivirus,
        Empechement::Abimee,
        Empechement::NeDemarrePas,
        Empechement::AutreVersion,
        Empechement::Fermeture,
        Empechement::Disque(detail()),
    ];
    let dits = (pannes.map(|panne| panne.en_clair()))
        .chain(empechements.iter().map(Empechement::en_clair));
    for dit in dits {
        for mot in [
            "os error",
            " : ",
            "signature",
            "manifeste",
            "étiquette",
            ".exe",
            "0.2.0",
        ] {
            assert!(!dit.contains(mot), "{dit}");
        }
        assert!(!dit.is_empty() && !dit.ends_with('.'), "{dit}");
    }
}
