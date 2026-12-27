//! Un renommage en lot coupé entre ses deux étages, et ce que le Récif suivant en fait.

use essais_par_regles::prelude::*;
use recif_core::lot::{Paire, est_provisoire, etages, nom_provisoire};

use super::super::carnet::{Acces, Reparation};
use super::super::reglages_d_essai::Moment;
use super::*;

impl Essai {
    fn fichier_du_carnet(&self) -> PathBuf {
        self.racine.join("etat").join("lots.json")
    }

    fn carnet(&self) -> Carnet {
        Carnet::lire(self.fichier_du_carnet())
    }

    /// Ce qu'un Récif coupé a laissé : `(ancien nom, nom provisoire, nom voulu)`.
    fn coupe(&self, en_route: &[[&str; 3]]) -> Carnet {
        for [_, provisoire, _] in en_route {
            self.fichier(provisoire, provisoire);
        }
        let paires = (en_route.iter()).map(|[a, _, v]| (self.chemin(a), self.chemin(v)));
        let paires: Vec<_> = paires.collect();
        let ici: Vec<_> = en_route.iter().map(|[_, p, _]| self.chemin(p)).collect();
        let lot = paires.iter().zip(ici.iter().map(PathBuf::as_path));
        self.carnet().noter(lot).unwrap();
        assert!(self.fichier_du_carnet().exists());
        self.carnet()
    }

    fn contenu(&self, nom: &str) -> String {
        fs::read_to_string(self.chemin(nom)).unwrap()
    }
}

impl Carnet {
    /// Répare, et l'utilisateur le voit.
    fn reparer_et_remettre(&self, acces: impl FnMut(&Path) -> Acces) -> Reparation {
        let fait = self.reparer_selon(acces);
        self.remis();
        fait
    }
}

fn eveille(_: &Path) -> Acces {
    Acces::Repond
}

/// Une raison d'un Récif plus récent ne fait pas perdre le reste du fichier.
#[test]
fn une_raison_inconnue_se_lit_comme_aucune() {
    let t = essai();
    t.coupe(&[["a", "~r1-0", "b"], ["c", "~r1-1", "d"]]);
    let lu = fs::read(t.fichier_du_carnet()).unwrap();
    let mut entrees: serde_json::Value = serde_json::from_slice(&lu).unwrap();
    entrees[0]["dit"] = "Futur".into();
    entrees[1]["dit"] = serde_json::json!({ "Futur": 3 });
    fs::write(t.fichier_du_carnet(), entrees.to_string()).unwrap();
    assert_eq!(t.carnet().reparer_et_remettre(eveille).rendus, 2);
}

/// Récif s'est fermé avant qu'une fenêtre ne le dise, ou que les pages ne suivent : le suivant redit tout.
#[test]
fn ce_qui_n_est_pas_remis_se_redit_au_lancement_suivant() {
    let t = essai();
    t.coupe(&[
        ["a", "~r1-0", "b"],
        ["pris", "~r1-1", "libre"],
        ["pris", "~r1-2", "pris"],
    ]);
    t.fichier("pris", "pris");
    let fait = t.carnet().reparer_selon(eveille);
    assert_eq!((fait.rendus, fait.avances.len()), (1, 1));
    assert_eq!((fait.deplaces.len(), fait.restes.len()), (2, 1));

    let carnet = t.carnet();
    let encore = carnet.reparer_selon(eveille);
    assert_eq!((encore.rendus, &encore.avances), (1, &fait.avances));
    assert_eq!(
        (&encore.deplaces, &encore.restes),
        (&fait.deplaces, &fait.restes)
    );
    carnet.remis();
    let muet = Reparation {
        tus: 1,
        ..Reparation::default()
    };
    assert_eq!(t.carnet().reparer_selon(eveille), muet);
}

