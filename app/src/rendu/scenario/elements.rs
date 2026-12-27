//! Les éléments du dossier d'essai, tels qu'un scénario les écrit.

use std::path::{Component, Path, PathBuf};

use recif_core::entree::attr;
use recif_core::etiquettes::Couleur;

use super::{Scenario, Serie};

/// Un élément du dossier d'essai.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// Relatif au dossier d'essai.
    pub chemin: PathBuf,
    /// La taille d'un fichier ; `None` pour un dossier.
    pub taille: Option<u64>,
    /// Celle qu'Everything dit d'un dossier.
    pub mesure: Option<u64>,
    /// Sa date, en secondes après la date fixe.
    pub decalage: i64,
    /// Ceux de Windows, comme `attr` les nomme.
    pub attributs: u32,
}

/// Les éléments que disent `fichiers`, puis ceux des `series`.
pub(super) fn lire(fichiers: &[String], series: &[Serie]) -> Result<Vec<Element>, String> {
    let lus = fichiers.iter().map(|f| element(f));
    let mut elements = lus.collect::<Result<Vec<_>, _>>()?;
    for serie in series {
        let largeur = serie.combien.to_string().len();
        for n in 1..=serie.combien {
            elements.push(element(&serie.nom.replace('#', &format!("{n:0largeur$}")))?);
        }
    }
    Ok(elements)
}

impl Scenario {
    /// Les éléments à créer : « nom/ » est un dossier, « nom:octets » un fichier de cette
    /// taille, « nom:octets@secondes » le même à une autre date, « nom » un fichier vide. Les chemins sont relatifs, sans « .. ».
    /// Ceux de `caches` et d'`en_ligne` doivent en être, et ceux de `tailles` en être des dossiers.
    pub fn elements(&self) -> Result<Vec<Element>, String> {
        let mut elements = lire(&self.fichiers, &self.series)?;
        for (chemins, attribut, dit) in [
            (&self.caches, attr::CACHE, "caché"),
            (&self.en_ligne, attr::HORS_LIGNE, "en ligne"),
        ] {
            for chemin in chemins {
                let element = (elements.iter_mut())
                    .find(|e| e.chemin == Path::new(chemin))
                    .ok_or_else(|| format!("{dit} « {chemin} » : absent de « fichiers »"))?;
                element.attributs |= attribut;
            }
        }
        for (dossier, &taille) in &self.tailles {
            let element = (elements.iter_mut())
                .find(|e| e.taille.is_none() && e.chemin == Path::new(dossier))
                .ok_or_else(|| {
                    format!("taille de « {dossier} » : pas un dossier de « fichiers »")
                })?;
            element.mesure = Some(taille);
        }
        Ok(elements)
    }

    /// Les éléments étiquetés, et leur couleur, nommée comme au menu, sans majuscule.
    pub fn etiquetes(&self) -> Result<Vec<(PathBuf, Couleur)>, String> {
        let etiquete = |(chemin, nom): (&String, &String)| {
            let couleur = (Couleur::TOUS.iter())
                .find(|couleur| couleur.libelle().to_lowercase() == *nom)
                .ok_or_else(|| format!("étiquette « {nom} » : couleur inconnue"))?;
            let relatif = relatif(chemin)
                .ok_or_else(|| format!("étiquette de « {chemin} » : hors du dossier"))?;
            Ok((relatif.to_path_buf(), *couleur))
        };
        self.etiquettes.iter().map(etiquete).collect()
    }
}

pub(super) fn element(texte: &str) -> Result<Element, String> {
    let (chemin, taille, decalage) = match texte.strip_suffix('/') {
        Some(dossier) => (dossier, None, 0),
        None => match texte.rsplit_once(':') {
            Some((nom, reste)) => {
                let (octets, secondes) = reste.split_once('@').unwrap_or((reste, "0"));
                let octets = octets
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| format!("fichier « {texte} » : taille « {octets} » illisible"))?;
                let secondes = secondes
                    .parse::<i64>()
                    .map_err(|_| format!("fichier « {texte} » : date « {secondes} » illisible"))?;
                (nom, Some(octets), secondes)
            }
            None => (texte, Some(0), 0),
        },
    };
    let chemin = relatif(chemin).ok_or_else(|| {
        format!("fichier « {texte} » : un chemin relatif au dossier d'essai est attendu")
    })?;
    Ok(Element {
        chemin: chemin.to_path_buf(),
        taille,
        mesure: None,
        decalage,
        attributs: 0,
    })
}

/// `texte` en chemin relatif au dossier d'essai, sans « .. » ni racine ; `None` sinon.
pub(in crate::rendu) fn relatif(texte: &str) -> Option<&Path> {
    let chemin = Path::new(texte);
    let normal = chemin
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    (!chemin.as_os_str().is_empty() && normal).then_some(chemin)
}
