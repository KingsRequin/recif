use std::fs;

use tempfile::TempDir;

use super::*;
use crate::journal::essai::lignes_avec;

const LONGTEMPS: Duration = Duration::from_secs(60);

/// Un `recents.json` dans un dossier temporaire, que rien n'exclut.
struct Banc(TempDir);

impl Drop for Banc {
    fn drop(&mut self) {
        lacher();
    }
}

impl Banc {
    fn vide() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    /// Le fichier a ce contenu au lancement.
    fn sur(contenu: &str) -> Self {
        let b = Self::vide();
        fs::write(b.fichier(), contenu).unwrap();
        b
    }

    fn fichier(&self) -> PathBuf {
        self.0.path().join("recents.json")
    }

    fn charger(&self) {
        charger_pour_un_essai(self.fichier(), Vec::new());
    }

    /// Les noms de tout ce que contient son dossier.
    fn tout(&self) -> Vec<String> {
        let noms = fs::read_dir(self.0.path()).unwrap();
        let mut noms: Vec<_> = noms
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        noms.sort();
        noms
    }

    /// Ce que le fichier retient.
    fn ecrits(&self) -> Vec<PathBuf> {
        assert!(vider(LONGTEMPS));
        chemins(&lire(&self.fichier()).recents)
    }
}

fn chemins(recents: &Recents) -> Vec<PathBuf> {
    let elements = recents.elements().iter();
    elements.map(|e| e.chemin.clone()).collect()
}

fn ouvrir(chemin: &str) {
    noter(maintenant(), Path::new(chemin), false);
}

fn montres() -> Vec<PathBuf> {
    avec(chemins)
}

/// `fichier` ouvert par un autre programme, qui ne partage rien.
fn tenir(fichier: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = fs::OpenOptions::new();
    options.read(true).share_mode(0).open(fichier).unwrap()
}

#[test]
fn l_historique_se_retrouve_au_lancement_suivant() {
    let b = Banc::vide();
    b.charger();
    assert!(vider(LONGTEMPS));
    assert!(b.tout().is_empty(), "rien n'a changé : rien ne s'écrit");
    fixer_l_heure(1_000);
    ouvrir(r"D:\un.txt");
    fixer_l_heure(2_000);
    noter_un_dossier(Path::new(r"D:\deux"));
    let avant = avec(Recents::clone);
    lacher();
    assert!(montres().is_empty());
    b.charger();
    assert_eq!(avec(Recents::clone), avant);
    assert_eq!(montres(), [Path::new(r"D:\deux"), Path::new(r"D:\un.txt")]);
}

/// [`HISTORIQUE`] à faux : ni fichier lu, ni fichier écrit, quoi qu'on ouvre.
#[test]
fn sans_historique_aucun_fichier_ne_s_ecrit() {
    let b = Banc::vide();
    charger_sans(Some(b.fichier()), false, Vec::new());
    assert!(!est_actif());
    ouvrir(r"D:\un.txt");
    effacer_tout();
    lacher();
    assert!(b.tout().is_empty());
    assert!(montres().is_empty());
}

/// Sans [`charger`], comme dans un rendu ou un mode d'essai, rien n'entre ni ne s'écrit.
#[test]
fn sans_l_instance_rien_n_entre() {
    ouvrir(r"D:\un.txt");
    assert!(montres().is_empty());
    poser(vec![Recent::nouveau(r"D:\inventé.txt", false, 1)]);
    ouvrir(r"D:\un.txt");
    assert_eq!(montres(), [Path::new(r"D:\inventé.txt")]);
    lacher();
}

#[test]
fn le_temporaire_et_la_corbeille_n_entrent_pas() {
    let b = Banc::vide();
    charger_pour_un_essai(b.fichier(), vec![r"D:\Temp".into()]);
    for refuse in [
        r"D:\Temp",
        r"d:\TEMP\sous\a.txt",
        r"C:\$Recycle.Bin\S-1-5\$R1.txt",
        r"relatif\a.txt",
        "",
    ] {
        ouvrir(refuse);
        noter_un_dossier(Path::new(refuse));
    }
    assert!(montres().is_empty(), "{:?}", montres());
    ouvrir(r"D:\Temporaire\a.txt");
    assert_eq!(montres().len(), 1);
    // Les vrais, là où les programmes et les essais posent les leurs.
    charger_sans(Some(b.fichier()), true, dossiers_temporaires());
    let essai = b.0.path().join("a.txt");
    noter(maintenant(), &essai, false);
    assert!(!montres().contains(&essai));
}

