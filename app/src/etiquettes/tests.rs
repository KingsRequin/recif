use std::fs;
use std::os::windows::fs::OpenOptionsExt;

use recif_core::etiquettes::{Identite, Sort, Vu};
use recif_sys::disques::SansReveil;
use tempfile::TempDir;

use super::recherche::Disque;
use super::*;

const LONGTEMPS: Duration = Duration::from_secs(60);

/// Un `etiquettes.json` dans un dossier temporaire.
struct Banc(TempDir);

impl Drop for Banc {
    fn drop(&mut self) {
        lacher();
    }
}

impl Banc {
    fn nouveau() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    /// Le fichier a ce contenu au lancement.
    fn sur(contenu: &str) -> Self {
        let b = Self::nouveau();
        fs::write(b.fichier(), contenu).unwrap();
        b
    }

    fn fichier(&self) -> PathBuf {
        self.0.path().join("etiquettes.json")
    }

    fn charger(&self, ecrire: bool) {
        charger(Some(self.fichier()), ecrire);
    }

    fn contenu(&self) -> String {
        fs::read_to_string(self.fichier()).unwrap()
    }

    /// Les fichiers du dossier, `etiquettes.json` à part.
    fn autres(&self) -> Vec<String> {
        let noms = fs::read_dir(self.0.path()).unwrap();
        let noms = noms.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut noms: Vec<_> = noms.filter(|nom| nom != "etiquettes.json").collect();
        noms.sort();
        noms
    }

    /// Un autre programme tient le fichier, et ne partage rien.
    fn tenir(&self) -> fs::File {
        let mut options = fs::OpenOptions::new();
        let options = options.read(true).share_mode(0);
        options.open(self.fichier()).unwrap()
    }
}

/// L'élément `chemin` du volume 7, au numéro et à la date `numero`.
fn cible(chemin: &str, numero: u64) -> Cible {
    Cible {
        chemin: chemin.into(),
        identite: Some((7, numero.into())),
        creation: numero,
    }
}

fn poser_une(chemin: &str, numero: u64, couleur: Couleur) -> Retrait {
    poser(&[cible(chemin, numero)], Some(couleur)).unwrap()
}

fn chemins(etiquettes: &Etiquettes) -> Vec<PathBuf> {
    let toutes = etiquettes.toutes().iter();
    toutes.map(|e| e.chemin.clone()).collect()
}

/// Les chemins étiquetés, ici puis dans le fichier.
fn ici() -> Vec<PathBuf> {
    TENUES.with_borrow(|tenues| chemins(&tenues.etiquettes))
}

fn ecrits(b: &Banc) -> Vec<PathBuf> {
    chemins(&lire(&b.fichier()).etiquettes)
}

fn deplacer(paires: &[(&str, &str)]) {
    let paires: Vec<_> = paires.iter().map(|(a, n)| (a.into(), n.into())).collect();
    chemins_deplaces(&Rc::new(Deplacements::de(paires)));
}

/// Un fichier où `D:\un` a une étiquette.
fn avec_une() -> String {
    r#"{"version":1,"etiquettes":[{"couleur":"vert","chemin":"D:\\un","numero":"7:1","creation":1,"vue_le":0}]}"#.to_owned()
}

#[test]
fn les_etiquettes_se_retrouvent_au_lancement_suivant() {
    let b = Banc::nouveau();
    b.charger(true);
    assert!(vider(LONGTEMPS));
    assert!(!b.fichier().exists(), "rien n'a changé");
    poser_une(r"D:\un", 1, Couleur::Rouge);
    deplacer(&[(r"D:\un", r"D:\deux")]);
    let avant = TENUES.with_borrow(|t| t.etiquettes.clone());
    lacher();
    assert_eq!(ici(), Vec::<PathBuf>::new());
    b.charger(true);
    assert_eq!(TENUES.with_borrow(|t| t.etiquettes.clone()), avant);
    assert_eq!(ici(), [Path::new(r"D:\deux")]);
    assert!(b.autres().is_empty());
}

#[test]
fn un_fichier_abime_est_mis_de_cote() {
    for abime in ["{ abîmé".to_owned(), avec_une().replace("vert", "fluo")] {
        let b = Banc::sur(&abime);
        b.charger(true);
        poser_une(r"D:\deux", 2, Couleur::Rouge);
        lacher();
        assert_eq!(ecrits(&b), [Path::new(r"D:\deux")]);
        assert_eq!(b.autres(), ["etiquettes.json.bak"]);
        let copie = b.0.path().join("etiquettes.json.bak");
        assert_eq!(fs::read_to_string(copie).unwrap(), abime);
    }
}