#[test]
fn au_bout_d_un_an_un_element_introuvable_s_oublie() {
    for acces in [Acces::Muet, Acces::Partage] {
        let t = essai();
        t.coupe(&[["a", "~r1-0", "b"]]);
        // D'un ancien Récif, sans date : il prend celle du jour.
        let lu = fs::read(t.fichier_du_carnet()).unwrap();
        let mut entrees: serde_json::Value = serde_json::from_slice(&lu).unwrap();
        assert!(entrees[0]["jour"].is_u64(), "{entrees}");
        entrees[0].as_object_mut().unwrap().remove("jour");
        fs::write(t.fichier_du_carnet(), entrees.to_string()).unwrap();

        for jour in [20_000, 20_001, 20_365] {
            t.carnet().reparer_le(jour, |_| acces);
            assert!(t.carnet().a_reparer(), "{acces:?}, jour {jour}");
        }
        t.carnet().reparer_le(20_366, |_| acces);
        assert!(!t.fichier_du_carnet().exists(), "{acces:?}");
        assert_eq!(t.contenu("~r1-0"), "~r1-0");
    }
}

#[test]
fn un_lot_se_note_avant_son_premier_etage_et_s_oublie_a_la_fin() {
    let t = essai();
    let carnet = Arc::new(t.carnet());
    let mener = |paires: &[(&str, &str)], attendu: usize| {
        for (avant, _) in paires {
            t.fichier(avant, avant);
        }
        let paires = paires.iter().map(|(a, b)| (t.chemin(a), t.chemin(b)));
        let demande = Demande::RenommerEnLot {
            paires: paires.collect(),
        };
        let options = Options {
            carnet: Some(Arc::clone(&carnet)),
            ..t.options()
        };
        let fichier = t.fichier_du_carnet();
        let (racine, notes) = (t.racine.clone(), Arc::new(Mutex::new(None)));
        let vues = Arc::clone(&notes);
        let bilan = lot::mener_avec(options, demande, Reglages::default(), move |quand, _| {
            if quand == Moment::AvantDAgir(0) {
                let lu = fs::read(&fichier).unwrap_or_else(|_| b"[]".into());
                let lus: Vec<serde_json::Value> = serde_json::from_slice(&lu).unwrap();
                *vues.lock().unwrap() = Some(lus);
                let etape = noms(&racine).into_iter().any(|nom| est_provisoire(&nom));
                assert!(!etape, "noté avant d'agir");
            }
        });
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert_eq!(notes.lock().unwrap().as_ref().unwrap().len(), attendu);
        assert!(!t.fichier_du_carnet().exists());
    };
    // Sans second étage, rien ne peut rester en route.
    mener(&[("m", "n")], 0);
    // « c » va droit à son nom.
    mener(&[("a", "b"), ("b", "a"), ("c", "d")], 2);
}

/// Les noms seuls, sans leur dossier.
fn noms_des(paires: &[Paire]) -> Vec<(String, String)> {
    let nom = |chemin: &Path| chemin.file_name().unwrap().to_str().unwrap().to_owned();
    paires.iter().map(|(a, b)| (nom(a), nom(b))).collect()
}

fn paire(a: &str, b: &str) -> (String, String) {
    (a.to_owned(), b.to_owned())
}

