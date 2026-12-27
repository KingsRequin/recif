//! Le sommaire d'un zip, entrée par entrée (`ZipIterable`) : rien ne reste en mémoire que les
//! entrées montrées, et deux entrées du même nom restent deux.

use std::collections::BTreeMap;
use std::io::Read;
use std::time::SystemTime;

use recif_core::extraction::Mot;
use zip::CompressionMethod;
use zip::extra_fields::ExtraField;
use zip::read::{Config, ZipFile, ZipFileEntry, ZipReadOptions};
use zip::result::ZipError;
use zip::unstable::format::flags::ZipFlags;
use zip::unstable::read::ZipIterable;

use zeroize::Zeroizing;

use super::dates::{du_dos, du_filetime, du_unix};
use super::extraire::{Arret, Entete, Genre, Puits, Secret, copier};
use super::noms::{Page, decoder, en_oem};
use super::{EchecDExtraction, ListeArchive, Recolte};
use crate::Echec;
use crate::source::Source;

const FORMAT: &str = "ZIP";

pub(super) fn lister(source: Source) -> Result<ListeArchive, Echec> {
    let mut archive = ZipIterable::try_new(source, Config::default()).map_err(echec)?;
    let mut recolte = Recolte::default();
    for entree in archive.files().map_err(echec)? {
        let entree = match entree {
            Ok(entree) => entree,
            Err(e) => return recolte.interrompre(FORMAT, echec(e)),
        };
        recolte.ajouter(&nom(&entree), entree.is_dir(), Some(entree.size()));
    }
    Ok(recolte.finir(FORMAT, true))
}

fn nom(entree: &ZipFileEntry<'_>) -> String {
    if entree.flags().matching(ZipFlags::LanguageEncoding) {
        String::from_utf8_lossy(entree.name_raw()).into_owned()
    } else {
        decoder(entree.name_raw(), Page::Oem)
    }
}

/// Pousse le contenu d'un zip dans `puits` : `sommaire` et `corps` lisent le même fichier. Le sommaire se lit deux fois, d'abord
/// pour refuser avant d'écrire ce qui ne se lira pas.
pub(super) fn extraire(
    sommaire: Source,
    mut corps: Source,
    secret: &Secret,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let mut archive = ZipIterable::try_new(sommaire, Config::default()).map_err(|e| refus(&e))?;
    let mut annonces = 0_u64;
    for entree in archive.files().map_err(|e| refus(&e))? {
        let entree = entree.map_err(|e| refus(&e))?;
        if let Some(methode) = methode_inconnue(entree.compression()) {
            return Err(EchecDExtraction::Methode(methode));
        }
        if entree.encrypted() && secret.lire().is_none() {
            return Err(EchecDExtraction::MotDePasse(Mot::Absent));
        }
        annonces = annonces.saturating_add(entree.size());
    }
    puits.annoncer(annonces);

    let secret = octets_du_secret(&mut archive, &mut corps, secret)?;
    let secret = secret.as_ref().map(|secret| &secret[..]);
    pousser(&mut archive, &mut corps, secret, puits).map_err(|echec| match echec {
        // À l'ancienne, un octet abîmé fait aussi refuser le bon.
        EchecDExtraction::MotDePasse(Mot::Faux) if !tout_en_aes(&mut archive, &mut corps) => {
            EchecDExtraction::MotDePasse(Mot::Douteux)
        }
        echec => echec,
    })
}

fn pousser(
    archive: &mut ZipIterable<Source>,
    corps: &mut Source,
    secret: Option<&[u8]>,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let mut etendues = Etendues::default();
    for entree in archive.files().map_err(|e| refus(&e))? {
        let entree = entree.map_err(|e| refus(&e))?;
        let genre = if entree.is_symlink() {
            Genre::Lien
        } else if entree.is_dir() {
            Genre::Dossier
        } else {
            Genre::Fichier
        };
        let nom = nom(&entree);
        let options = ZipReadOptions::new().password(secret);
        let mut lu = (entree.with_reader(corps, options)).map_err(|e| refus(&e))?;
        // L'AES reconnaît un mot de passe faux ; à l'ancienne, un sur 256 passe et rend des octets au hasard.
        let doute = lu.encrypted() && !en_aes(&lu);
        let fin = lu
            .data_start()
            .and_then(|debut| debut.checked_add(lu.compressed_size()));
        let fin = fin.ok_or(EchecDExtraction::Abime)?;
        // Des fichiers qui partagent leurs octets : la bombe qui se recouvre (R1707).
        if lu.compressed_size() > 0 && !etendues.ajouter(lu.header_start(), fin) {
            return Err(EchecDExtraction::Hostile);
        }
        let est_fichier = genre == Genre::Fichier;
        puits.entree(&Entete {
            nom,
            genre,
            modifie: modifie(&lu),
        })?;
        if !est_fichier {
            continue;
        }
        copier(&mut lu, puits).map_err(|arret| {
            let lecture = matches!(arret, Arret::Lecture(_));
            match EchecDExtraction::from(arret) {
                EchecDExtraction::Abime if doute && lecture => {
                    EchecDExtraction::MotDePasse(Mot::Douteux)
                }
                echec => echec,
            }
        })?;
    }
    Ok(())
}