#[test]
fn un_fichier_plus_recent_se_montre_et_ne_se_reecrit_jamais() {
    let contenu = avec_une().replace("\"version\":1", "\"version\":2");
    let b = Banc::sur(&contenu);
    b.charger(true);
    assert_eq!(ici(), [Path::new(r"D:\un")]);
    poser_une(r"D:\deux", 2, Couleur::Rouge);
    assert_eq!(non_retenu(), Some(NON_RETENU));
    assert_eq!(non_retenu(), None, "une fois");
    lacher();
    assert_eq!(b.contenu(), contenu);
    assert!(b.autres().is_empty());
}

/// Un essai, ou une seconde instance, lit et n'écrit rien.
#[test]
fn sans_ecrire_rien_ne_se_touche() {
    for contenu in [avec_une(), "{ abîmé".to_owned()] {
        let b = Banc::sur(&contenu);
        b.charger(false);
        poser_une(r"D:\deux", 2, Couleur::Rouge);
        assert_eq!(non_retenu(), None);
        lacher();
        assert_eq!(b.contenu(), contenu);
        assert!(b.autres().is_empty());
    }
}

/// Un antivirus tient le fichier au lancement : rien ne se pose, et ce qui bouge se refait sur ce qui est lu.
#[test]
fn un_fichier_tenu_au_lancement_se_relit_et_suit_ce_qui_a_bouge() {
    let b = Banc::sur(&avec_une());
    let tenu = b.tenir();
    b.charger(true);
    assert_eq!(
        poser(&[cible(r"D:\x", 3)], Some(Couleur::Bleu)),
        Err(PasEncoreLues)
    );
    deplacer(&[(r"D:\un", r"D:\a")]);
    deplacer(&[(r"D:\a", r"D:\b")]);
    assert!(!vider(Duration::from_millis(1)));
    drop(tenu);
    let debut = Instant::now();
    while ici().is_empty() {
        assert!(debut.elapsed() < LONGTEMPS, "le fichier ne se relit pas");
        std::thread::yield_now();
        relues();
    }
    assert_eq!(ici(), [Path::new(r"D:\b")]);
    lacher();
    assert_eq!(ecrits(&b), [Path::new(r"D:\b")]);
}

#[test]
fn seul_un_changement_part_a_l_ecrivain_et_se_dit() {
    thread_local!(static DITS: Cell<usize> = const { Cell::new(0) });
    prevenir_par(|| DITS.set(DITS.get() + 1));
    let bilan = || (ENVOIS.get(), DITS.get());
    let b = Banc::nouveau();
    b.charger(true);
    deplacer(&[(r"D:\un", r"D:\deux")]);
    assert_eq!(bilan(), (0, 0));
    let pose = poser_une(r"D:\un", 1, Couleur::Rouge);
    assert_eq!(bilan(), (1, 1));
    poser_une(r"D:\un", 1, Couleur::Rouge);
    deplacer(&[(r"E:\ailleurs", r"E:\plus loin")]);
    assert_eq!(bilan(), (1, 1));
    deplacer(&[(r"D:\un", r"D:\deux")]);
    assert_eq!(bilan(), (2, 2));
    assert_eq!(rendre(&pose), Ok(true));
    assert_eq!(rendre(&pose), Ok(false));
    assert_eq!(bilan(), (3, 3));
    // Aucune couleur ne change à l'écran, mais l'étiquette retient qu'un autre a son nom.
    poser_une(r"D:\un", 1, Couleur::Rouge);
    let otee = poser(&[cible(r"D:\un", 2)], None).unwrap();
    assert_eq!((otee.combien(), bilan()), (0, (5, 4)));
}

