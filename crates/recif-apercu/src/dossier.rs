//! La fiche d'un dossier (R283) : ses enfants directs comptés, ses premières images et vidéos, et
//! la taille de son arbre, bornée. Rien ne s'ouvre que les dossiers eux-mêmes : tout vient de
//! leur liste. Une jonction ou un lien compte, mais ne se suit pas ; un dossier resté dans le
//! nuage ne se lit pas, Windows irait en chercher la liste.

use std::cmp::Ordering;
use std::fs::{self, Metadata};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use recif_core::apercu::Jeton;
use recif_core::entree::attr;
use recif_core::famille::{Famille, famille_de};
use recif_core::tri::comparer_naturel;

use crate::Echec;

/// Les éléments de l'arbre comptés au plus pour la taille.
pub const BORNE_DOSSIER: usize = 20_000;
/// Les vignettes d'un dossier, au plus.
pub const VIGNETTES_DOSSIER: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FicheDossier {
    /// Les enfants directs, comme la liste les montre (les cachés seulement avec `voir_caches`).
    pub dossiers: u64,
    pub fichiers: u64,
    /// La taille des fichiers de tout l'arbre, cachés compris ; `None` pas encore calculée, ou
    /// au-delà de la borne.
    pub taille: Option<u64>,
    pub borne_atteinte: bool,
    /// Une partie de l'arbre n'a pas pu se lire : la taille est un minimum.
    pub partielle: bool,
    /// Les premières images et vidéos du dossier, dans l'ordre naturel.
    pub a_montrer: Vec<PathBuf>,
}

/// Les enfants directs de `chemin` seuls : leur compte et les premières images, sans la taille.
pub fn enfants(chemin: &Path, voir_caches: bool, jeton: &Jeton) -> Result<FicheDossier, Echec> {
    lire_la_racine(chemin, voir_caches, jeton, |_, _| ())
}

/// La fiche entière de `chemin` : [`enfants`], et la taille de l'arbre s'il a `borne` éléments au
/// plus. Un sous-dossier qui ne se lit pas laisse la taille `partielle`.
pub fn parcourir(
    chemin: &Path,
    voir_caches: bool,
    borne: usize,
    jeton: &Jeton,
) -> Result<FicheDossier, Echec> {
    let mut arbre = Arbre::new(borne);
    let mut fiche = lire_la_racine(chemin, voir_caches, jeton, |chemin, meta| {
        arbre.compter(chemin, meta);
    })?;
    arbre.partiel |= fiche.partielle;
    while !arbre.depasse()
        && let Some(dossier) = arbre.a_visiter.pop()
    {
        let lu = visiter(&dossier, jeton, |entree, meta| {
            arbre.compter(|| entree.path(), meta);
            !arbre.depasse()
        });
        match lu {
            Ok(entier) => arbre.partiel |= !entier,
            Err(Echec::Annule) => return Err(Echec::Annule),
            Err(_) => arbre.partiel = true,
        }
    }
    fiche.borne_atteinte = arbre.depasse();
    fiche.taille = (!fiche.borne_atteinte).then_some(arbre.octets);
    fiche.partielle = arbre.partiel;
    Ok(fiche)
}

/// Compte les enfants directs de `chemin` et retient ses premières images ; `chaque` les voit
/// tous, cachés compris.
fn lire_la_racine(
    chemin: &Path,
    voir_caches: bool,
    jeton: &Jeton,
    mut chaque: impl FnMut(&dyn Fn() -> PathBuf, &Metadata),
) -> Result<FicheDossier, Echec> {
    let mut fiche = FicheDossier::default();
    let mut premiers = Premiers::default();
    let entier = visiter(chemin, jeton, |entree, meta| {
        chaque(&|| entree.path(), meta);
        let attributs = meta.file_attributes();
        if !attr::est_montre(attributs, voir_caches) {
            return true;
        }
        if attributs & attr::DOSSIER != 0 {
            fiche.dossiers += 1;
            return true;
        }
        fiche.fichiers += 1;
        if !attr::dans_le_nuage(attributs) {
            premiers.proposer(entree.file_name().to_string_lossy().into_owned(), || {
                entree.path()
            });
        }
        true
    })?;
    fiche.partielle = !entier;
    fiche.a_montrer = premiers.0.into_iter().map(|(_, chemin)| chemin).collect();
    Ok(fiche)
}

/// Donne à `chaque` les éléments de `dossier`, jusqu'à ce qu'il rende faux ; rend faux si
/// Windows en a interrompu la liste.
fn visiter(
    dossier: &Path,
    jeton: &Jeton,
    mut chaque: impl FnMut(&fs::DirEntry, &Metadata) -> bool,
) -> Result<bool, Echec> {
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    for entree in fs::read_dir(dossier).map_err(|_| Echec::Illisible)? {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        // Les métadonnées viennent de la liste : le fichier ne s'ouvre pas.
        let Ok((entree, meta)) = entree.and_then(|e| e.metadata().map(|m| (e, m))) else {
            return Ok(false);
        };
        if !chaque(&entree, &meta) {
            break;
        }
    }
    Ok(true)
}

/// L'arbre en cours de parcours.
struct Arbre {
    borne: usize,
    vus: usize,
    octets: u64,
    partiel: bool,
    a_visiter: Vec<PathBuf>,
}

impl Arbre {
    fn new(borne: usize) -> Self {
        Self {
            borne,
            vus: 0,
            octets: 0,
            partiel: false,
            a_visiter: Vec::new(),
        }
    }

    fn depasse(&self) -> bool {
        self.vus > self.borne
    }

    fn compter(&mut self, chemin: impl Fn() -> PathBuf, meta: &Metadata) {
        // Au-delà de la borne, plus rien ne sert : la file ne grossit pas.
        if self.depasse() {
            return;
        }
        self.vus += 1;
        let attributs = meta.file_attributes();
        if attributs & attr::DOSSIER == 0 {
            self.octets = self.octets.saturating_add(meta.file_size());
        } else if meta.file_type().is_symlink() {
            // Une jonction, un lien ou un point de montage : son contenu est ailleurs. Un
            // dossier de OneDrive, point d'analyse aussi, n'en est pas un.
        } else if attr::dans_le_nuage(attributs) {
            self.partiel = true;
        } else {
            self.a_visiter.push(chemin());
        }
    }
}

/// Les premières images et vidéos dans l'ordre naturel, sans garder les autres.
#[derive(Default)]
struct Premiers(Vec<(String, PathBuf)>);

impl Premiers {
    fn proposer(&mut self, nom: String, chemin: impl FnOnce() -> PathBuf) {
        if !matches!(famille_de(&nom, false), Famille::Image | Famille::Video) {
            return;
        }
        let rang = self
            .0
            .partition_point(|(n, _)| comparer_naturel(n, &nom) != Ordering::Greater);
        if rang < VIGNETTES_DOSSIER {
            self.0.insert(rang, (nom, chemin()));
            self.0.truncate(VIGNETTES_DOSSIER);
        }
    }
}

#[cfg(test)]
mod tests;
