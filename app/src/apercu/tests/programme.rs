//! Les vrais lecteurs des dossiers, des programmes et des raccourcis (R283, R285), ce qui reste
//! dans le nuage (R396), et où mène « Aller à la cible » (R399).

use std::fs::{self, File};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::AtomicU64;

use recif_apercu::com::ComDuFil;
use recif_apercu::programme::{Raccourci, creer_raccourci};

use recif_core::citation::citer;

use super::*;
use crate::apercu::lecteurs;
use crate::apercu::lien::{SuiteDuLien, suite_de_la_cible};
use crate::exterieur::Programme;

/// `FILE_ATTRIBUTE_OFFLINE` (winnt.h).
const HORS_LIGNE: u32 = 0x1000;

const FICHIER: Quoi = contenu((600, 400));

fn lire(chemin: &Path, genre: Genre, quoi: Quoi) -> (Result<Lu, Echec>, Vec<Info>) {
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    let demande = DemandeApercu {
        generation: 1,
        revision: 0,
        chemin: chemin.to_path_buf(),
        d_ailleurs: false,
        genre,
        quoi,
        voir_caches: false,
    };
    // COM ne se partage pas avec les autres essais du fil.
    thread::scope(|s| s.spawn(|| lecteurs::lire(&demande, &jeton)).join()).unwrap()
}

fn visible(chemin: PathBuf) -> SuiteDuLien {
    SuiteDuLien::Montrer {
        chemin,
        attributs: 0,
    }
}

fn libelles(infos: &[Info]) -> Vec<&'static str> {
    infos.iter().map(|i| i.libelle).collect()
}

#[test]
fn un_dossier_se_lit_enfants_puis_arbre() {
    let dossier = tempfile::tempdir().unwrap();
    fs::create_dir(dossier.path().join("sous")).unwrap();
    fs::write(dossier.path().join("a.png"), "xxx").unwrap();
    fs::write(dossier.path().join("sous").join("b.txt"), "xxxx").unwrap();
    for (quoi, taille) in [(Quoi::Parcours, None), (Quoi::Taille, Some(7))] {
        let (lu, _) = lire(dossier.path(), Genre::Autre, quoi);
        let Ok(Lu::Dossier(fiche)) = lu else {
            panic!("{lu:?}");
        };
        assert_eq!(
            (fiche.dossiers, fiche.fichiers, fiche.taille),
            (1, 1, taille)
        );
        assert_eq!(fiche.a_montrer, [dossier.path().join("a.png")]);
    }
}

#[test]
fn un_programme_dit_sa_version() {
    let windows = std::env::var_os("SystemRoot").unwrap();
    let notepad = Path::new(&windows).join(r"System32\notepad.exe");
    let (lu, infos) = lire(&notepad, Genre::Programme, FICHIER);
    assert!(matches!(lu, Ok(Lu::Programme(Some(_)))), "{lu:?}");
    let attendus = ["Produit", "Éditeur", "Version", "Description", "Copyright"];
    assert_eq!(libelles(&infos), attendus);
}

#[test]
fn un_raccourci_dit_sa_cible_ou_son_adresse() {
    let dossier = tempfile::tempdir().unwrap();
    let (lien, url) = (dossier.path().join("a.lnk"), dossier.path().join("a.url"));
    thread::scope(|s| {
        s.spawn(|| {
            let _com = ComDuFil::initialiser().unwrap();
            creer_raccourci(&lien, Path::new(r"D:\Applis\a.exe")).unwrap();
        });
    });
    fs::write(&url, "[InternetShortcut]\nURL=https://exemple.fr\n").unwrap();
    let (_, infos) = lire(&lien, Genre::Raccourci, FICHIER);
    assert_eq!(infos, [Info::chemin("Cible", r"D:\Applis\a.exe".into())]);
    let (_, infos) = lire(&url, Genre::Raccourci, FICHIER);
    assert_eq!(infos, [Info::new("Adresse", "https://exemple.fr".into())]);
}

#[test]
fn une_longue_adresse_se_montre_sur_une_ligne_et_se_suit_entiere() {
    let dossier = tempfile::tempdir().unwrap();
    let url = dossier.path().join("a.url");
    let adresse = format!("https://exemple.fr/\t{}", "a".repeat(5000));
    fs::write(&url, format!("[InternetShortcut]\nURL={adresse}\n")).unwrap();
    let (lu, infos) = lire(&url, Genre::Raccourci, FICHIER);
    let montree = &infos[0].valeur;
    assert_eq!(montree.chars().count(), 300, "bornée");
    assert!(!montree.contains('\t'));
    let Ok(Lu::Raccourci(raccourci)) = lu else {
        panic!("{lu:?}");
    };
    assert_eq!(raccourci.adresse, Some(adresse));
}

#[test]
fn rien_du_nuage_ne_se_lit() {
    let dossier = tempfile::tempdir().unwrap();
    for (nom, genre) in [("a.txt", Genre::Texte), ("a.exe", Genre::Programme)] {
        let chemin = dossier.path().join(nom);
        File::options()
            .write(true)
            .create_new(true)
            .attributes(HORS_LIGNE)
            .open(&chemin)
            .and_then(|mut f| f.write_all(b"un texte"))
            .unwrap();
        let (lu, infos) = lire(&chemin, genre, FICHIER);
        assert!(matches!(lu, Err(Echec::DansLeNuage)), "{nom} : {lu:?}");
        assert!(infos.is_empty());
    }
}

#[test]
fn la_cible_se_montre_et_ne_se_lance_pas() {
    let dossier = tempfile::tempdir().unwrap();
    let exe = dossier.path().join("a.exe");
    fs::write(&exe, "MZ").unwrap();
    let vers = |cible: &Path| {
        suite_de_la_cible(&Raccourci {
            cible: Some(cible.to_path_buf()),
            ..Raccourci::default()
        })
    };
    assert_eq!(vers(&exe), Some(visible(exe.clone())));
    let Some(SuiteDuLien::Dire(avis)) = vers(&dossier.path().join("parti.exe")) else {
        panic!("une cible absente se dit");
    };
    assert_eq!(
        avis,
        format!(
            "Le raccourci mène à {}, qui n'existe pas.",
            citer("parti.exe")
        )
    );
    assert_eq!(vers(Path::new("a.exe")), None, "un chemin incomplet");
    let internet = |adresse: &str| {
        suite_de_la_cible(&Raccourci {
            adresse: Some(adresse.into()),
            ..Raccourci::default()
        })
    };
    let adresse = Programme::Adresse("https://exemple.fr/a%20b".into());
    assert_eq!(
        internet("https://exemple.fr/a b"),
        Some(SuiteDuLien::Lancer(adresse))
    );
    assert_eq!(internet("steam://rungameid/1"), None);
}