/// Les octets du mot de passe : en UTF-8, ou dans la page de la console si l'archive ne s'ouvre qu'ainsi (un vieux programme, un
/// accent). La même partout : c'est celle qui ouvre les premiers fichiers chiffrés.
fn octets_du_secret(
    archive: &mut ZipIterable<Source>,
    corps: &mut Source,
    secret: &Secret,
) -> Result<Option<Zeroizing<Vec<u8>>>, EchecDExtraction> {
    /// À l'ancienne, un mot de passe faux en ouvre un sur 256 : plusieurs doivent s'ouvrir.
    const ESSAYES: usize = 4;
    let Some(secret) = secret.lire() else {
        return Ok(None);
    };
    let utf8 = Zeroizing::new(secret.as_bytes().to_vec());
    let oem = en_oem(secret).map(Zeroizing::new);
    let Some(oem) = oem.filter(|oem| oem[..] != utf8[..]) else {
        return Ok(Some(utf8));
    };
    let mut ouvre = |octets: &[u8]| -> Result<bool, EchecDExtraction> {
        let entrees = archive.files().map_err(|e| refus(&e))?;
        let chiffrees = entrees.filter(|e| e.as_ref().is_ok_and(|e| e.encrypted()));
        for entree in chiffrees.take(ESSAYES).flatten() {
            let options = ZipReadOptions::new().password(Some(octets));
            if let Err(ZipError::InvalidPassword) = entree.with_reader(corps, options) {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let oem_seul = !ouvre(&utf8)? && ouvre(&oem)?;
    Ok(Some(if oem_seul { oem } else { utf8 }))
}

/// Vrai si tout ce que l'archive chiffre l'est en AES, qui reconnaît le bon mot de passe.
fn tout_en_aes(archive: &mut ZipIterable<Source>, corps: &mut Source) -> bool {
    let Ok(entrees) = archive.files() else {
        return false;
    };
    let mut chiffrees = entrees.filter(|e| e.as_ref().is_ok_and(|e| e.encrypted()));
    chiffrees.all(|entree| {
        // Sans tenir compte du chiffrement, le paquet ouvre tout, sauf l'AES : une entrée fermée ne dit pas son genre.
        let brut = ZipReadOptions::new().ignore_encryption_flag(true);
        let lue = entree.and_then(|entree| entree.with_reader(corps, brut));
        matches!(lue, Err(ZipError::InvalidPassword))
    })
}

fn en_aes<R: Read>(lu: &ZipFile<'_, R>) -> bool {
    let mut champs = lu.extra_data_fields();
    champs.any(|champ| matches!(champ, ExtraField::AeXEncryption(_)))
}

/// Les parties du fichier déjà lues, de leur début à leur fin.
#[derive(Default)]
struct Etendues(BTreeMap<u64, u64>);

impl Etendues {
    /// Faux si cette partie en recouvre une autre.
    fn ajouter(&mut self, debut: u64, fin: u64) -> bool {
        // Elles ne se recouvrent pas : la dernière qui commence avant `fin` est aussi celle qui finit le plus loin.
        let avant = self.0.range(..fin).next_back();
        let libre = avant.is_none_or(|(_, &sa_fin)| sa_fin <= debut);
        self.0.insert(debut, fin);
        libre
    }
}

/// L'heure universelle si l'archive l'a, sinon celle de MS-DOS, dans l'heure du PC.
fn modifie<R: Read>(lu: &ZipFile<'_, R>) -> Option<SystemTime> {
    let universelle = lu.extra_data_fields().find_map(|champ| match champ {
        ExtraField::Ntfs(dates) => du_filetime(dates.mtime()),
        ExtraField::ExtendedTimestamp(dates) => du_unix(dates.mod_time()?.into()),
        _ => None,
    });
    universelle.or_else(|| {
        let date = lu.last_modified()?;
        du_dos(date.datepart(), date.timepart())
    })
}

/// Le nom de la méthode de compression, si elle ne se lit pas ici.
fn methode_inconnue(methode: CompressionMethod) -> Option<String> {
    #[allow(deprecated, reason = "le seul accès au numéro d'une méthode inconnue")]
    let numero = match methode {
        CompressionMethod::Stored | CompressionMethod::Deflated | CompressionMethod::Deflate64 => {
            return None;
        }
        CompressionMethod::Unsupported(numero) => numero,
        autre => return Some(autre.to_string()),
    };
    Some(match numero {
        1 => "Shrink".to_owned(),
        2..=5 => "Reduce".to_owned(),
        6 => "Implode".to_owned(),
        12 => "BZip2".to_owned(),
        14 => "LZMA".to_owned(),
        93 => "Zstandard".to_owned(),
        95 => "XZ".to_owned(),
        98 => "PPMd".to_owned(),
        autre => format!("méthode {autre}"),
    })
}

fn refus(e: &ZipError) -> EchecDExtraction {
    match e {
        ZipError::Io(e) => EchecDExtraction::en_lisant(e),
        ZipError::InvalidPassword => EchecDExtraction::MotDePasse(Mot::Faux),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => {
            EchecDExtraction::MotDePasse(Mot::Absent)
        }
        ZipError::UnsupportedArchive(_) => {
            EchecDExtraction::Methode("zip d'un genre inconnu".to_owned())
        }
        _ => EchecDExtraction::Abime,
    }
}

fn echec(e: ZipError) -> Echec {
    match e {
        // Un zip en plusieurs disques, entre autres : il n'est pas abîmé.
        ZipError::UnsupportedArchive(_) => Echec::SansLecteur,
        _ => Echec::Illisible,
    }
}
