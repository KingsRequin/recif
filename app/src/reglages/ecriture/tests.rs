use std::cell::Cell;
use std::os::windows::fs::{OpenOptionsExt, symlink_file};

use recif_core::reglages::ChoixDuTheme;
use recif_sys::essais::jonction;
use tempfile::TempDir;

use super::*;

const A_LA_MAIN: &str = "# à moi\r\ntheme = 'clair' # le jour\r\n";

/// Un `reglages.toml` dans un dossier temporaire.
struct Banc(TempDir);

impl Banc {
    fn sur(contenu: &str) -> Self {
        let b = Self::vide();
        fs::write(b.fichier(), contenu).unwrap();
        b
    }

    fn vide() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn fichier(&self) -> PathBuf {
        self.0.path().join("reglages.toml")
    }

    fn contenu(&self) -> String {
        fs::read_to_string(self.fichier()).unwrap()
    }

    fn noms(&self) -> Vec<String> {
        let noms = fs::read_dir(self.0.path()).unwrap();
        let mut noms: Vec<_> = noms
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        noms.sort();
        noms
    }
}

fn file(changements: &[Changement]) -> File {
    let numerotes = (1..).zip(changements.iter().cloned());
    File {
        changements: numerotes.collect(),
        dernier: changements.len() as u64,
        neuf: None,
        reprises: 0,
    }
}

fn ecrire(chemin: PathBuf, file: &File) -> io::Result<Option<Issue>> {
    Ouvrier::nouveau(chemin).ecrire(file)
}

const CACHES: Changement = Changement::Caches(true);

#[test]
fn un_fichier_qui_bouge_pendant_l_ecriture_se_reprend() {
    let b = Banc::sur(A_LA_MAIN);
    let lectures = Cell::new(0);
    let main = |chemin: &Path| {
        lectures.set(lectures.get() + 1);
        // La main enregistre entre la première lecture et la vérification.
        if lectures.get() == 2 {
            fs::write(chemin, format!("{A_LA_MAIN}moi = 1\r\n")).unwrap();
        }
        lire_octets(chemin)
    };
    let caches = |_: Option<&[u8]>, _: bool| vec![(1, CACHES)];
    let Ecrit { refuses, .. } = ecrire_sur(&b.fichier(), caches, None, main).unwrap();
    assert_eq!((refuses, lectures.get()), (vec![], 4));
    let voulu = format!("{A_LA_MAIN}moi = 1\r\nvoir_caches = true\r\n");
    assert_eq!(b.contenu(), voulu);
}

#[test]
fn un_fichier_qui_bouge_sans_cesse_n_est_pas_touche() {
    let b = Banc::sur(A_LA_MAIN);
    let lectures = Cell::new(0);
    let main = |_: &Path| {
        lectures.set(lectures.get() + 1);
        Ok(Some(format!("x = {}\n", lectures.get()).into_bytes()))
    };
    let caches = |_: Option<&[u8]>, _: bool| vec![(1, CACHES)];
    let refus = ecrire_sur(&b.fichier(), caches, None, main).unwrap_err();
    assert!(matches!(refus, Refus::Windows(_)));
    assert_eq!(lectures.get(), 6);
    assert_eq!(b.contenu(), A_LA_MAIN);
}

#[test]
fn un_fichier_en_lecture_seule_le_reste() {
    let b = Banc::sur(A_LA_MAIN);
    let mut droits = fs::metadata(b.fichier()).unwrap().permissions();
    droits.set_readonly(true);
    fs::set_permissions(b.fichier(), droits.clone()).unwrap();
    let mut ouvrier = Ouvrier::nouveau(b.fichier());
    let e = ouvrier.ecrire(&file(&[CACHES])).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(b.contenu(), A_LA_MAIN);
    assert_eq!(b.noms(), ["reglages.toml"]);
    // Rendu, il prend ce qui attendait.
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "sous Windows, un seul attribut"
    )]
    droits.set_readonly(false);
    fs::set_permissions(b.fichier(), droits).unwrap();
    assert!(ouvrier.ecrire(&file(&[CACHES])).unwrap().is_some());
    assert!(b.contenu().ends_with("voir_caches = true\r\n"));
}

/// Un éditeur qui le tient ouvert le laisse souvent lire, pas remplacer.
#[test]
fn un_fichier_qu_un_editeur_tient_n_est_pas_touche() {
    const LIRE_ET_ECRIRE: u32 = 3;
    for partage in [0, LIRE_ET_ECRIRE] {
        let b = Banc::sur(A_LA_MAIN);
        let mut options = fs::OpenOptions::new();
        let tenu = options.read(true).share_mode(partage).open(b.fichier());
        let mut ouvrier = Ouvrier::nouveau(b.fichier());
        assert!(ouvrier.ecrire(&file(&[CACHES])).is_err());
        drop(tenu);
        assert_eq!((b.contenu(), b.noms().len()), (A_LA_MAIN.to_owned(), 1));
        assert!(ouvrier.ecrire(&file(&[CACHES])).unwrap().is_some());
        assert!(b.contenu().starts_with(A_LA_MAIN));
    }
}

