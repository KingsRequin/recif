//! Le mot de passe et la marque d'Internet d'un document, sur des fichiers fabriqués.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use tempfile::TempDir;
use windows::Win32::System::Com::StructuredStorage::StgCreateDocfile;
use windows::Win32::System::Com::{STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE};
use windows::core::HSTRING;
use zip::write::SimpleFileOptions;

use super::*;

/// Un document composé dont le flux `nom` contient `octets`.
fn compose(dossier: &TempDir, fichier: &str, nom: &str, octets: &[u8]) -> PathBuf {
    let chemin = dossier.path().join(fichier);
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
    // SAFETY: chaînes et tampon locaux ; les interfaces se rendent ici.
    unsafe {
        let document = StgCreateDocfile(&HSTRING::from(chemin.as_path()), mode, None).unwrap();
        let flux = document
            .CreateStream(&HSTRING::from(nom), mode, 0, 0)
            .unwrap();
        flux.Write(octets.as_ptr().cast(), octets.len() as u32, None)
            .unwrap();
    }
    chemin
}

fn archive(dossier: &TempDir, fichier: &str, nom: &str, contenu: &str) -> PathBuf {
    let chemin = dossier.path().join(fichier);
    let mut zip = zip::ZipWriter::new(fs::File::create(&chemin).unwrap());
    zip.start_file(nom, SimpleFileOptions::default()).unwrap();
    zip.write_all(contenu.as_bytes()).unwrap();
    zip.finish().unwrap();
    chemin
}

/// Un enregistrement d'un classeur : son genre, sa longueur, ses octets.
fn enregistrement(genre: u16, octets: &[u8]) -> Vec<u8> {
    let mut tout = genre.to_le_bytes().to_vec();
    tout.extend((octets.len() as u16).to_le_bytes());
    tout.extend(octets);
    tout
}

#[test]
fn un_document_a_mot_de_passe_se_reconnait() {
    let d = TempDir::new().unwrap();
    assert!(est_protege(&compose(
        &d,
        "a.docx",
        "EncryptedPackage",
        b"x"
    )));
    let mut word = [0u8; 64];
    let clair = compose(&d, "clair.doc", "WordDocument", &word);
    assert!(!est_protege(&clair));
    word[11] = 1;
    assert!(est_protege(&compose(&d, "b.doc", "WordDocument", &word)));

    let debut = enregistrement(0x809, &[0; 16]);
    let chiffre = [debut.clone(), enregistrement(0x2F, &[1; 54])].concat();
    let ouvert = [debut, enregistrement(0x0A, &[]), enregistrement(0x2F, &[])].concat();
    assert!(est_protege(&compose(&d, "c.xls", "Workbook", &chiffre)));
    assert!(!est_protege(&compose(&d, "clair.xls", "Workbook", &ouvert)));

    let mut pp = [0u8; 32];
    pp[12..16].copy_from_slice(&0xE391_C05F_u32.to_le_bytes());
    assert!(!est_protege(&compose(&d, "clair.ppt", "Current User", &pp)));
    pp[12..16].copy_from_slice(&0xF3D1_C4DF_u32.to_le_bytes());
    assert!(est_protege(&compose(&d, "d.ppt", "Current User", &pp)));

    let manifeste = "META-INF/manifest.xml";
    let clair = archive(&d, "clair.odt", manifeste, "<manifest:file-entry/>");
    assert!(!est_protege(&clair));
    let chiffre = "<manifest:encryption-data/>";
    assert!(est_protege(&archive(&d, "e.ods", manifeste, chiffre)));
}

#[test]
fn un_document_sans_mot_de_passe_ou_abime_n_est_pas_protege() {
    let d = TempDir::new().unwrap();
    assert!(!est_protege(&archive(
        &d,
        "a.docx",
        "[Content_Types].xml",
        "<Types/>"
    )));
    let abimes: [&[u8]; 4] = [
        b"",
        b"PK",
        b"PK\x03\x04 rien de plus",
        &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0],
    ];
    for (i, octets) in abimes.into_iter().enumerate() {
        let chemin = d.path().join(format!("{i}.docx"));
        fs::write(&chemin, octets).unwrap();
        assert!(!est_protege(&chemin), "{i}");
    }
    assert!(!est_protege(&d.path().join("absent.docx")));
}

#[test]
fn la_marque_d_internet_se_lit() {
    let d = TempDir::new().unwrap();
    let chemin = d.path().join("télécharge.docx");
    fs::write(&chemin, "x").unwrap();
    assert!(!vient_d_internet(&chemin), "sans marque");
    let marque = d.path().join("télécharge.docx:Zone.Identifier");
    for (zone, attendu) in [("3", true), ("4", true), ("1", false), ("?", false)] {
        let texte = format!("[ZoneTransfer]\r\nReferrerUrl=a\r\nZoneId={zone}\r\n");
        fs::write(&marque, texte).unwrap();
        assert_eq!(vient_d_internet(&chemin), attendu, "{zone}");
    }
}