#[test]
fn un_lot_coupe_rend_les_anciens_noms_sinon_donne_les_nouveaux() {
    let t = essai();
    let carnet = t.coupe(&[
        ["a", "~r1-0", "b"],
        // « pris » l'est déjà, mais pas le nom voulu.
        ["pris", "~r1-1", "libre"],
        ["pris2", "~r1-2", "pris3"],
        // Ctrl+Z reprenait un élément déjà en route : « c » est le nom que l'utilisateur connaît.
        ["~r1-9", "~r1-3", "c"],
        ["~r1-8", "~r1-5", "pris"],
        // Fini avant la coupure, ou supprimé depuis.
        ["d", "~r1-4", "e"],
    ]);
    for nom in ["pris", "pris2", "pris3"] {
        t.fichier(nom, nom);
    }
    fs::remove_file(t.chemin("~r1-4")).unwrap();
    assert!(carnet.a_reparer());
    let fait = carnet.reparer_et_remettre(eveille);
    assert_eq!(fait.rendus, 2);
    assert_eq!(noms_des(&fait.avances), [paire("pris", "libre")]);
    assert_eq!(
        noms_des(&fait.restes),
        [paire("pris2", "~r1-2"), paire("pris", "~r1-5")]
    );
    assert_eq!(
        noms_des(&fait.deplaces),
        [
            paire("~r1-0", "a"),
            paire("~r1-1", "libre"),
            paire("~r1-3", "c")
        ]
    );
    for (nom, contenu) in [
        ("a", "~r1-0"),
        ("libre", "~r1-1"),
        ("~r1-2", "~r1-2"),
        ("c", "~r1-3"),
        ("~r1-5", "~r1-5"),
        ("pris", "pris"),
        ("pris2", "pris2"),
        ("pris3", "pris3"),
    ] {
        assert_eq!(t.contenu(nom), contenu);
    }

    // Réessayé à chaque lancement, sans se redire ; un nom libéré suffit.
    let carnet = t.carnet();
    let fait = carnet.reparer_et_remettre(eveille);
    assert_eq!((fait.restes.len(), fait.tus), (0, 2));
    fs::remove_file(t.chemin("pris2")).unwrap();
    fs::remove_file(t.chemin("pris")).unwrap();
    assert_eq!(t.carnet().reparer_et_remettre(eveille).rendus, 2);
    assert_eq!(t.contenu("pris2"), "~r1-2");
    assert!(!t.fichier_du_carnet().exists());
}

/// a → b, b → c, c → a, coupé quand « a » est devenu « b » : « b » ne peut plus revenir, donc « c » avance aussi.
#[test]
fn un_cycle_coupe_au_second_etage_va_au_bout() {
    let t = essai();
    t.fichier("b", "a");
    let carnet = t.coupe(&[["b", "~r1-1", "c"], ["c", "~r1-2", "a"]]);
    let fait = carnet.reparer_et_remettre(eveille);
    assert_eq!(noms_des(&fait.avances), [paire("b", "c"), paire("c", "a")]);
    assert_eq!(t.contenu("c"), "~r1-1");
    assert_eq!(t.contenu("a"), "~r1-2");
}

/// Deux lots coupés dans le même dossier : ce que l'un rend libère ce qu'attend l'autre.
#[test]
fn deux_lots_coupes_ne_se_volent_aucun_nom() {
    let t = essai();
    let carnet = t.coupe(&[
        ["a", "~r1-0", "x"],
        ["a", "~r1-1", "b"],
        ["c", "~r1-2", "a"],
    ]);
    let fait = carnet.reparer_et_remettre(eveille);
    assert_eq!(fait.deplaces.len(), 3, "{fait:?}");
    assert_eq!(fait.restes, []);
}

#[test]
fn un_disque_endormi_attend_et_un_refus_ne_se_dit_qu_une_fois() {
    let t = essai();
    let carnet = t.coupe(&[["a", "~r1-0", "b"]]);
    let fait = carnet.reparer_et_remettre(|_| Acces::Muet);
    assert_eq!((fait.tus, fait.restes.len()), (1, 0));
    assert_eq!(t.contenu("~r1-0"), "~r1-0");

    let tenu = lot::tenir(&t.chemin("~r1-0"));
    let fait = t.carnet().reparer_et_remettre(eveille);
    assert_eq!(noms_des(&fait.restes), [paire("a", "~r1-0")]);
    let fait = t.carnet().reparer_et_remettre(eveille);
    assert_eq!((fait.restes.len(), fait.tus), (0, 1));
    drop(tenu);
    // Plus tenu, mais ses deux noms sont pris : l'état a changé.
    t.fichier("a", "a");
    t.fichier("b", "b");
    let carnet = t.carnet();
    assert_eq!(carnet.reparer_et_remettre(eveille).restes.len(), 1);

    // Un lot mené et fini entre-temps n'efface pas ce qui attend.
    let xy = (t.chemin("x"), t.chemin("y"));
    let numero = carnet
        .noter([(&xy, &*t.chemin("~r2-0"))].into_iter())
        .unwrap();
    carnet.finir(Some(numero), &Bilan::default());
    fs::remove_file(t.chemin("a")).unwrap();
    assert_eq!(t.carnet().reparer_et_remettre(eveille).rendus, 1);
    assert!(!t.fichier_du_carnet().exists());
}

