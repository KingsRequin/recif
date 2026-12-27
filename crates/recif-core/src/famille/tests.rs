use super::*;
use crate::pages::Picto;

#[test]
fn familles_de_la_table() {
    assert_eq!(famille_de("photo.HEIC", false), Famille::Image);
    assert_eq!(famille_de("baniere discord.psd", false), Famille::Image);
    assert_eq!(famille_de("video vrais.mp4", false), Famille::Video);
    assert_eq!(famille_de("projet sans titre.aep", false), Famille::Video);
    assert_eq!(famille_de("son.flac", false), Famille::Son);
    assert_eq!(famille_de("fonctions.md", false), Famille::Document);
    assert_eq!(famille_de("police.ttf", false), Famille::Document);
    assert_eq!(famille_de("main.rs", false), Famille::Code);
    assert_eq!(famille_de("export_presets.cfg", false), Famille::Code);
    assert_eq!(famille_de("projet.7z", false), Famille::Archive);
    assert_eq!(famille_de("setup.exe", false), Famille::Executable);
    assert_eq!(famille_de("project.godot", false), Famille::Jeu);
    assert_eq!(famille_de("scene.blend", false), Famille::Modele3d);
    assert_eq!(famille_de("decor.glb", false), Famille::Modele3d);
    assert_eq!(famille_de("inconnu.xyz", false), Famille::Autre);
    assert_eq!(famille_de("sans extension", false), Famille::Autre);
    assert_eq!(famille_de("crown", true), Famille::Dossier);
    assert_eq!(famille_de("dossier.png", true), Famille::Dossier);
}

#[test]
fn noms_de_type() {
    assert_eq!(nom_de_type("a.png", false), Some("Image PNG"));
    assert_eq!(nom_de_type("a.jpg", false), Some("Image JPEG"));
    assert_eq!(nom_de_type("a.gif", false), Some("Image GIF"));
    assert_eq!(nom_de_type("a.mp4", false), Some("Vidéo MP4"));
    assert_eq!(nom_de_type("project.godot", false), Some("Projet Godot"));
    assert_eq!(nom_de_type("a.psd", false), Some("Photoshop"));
    assert_eq!(nom_de_type("a.md", false), Some("Markdown"));
    assert_eq!(nom_de_type("a.cfg", false), Some("Configuration"));
    assert_eq!(nom_de_type("a.aep", false), Some("After Effects"));
    assert_eq!(nom_de_type("x", true), Some("Dossier"));
    assert_eq!(nom_de_type("a.xyz", false), None);
}

#[test]
fn pictos_tous_embarques() {
    for nom in [
        "a.png",
        "a.psd",
        "a.mp4",
        "a.flac",
        "a.pdf",
        "a.xlsx",
        "a.rs",
        "a.json",
        "a.zip",
        "a.exe",
        "project.godot",
        "a.blend",
        "a.xyz",
    ] {
        assert!(
            pictos_des_familles().contains(&picto_de(nom, false)),
            "{nom}"
        );
    }
    assert!(pictos_des_familles().contains(&picto_de("d", true)));
}

#[test]
fn pictos_de_toute_la_table_embarques() {
    for &(extension, _, picto, _) in EXTENSIONS.iter().chain(NOMS_ENTIERS) {
        assert!(
            pictos_des_familles().contains(&picto),
            "{extension} : {picto}"
        );
    }
}

#[test]
fn pictos_en_double_et_fichiers_presents() {
    let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/icones/lucide");
    let mut vus = std::collections::HashSet::new();
    for picto in pictos_utilises() {
        assert!(vus.insert(picto), "{picto} en double");
        assert!(
            dossier.join(format!("{picto}.svg")).is_file(),
            "{picto}.svg manquant"
        );
    }
}

#[test]
fn les_pictos_des_pages_sont_embarques() {
    for picto in Picto::TOUS {
        let nom = picto.nom();
        assert!(pictos_utilises().any(|p| p == nom), "{nom} pas déclaré");
    }
}

