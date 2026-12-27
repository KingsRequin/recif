//! Des documents inventés, pour les essais avec les vrais gestionnaires : un message Outlook (MS-OXMSG) et
//! un document Word, les plus simples que leurs gestionnaires acceptent.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::StructuredStorage::{
    IStorage, STGFMT_DOCFILE, StgCreateStorageEx,
};
use windows::Win32::System::Com::{
    STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE, STGM_TRANSACTED,
};
use windows::core::{GUID, HSTRING, Interface};
use zip::write::SimpleFileOptions;

/// La classe d'un message Outlook (MS-OXMSG, 2.1).
const MESSAGE: GUID = GUID::from_u128(0x0002_0D0B_0000_0000_C000_0000_0000_0046);
const UNICODE: u32 = 0x001F;
const NOMBRE: u32 = 0x0003;

/// Un message d'un expéditeur inventé, sous `dossier`.
pub fn message(dossier: &Path) -> PathBuf {
    let chemin = dossier.join("message inventé.msg");
    let mut racine = std::ptr::null_mut();
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE | STGM_TRANSACTED;
    // SAFETY: chaîne locale, sortie locale du type demandé.
    unsafe {
        StgCreateStorageEx(
            &HSTRING::from(chemin.as_path()),
            mode,
            STGFMT_DOCFILE,
            0,
            None,
            None,
            &IStorage::IID,
            &mut racine,
        )
    }
    .unwrap();
    // SAFETY: l'interface demandée, dont la référence est à nous.
    let racine = unsafe { IStorage::from_raw(racine) };
    // SAFETY: interface vivante.
    unsafe { racine.SetClass(&MESSAGE) }.unwrap();

    let noms = sous(&racine, "__nameid_version1.0");
    for flux in ["00020102", "00030102", "00040102"] {
        ecrire(&noms, &format!("__substg1.0_{flux}"), &[]);
    }
    let destinataire = sous(&racine, "__recip_version1.0_#00000000");
    proprietes(
        &destinataire,
        &[0; 8],
        &[(0x0C15, 1)],
        &[
            (0x3001, "Destinataire d'essai"),
            (0x3002, "SMTP"),
            (0x3003, "destinataire@example.org"),
        ],
    );
    let mut entete = [0u8; 32];
    // Le prochain destinataire, et leur nombre.
    entete[8] = 1;
    entete[16] = 1;
    proprietes(
        &racine,
        &entete,
        // Déjà lu ; ses textes sont en Unicode.
        &[(0x0E07, 1), (0x340D, 0x0004_0000)],
        &[
            (0x001A, "IPM.Note"),
            (0x0037, "Un message inventé"),
            (0x0C1A, "Expéditeur d'essai"),
            (0x0C1E, "SMTP"),
            (0x0C1F, "expediteur@example.org"),
            (0x0E04, "Destinataire d'essai"),
            (0x1000, "Ce message ne vient de personne.\r\n"),
        ],
    );
    // SAFETY: interface vivante ; tout s'écrit ici.
    unsafe { racine.Commit(0) }.unwrap();
    chemin
}

/// Un message coupé après son en-tête : un document composé, que rien ne sait lire.
pub fn message_abime(dossier: &Path) -> PathBuf {
    let octets = fs::read(message(dossier)).unwrap();
    let chemin = dossier.join("message abîmé.msg");
    fs::write(&chemin, &octets[..600]).unwrap();
    chemin
}

/// Un document Word d'une phrase, sous `dossier`.
pub fn document(dossier: &Path) -> PathBuf {
    let chemin = dossier.join("document inventé.docx");
    let mut zip = zip::ZipWriter::new(fs::File::create(&chemin).unwrap());
    for (nom, texte) in [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
        ),
        (
            "word/document.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Une phrase inventée.</w:t></w:r></w:p></w:body></w:document>"#,
        ),
    ] {
        zip.start_file(nom, SimpleFileOptions::default()).unwrap();
        zip.write_all(texte.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    chemin
}

fn sous(stockage: &IStorage, nom: &str) -> IStorage {
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
    // SAFETY: chaîne locale, interface vivante.
    unsafe { stockage.CreateStorage(&HSTRING::from(nom), mode, 0, 0) }.unwrap()
}

fn ecrire(stockage: &IStorage, nom: &str, octets: &[u8]) {
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
    // SAFETY: chaînes et octets locaux, interface vivante.
    unsafe {
        let flux = stockage
            .CreateStream(&HSTRING::from(nom), mode, 0, 0)
            .unwrap();
        let taille = octets.len() as u32;
        flux.Write(octets.as_ptr().cast(), taille, None)
            .ok()
            .unwrap();
    }
}

/// Les propriétés d'un stockage (MS-OXMSG, 2.4) : les nombres dans la table, chaque texte dans son flux.
fn proprietes(stockage: &IStorage, entete: &[u8], nombres: &[(u32, u32)], textes: &[(u32, &str)]) {
    let mut table = entete.to_vec();
    let mut ajouter = |numero: u32, genre: u32, valeur: u32| {
        // Lisible et modifiable.
        for mot in [numero << 16 | genre, 6, valeur, 0] {
            table.extend(mot.to_le_bytes());
        }
    };
    for &(numero, valeur) in nombres {
        ajouter(numero, NOMBRE, valeur);
    }
    for &(numero, texte) in textes {
        let octets: Vec<u8> = texte.encode_utf16().flat_map(u16::to_le_bytes).collect();
        // Le nul final se compte, mais ne s'écrit pas.
        ajouter(numero, UNICODE, octets.len() as u32 + 2);
        ecrire(
            stockage,
            &format!("__substg1.0_{numero:04X}{UNICODE:04X}"),
            &octets,
        );
    }
    ecrire(stockage, "__properties_version1.0", &table);
}
