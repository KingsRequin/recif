//! Les volumes d'une archive RAR découpée, reconnus à leur nom : « x.part1.rar », « x.part2.rar »…, ou à l'ancienne
//! « x.rar », « x.r00 », « x.r01 »… UnRAR trouve seul les suivants, à condition d'ouvrir le premier. Une archive entière peut
//! porter un tel nom : son en-tête le dit.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::chemin::CleDeChemin;

/// Ce que dit le nom d'un volume. « x.rar » est aussi celui d'une archive entière.
struct Volume {
    est_le_premier: bool,
    /// Les noms que peut porter le premier, le plus probable d'abord ; le dernier est le même pour toute la série.
    premiers: Vec<String>,
}

/// Vrai pour « x.r00 » et les suivants, dont l'extension seule ne dit pas que c'est une archive.
pub fn est_un_ancien_volume(nom: &OsStr) -> bool {
    let extension = nom.to_str().and_then(|nom| nom.rsplit_once('.'));
    extension.is_some_and(|(debut, fin)| !debut.is_empty() && est_une_ancienne_extension(fin))
}

/// Où chercher le premier volume de l'archive dont `volume` est un volume suivant. Vide si ce n'en est pas un.
pub fn premiers(volume: &Path) -> Vec<PathBuf> {
    match lire(volume) {
        Some(lu) if !lu.est_le_premier => {
            let premiers = lu.premiers.iter();
            premiers.map(|nom| volume.with_file_name(nom)).collect()
        }
        _ => Vec::new(),
    }
}

/// Où est le volume qui suit `volume`, si son nom est celui d'un volume. Celui de « x.rar » est « x.r00 », même si l'archive est
/// entière : voir [`est_entiere`].
pub fn suivant(volume: &Path) -> Option<PathBuf> {
    let (debut, extension) = volume.file_name()?.to_str()?.rsplit_once('.')?;
    let nom = if est_une_ancienne_extension(extension) {
        let lettre = extension.chars().next()?;
        let rang: u32 = extension[1..].parse().ok()?;
        match (rang, lettre) {
            (0..99, _) => format!("{debut}.{lettre}{:02}", rang + 1),
            (_, 'r') => format!("{debut}.s00"),
            (_, 'R') => format!("{debut}.S00"),
            _ => return None,
        }
    } else if extension.eq_ignore_ascii_case("rar") {
        let coupe = debut.rsplit_once('.');
        let numerote = coupe.and_then(|(base, morceau)| Some((base, morceau, numero(morceau)?)));
        match numerote {
            Some((base, morceau, numero)) => {
                let (part, chiffres) = (&morceau[..4], numero.len());
                let rang = numero.parse::<u32>().ok()?.checked_add(1)?;
                format!("{base}.{part}{rang:0chiffres$}.{extension}")
            }
            None => format!("{debut}.r00"),
        }
    } else {
        return None;
    };
    Some(volume.with_file_name(nom))
}

/// Assez du début d'un fichier pour [`est_entiere`].
pub const DEBUT: usize = 128;

/// Vrai si l'archive RAR qui commence par `debut` dit dans son en-tête qu'elle n'est pas un volume.
/// Chiffrée jusqu'aux noms en RAR 5, abîmée ou d'un autre format, elle ne le prouve pas.
pub fn est_entiere(debut: &[u8]) -> bool {
    est_un_volume(debut) == Some(false)
}

fn est_un_volume(debut: &[u8]) -> Option<bool> {
    const VOLUME: u64 = 1;
    if let Some(entete) = debut.strip_prefix(b"Rar!\x1a\x07\0") {
        // Somme (2), genre, drapeaux (2).
        let &[_, _, 0x73, drapeaux, ..] = entete else {
            return None;
        };
        return Some(u64::from(drapeaux) & VOLUME != 0);
    }
    let entete = debut.strip_prefix(b"Rar!\x1a\x07\x01\0")?;
    let mut reste = entete.get(4..)?;
    let _taille = nombre(&mut reste)?;
    if nombre(&mut reste)? != 1 {
        return None;
    }
    // Les tailles facultatives des données en plus : une par drapeau.
    let drapeaux = nombre(&mut reste)?;
    for facultative in [1, 2] {
        if drapeaux & facultative != 0 {
            nombre(&mut reste)?;
        }
    }
    Some(nombre(&mut reste)? & VOLUME != 0)
}

