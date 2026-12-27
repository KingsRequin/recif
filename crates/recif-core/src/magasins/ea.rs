//! EA : ses jeux sont parmi les programmes à désinstaller de Windows, et chacun garde dans son dossier un
//! `__Installer\installerdata.xml` qui dit comment EA l'appelle.

use std::path::PathBuf;

use roxmltree::Document;

use super::chemins::{dossier_de_jeu, exe_d_une_icone};
use super::{ContenuEa, Jeu, Lancement, Magasin, Raison, XML_MAX, champ, nom_lisible, texte};

/// Une clé de `…\CurrentVersion\Uninstall` ; vide ce qui n'y est pas.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entree<'a> {
    /// Le nom de la clé.
    pub cle: &'a str,
    /// `DisplayName`
    pub nom: &'a str,
    /// `Publisher`
    pub editeur: &'a str,
    /// `InstallLocation`
    pub dossier: &'a str,
    /// `DisplayIcon`
    pub icone: &'a str,
}

/// Où lire la description d'un jeu d'EA ; `None` si ce programme n'est pas d'EA, ou si Steam le décrit déjà.
pub fn description(entree: Entree<'_>) -> Option<Result<PathBuf, Raison>> {
    let editeur = entree.editeur.to_ascii_lowercase();
    let d_ea = editeur.contains("electronic arts") && !entree.cle.starts_with("Steam App ");
    d_ea.then(|| Ok(dossier(entree)?.join(r"__Installer\installerdata.xml")))
}

fn dossier(entree: Entree<'_>) -> Result<PathBuf, Raison> {
    let dossier = champ("InstallLocation", Some(entree.dossier))?;
    dossier_de_jeu(dossier).ok_or(Raison::Refuse("InstallLocation"))
}

/// Le jeu de cette clé, d'après le fichier que désigne [`description`].
pub fn jeu(entree: Entree<'_>, octets: &[u8]) -> Result<Jeu, Raison> {
    let dossier = dossier(entree)?;
    let texte = texte(octets, XML_MAX)?;
    let document = Document::parse(&texte).or(Err(Raison::Illisible))?;
    // Le premier est le jeu ; les suivants, ses éditions et ses langues.
    let premier = (document.descendants()).find(|noeud| noeud.tag_name().name() == "contentID");
    let contenu = champ("contentID", premier.and_then(|noeud| noeud.text()))?;
    let contenu = ContenuEa::lire(contenu.trim()).ok_or(Raison::Refuse("contentID"))?;
    Ok(Jeu {
        source: Magasin::Ea,
        id: contenu.to_string(),
        nom: nom_lisible(Some(entree.nom), &dossier),
        programme: exe_d_une_icone(entree.icone, &dossier),
        dossier,
        lancement: Lancement::Ea(contenu),
        a_mettre_a_jour: false,
    })
}

#[cfg(test)]
pub(super) mod tests;
