//! Les provisoires : ce qui s'efface, et tout ce qui ne s'efface pas.

use std::ffi::OsString;

use super::*;
use crate::essais::jonction;

struct Banc {
    dossier: tempfile::TempDir,
}

impl Banc {
    fn new() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        fs::create_dir(dossier.path().join("arrivée")).unwrap();
        Self { dossier }
    }

    fn arrivee(&self) -> PathBuf {
        self.dossier.path().join("arrivée")
    }

    fn fichier(&self) -> PathBuf {
        self.dossier.path().join("archives.json")
    }

    fn registre(&self) -> Arc<Provisoires> {
        Arc::new(Provisoires::lire(self.fichier()).unwrap())
    }

    fn noms(&self) -> Vec<OsString> {
        let lus = fs::read_dir(self.arrivee()).unwrap();
        lus.map(|e| e.unwrap().file_name()).collect()
    }

    /// Le provisoire d'un Récif tué, avec un fichier dedans : le Récif suivant le lit.
    fn laisse(&self) -> (Arc<Provisoires>, PathBuf) {
        let provisoire = self.registre().creer(&self.arrivee()).unwrap();
        fs::write(provisoire.contenu().join("a.txt"), "a").unwrap();
        let dossier = provisoire.dossier.clone();
        // Tué : rien ne se range.
        std::mem::forget(provisoire);
        (self.registre(), dossier)
    }
}

fn ici(registre: &Provisoires) -> Menage {
    registre.ranger(|_| true)
}

#[test]
fn un_provisoire_ne_se_montre_pas_et_ne_laisse_rien() {
    let banc = Banc::new();
    let registre = banc.registre();
    let provisoire = registre.creer(&banc.arrivee()).unwrap();
    assert!(est_un_provisoire(provisoire.dossier.file_name().unwrap()));
    assert!(banc.fichier().exists(), "noté");
    let montres = crate::liste::lire_entree(&provisoire.dossier, true).unwrap();
    assert!(montres.is_none(), "même avec les éléments cachés");
    fs::write(provisoire.contenu().join("a.txt"), "a").unwrap();
    drop(provisoire);
    assert_eq!(banc.noms(), Vec::<OsString>::new());
    assert!(!banc.fichier().exists(), "plus rien à noter");
}

#[test]
fn celui_d_un_recif_tue_s_efface() {
    let banc = Banc::new();
    let (registre, dossier) = banc.laisse();
    assert!(registre.a_ranger());
    let fait = ici(&registre);
    assert_eq!((fait.effaces, fait.gardes, fait.etrangers), (1, 0, 0));
    assert!(!dossier.exists() && !banc.fichier().exists());
    assert!(!registre.a_ranger());
}

/// Le nom sans la marque, la marque sans le nom, une marque d'un autre, un lien à sa place : rien n'est à nous.
#[test]
fn un_provisoire_qui_n_est_pas_a_nous_reste() {
    type Geste = fn(&Path);
    let gestes: [(&str, Geste); 4] = [
        ("sans marque", |d| {
            fs::remove_file(d.join(MARQUEUR)).unwrap()
        }),
        ("une autre marque", |d| {
            fs::write(d.join(MARQUEUR), "0".repeat(TAILLE_D_UNE_MARQUE)).unwrap();
        }),
        ("une marque trop longue", |d| {
            let marque = fs::read_to_string(d.join(MARQUEUR)).unwrap();
            fs::write(d.join(MARQUEUR), format!("{marque}\n")).unwrap();
        }),
        ("une marque qui est un dossier", |d| {
            fs::remove_file(d.join(MARQUEUR)).unwrap();
            fs::create_dir(d.join(MARQUEUR)).unwrap();
        }),
    ];
    for (quoi, geste) in gestes {
        let banc = Banc::new();
        let (registre, dossier) = banc.laisse();
        geste(&dossier);
        assert_eq!(ici(&registre).etrangers, 1, "{quoi}");
        let garde = fs::read(dossier.join(CONTENU).join("a.txt")).unwrap();
        assert_eq!(garde, b"a", "{quoi}");
    }

    let banc = Banc::new();
    let (registre, dossier) = banc.laisse();
    let ailleurs = banc.dossier.path().join("ailleurs");
    fs::rename(&dossier, &ailleurs).unwrap();
    jonction(&dossier, &ailleurs);
    assert_eq!(ici(&registre).etrangers, 1, "une jonction");
    assert!(ailleurs.join(CONTENU).join("a.txt").exists());
}