#[test]
fn tout_effacer_vide_le_fichier_et_supprime_ses_copies() {
    let b = Banc::sur("{ abîmé, avec D:\\secret");
    b.charger();
    assert!(montres().is_empty());
    let retrait = {
        ouvrir(r"D:\un.txt");
        ouvrir(r"D:\deux.txt");
        retirer(&[r"D:\un.txt".into()]).unwrap()
    };
    assert_eq!(b.ecrits(), [Path::new(r"D:\deux.txt")]);
    assert_eq!(b.tout(), ["recents.json", "recents.json.bak"]);
    let en_route = maintenant();
    effacer_tout();
    // Un lancement et un séjour partis avant, et un retrait qu'on défait : rien ne revient.
    noter(en_route, Path::new(r"D:\tard.txt"), false);
    assert!(!rendre(retrait));
    assert!(b.ecrits().is_empty());
    assert_eq!(b.tout(), ["recents.json"]);
    let ecrit = fs::read_to_string(b.fichier()).unwrap();
    assert!(!ecrit.contains("D:"), "{ecrit}");
    // Ce qui s'ouvre après entre de nouveau.
    ouvrir(r"D:\neuf.txt");
    assert_eq!(b.ecrits(), [Path::new(r"D:\neuf.txt")]);
}

/// Un historique qui ne se réécrit pas s'efface pourtant, quand on le demande.
#[test]
fn tout_effacer_vaut_aussi_pour_un_fichier_plus_recent() {
    let element = r#"{"chemin":"D:\\un","est_dossier":true,"ouvert_ms":5}"#;
    let contenu = format!(r#"{{"version":9,"elements":[{element}]}}"#);
    let b = Banc::sur(&contenu);
    b.charger();
    ouvrir(r"D:\deux.txt");
    assert!(vider(LONGTEMPS));
    assert_eq!(fs::read_to_string(b.fichier()).unwrap(), contenu);
    effacer_tout();
    assert!(b.ecrits().is_empty());
    ouvrir(r"D:\trois.txt");
    assert_eq!(b.ecrits(), [Path::new(r"D:\trois.txt")]);
}

/// Tenu par un autre programme pendant « Tout effacer », le fichier se vide à l'arrêt.
#[test]
fn un_fichier_tenu_s_efface_en_se_fermant() {
    let b = Banc::vide();
    b.charger();
    ouvrir(r"D:\un.txt");
    assert_eq!(b.ecrits().len(), 1);
    let tenu = tenir(&b.fichier());
    effacer_tout();
    assert!(!vider(LONGTEMPS), "tenu pendant tous les essais");
    drop(tenu);
    lacher();
    assert!(chemins(&lire(&b.fichier()).recents).is_empty());
}

#[test]
fn un_fichier_tenu_au_lancement_n_est_pas_ecrase() {
    let b = Banc::vide();
    b.charger();
    ouvrir(r"D:\un.txt");
    lacher();
    let tenu = tenir(&b.fichier());
    b.charger();
    assert!(est_illisible());
    ouvrir(r"D:\deux.txt");
    assert!(!est_illisible(), "ce qui s'y ouvre se montre");
    drop(tenu);
    lacher();
    let restes = chemins(&lire(&b.fichier()).recents);
    assert_eq!(restes, [Path::new(r"D:\un.txt")]);
}

#[test]
fn un_renommage_de_recif_suit() {
    let b = Banc::vide();
    b.charger();
    ouvrir(r"D:\photos\été.jpg");
    let paires = vec![(r"D:\photos".into(), r"D:\images".into())];
    chemins_deplaces(&Deplacements::de(paires));
    assert_eq!(b.ecrits(), [Path::new(r"D:\images\été.jpg")]);
}

#[test]
fn le_journal_ne_dit_aucun_chemin_de_l_historique() {
    let secret = r#"{"chemin":"relatif\\secret-91c","est_dossier":true}"#;
    for contenu in [
        format!(r#"{{"version":1,"elements":[{secret}]}}"#),
        format!("{{ {secret}"),
        format!(r#"{{"version":7,"elements":[{secret}]}}"#),
    ] {
        let b = Banc::sur(&contenu);
        b.charger();
        ouvrir(r"D:\secret-91c.txt");
        noter_un_dossier(Path::new(r"D:\secret-91c"));
        effacer_tout();
        assert!(b.ecrits().is_empty());
    }
    assert!(!lignes_avec("L'historique retient").is_empty(), "en debug");
    assert_eq!(lignes_avec("secret-91c"), Vec::<String>::new());
}
