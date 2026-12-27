//! Lire la réponse à [`Lister`](crate::distant::commande::CommandeDocker::Lister) (R2567).

use std::collections::HashSet;

use super::{CONTENEURS_MAX, PanneDocker, Vu};

/// Ce qui commence la ligne d'un conteneur, avec le crochet de son tableau.
const MARQUE: &[u8] = b"recif:[";

/// Le tableau JSON de chaque ligne marquée ; `None` si elle est coupée. Ce qu'un `.bashrc` bavard écrit devant se saute.
pub(super) fn lignes_marquees(reponse: &[u8]) -> impl Iterator<Item = Option<&[u8]>> {
    let lignes = reponse.split_inclusive(|&octet| octet == b'\n');
    lignes.filter_map(|ligne| {
        // Ce qui s'est écrit sans finir sa ligne colle à la première marque.
        let marque = ligne.windows(MARQUE.len()).position(|m| m == MARQUE)?;
        Some(ligne[marque + MARQUE.len() - 1..].strip_suffix(b"\n"))
    })
}

/// Les conteneurs de cette réponse. Une ligne mal faite, un conteneur deux fois ou plus de [`CONTENEURS_MAX`] : rien de la
/// réponse ne se croit.
pub fn lire(reponse: &[u8]) -> Result<Vec<Vu>, PanneDocker> {
    let (mut vus, mut connus) = (Vec::new(), HashSet::new());
    for tableau in lignes_marquees(reponse) {
        let champs = tableau.and_then(|tableau| serde_json::from_slice(tableau).ok());
        let vu = champs.and_then(Vu::new).ok_or(PanneDocker::Illisible)?;
        if vus.len() == CONTENEURS_MAX || !connus.insert(vu.conteneur.id.clone()) {
            return Err(PanneDocker::Illisible);
        }
        vus.push(vu);
    }
    Ok(vus)
}

/// Entiers, les noms sont séparés par des virgules, et ceux que d'autres conteneurs lui donnent portent un `/`.
pub(super) fn premier_nom(noms: &str) -> Option<&str> {
    noms.split(',').find(|n| !n.is_empty() && !n.contains('/'))
}
