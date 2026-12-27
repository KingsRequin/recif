//! Les essais des médias d'un scénario : chacun dans un dossier temporaire à lui.

use std::time::SystemTime;

use super::*;
use crate::rendu::essai::{DATE_FIXE, DossierEssai};
use crate::rendu::scenario::Scenario;

/// Les médias écrits dans un scénario (TOML, sans crochets).
fn lus(medias: &str) -> Vec<MediaLu> {
    Scenario::lire(&format!("largeur = 1\nhauteur = 1\nmedias = [{medias}]"))
        .unwrap()
        .medias
}

#[test]
fn medias_copiees_dans_le_dossier_d_essai() {
    let dossier = tempfile::tempdir().unwrap();
    let scenarios = dossier.path().join("scenarios");
    std::fs::create_dir_all(scenarios.join("medias")).unwrap();
    std::fs::write(
        scenarios.join("medias").join("photo.jpg"),
        b"des octets de photo",
    )
    .unwrap();
    let absolue = dossier.path().join("ailleurs.txt");
    std::fs::write(&absolue, "un texte, écrit ailleurs").unwrap();
    let toml = format!(
        r#"{{ nom = "photo.jpg", source = "medias/photo.jpg" }},
           {{ nom = "Textes/note.txt", source = '{}' }},
           {{ nom = "recif.exe", source = "@recif" }}"#,
        absolue.display()
    );
    let medias = resoudre(&lus(&toml), &scenarios).unwrap();
    let racine = dossier.path().join("rendu");
    let essai = DossierEssai::preparer_sous(&racine, "medias", &[], &medias).unwrap();
    let exe = std::env::current_exe().unwrap();
    let date = SystemTime::UNIX_EPOCH + DATE_FIXE;
    for (copie, source) in [
        ("photo.jpg", scenarios.join("medias").join("photo.jpg")),
        ("Textes/note.txt", absolue.clone()),
        ("recif.exe", exe),
    ] {
        let chemin = essai.chemin.join(copie);
        assert_eq!(
            std::fs::read(&chemin).unwrap(),
            std::fs::read(&source).unwrap(),
            "{copie} : mêmes octets que {}",
            source.display()
        );
        let meta = std::fs::metadata(&chemin).unwrap();
        assert_eq!(meta.modified().unwrap(), date, "{copie} à la date fixe");
    }
    assert_eq!(
        std::fs::metadata(essai.chemin.join("Textes"))
            .unwrap()
            .modified()
            .unwrap(),
        date,
        "le dossier créé en route aussi"
    );
    drop(essai);
}

#[test]
fn un_raccourci_mene_a_son_element_du_dossier_d_essai() {
    let dossier = tempfile::tempdir().unwrap();
    let toml = r#"{ nom = "Récif.lnk", raccourci = "Applis/Récif.exe" }"#;
    let medias = resoudre(&lus(toml), dossier.path()).unwrap();
    let essai = DossierEssai::preparer_sous(dossier.path(), "lien", &[], &medias).unwrap();
    let chemin = essai.chemin.join("Récif.lnk");
    let date = std::fs::metadata(&chemin).unwrap().modified().unwrap();
    assert_eq!(date, SystemTime::UNIX_EPOCH + DATE_FIXE);
    let lu = std::thread::spawn(move || {
        let _com = recif_apercu::com::ComDuFil::initialiser().unwrap();
        recif_apercu::programme::lire_raccourci(&chemin).unwrap()
    });
    let attendue = essai.chemin.join("Applis/Récif.exe");
    assert_eq!(lu.join().unwrap().cible, Some(attendue));
}

#[test]
fn media_introuvable_refuse_le_scenario() {
    let dossier = tempfile::tempdir().unwrap();
    let e = resoudre(
        &lus(r#"{ nom = "photo.jpg", source = "medias/absente.jpg" }"#),
        dossier.path(),
    )
    .unwrap_err();
    assert!(e.contains("medias/absente.jpg"), "{e}");
    assert!(e.contains("photo.jpg"), "{e}");
}

#[test]
fn media_mal_ecrit_refuse() {
    let mal_ecrits = [
        r#"{ nom = "../dehors.jpg", source = "@recif" }"#,
        r#"{ nom = "", source = "@recif" }"#,
        r#"{ nom = "photo.jpg" }"#,
        r#"{ nom = "photo.jpg", source = "@recif", raccourci = "x" }"#,
        r#"{ nom = "a.lnk", raccourci = "../dehors.exe" }"#,
        r#"{ nom = "photo.jpg", source = "@recif", autre = "x" }"#,
    ];
    for toml in mal_ecrits {
        let lu = Scenario::lire(&format!("largeur = 1\nhauteur = 1\nmedias = [{toml}]"))
            .map(|s| s.medias)
            .and_then(|m| resoudre(&m, Path::new(".")).map(drop));
        assert!(lu.is_err(), "{toml} accepté");
    }
}
