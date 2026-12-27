//! Le sommaire d'un 7z, lu d'un bloc (il est compressé), sa mémoire bornée.

use lzma_rust2::{lzma_get_memory_usage_by_props, lzma2_get_memory_usage};
use sevenz_rust2::{
    Archive, ArchiveEntry, ArchiveReader, Block, Coder, EncoderMethod, EntryDecision, Error,
    Password,
};

use recif_core::extraction::{Borne, Mot};

use super::dates::du_filetime;
use super::extraire::{Arret, Entete, Genre, Puits, Secret, copier, jeter};
use super::{EchecDExtraction, ListeArchive, MEMOIRE_MAX_KIO, Recolte};
use crate::Echec;
use crate::source::Source;

pub(super) fn lister(mut source: Source) -> Result<ListeArchive, Echec> {
    let memoire = MEMOIRE_MAX_KIO as usize;
    let archive = Archive::read_with_memory_limit(&mut source, &Password::empty(), memoire)
        .map_err(|e| match e {
            Error::PasswordRequired | Error::MaybeBadPassword(_) => Echec::Protege,
            Error::MaxMemLimited { .. } => Echec::TropGros,
            _ => Echec::Illisible,
        })?;
    let mut recolte = Recolte::default();
    // Une « anti-entrée » supprime un fichier à l'extraction : elle n'est pas un contenu.
    for entree in archive.files.iter().filter(|e| !e.is_anti_item()) {
        recolte.ajouter(entree.name(), entree.is_directory(), Some(entree.size()));
    }
    Ok(recolte.finir("7z", true))
}

/// Pousse le contenu de `source` dans `puits`, bloc par bloc, les entrées vides à la fin.
pub(super) fn extraire(
    mut source: Source,
    secret: &Secret,
    memoire_kio: u32,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let mot_de_passe = secret.lire().map_or_else(Password::empty, Password::new);
    let memoire = memoire_kio as usize;
    let sommaire = match Archive::read_with_memory_limit(&mut source, &mot_de_passe, memoire) {
        Ok(sommaire) => sommaire,
        Err(e) => {
            // Le mot de passe n'y est pour rien si le sommaire n'en demande pas.
            let sans = Archive::read_with_memory_limit(&mut source, &Password::empty(), memoire);
            return Err(echec(e, matches!(sans, Err(Error::PasswordRequired))));
        }
    };
    let chiffree = (0..sommaire.files.len()).any(|i| sommaire.is_file_encrypted(i));
    if chiffree && secret.lire().is_none() {
        return Err(EchecDExtraction::MotDePasse(Mot::Absent));
    }
    if (sommaire.blocks.iter()).any(|bloc| memoire_du_bloc(bloc) > u64::from(memoire_kio)) {
        return Err(Borne::Memoire.into());
    }
    let utiles = sommaire.files.iter().filter(|e| !e.is_anti_item());
    puits.annoncer(utiles.fold(0, |total, e| total.saturating_add(e.size())));
    let mut archive = ArchiveReader::from_archive(sommaire, source, mot_de_passe);
    // Un seul fil : chacun de plus prendrait son dictionnaire.
    archive.set_thread_count(1);

    let mut arret = None;
    let lue = archive.for_each_entries_with_decision(|entree, contenu| {
        let entete = entete(entree);
        let poussee = if entree.is_anti_item() {
            // Une « anti-entrée » demande d'effacer un fichier.
            jeter(contenu, puits)
        } else {
            let annoncee = puits.entree(&entete).map_err(Arret::Puits);
            annoncee.and_then(|()| match entete.genre {
                Genre::Fichier => copier(contenu, puits),
                _ => jeter(contenu, puits),
            })
        };
        match poussee {
            Ok(()) => Ok(EntryDecision::Continue),
            Err(Arret::Puits(echec)) => {
                arret = Some(echec);
                Ok(EntryDecision::Stop)
            }
            Err(Arret::Lecture(e)) => Err(e.into()),
        }
    });
    if let Some(arret) = arret {
        return Err(arret);
    }
    lue.map_err(|e| echec(e, chiffree))
}

/// La mémoire des décodeurs d'un bloc, en Kio : ils servent ensemble, et le paquet ne borne que chacun. Des propriétés
/// abîmées comptent pour rien : le paquet les refuse.
fn memoire_du_bloc(bloc: &Block) -> u64 {
    /// Ce qu'un autre décodeur prend au plus (BCJ2).
    const AUTRE_KIO: u32 = 1024;
    let memoire = |(rang, codeur): (usize, &Coder)| {
        // Comme le paquet : un dictionnaire n'est jamais plus grand que ce qu'il décode.
        let taille = u32::try_from(bloc.get_unpack_size_at_index(rang)).unwrap_or(u32::MAX);
        match (codeur.encoder_method_id(), codeur.properties()) {
            (EncoderMethod::ID_LZMA, &[props, a, b, c, d, ..]) => {
                let dictionnaire = u32::from_le_bytes([a, b, c, d]).min(taille);
                lzma_get_memory_usage_by_props(dictionnaire, props).unwrap_or(0)
            }
            (EncoderMethod::ID_LZMA2, &[bits @ 0..=40, ..]) => {
                let bits = u32::from(bits);
                let dictionnaire = (2 | u64::from(bits & 1)) << (bits / 2 + 11);
                let dictionnaire = u32::try_from(dictionnaire).unwrap_or(u32::MAX);
                lzma2_get_memory_usage(dictionnaire.min(taille))
            }
            _ => AUTRE_KIO,
        }
    };
    (bloc.coders.iter().enumerate())
        .map(|codeur| u64::from(memoire(codeur)))
        .sum()
}

fn entete(entree: &ArchiveEntry) -> Entete {
    /// `FILE_ATTRIBUTE_REPARSE_POINT` : un lien ou une jonction de Windows.
    const POINT_D_ANALYSE: u32 = 0x400;
    /// Le mode d'Unix est dans la moitié haute, quand ce bit le dit.
    const MODE_UNIX: u32 = 0x8000;
    let attributs = if entree.has_windows_attributes {
        entree.windows_attributes
    } else {
        0
    };
    // Tout ce qui n'est ni un dossier ni un fichier ordinaire.
    let special = attributs & MODE_UNIX != 0 && !matches!(attributs >> 28, 0 | 0x4 | 0x8);
    let genre = if special || attributs & POINT_D_ANALYSE != 0 {
        Genre::Lien
    } else if entree.is_directory() {
        Genre::Dossier
    } else {
        Genre::Fichier
    };
    let modifie = entree
        .has_last_modified_date
        .then(|| entree.last_modified_date.into());
    Entete {
        nom: entree.name().to_owned(),
        genre,
        modifie: modifie.and_then(du_filetime),
    }
}

/// `avec_secret` : ce qui échoue s'est lu avec le mot de passe.
fn echec(e: Error, avec_secret: bool) -> EchecDExtraction {
    match e {
        Error::PasswordRequired => EchecDExtraction::MotDePasse(Mot::Absent),
        Error::MaxMemLimited { .. } => Borne::Memoire.into(),
        Error::UnsupportedCompressionMethod(nom) => EchecDExtraction::Methode(nom),
        Error::Io(e, _) if e.raw_os_error().is_some() => EchecDExtraction::en_lisant(&e),
        // Un mot de passe faux ne se distingue pas de données abîmées.
        _ if avec_secret => EchecDExtraction::MotDePasse(Mot::Douteux),
        Error::Io(e, _) => EchecDExtraction::en_lisant(&e),
        _ => EchecDExtraction::Abime,
    }
}
