//! Ce que le protocole dit d'un élément.

use super::lecteur::Lecteur;
use super::{Illisible, nombre};
use crate::distant::{Etat, Genre};

/// L'état d'un élément, tel qu'il voyage ; `None` : pas dit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attributs {
    pub taille: Option<u64>,
    /// Le compte, puis le groupe.
    pub proprietaires: Option<(u32, u32)>,
    /// Le genre et les droits, comme `st_mode`.
    pub mode: Option<u32>,
    /// Le dernier accès, puis la dernière modification, en secondes Unix : sans signe, donc justes jusqu'en 2106.
    pub dates: Option<(u32, u32)>,
}

const AVEC_TAILLE: u32 = 0x1;
const AVEC_PROPRIETAIRES: u32 = 0x2;
const AVEC_MODE: u32 = 0x4;
const AVEC_DATES: u32 = 0x8;
const AVEC_AUTRES: u32 = 0x8000_0000;

impl Attributs {
    pub fn etat(&self) -> Etat {
        let genre = match self.mode.map(|mode| mode & 0o170_000) {
            None | Some(0) => Genre::Illisible,
            Some(0o040_000) => Genre::Dossier,
            Some(0o100_000) => Genre::Fichier,
            Some(0o120_000) => Genre::Lien,
            Some(_) => Genre::Special,
        };
        Etat {
            genre,
            taille: self.taille.unwrap_or_default(),
            modifie: self.dates.map(|(_, modifie)| i64::from(modifie)),
            droits: self.mode.map(|mode| mode & 0o7777),
            proprietaire: self.proprietaires.map(|(compte, _)| compte),
            groupe: self.proprietaires.map(|(_, groupe)| groupe),
        }
    }

    pub(super) fn ecrire(&self, corps: &mut Vec<u8>) {
        let marques = [
            (self.taille.is_some(), AVEC_TAILLE),
            (self.proprietaires.is_some(), AVEC_PROPRIETAIRES),
            (self.mode.is_some(), AVEC_MODE),
            (self.dates.is_some(), AVEC_DATES),
        ];
        let presents = marques.into_iter().filter(|(present, _)| *present);
        nombre(corps, presents.map(|(_, marque)| marque).sum());
        if let Some(taille) = self.taille {
            corps.extend(taille.to_be_bytes());
        }
        let paires = |paire: Option<(u32, u32)>| paire.into_iter().flat_map(|(a, b)| [a, b]);
        let suite = paires(self.proprietaires)
            .chain(self.mode)
            .chain(paires(self.dates));
        suite.for_each(|n| nombre(corps, n));
    }
}

impl Lecteur<'_> {
    pub fn attributs(&mut self) -> Result<Attributs, Illisible> {
        let marques = self.nombre()?;
        let connues = AVEC_TAILLE | AVEC_PROPRIETAIRES | AVEC_MODE | AVEC_DATES | AVEC_AUTRES;
        // La place d'un champ inconnu ne se devine pas : la suite se lirait de travers.
        if marques & !connues != 0 {
            return Err(Illisible);
        }
        let porte = |marque| marques & marque != 0;
        let mut attributs = Attributs::default();
        if porte(AVEC_TAILLE) {
            attributs.taille = Some(self.grand()?);
        }
        if porte(AVEC_PROPRIETAIRES) {
            attributs.proprietaires = Some((self.nombre()?, self.nombre()?));
        }
        if porte(AVEC_MODE) {
            attributs.mode = Some(self.nombre()?);
        }
        if porte(AVEC_DATES) {
            attributs.dates = Some((self.nombre()?, self.nombre()?));
        }
        if porte(AVEC_AUTRES) {
            for _ in 0..self.nombre()? {
                self.texte()?;
                self.texte()?;
            }
        }
        Ok(attributs)
    }
}
