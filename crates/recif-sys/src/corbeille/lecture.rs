//! Lire une corbeille par ses fiches.
//!
//! Windows écrit la fiche avant ou après le contenu, et un autre programme peut jeter ou restaurer
//! pendant la lecture. Un élément dont une moitié manque se relit donc à la fin, avant d'être compté.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, DirEntry, File, Metadata};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use recif_core::chemin::CleDeChemin;
use recif_core::corbeille::{Defaut, Fiche, Jete, nom_de_la_fiche, nom_du_contenu};
use recif_core::entree::attr;

use super::{Racine, shell};
use crate::erreurs::dit_introuvable;
use crate::liste::chemin_etendu;

/// Le nombre d'éléments d'un lot plein.
const LOT: usize = 200;

/// Les contenus de la corbeille que rien ne décrit : leur nombre se dit, rien ne s'y fait (R1415).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Orphelins {
    /// Sans fiche : Windows ne les montre pas non plus.
    pub sans_fiche: usize,
    /// Leur fiche est là, mais ne se lit pas, même par le shell.
    pub illisibles: usize,
}

/// Lit la corbeille `racine` et remet ses éléments par lots de 200, dans l'ordre de ses fiches (celui de
/// leurs noms sur NTFS) ; ceux qu'il a fallu relire viennent après. `lot` rend faux pour arrêter : rien
/// n'arrive plus, et aucun orphelin n'est compté. Une fiche sans contenu (Windows en laisse après une
/// restauration) est ignorée. Une erreur si le dossier ne se liste pas ou plus.
pub fn lire(racine: &Racine, lot: impl FnMut(Vec<Jete>) -> bool) -> io::Result<Orphelins> {
    lire_avec(&racine.dossier, lot, shell::demander)
}

/// [`lire`], `au_shell` donné : ce que le shell dit d'un contenu dont la version de fiche est inconnue.
pub(super) fn lire_avec(
    dossier: &Path,
    mut lot: impl FnMut(Vec<Jete>) -> bool,
    au_shell: impl Fn(&Path) -> Option<Fiche>,
) -> io::Result<Orphelins> {
    let (fiches, mut contenus) = lister(dossier)?;
    let mut en_cours = Vec::with_capacity(LOT);
    // Faux quand `lot` arrête.
    let mut remettre = |jete: Option<Jete>| {
        en_cours.extend(jete);
        en_cours.len() < LOT || lot(std::mem::replace(&mut en_cours, Vec::with_capacity(LOT)))
    };

    let mut a_relire = Vec::new();
    for fiche in fiches {
        let Some(contenu) = contenus.remove(&CleDeChemin::de(&fiche)) else {
            a_relire.push((fiche, None));
            continue;
        };
        let jete = match lire_la_fiche(&dossier.join(&fiche)) {
            Ok(lue) => Some(Jete::nouveau(contenu.chemin, contenu.est_dossier, lue)),
            Err(_) => {
                a_relire.push((fiche, Some(contenu)));
                None
            }
        };
        if !remettre(jete) {
            return Ok(Orphelins::default());
        }
    }

    // Les contenus restants n'avaient pas de fiche.
    let restants = contenus.into_values().filter_map(|contenu| {
        let fiche = nom_de_la_fiche(contenu.chemin.file_name()?)?;
        Some((fiche, Some(contenu)))
    });
    a_relire.extend(restants);
    a_relire.sort_by(|(une, _), (autre, _)| une.cmp(autre));
    let douteuse = !a_relire.is_empty();
    let mut orphelins = Orphelins::default();
    for (fiche, contenu) in a_relire {
        let Some(contenu) = contenu.or_else(|| Contenu::arrive_depuis(dossier, &fiche)) else {
            continue;
        };
        let jete = match lire_la_fiche(&dossier.join(fiche)) {
            Ok(lue) => Some(lue),
            Err(Echec::VersionInconnue) => au_shell(&contenu.chemin),
            Err(Echec::Absente) => {
                // Parti avec sa fiche, il n'est plus dans la corbeille.
                orphelins.sans_fiche += usize::from(contenu.est_la());
                continue;
            }
            Err(Echec::Illisible) => None,
        };
        let jete = jete.map(|lue| Jete::nouveau(contenu.chemin.clone(), contenu.est_dossier, lue));
        orphelins.illisibles += usize::from(jete.is_none() && contenu.est_la());
        if !remettre(jete) {
            return Ok(Orphelins::default());
        }
    }
    if !en_cours.is_empty() && !lot(en_cours) {
        return Ok(Orphelins::default());
    }
    if douteuse {
        // Un disque débranché dit ses éléments absents : son dossier, lui, ne se liste plus.
        fs::read_dir(dossier)?.next().transpose()?;
    }
    Ok(orphelins)
}

/// Le contenu `$R…` d'un élément.
struct Contenu {
    chemin: PathBuf,
    est_dossier: bool,
}

impl Contenu {
    /// Une jonction ou un lien vers un dossier est un dossier, comme dans une liste ; rien n'est suivi.
    fn nouveau(chemin: PathBuf, lu: io::Result<Metadata>) -> Self {
        let est_dossier = lu.is_ok_and(|lu| lu.file_attributes() & attr::DOSSIER != 0);
        Self {
            chemin,
            est_dossier,
        }
    }

    /// Celui de `fiche`, absent quand le dossier a été listé, s'il est arrivé depuis.
    fn arrive_depuis(dossier: &Path, fiche: &OsString) -> Option<Self> {
        let chemin = dossier.join(nom_du_contenu(fiche)?);
        let lu = fs::symlink_metadata(chemin_etendu(&chemin));
        lu.is_ok().then(|| Self::nouveau(chemin, lu))
    }

    fn est_la(&self) -> bool {
        !fs::symlink_metadata(chemin_etendu(&self.chemin)).is_err_and(|e| dit_introuvable(&e))
    }
}

/// Les noms des fiches, dans l'ordre du dossier, et les contenus rangés par le nom de leur fiche, sans
/// casse. Le reste (`desktop.ini`) est ignoré.
fn lister(dossier: &Path) -> io::Result<(Vec<OsString>, HashMap<CleDeChemin, Contenu>)> {
    let mut fiches = Vec::new();
    let mut contenus = HashMap::new();
    for element in fs::read_dir(dossier)? {
        let element: DirEntry = element?;
        let nom = element.file_name();
        if let Some(fiche) = nom_de_la_fiche(&nom) {
            // Ses attributs viennent avec son nom, sans autre lecture.
            let contenu = Contenu::nouveau(element.path(), element.metadata());
            contenus.insert(CleDeChemin::de(fiche), contenu);
        } else if nom_du_contenu(&nom).is_some() {
            fiches.push(nom);
        }
    }
    Ok((fiches, contenus))
}

/// Pourquoi une fiche n'a rien donné.
enum Echec {
    Absente,
    VersionInconnue,
    Illisible,
}

fn lire_la_fiche(chemin: &Path) -> Result<Fiche, Echec> {
    let mut octets = Vec::new();
    // Bornée : un fichier énorme à ce nom ne remplit pas la mémoire.
    let lus = File::open(chemin_etendu(chemin))
        .and_then(|fiche| (fiche.take(Fiche::TAILLE_MAX as u64)).read_to_end(&mut octets));
    match lus {
        Err(e) if dit_introuvable(&e) => Err(Echec::Absente),
        Err(_) => Err(Echec::Illisible),
        Ok(_) => Fiche::lire(&octets).map_err(|defaut| match defaut {
            Defaut::VersionInconnue => Echec::VersionInconnue,
            Defaut::Abimee => Echec::Illisible,
        }),
    }
}
