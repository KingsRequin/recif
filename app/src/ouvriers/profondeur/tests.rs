use std::fs::File;
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

use super::*;

const HEURE: Duration = Duration::from_secs(3600);

/// Deux dossiers temporaires, et ce qu'on y écrit.
struct Banc {
    racines: [PathBuf; 2],
    _t: tempfile::TempDir,
}

impl Banc {
    fn nouveau() -> Self {
        let t = tempfile::tempdir().unwrap();
        let racines = ["original", "sauvegarde"].map(|nom| t.path().join(nom));
        for racine in &racines {
            fs::create_dir(racine).unwrap();
        }
        Self { racines, _t: t }
    }

    /// Écrit ce fichier d'un côté, à la date du premier plus `retard`.
    fn ecrire(&self, cote: usize, nom: &str, contenu: &[u8], retard: Duration) {
        let chemin = self.racines[cote].join(nom);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(&chemin, contenu).unwrap();
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000) + retard;
        let fichier = File::options().write(true).open(&chemin).unwrap();
        fichier.set_modified(date).unwrap();
    }

    fn des_deux_cotes(&self, nom: &str, contenus: [&[u8]; 2], retard: Duration) {
        self.ecrire(0, nom, contenus[0], Duration::ZERO);
        self.ecrire(1, nom, contenus[1], retard);
    }

    fn comparer(&self) -> (Comparateur, Receiver<DeLaComparaison>) {
        self.comparer_ainsi(false)
    }

    fn comparer_ainsi(&self, tout_lire: bool) -> (Comparateur, Receiver<DeLaComparaison>) {
        let (envoi, dits) = channel();
        let rendre = Arc::new(move |(_, dit)| {
            let _ = envoi.send(dit);
        });
        (
            Comparateur::lancer(self.racines.clone(), tout_lire, rendre).unwrap(),
            dits,
        )
    }

    /// Un ouvrier que l'essai mène lui-même.
    fn conducteur(&self) -> Conducteur {
        let ordres = channel().0;
        Conducteur::nouveau(
            self.racines.clone(),
            false,
            jeton(),
            ordres,
            Arc::new(|_| {}),
        )
    }
}

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

/// Reprend les dossiers changés ; rend combien se sont listés.
fn reprendre(c: &mut Conducteur) -> usize {
    c.reprendre();
    let mut listes = 0;
    while c.lister_un_dossier() {
        listes += 1;
    }
    c.finir_la_reprise();
    listes
}

/// La première réponse qui convient ; les autres passent.
fn attendre(dits: &Receiver<DeLaComparaison>, convient: impl Fn(&Vue) -> bool) -> Vue {
    loop {
        match dits.recv_timeout(Duration::from_secs(30)) {
            Ok(DeLaComparaison::Vue(vue)) if convient(&vue) => return *vue,
            Ok(DeLaComparaison::Vue(_)) => {}
            autre => panic!("{autre:?}"),
        }
    }
}

fn dit(vue: &Vue, cote: usize, nom: &str) -> Difference {
    vue.ici.as_ref().expect("un dossier listé").tables[cote][&OsString::from(nom)]
}

#[test]
fn un_nom_a_point_n_est_jamais_lu_a_la_place_d_un_autre() {
    // Dedans : « a. » n'est pas comparé, et « a », lu, ne prend rien de lui.
    let banc = Banc::nouveau();
    banc.des_deux_cotes("a", [b"abc", b"abc"], HEURE);
    for (racine, contenu) in banc.racines.iter().zip(["abc", "abd"]) {
        fs::write(chemin_exact(&racine.join("a.")), contenu).unwrap();
    }
    let (_comparateur, dits) = banc.comparer_ainsi(true);
    let vue = attendre(&dits, |vue| vue.finie);
    let nom_change = Difference::PasCompare(Raison::NomChange);
    for cote in [0, 1] {
        assert_eq!(dit(&vue, cote, "a."), nom_change);
        assert!(matches!(dit(&vue, cote, "a"), Difference::Lu(_)));
    }

    // Les dossiers comparés eux-mêmes : « d. » n'est pas « d ».
    let mut banc = Banc::nouveau();
    banc.racines = ["d", "d."].map(|nom| banc._t.path().join(nom));
    for (racine, contenu) in banc.racines.iter().zip(["abc", "abd"]) {
        let racine = chemin_exact(racine);
        fs::create_dir(&racine).unwrap();
        fs::write(racine.join("a"), contenu).unwrap();
    }
    let (_comparateur, dits) = banc.comparer_ainsi(true);
    let vue = attendre(&dits, |vue| vue.finie);
    assert_eq!(dit(&vue, 0, "a"), Difference::Contenu);
    assert!(!vue.doute);
}