#[test]
fn extensions_sans_doublon_et_en_minuscules() {
    let mut vues = std::collections::HashSet::new();
    for &(cle, ..) in EXTENSIONS.iter().chain(NOMS_ENTIERS) {
        assert_eq!(
            cle,
            cle.to_ascii_lowercase(),
            "{cle} doit être en minuscules"
        );
        assert!(cle.len() <= 32, "{cle} trop long pour le tampon");
        assert!(vues.insert(cle), "{cle} en double");
    }
}

#[test]
fn casse_et_noms_difficiles() {
    assert_eq!(famille_de("PROJECT.GODOT", false), Famille::Jeu);
    assert_eq!(famille_de("Scene Finale.BLEND", false), Famille::Modele3d);
    assert_eq!(famille_de("archive.tar.gz", false), Famille::Archive);
    assert_eq!(famille_de(".env", false), Famille::Code);
    assert_eq!(famille_de("fin.", false), Famille::Autre);
    assert_eq!(famille_de("😀 fête 100%.png", false), Famille::Image);
    let trop_longue = concat!(
        "extension-beaucoup-trop-longue-pour-etre-connue.",
        "abcdefghijklmnopqrstuvwxyz0123456789"
    );
    assert_eq!(famille_de(trop_longue, false), Famille::Autre);
    // Un espace final (possible avec le préfixe `\\?\`) fait une autre extension.
    assert_eq!(famille_de("photo.png ", false), Famille::Autre);
    assert_eq!(picto_de("photo.png ", false), "file");
    assert_eq!(nom_de_type("photo.png ", false), None);
    assert_eq!(picto_de("projet.PSD", false), "file-image");
    assert_eq!(picto_de("photo.png", false), "image");
    assert_eq!(picto_de("dossier", true), "folder");
    assert_eq!(picto_de("a.json", false), "file-json");
    assert_eq!(picto_de("a.xyz", false), "file");
}

#[test]
fn famille_du_picto_deduite_de_la_table() {
    assert_eq!(famille_du_picto("image"), Some(Famille::Image));
    assert_eq!(famille_du_picto("audio-lines"), Some(Famille::Son));
    assert_eq!(famille_du_picto("file-text"), Some(Famille::Document));
    assert_eq!(famille_du_picto("gamepad-2"), Some(Famille::Jeu));
    assert_eq!(famille_du_picto("folder"), None);
    assert_eq!(famille_du_picto("file"), None);
    assert_eq!(famille_du_picto("monitor"), None);
}

#[test]
fn picto_d_un_favori_connu_sinon_dossier() {
    assert_eq!(picto_du_favori("monitor"), "monitor");
    assert_eq!(picto_du_favori("download"), "download");
    assert_eq!(picto_du_favori("audio-lines"), "audio-lines");
    assert_eq!(picto_du_favori("folder"), "folder");
    assert_eq!(picto_du_favori("rocket"), "folder", "pas embarqué");
    assert_eq!(picto_du_favori(""), "folder");
}

#[test]
fn noms_de_type_des_motifs_de_la_maquette() {
    assert_eq!(nom_de_type("a.exe", false), Some("Application"));
    assert_eq!(nom_de_type("a.lnk", false), Some("Raccourci"));
    assert_eq!(nom_de_type("a.mp3", false), Some("Son MP3"));
    assert_eq!(nom_de_type("a.pdf", false), Some("Document PDF"));
    assert_eq!(nom_de_type("a.zip", false), Some("Archive ZIP"));
    assert_eq!(nom_de_type("a.glb", false), Some("Modèle glTF binaire"));
}

#[test]
fn chaque_extension_rendue_redonne_sa_famille() {
    use Famille::{Autre, Dossier};
    let mut vues = 0;
    for famille in [
        Dossier, Image, Video, Son, Document, Code, Archive, Executable, Jeu, Modele3d, Autre,
    ] {
        for extension in extensions(famille) {
            assert_eq!(
                famille_de(&format!("x.{extension}"), false),
                famille,
                "{extension}"
            );
            vues += 1;
        }
    }
    assert_eq!(vues, EXTENSIONS.len());
    assert_eq!(extensions(Dossier).count(), 0);
    assert!(extensions(Image).any(|e| e == "png"));
}
