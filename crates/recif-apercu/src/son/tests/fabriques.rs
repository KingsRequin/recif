//! Les sons d'essai, faits octet par octet.

use std::fs;

use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::image::tests::fabriques::media;

/// `n` échantillons d'un la à 8 kHz.
pub(super) fn sinus(n: u32) -> Vec<i16> {
    (0..n)
        .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / 8000.0).sin() * 30_000.0) as i16)
        .collect()
}

/// Un WAV mono, 16 bits, 8 kHz.
pub(super) fn wav(echantillons: &[i16]) -> Vec<u8> {
    wav_annonce(echantillons, 2 * echantillons.len() as u32)
}

/// [`wav`], dont l'en-tête annonce `octets` octets de son.
pub(super) fn wav_annonce(echantillons: &[i16], octets: u32) -> Vec<u8> {
    let mut wav = b"RIFF".to_vec();
    wav.extend(octets.saturating_add(36).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16_000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(octets.to_le_bytes());
    wav.extend(echantillons.iter().flat_map(|e| e.to_le_bytes()));
    wav
}

/// Le son de `chanson.mp3`, sans ses étiquettes.
pub(super) fn mp3_nu() -> Vec<u8> {
    let octets = fs::read(media("chanson.mp3")).unwrap();
    let longueur = octets[6..10]
        .iter()
        .fold(0, |n, &o| n << 7 | usize::from(o));
    octets[10 + longueur..].to_vec()
}

/// Des étiquettes ID3v2.3 de ces cadres.
pub(super) fn id3v2(cadres: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut corps = Vec::new();
    for (nom, contenu) in cadres {
        corps.extend(nom.as_bytes());
        corps.extend((contenu.len() as u32).to_be_bytes());
        corps.extend([0, 0]);
        corps.extend(contenu);
    }
    let mut tout = b"ID3\x03\0\0".to_vec();
    tout.extend([21, 14, 7, 0].map(|d| (corps.len() >> d & 0x7F) as u8));
    tout.extend(corps);
    tout
}

/// Un texte de cadre ID3v2 en Latin-1.
pub(super) fn latin1(texte: &str) -> Vec<u8> {
    std::iter::once(0).chain(octets_latin1(texte)).collect()
}

/// Un texte de cadre ID3v2 en UTF-16, avec sa marque.
pub(super) fn utf16(texte: &str) -> Vec<u8> {
    let unites = std::iter::once(0xFEFF).chain(texte.encode_utf16());
    std::iter::once(1)
        .chain(unites.flat_map(u16::to_le_bytes))
        .collect()
}

fn octets_latin1(texte: &str) -> impl Iterator<Item = u8> {
    texte.chars().map(|c| u8::try_from(u32::from(c)).unwrap())
}

/// Une image de cadre ID3v2, du genre `genre` (3 : le devant de la pochette).
pub(super) fn image(genre: u8, octets: &[u8]) -> Vec<u8> {
    [b"\0image/png\0".as_slice(), &[genre, 0], octets].concat()
}

/// Des étiquettes ID3v1.
pub(super) fn id3v1(titre: &str, artiste: &str, album: &str, annee: &str) -> Vec<u8> {
    let mut tout = b"TAG".to_vec();
    for (texte, place) in [(titre, 30), (artiste, 30), (album, 30), (annee, 4)] {
        let fin = tout.len() + place;
        tout.extend(octets_latin1(texte).take(place));
        tout.resize(fin, 0);
    }
    tout.resize(127, 0);
    tout.push(255);
    tout
}

/// Un paquet AAC du milieu de `son-seul.mp4` (LC, 44 100 Hz, mono).
pub(super) fn paquet_aac() -> Vec<u8> {
    let fichier = fs::File::open(media("son-seul.mp4")).unwrap();
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            MediaSourceStream::new(Box::new(fichier), Default::default()),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .unwrap();
    std::iter::from_fn(|| format.next_packet().unwrap())
        .nth(20)
        .unwrap()
        .data
        .to_vec()
}

/// Un paquet AAC et son en-tête ADTS.
pub(super) fn adts(paquet: &[u8]) -> Vec<u8> {
    let longueur = paquet.len() + 7;
    let tete = [
        0xFF,
        0xF1,
        0x50,
        0x40 | (longueur >> 11) as u8,
        (longueur >> 3) as u8,
        (longueur << 5) as u8 | 0x1F,
        0xFC,
    ];
    [&tete, paquet].concat()
}

/// Un Opus en Ogg : ses deux pages d'en-tête et une page de son.
pub(super) fn opus() -> Vec<u8> {
    let tete = b"OpusHead\x01\x01\0\0\x80\xBB\0\0\0\0\0";
    let commentaires = b"OpusTags\0\0\0\0\0\0\0\0";
    [
        page_ogg(2, 0, 0, tete),
        page_ogg(0, 0, 1, commentaires),
        page_ogg(4, 960, 2, &[0xF8, 0xFF, 0xFE]),
    ]
    .concat()
}

fn page_ogg(genre: u8, position: u64, numero: u32, paquet: &[u8]) -> Vec<u8> {
    let mut page = b"OggS\0".to_vec();
    page.push(genre);
    page.extend(position.to_le_bytes());
    page.extend(1u32.to_le_bytes());
    page.extend(numero.to_le_bytes());
    page.extend([0; 4]);
    page.extend([1, paquet.len() as u8]);
    page.extend(paquet);
    let somme = page.iter().fold(0u32, |somme, &octet| {
        (0..8).fold(somme ^ u32::from(octet) << 24, |s, _| {
            s << 1 ^ if s >> 31 == 1 { 0x04C1_1DB7 } else { 0 }
        })
    });
    page[22..26].copy_from_slice(&somme.to_le_bytes());
    page
}
