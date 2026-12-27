//! Les archives d'essai, en mémoire.

use std::io::{Cursor, Write};
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::GzEncoder;
use lzma_rust2::{XzOptions, XzWriter};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};
use sevenz_rust2::encoder_options::AesEncoderOptions;
use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderMethod, Password};
use zip::write::SimpleFileOptions;

/// Un dossier (« nom/ ») et deux fichiers, dans l'ordre de l'archive.
pub const EXEMPLE: [(&str, usize); 3] = [
    ("Photos/", 0),
    ("Photos/plage.jpg", 2_100),
    ("notes.txt", 10),
];

/// Un fichier de `tests/donnees`.
pub fn donnees(nom: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/donnees")
        .join(nom)
}

pub fn zip(elements: &[(&str, usize)]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for &(nom, taille) in elements {
        if nom.ends_with('/') {
            archive
                .add_directory(nom, SimpleFileOptions::default())
                .unwrap();
        } else {
            archive
                .start_file(nom, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(&vec![b'x'; taille]).unwrap();
        }
    }
    archive.finish().unwrap().into_inner()
}

/// `nombre` fichiers d'un octet, « f0.txt », « f1.txt »…, rangés à l'envers.
pub fn zip_de(nombre: usize) -> Vec<u8> {
    let noms: Vec<String> = (0..nombre).rev().map(|i| format!("f{i}.txt")).collect();
    let entrees: Vec<ZipBrut> = noms.iter().map(|n| ZipBrut::new(n.as_bytes(), 1)).collect();
    zip_brut(&entrees, nombre as u64)
}

/// Une entrée de zip écrite à la main : nom en octets quelconques, taille annoncée.
pub struct ZipBrut<'a> {
    pub nom: &'a [u8],
    pub taille: u32,
    /// Le drapeau « nom en UTF-8 » (bit 11).
    pub utf8: bool,
}

impl<'a> ZipBrut<'a> {
    pub fn new(nom: &'a [u8], taille: u32) -> Self {
        Self {
            nom,
            taille,
            utf8: false,
        }
    }
}

/// Un zip fait de son seul sommaire (la liste n'ouvre pas les fichiers), qui annonce `annonce`
/// entrées ; au-delà de 65 534, en zip64.
pub fn zip_brut(entrees: &[ZipBrut], annonce: u64) -> Vec<u8> {
    // Un octet devant : un sommaire en tête de fichier n'existe pas.
    let mut octets = vec![0; 64];
    let debut = octets.len() as u64;
    for entree in entrees {
        octets.extend(b"PK\x01\x02");
        octets.extend([20, 0, 20, 0]);
        octets.extend((if entree.utf8 { 1_u16 << 11 } else { 0 }).to_le_bytes());
        octets.extend([0; 10]);
        octets.extend(entree.taille.to_le_bytes());
        octets.extend(entree.taille.to_le_bytes());
        octets.extend((entree.nom.len() as u16).to_le_bytes());
        octets.extend([0; 16]);
        octets.extend(entree.nom);
    }
    let taille = octets.len() as u64 - debut;
    let fin = octets.len() as u64;
    let zip64 = annonce > 65_534;
    if zip64 {
        octets.extend(b"PK\x06\x06");
        octets.extend(44_u64.to_le_bytes());
        octets.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        octets.extend(annonce.to_le_bytes());
        octets.extend(annonce.to_le_bytes());
        octets.extend(taille.to_le_bytes());
        octets.extend(debut.to_le_bytes());
        octets.extend(b"PK\x06\x07\0\0\0\0");
        octets.extend(fin.to_le_bytes());
        octets.extend(1_u32.to_le_bytes());
    }
    let court = if zip64 { u16::MAX } else { annonce as u16 };
    octets.extend(b"PK\x05\x06\0\0\0\0");
    octets.extend(court.to_le_bytes());
    octets.extend(court.to_le_bytes());
    octets.extend((if zip64 { u32::MAX } else { taille as u32 }).to_le_bytes());
    octets.extend((if zip64 { u32::MAX } else { debut as u32 }).to_le_bytes());
    octets.extend([0, 0]);
    octets
}

fn remplir_sept_z(
    mut archive: ArchiveWriter<Cursor<Vec<u8>>>,
    elements: &[(&str, usize)],
) -> Vec<u8> {
    for &(nom, taille) in elements {
        let contenu = Cursor::new(vec![b'x'; taille]);
        if let Some(dossier) = nom.strip_suffix('/') {
            let entree = ArchiveEntry::new_directory(dossier);
            archive.push_archive_entry::<&[u8]>(entree, None).unwrap();
        } else {
            let entree = ArchiveEntry::new_file(nom);
            archive.push_archive_entry(entree, Some(contenu)).unwrap();
        }
    }
    archive.finish().unwrap().into_inner()
}