#[test]
fn le_contenu_tranche_quand_les_dates_different() {
    let banc = Banc::nouveau();
    banc.des_deux_cotes("suppose", [b"abc", b"abd"], Duration::ZERO);
    banc.des_deux_cotes("fat", [b"abc", b"abc"], Duration::from_secs(2));
    banc.des_deux_cotes(r"d\heure", [b"abc", b"abc"], HEURE);
    banc.des_deux_cotes(r"d\autre", [b"abc", b"abd"], HEURE);
    let (_comparateur, dits) = banc.comparer();
    let vue = attendre(&dits, |vue| vue.finie);
    assert!(!vue.aveugle);
    // Même taille, même date : pas lu, et dit comme tel.
    assert_eq!(dit(&vue, 0, "suppose"), Difference::Suppose);
    assert_eq!(dit(&vue, 1, "fat"), Difference::Suppose);
    let bilan = Bilan {
        ecarts: 1,
        lus: 1,
        ..Bilan::default()
    };
    assert_eq!(dit(&vue, 0, "d"), Difference::Dedans(bilan));
    assert_eq!(
        vue.bilan,
        Bilan {
            supposes: 2,
            ..bilan
        }
    );
}

#[test]
fn ce_qui_change_se_voit_et_un_sous_dossier_se_regarde_des_deux_cotes() {
    let banc = Banc::nouveau();
    banc.ecrire(0, r"Photos\a", b"abc", Duration::ZERO);
    banc.ecrire(1, r"PHOTOS\a", b"abc", Duration::ZERO);
    fs::create_dir(banc.racines[0].join("seul")).unwrap();
    let (comparateur, dits) = banc.comparer();
    attendre(&dits, |vue| vue.finie && vue.bilan.ecarts == 1);
    comparateur.regarder(5, "photos".into());
    let vue = attendre(&dits, |vue| vue.regard == 5 && vue.ici.is_some());
    assert_eq!(
        vue.ici.as_ref().unwrap().chemins,
        [Path::new("Photos"), Path::new("PHOTOS")]
    );
    assert_eq!(dit(&vue, 0, "a"), Difference::Suppose);
    banc.ecrire(1, r"PHOTOS\a", b"abcd", Duration::ZERO);
    let vue = attendre(&dits, |vue| vue.finie && vue.bilan.ecarts == 2);
    assert_eq!(dit(&vue, 1, "a"), Difference::Taille);
    comparateur.regarder(6, "seul".into());
    loop {
        match dits.recv_timeout(Duration::from_secs(30)).unwrap() {
            DeLaComparaison::Absent(regard) => break assert_eq!(regard, 6),
            DeLaComparaison::Vue(_) => {}
            autre => panic!("{autre:?}"),
        }
    }
}

/// Rien que le dossier touché, une fois par seconde au plus, quoi qu'il s'y passe.
#[test]
fn un_dossier_qui_change_sans_arret_ne_recommence_pas_tout() {
    let banc = Banc::nouveau();
    for nom in [r"a\f", r"b\f", r"b\c\f"] {
        banc.des_deux_cotes(nom, [b"abc", b"abc"], Duration::ZERO);
    }
    let mut c = banc.conducteur();
    assert_eq!(reprendre(&mut c), 4);
    for _ in 0..500 {
        // Le dossier change de date avec son fichier.
        c.suivre(Ordre::Changes(
            0,
            vec![
                Changement::Modifie(r"b\c\f".into()),
                Changement::Modifie(r"b\c".into()),
            ],
        ));
    }
    assert!(!c.est_finie(), "rien n'est dit fini avant la reprise");
    assert_eq!(reprendre(&mut c), 1);
    c.suivre(Ordre::Changes(
        0,
        vec![Changement::Modifie(r"b\c\f".into())],
    ));
    c.rythme.prochaine = Some(Instant::now() + HEURE);
    assert_eq!(reprendre(&mut c), 0, "trop tôt");
    c.rythme.prochaine = None;
    assert_eq!(reprendre(&mut c), 1);
    assert!(c.est_finie());
}