#[test]
fn un_fichier_de_notes_retouche_ne_designe_rien_d_autre() {
    let banc = Banc::new();
    let precieux = banc.arrivee().join("précieux");
    fs::create_dir(&precieux).unwrap();
    for marque in [
        "",
        "..",
        r"..\précieux",
        "PRÉCIEUX",
        &"G".repeat(TAILLE_D_UNE_MARQUE),
    ] {
        let notes = [Note {
            arrivee: banc.arrivee().as_path().into(),
            marque: marque.to_owned(),
        }];
        ecrire_json(&banc.fichier(), &notes).unwrap();
        assert_eq!(ici(&banc.registre()).etrangers, 1, "{marque}");
        assert!(precieux.exists());
    }
    fs::write(banc.fichier(), "[{").unwrap();
    assert!(!banc.registre().a_ranger());
    assert!(banc.dossier.path().join("archives.json.bak").exists());
}

/// Un lien rangé dans le provisoire part ; ce qu'il montre reste.
#[test]
fn effacer_ne_suit_aucun_lien() {
    let banc = Banc::new();
    let (registre, dossier) = banc.laisse();
    let precieux = banc.dossier.path().join("précieux");
    fs::create_dir(&precieux).unwrap();
    fs::write(precieux.join("p.txt"), "p").unwrap();
    jonction(&dossier.join("lien"), &precieux);
    jonction(&dossier.join(CONTENU).join("lien"), &precieux);
    assert_eq!(ici(&registre).effaces, 1);
    assert!(!dossier.exists() && precieux.join("p.txt").exists());
}

#[test]
fn un_disque_muet_garde_sa_note() {
    let banc = Banc::new();
    let (registre, dossier) = banc.laisse();
    assert_eq!(registre.ranger(|_| false).gardes, 1);
    assert!(dossier.exists() && registre.a_ranger());
    // Le disque sert de nouveau : l'archive suivante y fait le ménage.
    let provisoire = registre.creer(&banc.arrivee()).unwrap();
    assert!(!dossier.exists());
    assert_eq!(
        registre.faire_le_menage(),
        Menage::default(),
        "celui en cours reste"
    );
    assert!(provisoire.contenu().exists());
}

#[test]
fn un_nom_pris_change_sans_rien_ecraser() {
    let banc = Banc::new();
    let provisoire = banc.registre().creer(&banc.arrivee()).unwrap();
    fs::write(banc.arrivee().join("A.txt"), "ancien").unwrap();
    fs::create_dir(banc.arrivee().join("a (2).txt")).unwrap();
    let neuf = provisoire.contenu().join("a.txt");
    fs::write(&neuf, "neuf").unwrap();
    let place = provisoire.mettre_en_place(
        &neuf,
        "a.txt".as_ref(),
        false,
        &Annulation::new(),
        &Patience::default().pour_un(),
    );
    assert_eq!(place.unwrap(), banc.arrivee().join("a (3).txt"));
    let lire = |nom: &str| fs::read_to_string(banc.arrivee().join(nom)).unwrap();
    assert_eq!([lire("A.txt"), lire("a (3).txt")], ["ancien", "neuf"]);
}

/// Un dossier ordinaire accepte l'essai, qui n'y laisse rien ; un dossier où seuls les dossiers se créent le refuse, comme la racine de
/// `C:\`.
#[test]
fn eprouver_ne_laisse_rien() {
    let banc = Banc::new();
    let avant = banc.noms();
    eprouver(&banc.arrivee()).unwrap();
    crate::essais::refuser_les_fichiers(&banc.arrivee());
    let refus = eprouver(&banc.arrivee()).unwrap_err();
    assert_eq!(refus.kind(), io::ErrorKind::PermissionDenied);
    fs::create_dir(banc.arrivee().join("un dossier")).unwrap();
    fs::remove_dir(banc.arrivee().join("un dossier")).unwrap();
    assert_eq!(banc.noms(), avant);
    let absent = eprouver(&banc.arrivee().join("absent")).unwrap_err();
    assert_eq!(absent.kind(), io::ErrorKind::NotFound);
}

/// Trois refus de suite pour la même raison, et plus rien ne s'attend ; une autre raison, un nom pris ou une réussite recommence le
/// compte.
#[test]
fn trois_refus_de_suite_arretent_les_attentes() {
    let patience = Patience::avec(5, 2, || {});
    let refus = |code| io::Error::from_raw_os_error(code);
    let (interdit, tenu, pris) = (refus(5), refus(32), refus(183));
    for autre in [Err(&tenu), Err(&pris), Ok(())] {
        patience.noter(Err(&interdit));
        patience.noter(Err(&interdit));
        patience.noter(autre);
        assert!(!patience.dossier_refuse());
        assert!(patience.pour_un().attendre());
    }
    for _ in 0..3 {
        patience.noter(Err(&tenu));
    }
    assert!(patience.dossier_refuse());
    assert!(!patience.pour_un().attendre());
    patience.noter(Ok(()));
    assert!(patience.pour_un().attendre());
    // Une épreuve du dossier le dit hors de cause : il en faut trois autres.
    for _ in 0..3 {
        assert!(!patience.dossier_refuse());
        patience.noter(Err(&tenu));
    }
    patience.innocenter_le_dossier();
    assert!(!patience.dossier_refuse() && patience.pour_un().attendre());
}