/// Une autre clé USB a pris la lettre : le dossier n'y est pas.
#[test]
fn sans_son_dossier_un_element_ne_s_oublie_pas() {
    let t = essai();
    t.coupe(&[[r"cle\a", r"cle\~r1-0", r"cle\b"]]);
    let [ici, ailleurs] = ["cle", "autre"].map(|nom| t.chemin(nom));
    fs::rename(&ici, &ailleurs).unwrap();
    let fait = t.carnet().reparer_et_remettre(eveille);
    assert_eq!((fait.tus, fait.restes.len()), (1, 0));
    fs::rename(&ailleurs, &ici).unwrap();
    assert_eq!(t.carnet().reparer_et_remettre(eveille).rendus, 1);
}

/// Un partage n'est pas interrogé, et cela se dit une fois.
#[test]
fn un_partage_se_dit_une_fois_sans_etre_touche() {
    let t = essai();
    t.coupe(&[["a", "~r1-0", "b"]]);
    let fait = t.carnet().reparer_et_remettre(|_| Acces::Partage);
    assert_eq!(noms_des(&fait.partages), [paire("a", "~r1-0")]);
    let fait = t.carnet().reparer_et_remettre(|_| Acces::Partage);
    assert_eq!((fait.partages.len(), fait.tus), (0, 1));
    assert_eq!(t.contenu("~r1-0"), "~r1-0");

    // Reconnu à son chemin seul : ce serveur n'existe pas.
    let fichier = t.fichier_du_carnet();
    let unc = [
        r"\\recif-absent\p\a",
        r"\\recif-absent\p\~r1-0",
        r"\\recif-absent\p\b",
    ];
    let [origine, provisoire, voulu] = unc;
    let entree = serde_json::json!([
        { "origine": origine, "provisoire": provisoire, "voulu": voulu }
    ]);
    fs::write(&fichier, entree.to_string()).unwrap();
    assert_eq!(t.carnet().reparer().partages.len(), 1);
}

/// Ce qu'un lot laisse en route reste noté, jusqu'à ce qu'un autre le reprenne.
#[test]
fn un_element_tenu_a_la_fin_du_lot_reste_note() {
    let t = essai();
    let carnet = Arc::new(t.carnet());
    let options = || Options {
        carnet: Some(Arc::clone(&carnet)),
        ..t.options()
    };
    let paires = vec![
        (t.chemin("a"), t.chemin("b")),
        (t.chemin("b"), t.chemin("a")),
    ];
    t.fichier("a", "a");
    t.fichier("b", "b");
    let (racine, garde) = (t.racine.clone(), Arc::new(Mutex::new(None)));
    let tenu = Arc::clone(&garde);
    let demande = Demande::RenommerEnLot { paires };
    let bilan = lot::mener_avec(options(), demande, Reglages::default(), move |quand, _| {
        if quand == Moment::AvantDeVoir(1) {
            *tenu.lock().unwrap() = Some(lot::tenir(&lot::celui_de(&racine, "a")));
        }
    });
    let [(origine, ici)] = &bilan.provisoires[..] else {
        panic!("{bilan:?}");
    };
    assert_eq!(origine, &t.chemin("a"));
    // Celui-ci ne le répare pas, le suivant si.
    assert!(!carnet.a_reparer());
    assert!(t.carnet().a_reparer());

    // Ctrl+Z le reprend : plus rien n'est noté, même par un lot d'un seul étage.
    garde.lock().unwrap().take();
    let vers = t.chemin("c");
    let demande = Demande::Inverse(Inverse::RenommerEnLot {
        paires: vec![(ici.clone(), vers)],
    });
    let bilan = lot::mener_avec(options(), demande, Reglages::default(), |_, _| {});
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(!t.fichier_du_carnet().exists());
}

