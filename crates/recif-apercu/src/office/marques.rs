//! Ce qu'un document dit de lui sans Office : un mot de passe pour s'ouvrir, et la marque d'Internet.
//! Lu sur un ouvrier, avant de le montrer : Excel demanderait le mot de passe dans une vraie fenêtre.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use windows::Win32::Foundation::S_OK;
use windows::Win32::System::Com::StructuredStorage::{IStorage, STGFMT_STORAGE, StgOpenStorageEx};
use windows::Win32::System::Com::{
    IStream, STGM_READ, STGM_SHARE_DENY_NONE, STGM_SHARE_EXCLUSIVE, STGM_TRANSACTED,
};
use windows::core::{HSTRING, Interface, PCWSTR, w};
use zip::ZipArchive;

use super::formats::COMPOSE;

/// Les zones de Windows : 3, Internet ; 4, les sites sensibles.
const INTERNET: u32 = 3;
/// Bien plus que ces petits fichiers.
const AU_PLUS: u64 = 1 << 20;

/// L'enregistrement d'un classeur chiffré, et ceux entre lesquels il se tient (format BIFF).
const FILEPASS: u16 = 0x2F;
const FIN: u16 = 0x0A;
const ENREGISTREMENTS_AU_PLUS: usize = 64;
/// L'en-tête d'un « Current User » de PowerPoint chiffré.
const POWERPOINT_CHIFFRE: u32 = 0xF3D1_C4DF;
/// Le drapeau « chiffré » de l'en-tête d'un document Word, et où il se trouve.
const WORD_CHIFFRE: u16 = 0x0100;
const DRAPEAUX_DE_WORD: usize = 10;

/// Vrai si `chemin` demande un mot de passe pour s'ouvrir ; un document que l'on ne sait pas lire n'en
/// demande pas.
pub fn est_protege(chemin: &Path) -> bool {
    let mut debut = [0u8; 8];
    let lu = File::open(chemin).and_then(|mut f| f.read_exact(&mut debut));
    if lu.is_err() {
        return false;
    }
    if debut == COMPOSE {
        compose_protege(chemin).unwrap_or(false)
    } else if debut.starts_with(b"PK") {
        opendocument_protege(chemin).unwrap_or(false)
    } else {
        false
    }
}

/// Vrai si Windows a marqué `chemin` comme venu d'Internet.
pub fn vient_d_internet(chemin: &Path) -> bool {
    let mut marque = chemin.as_os_str().to_owned();
    marque.push(":Zone.Identifier");
    let mut texte = Vec::new();
    let lu = File::open(marque).and_then(|f| f.take(AU_PLUS).read_to_end(&mut texte));
    lu.is_ok() && zone(&String::from_utf8_lossy(&texte)).is_some_and(|z| z >= INTERNET)
}

/// La zone d'un `Zone.Identifier`.
fn zone(texte: &str) -> Option<u32> {
    texte.lines().find_map(|ligne| {
        let (cle, valeur) = ligne.split_once('=')?;
        cle.trim()
            .eq_ignore_ascii_case("ZoneId")
            .then(|| valeur.trim().parse().ok())?
    })
}

fn compose_protege(chemin: &Path) -> windows::core::Result<bool> {
    let nom = HSTRING::from(chemin);
    let mode = STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_NONE;
    let mut document: Option<IStorage> = None;
    // SAFETY: chaîne et sortie locales ; l'interface rendue est du type demandé.
    unsafe {
        StgOpenStorageEx(
            &nom,
            mode,
            STGFMT_STORAGE,
            0,
            None,
            None,
            &IStorage::IID,
            (&raw mut document).cast(),
        )
    }?;
    let Some(document) = document else {
        return Ok(false);
    };
    let debut = |nom: PCWSTR, octets: usize| -> Option<Vec<u8>> {
        // SAFETY: nom statique ; flux compté, rendu ici.
        let flux = unsafe { document.OpenStream(nom, None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0) };
        lire(&flux.ok()?, octets)
    };
    // Un document récent chiffré est tout entier dans ce flux.
    if debut(w!("EncryptedPackage"), 0).is_some() {
        return Ok(true);
    }
    if let Some(word) = debut(w!("WordDocument"), 32) {
        let drapeaux = word.get(DRAPEAUX_DE_WORD..DRAPEAUX_DE_WORD + 2);
        return Ok(drapeaux.is_some_and(|d| u16::from_le_bytes([d[0], d[1]]) & WORD_CHIFFRE != 0));
    }
    if let Some(classeur) = debut(w!("Workbook"), 8 << 10).or_else(|| debut(w!("Book"), 8 << 10)) {
        return Ok(classeur_chiffre(&classeur));
    }
    let powerpoint = debut(w!("Current User"), 16);
    Ok(powerpoint.is_some_and(|p| {
        p.get(12..16)
            .is_some_and(|m| m == POWERPOINT_CHIFFRE.to_le_bytes())
    }))
}

/// Au plus `octets` du début de `flux`.
fn lire(flux: &IStream, octets: usize) -> Option<Vec<u8>> {
    let mut tampon = vec![0u8; octets];
    let mut lus = 0;
    if octets > 0 {
        // SAFETY: tampon local, de la taille annoncée.
        let etat = unsafe { flux.Read(tampon.as_mut_ptr().cast(), octets as u32, Some(&mut lus)) };
        // `S_FALSE` : le flux est plus court.
        if etat != S_OK && lus == 0 {
            return None;
        }
    }
    tampon.truncate(lus as usize);
    Some(tampon)
}

/// Vrai si le classeur, dont voici le début, est chiffré : l'enregistrement qui le dit vient parmi les
/// premiers.
fn classeur_chiffre(debut: &[u8]) -> bool {
    let mut reste = debut;
    for _ in 0..ENREGISTREMENTS_AU_PLUS {
        let [t0, t1, l0, l1, suite @ ..] = reste else {
            return false;
        };
        match u16::from_le_bytes([*t0, *t1]) {
            FILEPASS => return true,
            FIN => return false,
            _ => {}
        }
        let longueur = usize::from(u16::from_le_bytes([*l0, *l1]));
        reste = suite.get(longueur..).unwrap_or_default();
    }
    false
}

/// Un document OpenDocument (odt, ods, odp) dit dans son manifeste s'il est chiffré ; ceux d'Office
/// récents n'ont pas de manifeste de ce nom.
fn opendocument_protege(chemin: &Path) -> io::Result<bool> {
    let mut archive = ZipArchive::new(File::open(chemin)?)?;
    let manifeste = archive.by_name("META-INF/manifest.xml")?;
    let mut texte = Vec::new();
    manifeste.take(AU_PLUS).read_to_end(&mut texte)?;
    Ok(String::from_utf8_lossy(&texte).contains("encryption-data"))
}