pub fn sept_z(elements: &[(&str, usize)]) -> Vec<u8> {
    remplir_sept_z(
        ArchiveWriter::new(Cursor::new(Vec::new())).unwrap(),
        elements,
    )
}

/// Le même, son sommaire chiffré aussi.
pub fn sept_z_chiffre(elements: &[(&str, usize)]) -> Vec<u8> {
    let mut archive = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    archive.set_content_methods(vec![
        AesEncoderOptions::new(Password::new("secret")).into(),
        EncoderMethod::LZMA2.into(),
    ]);
    archive.set_encrypt_header(true);
    remplir_sept_z(archive, elements)
}

pub fn tar(elements: &[(&str, usize)]) -> Vec<u8> {
    let mut archive = tar::Builder::new(Vec::new());
    for &(nom, taille) in elements {
        let mut entete = tar::Header::new_gnu();
        entete.set_size(taille as u64);
        entete.set_mode(0o644);
        if nom.ends_with('/') {
            entete.set_entry_type(tar::EntryType::Directory);
        }
        archive
            .append_data(&mut entete, nom, &vec![b'x'; taille][..])
            .unwrap();
    }
    archive.into_inner().unwrap()
}

pub fn tar_de(nombre: usize) -> Vec<u8> {
    let noms: Vec<String> = (0..nombre).map(|i| format!("f{i}.txt")).collect();
    let elements: Vec<(&str, usize)> = noms.iter().map(|n| (n.as_str(), 1)).collect();
    tar(&elements)
}

/// Un bloc d'en-tête de tar, son nom et sa taille tels quels.
pub fn entete_tar(nom: &[u8], genre: u8, taille: u64) -> Vec<u8> {
    let mut entete = tar::Header::new_gnu();
    entete.as_mut_bytes()[..nom.len()].copy_from_slice(nom);
    entete.set_entry_type(tar::EntryType::new(genre));
    entete.set_size(taille);
    entete.set_cksum();
    entete.as_bytes().to_vec()
}

/// `octets` complété à un nombre entier de blocs.
pub fn blocs(octets: &[u8]) -> Vec<u8> {
    let mut blocs = octets.to_vec();
    blocs.resize(octets.len().next_multiple_of(512), 0);
    blocs
}

pub fn gz(octets: &[u8]) -> Vec<u8> {
    let mut sortie = GzEncoder::new(Vec::new(), Compression::fast());
    sortie.write_all(octets).unwrap();
    sortie.finish().unwrap()
}

pub fn xz(octets: &[u8]) -> Vec<u8> {
    let mut sortie = XzWriter::new(Vec::new(), XzOptions::with_preset(1)).unwrap();
    sortie.write_all(octets).unwrap();
    sortie.finish().unwrap()
}

pub fn zst(octets: &[u8]) -> Vec<u8> {
    compress_to_vec(octets, CompressionLevel::Fastest)
}

/// Des éléments avec leur contenu ; un nom qui finit par « / » est un dossier. Les noms restent tels quels.
pub fn tar_plein(elements: &[(&str, &[u8])]) -> Vec<u8> {
    let mut octets = Vec::new();
    for (nom, contenu) in elements {
        let genre = if nom.ends_with('/') { b'5' } else { b'0' };
        if nom.len() > 100 {
            octets.extend(pax(&[("path", nom)]));
        }
        let court = &nom.as_bytes()[..nom.len().min(100)];
        octets.extend(entree_tar(court, genre, contenu));
    }
    octets.extend([0; 1024]);
    octets
}

/// Un en-tête de tar et son contenu.
pub fn entree_tar(nom: &[u8], genre: u8, contenu: &[u8]) -> Vec<u8> {
    [entete_tar(nom, genre, contenu.len() as u64), blocs(contenu)].concat()
}

/// Un en-tête PAX de ces attributs.
pub fn pax(attributs: &[(&str, &str)]) -> Vec<u8> {
    let mut contenu = String::new();
    for (cle, valeur) in attributs {
        let suite = format!(" {cle}={valeur}\n");
        let mut n = suite.len();
        while n != suite.len() + n.to_string().len() {
            n = suite.len() + n.to_string().len();
        }
        contenu += &format!("{n}{suite}");
    }
    entree_tar(b"PaxHeader/x", b'x', contenu.as_bytes())
}