#[test]
fn la_place_libre_se_lit_par_dossier() {
    let banc = Banc::new();
    assert!(place_libre(&banc.arrivee()).unwrap() > 0);
    assert_eq!(place_libre(&banc.dossier.path().join("absent")), None);
}

/// Coupé entre sa création et sa marque : vide, au nom exact qu'on a noté, il ne peut rien faire perdre.
#[test]
fn un_provisoire_coupe_avant_sa_marque_s_efface_s_il_est_vide() {
    let banc = Banc::new();
    let (registre, dossier) = banc.laisse();
    fs::remove_dir_all(&dossier).unwrap();
    fs::create_dir(&dossier).unwrap();
    assert_eq!(ici(&registre).effaces, 1);
    assert!(!dossier.exists());
}

/// Dans « arrivée. », pas dans « arrivée ».
#[test]
fn un_dossier_d_arrivee_fini_par_un_point_recoit_son_archive() {
    let banc = Banc::new();
    let pointe = PathBuf::from(format!("{}.", banc.arrivee().display()));
    let exact = PathBuf::from(format!(r"\\?\{}", pointe.display()));
    fs::create_dir(&exact).unwrap();
    let provisoire = banc.registre().creer(&pointe).unwrap();
    let neuf = provisoire.contenu().join("a.txt");
    fs::write(&neuf, "neuf").unwrap();
    let place = provisoire.mettre_en_place(
        &neuf,
        "a.txt".as_ref(),
        false,
        &Annulation::new(),
        &Patience::default().pour_un(),
    );
    drop(provisoire);
    let recus: Vec<_> = fs::read_dir(&exact)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    fs::remove_dir_all(&exact).unwrap();
    assert_eq!(recus, ["a.txt"]);
    assert_eq!(
        place.unwrap(),
        pointe.join("a.txt"),
        "comme l'appelant l'écrit"
    );
    assert_eq!(banc.noms(), Vec::<OsString>::new());
}

/// Après une longue extraction, un antivirus lit encore ce qui vient de s'écrire : le résultat ne se jette pas pour autant.
#[test]
fn une_mise_en_place_attend_longtemps_un_fichier_tenu() {
    let banc = Banc::new();
    let provisoire = banc.registre().creer(&banc.arrivee()).unwrap();
    let ecrit = provisoire.contenu().join("d");
    fs::create_dir(&ecrit).unwrap();
    fs::write(ecrit.join("a.txt"), "a").unwrap();
    let mut tenu = Some(File::open(ecrit.join("a.txt")).unwrap());
    let mut tours = 0;
    let vers = banc.arrivee().join("d");
    // Dix secondes, si l'on attendait vraiment.
    let place = deplacer(&ecrit, &vers, &Annulation::new(), &mut || {
        tours += 1;
        if tours == 200 {
            tenu = None;
        }
        true
    });
    place.unwrap();
    assert_eq!(tours, 200);
    assert!(vers.join("a.txt").exists());

    // Pendant ce temps, l'arrêt s'entend au tour suivant.
    let _tenu = File::open(vers.join("a.txt")).unwrap();
    let annulation = Annulation::new();
    let arretee = deplacer(&vers, &ecrit, &annulation, &mut || {
        annulation.annuler();
        true
    });
    assert_eq!(arretee.unwrap_err().kind(), io::ErrorKind::Interrupted);
}

/// L'arrêt demandé avant la mise en place l'empêche.
#[test]
fn un_arret_empeche_la_mise_en_place() {
    let banc = Banc::new();
    let provisoire = banc.registre().creer(&banc.arrivee()).unwrap();
    let neuf = provisoire.contenu().join("a.txt");
    fs::write(&neuf, "neuf").unwrap();
    let annulation = Annulation::new();
    annulation.annuler();
    let place = provisoire.mettre_en_place(
        &neuf,
        "a.txt".as_ref(),
        false,
        &annulation,
        &Patience::default().pour_un(),
    );
    assert_eq!(place.unwrap_err().kind(), io::ErrorKind::Interrupted);
}