thread_local! {
    /// Ce que le disque fictif a lu : le volume, une liste, un élément.
    static LECTURES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn lu(quoi: &'static str) {
    LECTURES.with_borrow_mut(|lectures| lectures.push(quoi));
}

/// Le volume 7 contient, partout, `x` au numéro et à la date 1.
const DISQUE: Disque = Disque {
    volume: |_| {
        lu("volume");
        Ok(Some(7))
    },
    numeros: |_| {
        lu("liste");
        Ok(vec![Vu {
            nom: "x".into(),
            numero: Some(1),
            creation: 1,
        }])
    },
    cible: |chemin| {
        lu("élément");
        Ok(cible(chemin.to_str().unwrap(), 1))
    },
    nom: |chemin| {
        lu("nom");
        Ok(chemin.file_name().unwrap().to_ascii_lowercase())
    },
    repond: |_: &mut SansReveil, _| true,
    sort: |_: &Path, _: Identite| {
        lu("sort");
        Some(Sort::Mort)
    },
};

fn couleurs_de(dossier: &str) -> Option<HashMap<OsString, Couleur>> {
    let releve = chercher(Path::new(dossier))?.lire_sur(&DISQUE)?;
    Some(rapprocher(&releve).unwrap())
}

#[test]
fn sans_etiquette_aucune_lecture() {
    let _b = Banc::nouveau();
    assert_eq!(couleurs_de(r"D:\a"), None);
    assert!(chercher_parmi(vec![r"D:\a\x".into()]).is_none());
    assert_eq!(LECTURES.take(), [""; 0]);
    // Une étiquette sur un autre volume : le dossier ne se liste pas.
    let ailleurs = Cible {
        identite: Some((8, 1)),
        ..cible(r"E:\x", 1)
    };
    poser(&[ailleurs], Some(Couleur::Rouge)).unwrap();
    assert_eq!(couleurs_de(r"D:\a"), None);
    assert_eq!(LECTURES.take(), ["volume"]);
    let page = chercher_parmi(vec![r"D:\a\x".into()]).unwrap();
    assert!(page.lire_sur(&DISQUE).is_none());
    assert_eq!(LECTURES.take(), [""; 0]);
    // Sur celui-ci : une seule passe.
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    let attendu = HashMap::from([("x".into(), Couleur::Bleu)]);
    assert_eq!(couleurs_de(r"D:\a"), Some(attendu));
    assert_eq!(LECTURES.take(), ["volume", "liste"]);
}

#[test]
fn une_page_ne_lit_que_ses_elements_etiquetes() {
    let _b = Banc::nouveau();
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    let page = [r"D:\a\x", r"D:\a\y", r"E:\z"].map(PathBuf::from).to_vec();
    let releve = chercher_parmi(page).unwrap().lire_sur(&DISQUE).unwrap();
    let attendu = HashMap::from([(r"D:\a\x".into(), Couleur::Bleu)]);
    assert_eq!(rapprocher(&releve), Ok(attendu));
    assert_eq!(LECTURES.take(), ["élément"]);
}

/// Le disque ne cherche un fichier par son numéro que si un autre a pris son nom, et une fois par lecture.
#[test]
fn seul_un_fichier_remplace_fait_demander_un_sort() {
    let _b = Banc::nouveau();
    // Étiqueté, présent : aucun doute. Un autre, parti sans successeur : aucun non plus.
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    poser_une(r"D:\a\parti", 5, Couleur::Vert);
    couleurs_de(r"D:\a");
    let page = vec![PathBuf::from(r"D:\a\x")];
    let releve = chercher_parmi(page.clone())
        .unwrap()
        .lire_sur(&DISQUE)
        .unwrap();
    rapprocher(&releve).unwrap();
    assert_eq!(LECTURES.take(), ["volume", "liste", "élément"]);

    // `x` avait le numéro 2 : le 1 l'a remplacé, dans son dossier puis dans une page.
    let attendu = |nom: &str| HashMap::from([(nom.into(), Couleur::Rouge)]);
    lacher();
    poser_une(r"D:\a\x", 2, Couleur::Rouge);
    assert_eq!(couleurs_de(r"D:\a"), Some(attendu("x")));
    assert_eq!(LECTURES.take(), ["volume", "liste", "sort"]);
    lacher();
    poser_une(r"D:\a\x", 2, Couleur::Rouge);
    let releve = chercher_parmi(page).unwrap().lire_sur(&DISQUE).unwrap();
    assert_eq!(rapprocher(&releve), Ok(attendu(r"D:\a\x")));
    assert_eq!(LECTURES.take(), ["élément", "sort"]);
}

/// Un disque qui ne sait pas donner ses numéros d'une passe (une clé USB) : seuls les noms étiquetés se lisent.
#[test]
fn sans_liste_des_numeros_les_noms_connus_se_lisent_un_a_un() {
    let _b = Banc::nouveau();
    let sans_numero = |chemin: &str| Cible {
        identite: None,
        ..cible(chemin, 1)
    };
    poser(&[sans_numero(r"F:\x")], Some(Couleur::Rose)).unwrap();
    let cle = Disque {
        volume: |_| Ok(None),
        numeros: |_| Err(io::Error::other("pas ici")),
        cible: |chemin| {
            lu("élément");
            let numero = (DISQUE.cible)(chemin)?;
            Ok(Cible {
                identite: None,
                ..numero
            })
        },
        ..DISQUE
    };
    let releve = chercher(Path::new(r"F:\")).unwrap().lire_sur(&cle).unwrap();
    let attendu = HashMap::from([("x".into(), Couleur::Rose)]);
    assert_eq!(rapprocher(&releve), Ok(attendu));
    // Un autre dossier de la clé n'a rien à lire.
    assert!(
        chercher(Path::new(r"F:\sous"))
            .unwrap()
            .lire_sur(&cle)
            .is_none()
    );
}

/// Le disque écrit `x` ; l'étiquette le connaît par `X`. La couleur se dit au nom que la liste montre.
#[test]
fn lus_un_a_un_les_elements_d_un_dossier_ont_leur_vrai_nom() {
    let _b = Banc::nouveau();
    poser_une(r"D:\a\X", 1, Couleur::Rose);
    let sans_liste = Disque {
        numeros: |_| Err(io::Error::other("pas ici")),
        ..DISQUE
    };
    let recherche = chercher(Path::new(r"D:\a")).unwrap();
    let releve = recherche.lire_sur(&sans_liste).unwrap();
    let attendu = HashMap::from([("x".into(), Couleur::Rose)]);
    assert_eq!(rapprocher(&releve), Ok(attendu));
    assert_eq!(ici(), [Path::new(r"D:\a\x")]);
}

/// Les Récents peuvent montrer un fichier d'un disque arrêté, ou d'un partage : rien n'y touche, et sa dernière couleur
/// connue se montre.
#[test]
fn une_page_ne_reveille_aucun_disque() {
    let _b = Banc::nouveau();
    poser_une(r"E:\dort", 3, Couleur::Vert);
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    let disque = Disque {
        repond: |_, chemin| chemin.starts_with(r"D:\"),
        ..DISQUE
    };
    let page = [r"E:\dort", r"D:\a\x", r"E:\autre"]
        .map(PathBuf::from)
        .to_vec();
    let releve = chercher_parmi(page.clone())
        .unwrap()
        .lire_sur(&disque)
        .unwrap();
    let attendu = [(r"E:\dort", Couleur::Vert), (r"D:\a\x", Couleur::Bleu)];
    let attendu = attendu.map(|(nom, couleur)| (nom.into(), couleur));
    assert_eq!(rapprocher(&releve), Ok(HashMap::from(attendu)));
    assert_eq!(LECTURES.take(), ["élément"]);
    let releve = chercher_parmi(page[..1].to_vec()).unwrap();
    assert!(releve.lire_sur(&disque).is_some());
    assert_eq!(LECTURES.take(), [""; 0]);
}

/// Une étiquette change, pas la liste : un dossier qui dort ne se lit pas, et garde ses couleurs connues, celle du geste
/// comprise. Lu parce que sa liste vient de l'être, il se lit toujours.
#[test]
fn un_geste_ne_reveille_pas_le_dossier_montre() {
    let _b = Banc::nouveau();
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    poser_une(r"D:\a\y", 2, Couleur::Vert);
    poser_une(r"D:\ailleurs\z", 3, Couleur::Rose);
    let dort = Disque {
        repond: |_, _| false,
        ..DISQUE
    };
    let recherche = || chercher(Path::new(r"D:\a")).unwrap();
    let couleurs = |attendu: &[(&str, Couleur)]| {
        let releve = recherche().sans_reveil().lire_sur(&dort).unwrap();
        let attendu = attendu.iter().map(|(nom, c)| ((*nom).into(), *c));
        assert_eq!(rapprocher(&releve), Ok(attendu.collect()));
        assert_eq!(LECTURES.take(), [""; 0]);
    };
    couleurs(&[("x", Couleur::Bleu), ("y", Couleur::Vert)]);
    poser_une(r"D:\a\y", 2, Couleur::Rouge);
    couleurs(&[("x", Couleur::Bleu), ("y", Couleur::Rouge)]);
    poser(&[cible(r"D:\a\y", 2)], None).unwrap();
    couleurs(&[("x", Couleur::Bleu)]);

    recherche().sans_reveil().lire_sur(&DISQUE).unwrap();
    assert_eq!(LECTURES.take(), ["volume", "liste"]);
    recherche().lire_sur(&dort).unwrap();
    assert_eq!(LECTURES.take(), ["volume", "liste"]);
}

/// Une jonction est sur un disque qui tourne, ce qu'elle montre sur un disque arrêté : la lister le réveillerait.
#[test]
fn un_geste_ne_reveille_pas_ce_que_montre_une_jonction() {
    let _b = Banc::nouveau();
    poser_une(r"C:\lien\x", 1, Couleur::Bleu);
    let disque = Disque {
        repond: |_, chemin| chemin == Path::new(r"C:\lien"),
        ..DISQUE
    };
    let recherche = chercher(Path::new(r"C:\lien")).unwrap().sans_reveil();
    let releve = recherche.lire_sur(&disque).unwrap();
    assert_eq!(LECTURES.take(), [""; 0]);
    let attendu = HashMap::from([("x".into(), Couleur::Bleu)]);
    assert_eq!(rapprocher(&releve), Ok(attendu));
}

/// À plat, et dans les résultats d'un dossier : lu ou endormi, un élément se nomme depuis ce dossier.
#[test]
fn des_elements_se_nomment_depuis_leur_dossier() {
    let _b = Banc::nouveau();
    poser_une(r"D:\a\b\x", 1, Couleur::Bleu);
    let dort = Disque {
        repond: |_, _| false,
        ..DISQUE
    };
    for disque in [&DISQUE, &dort] {
        let recherche = chercher_parmi(vec![r"D:\a\b\x".into()]).unwrap();
        let releve = recherche.nommer_depuis(Some(r"D:\a".into()));
        let attendu = HashMap::from([(r"b\x".into(), Couleur::Bleu)]);
        assert_eq!(rapprocher(&releve.lire_sur(disque).unwrap()), Ok(attendu));
    }
}

/// Une couleur posée pendant la lecture manquerait à ce qu'elle rend.
#[test]
fn une_lecture_d_avant_un_geste_est_perimee() {
    let _b = Banc::nouveau();
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    let releve = chercher(Path::new(r"D:\a")).unwrap().lire_sur(&DISQUE);
    poser_une(r"D:\a\y", 2, Couleur::Rouge);
    assert_eq!(rapprocher(&releve.unwrap()), Err(Perimee));
}

/// La liste s'est lue avant un renommage : elle ramènerait l'étiquette à l'ancien nom.
#[test]
fn une_lecture_d_avant_un_deplacement_est_perimee() {
    let _b = Banc::nouveau();
    poser_une(r"D:\a\x", 1, Couleur::Bleu);
    let releve = chercher(Path::new(r"D:\a")).unwrap().lire_sur(&DISQUE);
    deplacer(&[(r"D:\a\x", r"D:\a\y")]);
    assert_eq!(rapprocher(&releve.unwrap()), Err(Perimee));
    assert_eq!(ici(), [Path::new(r"D:\a\y")]);
}

/// Les vraies lectures, sur un vrai dossier.
#[test]
fn un_vrai_fichier_renomme_garde_sa_couleur() {
    let b = Banc::nouveau();
    let dossier = b.0.path();
    fs::write(dossier.join("x"), "x").unwrap();
    let vrai = recif_sys::etiquettes::cible_de(&dossier.join("x")).unwrap();
    poser(&[vrai], Some(Couleur::Violet)).unwrap();
    fs::rename(dossier.join("x"), dossier.join("y")).unwrap();
    let releve = chercher(dossier).unwrap().lire().unwrap();
    let attendu = HashMap::from([("y".into(), Couleur::Violet)]);
    assert_eq!(rapprocher(&releve), Ok(attendu));
    assert_eq!(ici(), [dossier.join("y")]);
}

#[test]
fn le_journal_ne_dit_aucun_chemin() {
    let b = Banc::nouveau();
    for contenu in [
        avec_une().replace("vert", "secret").replace("un", "secret"),
        "{ secret".to_owned(),
        avec_une()
            .replace("un", "secret")
            .replace(":1,\"et", ":9,\"et"),
    ] {
        fs::write(b.fichier(), &contenu).unwrap();
        let dit = a_dire(&lire(&b.fichier()).constat, &b.fichier()).expect(&contenu);
        assert!(!dit.contains("secret"), "{dit}");
    }
}