/// Un nombre de longueur variable de RAR 5 : sept bits par octet, les plus faibles d'abord.
fn nombre(reste: &mut &[u8]) -> Option<u64> {
    let mut lu = 0;
    for rang in 0..10 {
        let (&octet, suite) = reste.split_first()?;
        *reste = suite;
        lu |= u64::from(octet & 0x7f) << (7 * rang);
        if octet & 0x80 == 0 {
            return Some(lu);
        }
    }
    None
}

/// `archives`, dans leur ordre, avec un seul volume de chaque archive découpée : le premier s'il en est. Celles qui sont
/// `entieres` restent toutes, quel que soit leur nom.
pub fn reunir(archives: Vec<PathBuf>, entieres: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let lire = |archive: &Path| lire(archive).filter(|_| !entieres(archive));
    let serie = |archive: &Path, lu: &Volume| {
        let commun = lu.premiers.last().map_or(OsStr::new(""), OsStr::new);
        CleDeChemin::de(archive.with_file_name(commun))
    };
    let mut prises: HashSet<CleDeChemin> = (archives.iter())
        .filter_map(|archive| {
            let lu = lire(archive).filter(|lu| lu.est_le_premier)?;
            Some(serie(archive, &lu))
        })
        .collect();
    let mut gardees = archives;
    gardees.retain(|archive| match lire(archive) {
        Some(lu) if !lu.est_le_premier => prises.insert(serie(archive, &lu)),
        _ => true,
    });
    gardees
}

/// Le numéro d'un volume, dans « part01 ».
pub(super) fn numero(morceau: &str) -> Option<&str> {
    let (part, numero) = morceau.split_at_checked(4)?;
    let chiffres = !numero.is_empty() && numero.bytes().all(|o| o.is_ascii_digit());
    (part.eq_ignore_ascii_case("part") && chiffres).then_some(numero)
}

fn lire(archive: &Path) -> Option<Volume> {
    let nom = archive.file_name()?.to_str()?;
    let (debut, extension) = nom
        .rsplit_once('.')
        .filter(|(debut, _)| !debut.is_empty())?;
    if est_une_ancienne_extension(extension) {
        return Some(Volume {
            est_le_premier: false,
            premiers: vec![format!("{debut}.rar")],
        });
    }
    if !extension.eq_ignore_ascii_case("rar") {
        return None;
    }
    let coupe = debut.rsplit_once('.').filter(|(base, _)| !base.is_empty());
    let numerote = coupe.and_then(|(base, morceau)| Some((base, morceau, numero(morceau)?)));
    let Some((base, morceau, numero)) = numerote else {
        return Some(Volume {
            est_le_premier: true,
            premiers: vec![nom.to_owned()],
        });
    };
    let part = &morceau[..4];
    // De « part10 », le premier est « part01 », ou « part1 ».
    let premiers = (1..=numero.len()).rev();
    Some(Volume {
        est_le_premier: numero.trim_start_matches('0') == "1",
        premiers: premiers
            .map(|chiffres| format!("{base}.{part}{:0chiffres$}.{extension}", 1))
            .collect(),
    })
}

/// « r00 » à « r99 », puis « s00 »…
fn est_une_ancienne_extension(extension: &str) -> bool {
    matches!(extension.as_bytes(), [b'r' | b'R' | b's' | b'S', dizaine, unite]
        if dizaine.is_ascii_digit() && unite.is_ascii_digit())
}