/// Une entrée de RAR 5 rangée telle quelle.
pub enum Rar<'a> {
    Fichier(&'a [u8]),
    /// Un renvoi : son genre (4 pour un lien dur, 5 pour une copie) et sa cible.
    Renvoi(u8, &'a str),
}

/// Un RAR 5 fait à la main : WinRAR n'est pas là pour en écrire.
pub fn rar_5(entrees: &[(&str, Rar)]) -> Vec<u8> {
    let entier = |mut n: usize| {
        let mut octets = Vec::new();
        while n >= 0x80 {
            octets.push(n as u8 | 0x80);
            n >>= 7;
        }
        octets.push(n as u8);
        octets
    };
    let somme = |octets: &[u8]| {
        let mut somme = flate2::Crc::new();
        somme.update(octets);
        somme.sum().to_le_bytes()
    };
    // Sa somme, sa taille, puis lui.
    let bloc = |corps: Vec<u8>| {
        let corps = [entier(corps.len()), corps].concat();
        [&somme(&corps)[..], &corps].concat()
    };
    let mut octets = b"Rar!\x1a\x07\x01\x00".to_vec();
    octets.extend(bloc(vec![1, 0, 0]));
    for (nom, entree) in entrees {
        let (contenu, renvoi) = match entree {
            Rar::Fichier(contenu) => (*contenu, Vec::new()),
            Rar::Renvoi(genre, cible) => {
                let renvoi = [&[5, *genre, 0][..], &entier(cible.len()), cible.as_bytes()].concat();
                (&b""[..], [entier(renvoi.len()), renvoi].concat())
            }
        };
        // Un en-tête de fichier, suivi d'un supplément et de données ; la somme du contenu est présente.
        let mut corps = vec![2, 3];
        corps.extend(entier(renvoi.len()));
        corps.extend(entier(contenu.len()));
        corps.push(4);
        corps.extend(entier(contenu.len()));
        corps.push(0x20);
        corps.extend(somme(contenu));
        // Ni compression ni système particulier.
        corps.extend([0, 0]);
        corps.extend(entier(nom.len()));
        corps.extend(nom.as_bytes());
        corps.extend(renvoi);
        octets.extend(bloc(corps));
        octets.extend(contenu);
    }
    octets.extend(bloc(vec![5, 0, 0]));
    octets
}

pub fn sept_z_plein(elements: &[(&str, &[u8])]) -> Vec<u8> {
    remplir_sept_z_plein(
        ArchiveWriter::new(Cursor::new(Vec::new())).unwrap(),
        elements,
    )
}

/// Le même, protégé ; `noms_aussi` chiffre le sommaire.
pub fn sept_z_protege(elements: &[(&str, &[u8])], secret: &str, noms_aussi: bool) -> Vec<u8> {
    let mut archive = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    archive.set_content_methods(vec![
        AesEncoderOptions::new(Password::new(secret)).into(),
        EncoderMethod::LZMA2.into(),
    ]);
    archive.set_encrypt_header(noms_aussi);
    remplir_sept_z_plein(archive, elements)
}

/// Un 7z aux méthodes données, celle du contenu en dernier, le sommaire rangé tel quel.
pub fn sept_z_par(
    methodes: &[sevenz_rust2::EncoderConfiguration],
    elements: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut archive = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    archive.set_content_methods(methodes.to_vec());
    remplir_sept_z_plein(archive, elements)
}

/// Un 7z en Deflate dont le sommaire annonce une autre `methode`, ses deux sommes refaites.
pub fn changer_le_deflate(octets: &[u8], methode: [u8; 3]) -> Vec<u8> {
    let mut octets = octets.to_vec();
    let somme = |octets: &[u8]| {
        let mut somme = flate2::Crc::new();
        somme.update(octets);
        somme.sum().to_le_bytes()
    };
    let debut = 32 + u64::from_le_bytes(octets[12..20].try_into().unwrap()) as usize;
    let place = octets[debut..].windows(3).position(|o| o == [4, 1, 8]);
    let place = debut + place.expect("sommaire compressé");
    octets[place..place + 3].copy_from_slice(&methode);
    let sommaire = somme(&octets[debut..]);
    octets[28..32].copy_from_slice(&sommaire);
    let entete = somme(&octets[12..32]);
    octets[8..12].copy_from_slice(&entete);
    octets
}

fn remplir_sept_z_plein(
    mut archive: ArchiveWriter<Cursor<Vec<u8>>>,
    elements: &[(&str, &[u8])],
) -> Vec<u8> {
    for &(nom, contenu) in elements {
        if let Some(dossier) = nom.strip_suffix('/') {
            let entree = ArchiveEntry::new_directory(dossier);
            archive.push_archive_entry::<&[u8]>(entree, None).unwrap();
        } else {
            let entree = ArchiveEntry::new_file(nom);
            archive.push_archive_entry(entree, Some(contenu)).unwrap();
        }
    }
    archive.finish().unwrap().into_inner()
}

/// Un zip écrit par le paquet, qui nettoie les noms : pour ses options.
pub fn zip_options(elements: &[(&str, &[u8])], options: SimpleFileOptions) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for &(nom, contenu) in elements {
        if nom.ends_with('/') {
            archive
                .add_directory(nom, SimpleFileOptions::default())
                .unwrap();
        } else {
            archive.start_file(nom, options).unwrap();
            archive.write_all(contenu).unwrap();
        }
    }
    archive.finish().unwrap().into_inner()
}

