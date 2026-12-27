//! Comparer les deux dossiers montrés face à face : les listes déjà lues, ce qu'elles ne montrent pas de ce PC (un fichier caché
//! n'est pas absent), et, la première fois, si ce ne serait pas le même dossier des deux côtés.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use recif_core::apercu::Jeton;
use recif_core::comparaison::{Caches, Difference, comparer};
use recif_core::distant::connus::Parente;
use recif_core::distant::{CheminDistant, LieuDistant, Panne};
use recif_core::entree::Entree;
use recif_distant::Annuaire;
use recif_sys::liste::{ErreurListe, lister_les_tus};

use super::profondeur::{le_meme_dossier, sur_un_partage};
use crate::ailleurs::meme_hote::est_le_meme_chemin;

/// Où sont les deux dossiers.
pub enum Endroits {
    Ici([PathBuf; 2]),
    /// L'un est chez un hôte ; voici celui de ce PC.
    UnSeulIci(PathBuf),
    LaBas([LieuDistant; 2], Parente),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distincts {
    Oui,
    /// C'est le même dossier.
    Non,
    /// Rien ne le dit.
    SansPreuve,
}

impl Endroits {
    /// Joint les hôtes s'il le faut : un lien peut mener de l'un à l'autre.
    pub fn distincts(&self, annuaire: &dyn Annuaire, jeton: &Jeton) -> Distincts {
        match self {
            Self::Ici(racines) => match le_meme_dossier(racines) {
                Some(true) => Distincts::Non,
                Some(false) => Distincts::Oui,
                None => Distincts::SansPreuve,
            },
            // Un partage peut être servi par cet hôte.
            Self::UnSeulIci(dossier) => match est_un_partage(dossier) {
                true => Distincts::SansPreuve,
                false => Distincts::Oui,
            },
            Self::LaBas(_, Parente::Autre) => Distincts::Oui,
            // Deux chemins différents n'y changent rien : un compte peut être enfermé dans son dossier (R2731).
            Self::LaBas(_, Parente::Inconnue) => Distincts::SansPreuve,
            Self::LaBas(lieux, Parente::Meme) => {
                let [un, deux] = lieux;
                let meme = match est_le_meme_chemin(&un.hote, &un.chemin, &deux.chemin) {
                    true => Ok(true),
                    false => menent_au_meme(lieux, annuaire, jeton),
                };
                match meme {
                    Ok(true) => Distincts::Non,
                    Ok(false) => Distincts::Oui,
                    Err(_) => Distincts::SansPreuve,
                }
            }
        }
    }
}

fn menent_au_meme(
    [un, deux]: &[LieuDistant; 2],
    annuaire: &dyn Annuaire,
    jeton: &Jeton,
) -> Result<bool, Panne> {
    let reel = |lieu: &LieuDistant| -> Result<CheminDistant, Panne> {
        let mut session = annuaire.ouvrir(&lieu.hote, jeton)?;
        session.chemin_reel(&lieu.chemin, jeton)
    };
    Ok(est_le_meme_chemin(&un.hote, &reel(un)?, &reel(deux)?))
}

/// Même par la lettre qu'il a reçue.
fn est_un_partage(dossier: &Path) -> bool {
    sur_un_partage(dossier) || fs::canonicalize(dossier).is_ok_and(|reel| sur_un_partage(&reel))
}

/// Un côté : ce qu'en a lu son panneau, et son dossier s'il est de ce PC.
pub struct CoteLu {
    pub entrees: Vec<Entree>,
    pub ici: Option<PathBuf>,
}

impl CoteLu {
    /// Ajoute ce que la liste de ce PC tait : les éléments cachés, si elle ne les montre pas, et ceux que Windows protège.
    fn completer(&mut self, voir_caches: bool) -> Result<(), ErreurListe> {
        let Some(dossier) = &self.ici else {
            return Ok(());
        };
        let tus = lister_les_tus(dossier, voir_caches)?;
        // L'un d'eux a pu se cacher depuis que la liste s'est lue.
        let lus: HashSet<&OsStr> = self.entrees.iter().map(|e| &*e.nom).collect();
        let tus: Vec<_> = (tus.into_iter())
            .filter(|tu| !lus.contains(&*tu.nom))
            .collect();
        self.entrees.extend(tus);
        Ok(())
    }
}

/// Ce qui n'est pas pareil, par son nom.
type ParNom = Vec<(OsString, Difference)>;

/// Compare ces deux côtés : ce qui n'est pas pareil de chacun, et combien sont cachés. `Err` : les éléments cachés de l'un ne se lisent pas, et passeraient pour absents.
pub fn comparer_face_a_face(
    mut cotes: [CoteLu; 2],
    voir_caches: bool,
) -> Result<([ParNom; 2], Caches), ErreurListe> {
    for cote in &mut cotes {
        cote.completer(voir_caches)?;
    }
    let [un, deux] = cotes.map(|cote| cote.entrees);
    let (d_un, de_deux) = comparer(&un, &deux);
    let caches = match voir_caches {
        true => Caches::default(),
        false => Caches::de([(&un, &d_un), (&deux, &de_deux)]),
    };
    Ok(([par_nom(un, d_un), par_nom(deux, de_deux)], caches))
}

/// Les `differences` des `entrees`, dans le même ordre, par leur nom.
fn par_nom(entrees: Vec<Entree>, differences: Vec<Difference>) -> ParNom {
    let nommees = entrees.into_iter().map(|e| e.nom).zip(differences);
    let marquees = nommees.filter(|(_, difference)| *difference != Difference::Aucune);
    marquees.collect()
}