proptest! {
    #![proptest_config(reglages(24))]

    /// Échanges, cycles et décalages, coupés après chaque renommage des deux étages : sans intrus, chacun retrouve un
    /// de ses deux noms.
    #[test]
    fn coupe_n_importe_ou_aucun_nom_provisoire_ne_reste(
        voulus in Just((0..8_usize).collect::<Vec<_>>()).prop_shuffle(),
        ordre in Just((0..6_usize).collect::<Vec<_>>()).prop_shuffle(),
    ) {
        let mut coupe = 0;
        loop {
            let t = essai();
            let paires = (0..6).map(|i| (t.chemin(&i.to_string()), t.chemin(&voulus[i].to_string())));
            let paires: Vec<Paire> = paires.filter(|(avant, apres)| avant != apres).collect();
            for (avant, _) in &paires {
                fs::write(avant, avant.file_name().unwrap().to_str().unwrap()).unwrap();
            }
            let mut deux = etages(&paires, |_, rang| t.chemin(&nom_provisoire(1, rang)));
            let en_route = paires.iter().zip(&deux[0]).filter(|((_, apres), (_, vers))| apres != vers);
            t.carnet().noter(en_route.map(|(paire, (_, vers))| (paire, vers.as_path()))).unwrap();
            for etage in &mut deux {
                let mut rangs = ordre.iter();
                etage.sort_by_cached_key(|_| rangs.next());
            }
            let pas = deux.concat();
            for (avant, apres) in &pas[..coupe] {
                fs::rename(avant, apres).unwrap();
            }

            let fait = t.carnet().reparer_et_remettre(eveille);
            prop_assert_eq!(&fait.restes, &[]);
            let restes = noms(&t.racine);
            prop_assert!(!restes.iter().any(|nom| est_provisoire(nom)), "{coupe} : {restes:?}");
            prop_assert!(!t.fichier_du_carnet().exists());
            for (avant, apres) in &paires {
                let contenu = avant.file_name().unwrap().to_str().unwrap();
                let la = |chemin: &Path| fs::read_to_string(chemin).is_ok_and(|lu| lu == contenu);
                prop_assert!(la(avant) || la(apres), "{coupe} : {avant:?} perdu");
            }
            if coupe == pas.len() {
                break;
            }
            coupe += 1;
        }
    }
}

/// Ce que ce processus mène n'est pas à réparer.
#[test]
fn un_lot_en_cours_ne_se_repare_pas() {
    let t = essai();
    let carnet = t.carnet();
    t.fichier("~r1-0", "x");
    let paire = (t.chemin("a"), t.chemin("b"));
    carnet
        .noter([(&paire, &*t.chemin("~r1-0"))].into_iter())
        .unwrap();
    assert!(!carnet.a_reparer());
    assert_eq!(carnet.reparer_et_remettre(eveille), Reparation::default());
    assert_eq!(t.contenu("~r1-0"), "x");
    assert!(t.fichier_du_carnet().exists());
}

#[test]
fn un_fichier_abime_est_mis_de_cote_et_un_chemin_etranger_ignore() {
    let t = essai();
    t.fichier(r"etat\lots.json", "[{");
    assert!(!t.carnet().a_reparer());
    assert!(!t.fichier_du_carnet().exists());
    assert_eq!(t.contenu(r"etat\lots.json.bak"), "[{");

    // Rien d'autre qu'un nom provisoire ne se renomme, et dans son dossier.
    t.fichier("x", "x");
    let ailleurs = [["a", "x", "b"], [r"etat\a", "~r1-0", "b"]];
    let carnet = t.coupe(&ailleurs);
    assert_eq!(carnet.reparer_et_remettre(eveille), Reparation::default());
    assert_eq!(t.contenu("x"), "x");
    assert_eq!(t.contenu("~r1-0"), "~r1-0");
}