#[test]
fn un_dossier_atteint_par_une_jonction_garde_son_fichier() {
    let b = Banc::sur(A_LA_MAIN);
    let ailleurs = tempfile::tempdir().unwrap();
    let lien = ailleurs.path().join("Recif");
    jonction(&lien, b.0.path());
    ecrire(lien.join("reglages.toml"), &file(&[CACHES])).unwrap();
    assert!(b.contenu().contains("voir_caches = true"));
    assert_eq!(b.noms(), ["reglages.toml"]);
}

/// Le fichier d'un dossier de réglages synchronisé, par exemple : le lien reste, et mène au fichier changé.
#[test]
fn un_lien_vers_le_fichier_reste_un_lien() {
    for contenu in [Some(A_LA_MAIN), None] {
        let (b, ailleurs) = (Banc::vide(), Banc::vide());
        if let Some(contenu) = contenu {
            fs::write(ailleurs.fichier(), contenu).unwrap();
        }
        if let Err(e) = symlink_file(ailleurs.fichier(), b.fichier()) {
            // Windows le réserve aux administrateurs, hors du mode développeur.
            assert_eq!(e.raw_os_error(), Some(1314), "{e}");
            return;
        }
        ecrire(b.fichier(), &file(&[CACHES])).unwrap();
        assert!(fs::symlink_metadata(b.fichier()).unwrap().is_symlink());
        assert!(ailleurs.contenu().contains("voir_caches = true"));
        assert_eq!(ailleurs.noms(), ["reglages.toml"]);
    }
}

#[test]
fn un_fichier_abime_n_est_remplace_que_si_on_le_demande() {
    for (contenu, constat) in [
        ("theme = = 1\n", fichier::lire(Some(b"theme = = 1\n")).1),
        ("version = 9\n", Constat::PlusRecent),
    ] {
        let b = Banc::sur(contenu);
        let dit = ecrire(b.fichier(), &file(&[CACHES])).unwrap();
        assert_eq!(dit, Some(Issue::Refuse(constat)));
        assert_eq!((b.contenu(), b.noms().len()), (contenu.to_owned(), 1));
    }
    let (_, constat) = fichier::lire(Some(b"theme = = 1\n"));
    let Constat::Abime { empreinte, .. } = constat else {
        panic!("{constat:?}");
    };
    let neuf = File {
        neuf: Some(empreinte),
        ..file(&[CACHES])
    };
    let b = Banc::sur("theme = = 1\n");
    let issue = ecrire(b.fichier(), &neuf).unwrap();
    assert!(
        matches!(issue, Some(Issue::Ecrits { garde: Some(nom), .. }) if nom == "reglages.toml.bak")
    );
    assert_eq!(b.contenu(), "version = 1\nvoir_caches = true\n");
    let copie = b.0.path().join("reglages.toml.bak");
    assert_eq!(fs::read_to_string(copie).unwrap(), "theme = = 1\n");
    // Réparé entre-temps : il n'y a plus rien à mettre de côté.
    let b = Banc::sur(A_LA_MAIN);
    ecrire(b.fichier(), &neuf).unwrap();
    assert!(b.contenu().starts_with(A_LA_MAIN));
    assert_eq!(b.noms(), ["reglages.toml"]);
}

#[test]
fn ce_qui_est_ecrit_ne_se_rejoue_pas_et_un_aller_retour_ne_cree_rien() {
    let b = Banc::vide();
    let aller = [CACHES, Changement::Caches(false)];
    ecrire(b.fichier(), &file(&aller)).unwrap();
    assert!(b.noms().is_empty());
    let mut ouvrier = Ouvrier::nouveau(b.fichier());
    let theme = Changement::Theme(ChoixDuTheme::Sombre);
    ouvrier.ecrire(&file(std::slice::from_ref(&theme))).unwrap();
    // La main défait ce que Récif a écrit : la rafale suivante, qui le porte encore, ne le refait pas.
    fs::write(b.fichier(), "version = 1\n").unwrap();
    ouvrier.ecrire(&file(&[theme, CACHES])).unwrap();
    assert_eq!(b.contenu(), "version = 1\nvoir_caches = true\n");
}

/// Encore mal écrit, le fichier se refuse sans qu'on y cherche ce que vise chaque changement.
#[test]
fn un_fichier_qui_ne_se_reecrit_pas_se_refuse_d_abord() {
    for casse in ["theme = \n", "version = 99\n"] {
        let b = Banc::sur(casse);
        let jamais = |_: Option<&[u8]>, _: bool| -> Numerotes { panic!("cherché pour rien") };
        let refus = ecrire_sur(&b.fichier(), jamais, None, lire_borne);
        assert!(matches!(refus, Err(Refus::Fichier(..))), "{casse}");
    }
}

#[test]
fn une_cle_qui_ne_se_change_pas_n_arrete_pas_les_autres() {
    let texte = "[theme]\nx = 1\n";
    let b = Banc::sur(texte);
    let changements = [Changement::Theme(ChoixDuTheme::Sombre), CACHES];
    let issue = ecrire(b.fichier(), &file(&changements)).unwrap().unwrap();
    let Issue::Ecrits { refuses, lus, .. } = issue else {
        panic!("{issue:?}");
    };
    assert_eq!(refuses, [1]);
    assert!(lus.0.voir_caches);
    assert!(b.contenu().ends_with(texte));
}
