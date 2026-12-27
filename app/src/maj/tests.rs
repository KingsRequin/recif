//! Le départ de Récif, et ce que l'appli fait d'une mise à jour, sans rien installer.

use recif_sys::instance::Demande as Lancee;

use recif_pose::manifeste::Refus;

use super::*;

#[test]
fn hors_d_un_recif_installe_tout_est_eteint() {
    demarrer();
    assert_eq!(
        vue(),
        Vue {
            etat: Etat::Eteinte,
            derniere: None,
            prete: None,
            reponse: None
        }
    );
    faire(Demande::Chercher);
    faire(Demande::Redemarrer);
    finir();
    for lancement in [Lancement::Fond, Lancement::Quitter] {
        let depart = au_depart(&lancement);
        assert!(matches!(depart, Depart::Continuer(None)));
    }
    assert_eq!(vue().etat, Etat::Eteinte);
}

fn nom(quoi: &str) -> String {
    format!("essai-maj-{quoi}-{}", std::process::id())
}

/// Au départ de la session, l'utilisateur ouvre un dossier pendant que l'échange se prépare : il passe avant, sa demande
/// arrive, et rien ne s'échange.
#[test]
fn une_fenetre_demandee_pendant_la_preparation_passe_avant() {
    let nom = nom("demande");
    let main = instance::prendre(&nom).unwrap().unwrap();
    let demande = Lancee::Ouvrir { chemin: None };
    let (dire, fin) = mpsc::channel();
    let (envoyee, autre) = (demande.clone(), nom.clone());
    let prete = en_tenant_la_main(&main, move |abandonne| {
        let transmise = instance::prendre_ou_transmettre(&autre, &envoyee).unwrap();
        assert!(
            transmise.is_none(),
            "la main se garde pendant toute la préparation"
        );
        // Un défaut rougit au lieu de tourner sans fin.
        let debut = std::time::Instant::now();
        while !abandonne.load(Ordering::Relaxed) {
            if debut.elapsed() > Duration::from_secs(20) {
                return Some("prête");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        dire.send(()).unwrap();
        Some("prête")
    });
    assert_eq!(prete, None);
    fin.recv_timeout(Duration::from_secs(30))
        .expect("la préparation ne s'arrête pas");
    let recues = Arc::new(Mutex::new(Vec::new()));
    let notees = recues.clone();
    main.recevoir(Box::new(move |demande, _| {
        notees.lock().unwrap().push(demande)
    }));
    assert_eq!(*recues.lock().unwrap(), [demande]);
    // La porte est ouverte : les suivantes passent aussi.
    let encore = instance::prendre_ou_transmettre(&nom, &Lancee::Ouvrir { chemin: None });
    assert!(encore.unwrap().is_none());
    assert_eq!(recues.lock().unwrap().len(), 2);
}

/// Tout est prêt et rien n'est demandé : le lancement d'après n'est pas pris par un Récif qui s'en va.
#[test]
fn prete_la_porte_se_ferme() {
    let nom = nom("prete");
    let main = instance::prendre(&nom).unwrap().unwrap();
    assert_eq!(en_tenant_la_main(&main, |_| Some(7)), Some(7));
    let (dire, issue) = mpsc::channel();
    let suivant = std::thread::spawn(move || {
        dire.send(()).unwrap();
        let demande = Lancee::Ouvrir { chemin: None };
        instance::prendre_ou_transmettre(&nom, &demande)
    });
    issue.recv().unwrap();
    drop(main);
    assert!(
        suivant.join().unwrap().unwrap().is_some(),
        "il prend la main"
    );
}

#[test]
fn une_preparation_ratee_laisse_recif_demarrer() {
    let nom = nom("ratee");
    let main = instance::prendre(&nom).unwrap().unwrap();
    assert_eq!(en_tenant_la_main(&main, |_| None::<()>), None);
    let demande = Lancee::Ouvrir { chemin: None };
    assert!(
        instance::prendre_ou_transmettre(&nom, &demande)
            .unwrap()
            .is_none()
    );
    assert!(main.a_une_demande());
}

#[test]
fn chaque_panne_a_son_etat() {
    let version: Version = "0.2.0".parse().unwrap();
    assert_eq!(apres_la_panne(Panne::RienDeNeuf), Etat::AJour);
    let ancienne = Panne::Refusee(Refus::PasPlusRecente(version));
    assert_eq!(apres_la_panne(ancienne), Etat::AJour);
    assert_eq!(
        apres_la_panne(Panne::DejaRefusee(version)),
        Etat::Refusee(version)
    );
    assert_eq!(
        apres_la_panne(Panne::Reseau("coupé".into())),
        Etat::HorsLigne
    );
    let plein = "le disque est trop plein. Libère de la place";
    assert_eq!(
        apres_la_panne(Panne::DisquePlein(1)),
        Etat::Empechee(plein.into())
    );
}

/// Une installation en 0.1.0 dans un dossier temporaire, où la 0.2.0 d'essai est prête.
struct Installee {
    ici: Ici,
    _dossier: tempfile::TempDir,
}

const NEUVE: &str = "0.2.0";

impl Installee {
    fn nouvelle(quoi: &str) -> Self {
        let dossier = tempfile::tempdir().unwrap();
        let ici = Ici {
            lieux: recif_pose::Lieux {
                programme: dossier.path().join("Recif"),
                maj: dossier.path().join("maj"),
                etats: None,
                porte: None,
                cles: recif_pose::cles::CLES.to_vec(),
                actuelle: "0.1.0".parse().unwrap(),
            },
            instance: nom(quoi),
        };
        let prete = ici.lieux.maj.join(NEUVE);
        std::fs::create_dir_all(&ici.lieux.programme).unwrap();
        std::fs::create_dir_all(&prete).unwrap();
        let racine = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../crates/recif-pose/tests/donnees/neuve"
        );
        for fichier in std::fs::read_dir(racine).unwrap() {
            let fichier = fichier.unwrap();
            std::fs::copy(fichier.path(), prete.join(fichier.file_name())).unwrap();
        }
        let _dossier = dossier;
        Self { ici, _dossier }
    }

    /// Ce que fait ce départ : la version qu'il a préparée, et s'il tient la main.
    fn regler(&self, ouvrir: bool, seul: bool) -> (Option<String>, bool) {
        let (dire, preparee) = mpsc::channel();
        let depart = regler(self.ici.clone(), ouvrir, seul, move |_, version, _| {
            dire.send(version.to_string()).unwrap();
            None
        });
        let tient = match depart {
            Depart::Continuer(main) => main.is_some(),
            Depart::Sortir => panic!("rien ne prend la suite"),
        };
        (preparee.try_recv().ok(), tient)
    }
}

#[test]
fn au_depart_de_la_session_la_version_prete_se_prepare() {
    let i = Installee::nouvelle("depart");
    assert_eq!(i.regler(false, true), (Some(NEUVE.into()), true));
}

/// Pas de lui-même : après un échange, en administrateur, ou sans chercher de version.
#[test]
fn rien_ne_se_prepare_sans_le_droit_de_le_faire_seul() {
    let i = Installee::nouvelle("pas-seul");
    assert_eq!(i.regler(false, false), (None, false));
}

/// Un autre Récif tourne : c'est lui qui échange.
#[test]
fn rien_ne_se_prepare_a_cote_d_un_autre_recif() {
    let i = Installee::nouvelle("autre");
    let _autre = instance::prendre(&i.ici.instance).unwrap().unwrap();
    assert_eq!(i.regler(false, true), (None, false));
}

/// Elle vient de rater : le départ suivant n'y revient pas aussitôt.
#[test]
fn rien_ne_se_prepare_juste_apres_un_echec() {
    let i = Installee::nouvelle("ratee-hier");
    let version = NEUVE.parse().unwrap();
    pose::noter_l_empechement(&i.ici.lieux, version, &Empechement::DejaEnCours);
    let moment = epreuve::essais_rates(&i.ici.lieux, version);
    assert_eq!(moment, 0, "le moment qui manque n'est pas un échec");
    pose::noter_l_empechement(&i.ici.lieux, version, &Empechement::SansEcriture);
    assert_eq!(i.regler(false, true), (None, false));
}

/// Celle qui tourne n'a pas fait ses preuves : la garder comme version d'avant serait risqué.
#[test]
fn rien_ne_se_prepare_pendant_une_epreuve() {
    let i = Installee::nouvelle("epreuve");
    let epreuve = r#"{"version":"0.1.0","locale":false,"etat":false,"chutes":0,"ouverte":null,
        "avant":null,"vecue":false,"fenetre":"Jamais"}"#;
    std::fs::write(i.ici.lieux.maj.join("epreuve.json"), epreuve).unwrap();
    assert!(epreuve::en_cours(&i.ici.lieux), "l'essai pose une épreuve");
    let (preparee, _) = i.regler(false, true);
    assert_eq!(preparee, None);
}