#[test]
fn une_reprise_attend_au_moins_autant_qu_elle_a_dure() {
    let debut = Instant::now();
    for (duree, attente) in [(0, 1_000), (300, 1_000), (4_000, 8_000), (300_000, 60_000)] {
        let mut rythme = Rythme::default();
        rythme.reprise(debut, debut + Duration::from_millis(duree));
        assert_eq!(rythme.attente(debut), Duration::from_millis(attente));
        assert_eq!(
            rythme.attente(debut + Duration::from_secs(61)),
            Duration::ZERO
        );
    }
}

#[test]
fn le_meme_dossier_par_deux_chemins_ne_se_compare_pas() {
    let banc = Banc::nouveau();
    fs::remove_dir(&banc.racines[1]).unwrap();
    recif_sys::essais::jonction(&banc.racines[1], &banc.racines[0]);
    let (_comparateur, dits) = banc.comparer();
    let dit = dits.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(matches!(dit, DeLaComparaison::Meme), "{dit:?}");
}

/// Le partage d'administration de ce disque, vu de ce PC : le même dossier, sous un chemin que rien ne rapproche.
#[test]
fn le_meme_dossier_par_un_partage_ne_se_compare_pas() {
    let mut banc = Banc::nouveau();
    let local = recif_sys::liste::vraie_casse(&banc.racines[0]).unwrap();
    let texte = local.to_str().unwrap();
    let partage = PathBuf::from(format!(r"\\localhost\{}$\{}", &texte[..1], &texte[3..]));
    if fs::read_dir(&partage).is_err() {
        eprintln!("pas de partage d'administration ici, rien à vérifier");
        return;
    }
    banc.racines[1] = partage;
    assert_eq!(le_meme_dossier(&banc.racines), Some(true));
}

#[test]
fn deux_dossiers_que_rien_ne_distingue_le_disent() {
    let banc = Banc::nouveau();
    assert_eq!(le_meme_dossier(&banc.racines), Some(false));
    fs::remove_dir(&banc.racines[1]).unwrap();
    assert_eq!(le_meme_dossier(&banc.racines), None);
    let (_comparateur, dits) = banc.comparer();
    let vue = attendre(&dits, |vue| vue.finie);
    assert!(vue.doute && vue.bilan.pas_compares > 0, "{vue:?}");
}

/// Deux partages d'un même serveur peuvent se recouvrir, et certains donnent à chacun son propre volume : le même dossier a
/// alors deux identités.
#[test]
fn deux_partages_de_volumes_differents_ne_prouvent_rien() {
    let nas = |partage: &str| PathBuf::from(format!(r"\\?\UNC\nas\{partage}\photos"));
    let [un, deux] = [nas("a"), nas("b")];
    let local = PathBuf::from(r"\\?\D:\photos");
    let (ici, ailleurs) = ((1, [7; 16]), (2, [7; 16]));
    let autre = (1, [8; 16]);
    for (chemins, identites, attendu) in [
        ([&un, &deux], [ici, ailleurs], None),
        ([&un, &deux], [ici, autre], Some(false)),
        ([&un, &deux], [ici, ici], Some(true)),
        ([&un, &un], [ici, ailleurs], Some(true)),
        ([&local, &un], [ici, ailleurs], Some(false)),
        ([&local, &nas("c")], [ici, ici], Some(true)),
    ] {
        let dit = les_memes(chemins.map(PathBuf::as_path), identites.map(Some));
        assert_eq!(dit, attendu, "{chemins:?}, {identites:?}");
    }
    let dit = |chemins: [&PathBuf; 2]| les_memes(chemins.map(PathBuf::as_path), [None, Some(ici)]);
    assert_eq!([dit([&un, &deux]), dit([&un, &un])], [None, Some(true)]);
}

/// Le doute se dit encore quand « Tout lire » a fini.
#[test]
fn le_doute_reste_jusqu_au_bout_de_tout_lire() {
    let banc = Banc::nouveau();
    banc.des_deux_cotes("a", [b"abc", b"abc"], Duration::ZERO);
    let (envoi, dits) = channel();
    let mut c = banc.conducteur();
    c.rendre = Arc::new(move |dit| {
        let _ = envoi.send(dit);
    });
    c.doute = true;
    for tout_lire in [false, true] {
        if tout_lire {
            c.suivre(Ordre::ToutLire);
        }
        reprendre(&mut c);
        // Sans lecteur, un fichier à lire se dit illisible aussitôt.
        c.donner_a_lire();
        c.rendre_si_besoin(true);
        let vue = attendre(&dits, |vue| vue.finie);
        assert!(vue.doute);
        assert_eq!(vue.bilan.supposes, usize::from(!tout_lire));
    }
}