/// Sans noter les noms d'origine, une coupure les perdrait : un échange ne part pas, un lot d'un seul étage si.
#[test]
fn un_carnet_qui_ne_s_ecrit_pas_retient_le_lot() {
    let t = essai();
    let carnet = Arc::new(t.carnet());
    // Un dossier tient la place du fichier.
    fs::create_dir_all(t.fichier_du_carnet().join("plein")).unwrap();
    let [a, b, c] = ["a", "b", "c"].map(|nom| t.chemin(nom));
    t.fichier("a", "a");
    t.fichier("b", "b");
    let mener = |paires: Vec<Paire>| {
        let options = Options {
            carnet: Some(Arc::clone(&carnet)),
            ..t.options()
        };
        let demande = Demande::RenommerEnLot { paires };
        lot::mener_avec(options, demande, Reglages::default(), |_, _| {})
    };
    let bilan = mener(vec![(a.clone(), b.clone()), (b.clone(), a.clone())]);
    assert_eq!([t.contenu("a"), t.contenu("b")], ["a", "b"], "{bilan:?}");
    assert_eq!((bilan.erreurs.len(), bilan.avance), (1, false), "{bilan:?}");
    assert!(
        bilan.erreurs[0].contains("noter les noms d'origine"),
        "{bilan:?}"
    );
    assert_eq!(bilan.restes, [a.clone(), b]);
    // Rien n'en reste en mémoire non plus.
    let bilan = mener(vec![(a, c)]);
    assert_eq!((bilan.erreurs.len(), t.contenu("c")), (0, "a".to_owned()));
}

/// Pendant la réparation, un lot reprend un des noms laissés : il ne revient pas dans le fichier.
#[test]
fn ce_qu_un_lot_reprend_pendant_la_reparation_ne_revient_pas() {
    let t = essai();
    let carnet = t.coupe(&[["a", "~r1-0", "b"], ["c", "~r1-1", "d"]]);
    let repris = Bilan {
        faite: Some(Faite::RenommageEnLot {
            paires: vec![(t.chemin("~r1-0"), t.chemin("x"))],
        }),
        ..Bilan::default()
    };
    carnet.reparer_selon(|_| {
        carnet.finir(None, &repris);
        Acces::Muet
    });
    let note = fs::read_to_string(t.fichier_du_carnet()).unwrap();
    assert!(!note.contains("~r1-0") && note.contains("~r1-1"), "{note}");
}

/// Illisible au lancement, le fichier garde ce qu'il retient : aucun échange ne part sans l'avoir relu.
#[test]
fn un_carnet_illisible_au_lancement_se_relit_avant_de_s_ecrire() {
    let t = essai();
    t.coupe(&[["ancien", "~r1-0", "voulu"]]);
    let avant = fs::read(t.fichier_du_carnet()).unwrap();
    let tenu = super::arret_en_route::tenir(&t.fichier_du_carnet());
    let carnet = Arc::new(t.carnet());
    assert!(!carnet.a_reparer());
    let [a, b] = ["a", "b"].map(|nom| t.fichier(nom, nom));
    let echanger = || {
        let options = Options {
            carnet: Some(Arc::clone(&carnet)),
            ..t.options()
        };
        let paires = vec![(a.clone(), b.clone()), (b.clone(), a.clone())];
        let demande = Demande::RenommerEnLot { paires };
        lot::mener_avec(options, demande, Reglages::default(), |_, _| {})
    };
    let bilan = echanger();
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!([t.contenu("a"), t.contenu("b")], ["a", "b"]);
    drop(tenu);
    assert_eq!(fs::read(t.fichier_du_carnet()).unwrap(), avant);

    let bilan = echanger();
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!([t.contenu("a"), t.contenu("b")], ["b", "a"]);
    assert_eq!(t.carnet().reparer_et_remettre(eveille).rendus, 1);
}

/// Un antivirus tient le fichier un instant.
#[test]
fn une_note_attend_que_son_fichier_se_libere() {
    let t = essai();
    let carnet = t.coupe(&[["a", "~r1-0", "b"]]);
    let paire = (t.chemin("c"), t.chemin("d"));
    let provisoire = t.chemin("~r1-1");
    let lot = || [(&paire, provisoire.as_path())].into_iter();
    let mut tenu = Some(super::arret_en_route::tenir(&t.fichier_du_carnet()));
    let mut attentes = 0;
    let note = carnet.noter_avec(lot(), |_| {
        attentes += 1;
        if attentes == 2 {
            tenu = None;
        }
    });
    assert!(note.is_ok(), "{note:?}");
    assert_eq!(attentes, 2);
    // Jamais libéré, il se dit.
    let _tenu = super::arret_en_route::tenir(&t.fichier_du_carnet());
    assert!(carnet.noter_avec(lot(), |_| {}).is_err());
}
