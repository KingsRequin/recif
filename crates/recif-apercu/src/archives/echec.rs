//! Pourquoi une archive ne s'est pas extraite, en une phrase qui n'accuse pas à tort.

use std::fmt;
use std::io;

use recif_core::extraction::{Borne, Mot, Refus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EchecDExtraction {
    /// Il en faut un, ou celui donné ne convient pas.
    MotDePasse(Mot),
    /// Un chemin qui sort de son dossier, ou des fichiers qui se recouvrent : l'archive est refusée en entier (R1708).
    Hostile,
    TropGros(Borne),
    /// Le disque s'est rempli.
    Plein,
    Abime,
    Arrete,
    /// Ce que Récif ne sait pas lire, par son nom.
    Methode(String),
    /// La suite de l'archive est dans un fichier absent.
    VolumeManquant,
    /// Windows a refusé de lire l'archive ou d'écrire un fichier.
    Disque(io::ErrorKind),
}

impl EchecDExtraction {
    /// Une erreur du système en écrivant.
    pub(super) fn en_ecrivant(e: &io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::Plein,
            autre => Self::Disque(autre),
        }
    }

    /// Une erreur d'un lecteur : celle du système si c'en est une, sinon le contenu ne se décode pas.
    pub(super) fn en_lisant(e: &io::Error) -> Self {
        match e.kind() {
            autre if e.raw_os_error().is_some() => Self::Disque(autre),
            io::ErrorKind::OutOfMemory => Self::TropGros(Borne::Memoire),
            _ => Self::Abime,
        }
    }
}

impl From<Borne> for EchecDExtraction {
    fn from(borne: Borne) -> Self {
        Self::TropGros(borne)
    }
}

impl From<Refus> for EchecDExtraction {
    fn from(refus: Refus) -> Self {
        match refus {
            Refus::Sortant | Refus::Absolu => Self::Hostile,
            Refus::TropProfond => Self::TropGros(Borne::Profondeur),
        }
    }
}

impl fmt::Display for EchecDExtraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MotDePasse(mot) => {
                (mot.refus()).unwrap_or("Cette archive demande un mot de passe.")
            }
            Self::Hostile => "Cette archive a l'air faite pour nuire : rien n'en a été extrait.",
            Self::TropGros(Borne::Place) | Self::Plein => {
                "Il n'y a pas assez de place sur le disque."
            }
            Self::TropGros(Borne::Entrees) => "Cette archive contient trop d'éléments.",
            Self::TropGros(Borne::Profondeur) => {
                "Cette archive emboîte trop de dossiers les uns dans les autres."
            }
            Self::TropGros(Borne::Taux) => {
                "Le contenu de cette archive est démesuré pour sa taille."
            }
            Self::TropGros(Borne::Memoire) => "Cette archive demande trop de mémoire.",
            Self::TropGros(Borne::FluxCaches) => {
                "Cette archive range trop de données cachées à côté de ses fichiers."
            }
            Self::Abime => "Cette archive est abîmée.",
            Self::Arrete => "L'extraction a été arrêtée.",
            Self::Methode(nom) => {
                return write!(f, "Récif ne sait pas extraire cette archive : {nom}.");
            }
            Self::VolumeManquant => "Il manque un autre morceau de cette archive.",
            Self::Disque(_) => "Windows a refusé de lire l'archive ou d'écrire un fichier.",
        })
    }
}