/// Demandé pendant une reprise, « Tout lire » n'attend ni sa fin, ni le repos qui la suit.
#[test]
fn tout_lire_n_attend_pas_la_reprise_en_cours() {
    let banc = Banc::nouveau();
    for nom in [r"a\f", r"b\f"] {
        banc.des_deux_cotes(nom, [b"abc", b"abc"], Duration::ZERO);
    }
    let mut c = banc.conducteur();
    assert_eq!(reprendre(&mut c), 3);
    c.rythme.prochaine = None;
    let change = Changement::Modifie(r"a\f".into());
    c.suivre(Ordre::Changes(0, vec![change]));
    c.reprendre();
    assert!(c.reprise.is_some());
    c.suivre(Ordre::ToutLire);
    assert_eq!(reprendre(&mut c), 3, "tout se reliste");
    assert!(!c.a_reprendre());
}

/// Un programme écrit par le nom court d'un dossier et d'un fichier : l'arbre n'en connaît que les noms longs.
#[test]
fn un_changement_sous_un_nom_court_se_voit() {
    let banc = Banc::nouveau();
    let long = r"Un dossier au nom long\Un fichier au nom long.txt";
    banc.des_deux_cotes(long, [b"abc", b"abc"], Duration::ZERO);
    let Some(court) = recif_sys::essais::nom_court(&banc.racines[1].join(long)) else {
        eprintln!("pas de noms courts sur ce volume, rien à vérifier");
        return;
    };
    let noms: Vec<_> = court.components().rev().take(2).collect();
    let court: PathBuf = noms.into_iter().rev().collect();
    assert!(
        court.to_str().unwrap().matches('~').count() == 2,
        "{court:?}"
    );
    let mut c = banc.conducteur();
    reprendre(&mut c);
    assert_eq!(c.ecarts.bilan().supposes, 1);
    banc.ecrire(1, long, b"abcdef", Duration::ZERO);
    let modifie = Changement::Modifie(court.into_os_string());
    c.suivre(Ordre::Changes(1, vec![modifie]));
    assert_eq!(c.ecarts.bilan().en_cours, 1);
    c.rythme = Rythme::default();
    assert_eq!(reprendre(&mut c), 1, "son dossier, et lui seul");
    assert_eq!(c.ecarts.bilan().ecarts, 1);
    // Parti, son nom court ne mène plus à rien.
    let parti = Changement::Supprime(r"AUTRED~1\FICHIE~1.TXT".into());
    c.suivre(Ordre::Changes(1, vec![parti]));
    assert!(!c.est_finie());
    c.rythme = Rythme::default();
    assert_eq!(reprendre(&mut c), 2, "tout");
}

/// Trop de changements pour les suivre : jusqu'à la reprise, une minute peut-être, rien ne vaut plus.
#[test]
fn un_debordement_remet_le_dossier_montre_en_cours() {
    let banc = Banc::nouveau();
    banc.des_deux_cotes("f", [b"abc", b"abc"], Duration::ZERO);
    let (envoi, dits) = channel();
    let rendre = Arc::new(move |dit| envoi.send(dit).unwrap());
    let ordres = channel().0;
    let mut c = Conducteur::nouveau(banc.racines.clone(), false, jeton(), ordres, rendre);
    let table = |c: &mut Conducteur| {
        c.rendre_si_besoin(true);
        let Ok(DeLaComparaison::Vue(vue)) = dits.try_recv() else {
            panic!("pas de réponse")
        };
        let ici = vue.ici.expect("le dossier montré");
        (ici.tables[0].len(), vue.finie)
    };
    reprendre(&mut c);
    assert_eq!(table(&mut c), (1, true));
    let nom_perdu = Changement::Modifie(r"AUTRED~1\FICHIE~1.TXT".into());
    for change in [Changement::ARelire, nom_perdu] {
        c.suivre(Ordre::Changes(1, vec![change]));
        assert_eq!(table(&mut c), (0, false), "ce qui n'y est pas est en cours");
        c.rythme = Rythme::default();
        reprendre(&mut c);
        assert_eq!(table(&mut c), (1, true));
    }
}