/// Un zip écrit à la main, noms tels quels, compressé en Deflate.
pub fn zip_plein(elements: &[(&str, &[u8])]) -> Vec<u8> {
    ecrire_zip(elements, true)
}

/// Le même, sans compression.
pub fn zip_range(elements: &[(&str, &[u8])]) -> Vec<u8> {
    ecrire_zip(elements, false)
}

fn ecrire_zip(elements: &[(&str, &[u8])], compresser: bool) -> Vec<u8> {
    let (mut octets, mut sommaire) = (Vec::new(), Vec::new());
    for (nom, contenu) in elements {
        let mut somme = flate2::Crc::new();
        somme.update(contenu);
        let range = if compresser {
            let mut sortie = flate2::write::DeflateEncoder::new(Vec::new(), Compression::fast());
            sortie.write_all(contenu).unwrap();
            sortie.finish().unwrap()
        } else {
            contenu.to_vec()
        };
        // Communs aux deux en-têtes : drapeaux (nom en UTF-8), méthode, date, somme, tailles, longueur du nom.
        let mut commun = (1_u16 << 11).to_le_bytes().to_vec();
        commun.extend((if compresser { 8_u16 } else { 0 }).to_le_bytes());
        commun.extend([0; 4]);
        commun.extend(somme.sum().to_le_bytes());
        commun.extend((range.len() as u32).to_le_bytes());
        commun.extend((contenu.len() as u32).to_le_bytes());
        commun.extend((nom.len() as u16).to_le_bytes());
        commun.extend([0; 2]);

        sommaire.extend(b"PK\x01\x02\x14\0\x14\0");
        sommaire.extend(&commun);
        sommaire.extend([0; 10]);
        sommaire.extend((octets.len() as u32).to_le_bytes());
        sommaire.extend(nom.as_bytes());

        octets.extend(b"PK\x03\x04\x14\0");
        octets.extend(&commun);
        octets.extend(nom.as_bytes());
        octets.extend(range);
    }
    let debut = octets.len() as u32;
    octets.extend(&sommaire);
    octets.extend(b"PK\x05\x06\0\0\0\0");
    octets.extend((elements.len() as u16).to_le_bytes());
    octets.extend((elements.len() as u16).to_le_bytes());
    octets.extend((sommaire.len() as u32).to_le_bytes());
    octets.extend(debut.to_le_bytes());
    octets.extend([0, 0]);
    octets
}

/// L'entrée `rang` du sommaire d'un zip fait ici : son nom ne contient pas la signature cherchée.
fn dans_le_sommaire(octets: &mut [u8], rang: usize) -> &mut [u8] {
    let places = octets.windows(4).enumerate();
    let place = places.filter(|(_, o)| o == b"PK\x01\x02").nth(rang);
    let place = place.unwrap().0;
    &mut octets[place..]
}

pub fn changer_la_methode(octets: &mut [u8], rang: usize, methode: u16) {
    dans_le_sommaire(octets, rang)[10..12].copy_from_slice(&methode.to_le_bytes());
}

/// Fait annoncer cette taille, une fois extraite, à l'entrée `rang`.
pub fn annoncer(octets: &mut [u8], rang: usize, taille: u32) {
    dans_le_sommaire(octets, rang)[24..28].copy_from_slice(&taille.to_le_bytes());
}

/// Fait lire à l'entrée `rang` les octets de la première.
pub fn pointer_sur_la_premiere(octets: &mut [u8], rang: usize) {
    dans_le_sommaire(octets, rang)[42..46].copy_from_slice(&[0; 4]);
}