/// L'autre disque dort peut-être : ce qui change ici ne le relit pas.
#[test]
fn un_changement_d_un_cote_ne_relit_pas_l_autre() {
    let banc = Banc::nouveau();
    banc.des_deux_cotes("f", [b"abc", b"abc"], Duration::ZERO);
    let mut c = banc.conducteur();
    reprendre(&mut c);
    // S'il se relisait, plus rien ne s'y trouverait.
    fs::remove_dir_all(&banc.racines[1]).unwrap();
    banc.ecrire(0, "neuf", b"", Duration::ZERO);
    let change = |c: &mut Conducteur| {
        c.suivre(Ordre::Changes(0, vec![Changement::Ajoute("neuf".into())]));
        c.rythme = Rythme::default();
        reprendre(c);
        c.ecarts.bilan()
    };
    let bilan = Bilan {
        ecarts: 1,
        supposes: 1,
        ..Bilan::default()
    };
    assert_eq!(change(&mut c), bilan);
    // Plus surveillé, il a pu changer sans le dire.
    c.aveugle = true;
    assert!(change(&mut c).pas_compares > 0);
}

/// La liste d'un dossier garde la taille d'avant d'un fichier écrit par un autre de ses noms.
#[test]
fn tout_lire_relit_la_taille_et_trouve_ce_qui_etait_suppose() {
    let banc = Banc::nouveau();
    banc.des_deux_cotes("ment", [b"abc", b"abc"], Duration::ZERO);
    banc.des_deux_cotes("autre", [b"abc", b"abd"], Duration::ZERO);
    banc.des_deux_cotes("bon", [b"abc", b"abc"], Duration::ZERO);
    let ailleurs = banc._t.path().join("ailleurs");
    fs::hard_link(banc.racines[1].join("ment"), &ailleurs).unwrap();
    fs::write(&ailleurs, [b'a'; 25]).unwrap();
    let (comparateur, dits) = banc.comparer();
    let vue = attendre(&dits, |vue| vue.finie);
    assert_eq!(vue.bilan.supposes, 3);
    comparateur.tout_lire();
    let lus = Bilan {
        ecarts: 2,
        lus: 1,
        ..Bilan::default()
    };
    let vue = attendre(&dits, |vue| vue.finie && vue.bilan.supposes == 0);
    assert_eq!(vue.bilan, lus);
    assert_eq!((vue.octets.lus, vue.octets.total), (9, 9));
    // Demandé dès le départ, rien ne se suppose.
    let (_comparateur, dits) = banc.comparer_ainsi(true);
    let vue = attendre(&dits, |vue| {
        assert_eq!(vue.bilan.supposes, 0);
        vue.finie
    });
    assert_eq!(vue.bilan, lus);
}

/// Un débordement fait tout relister, pas tout relire.
#[test]
fn un_fichier_intact_ne_se_relit_pas() {
    let banc = Banc::nouveau();
    banc.des_deux_cotes("f", [b"abc", b"abc"], Duration::ZERO);
    let mut lecteur = Lecteur::nouveau(banc.racines.clone(), jeton());
    let mut lire_ainsi = |nom: &str, du_disque| {
        let mut octets = 0;
        let a_lire = ALire {
            numero: 1,
            chemins: [nom.into(), nom.into()],
            du_disque,
        };
        let lu = lecteur.lire(&a_lire, &mut |n| octets += n);
        (lu, octets)
    };
    let gros = [7; 10_000];
    banc.des_deux_cotes("gros", [&gros, &gros], Duration::ZERO);
    let pareils = |source, octets| (Ok(Lus::Pareils(source)), octets);
    let lu = pareils(Source::Windows, 10_000);
    assert_eq!(lire_ainsi("gros", false), lu);
    // Ce que Windows gardait en mémoire ne vaut pas pour « Tout lire ».
    assert_eq!(lire_ainsi("gros", true), pareils(Source::Disque, 10_000));
    assert_eq!(lire_ainsi("gros", true), pareils(Source::Disque, 0));
    let mut lire = |nom: &str| lire_ainsi(nom, false);
    assert_eq!(lire("f"), pareils(Source::Windows, 3));
    assert_eq!(lire("f"), pareils(Source::Windows, 0));
    banc.ecrire(1, "f", b"abd", Duration::ZERO);
    assert_eq!(lire("f"), (Ok(Lus::Differents), 3));
    fs::hard_link(banc.racines[0].join("f"), banc.racines[1].join("lien")).unwrap();
    fs::hard_link(banc.racines[0].join("f"), banc.racines[0].join("lien")).unwrap();
    assert_eq!(lire("lien"), (Ok(Lus::Meme), 0));
}

/// Quittée en pleine lecture, elle rend les fichiers et les dossiers.
#[test]
fn quittee_elle_rend_tout() {
    let banc = Banc::nouveau();
    // Assez pour qu'une réponse parte avant la fin des lectures.
    for i in 0..1_500 {
        banc.des_deux_cotes(&format!(r"d\{i}"), [b"abc", b"abc"], HEURE);
    }
    let (comparateur, dits) = banc.comparer();
    attendre(&dits, |vue| vue.bilan.en_cours > 0 && vue.bilan.lus > 0);
    let debut = Instant::now();
    drop(comparateur);
    // Plus personne ne garde de quoi répondre : les deux ouvriers sont partis.
    while dits.recv_timeout(Duration::from_secs(30)).is_ok() {}
    println!("arrêt : {:?}", debut.elapsed());
    for racine in &banc.racines {
        fs::remove_dir_all(racine).unwrap();
    }
}

/// `cargo test --release -p recif mesure_de_tout_lire -- --ignored --nocapture`, avec `TMP` sur le disque à mesurer.
#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_de_tout_lire() {
    let contenu = |i: usize, taille: usize| -> Vec<u8> {
        (0..taille).map(|octet| (octet * 31 + i) as u8).collect()
    };
    for (nombre, taille) in [(5_000, 6_000), (1, 1 << 30)] {
        let banc = Banc::nouveau();
        for i in 0..nombre {
            let contenu = contenu(i, taille);
            banc.des_deux_cotes(
                &format!(r"{}\{i}", i / 100),
                [&contenu, &contenu],
                Duration::ZERO,
            );
        }
        let debut = Instant::now();
        let (_comparateur, dits) = banc.comparer_ainsi(true);
        let vue = attendre(&dits, |vue| vue.finie);
        println!(
            "{nombre} × {taille} octets : {:?}, {:?}",
            debut.elapsed(),
            vue.bilan
        );
    }
}

/// `cargo test --release -p recif mesure_de_la_comparaison -- --ignored --nocapture`
#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_de_la_comparaison() {
    let memoire = || recif_sys::systeme::memoire_privee().unwrap() as f64 / f64::from(1 << 20);
    // Des dates différentes : chaque contenu se lit, un petit fichier à la fois.
    let banc = Banc::nouveau();
    for i in 0..5_000 {
        banc.des_deux_cotes(&format!(r"{}\{i}", i / 100), [b"abc", b"abc"], HEURE);
    }
    let debut = Instant::now();
    let (_comparateur, dits) = banc.comparer();
    attendre(&dits, |vue| vue.finie && vue.bilan.lus == 5_000);
    println!("5000 contenus lus de chaque côté : {:?}", debut.elapsed());
    for (dossiers, par_dossier) in [(50, 100), (200, 100), (1_000, 100)] {
        let banc = Banc::nouveau();
        // Les mêmes dates : rien ne se lit.
        for i in 0..dossiers * par_dossier {
            let nom = format!(
                r"dossier {:04}\Photo de vacances {i:05}.jpg",
                i / par_dossier
            );
            banc.des_deux_cotes(&nom, [b"", b""], Duration::ZERO);
        }
        let comparer = || {
            let debut = Instant::now();
            let (comparateur, dits) = banc.comparer();
            let vue = attendre(&dits, |vue| vue.finie);
            assert_eq!(vue.bilan.supposes, dossiers * par_dossier);
            (debut.elapsed(), comparateur, dits)
        };
        let avant = memoire();
        let (premiere, _comparateur, dits) = comparer();
        let gardee = memoire() - avant;
        let debut = Instant::now();
        fs::write(banc.racines[0].join(r"dossier 0000\de plus"), "").unwrap();
        attendre(&dits, |vue| vue.finie && vue.bilan.ecarts > 0);
        let change = debut.elapsed();
        fs::remove_file(banc.racines[0].join(r"dossier 0000\de plus")).unwrap();
        let mut durees = [premiere, comparer().0, comparer().0];
        durees.sort_unstable();
        println!(
            "{} fichiers de chaque côté : {durees:?}, {gardee:.1} Mo ; un changement vu en {change:?}",
            dossiers * par_dossier,
        );
    }
}
