//! Ce qu'une suppression prendrait chez un hôte, élément par élément : le même recensement pour la question, et juste avant
//! d'effacer (R2216).

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Genre, NomDistant, Panne, Recense};
use recif_distant::{Contenu, Lointain, recenser};

/// Un élément demandé.
pub struct Partie {
    /// Tel qu'il a été demandé.
    pub chemin: CheminDistant,
    /// Ce qu'il porte, si c'est un dossier.
    pub contenu: Option<Contenu>,
}

impl Partie {
    /// Tout ce qui partirait avec lui, lui compris.
    pub fn elements(&self) -> Vec<Recense> {
        let recense = |chemin: &CheminDistant, est_un_dossier| Recense {
            chemin: chemin.clone(),
            est_un_dossier,
        };
        match &self.contenu {
            Some(contenu) => {
                let elements = contenu.elements();
                elements.map(|(c, dossier)| recense(c, dossier)).collect()
            }
            None => vec![recense(&self.chemin, false)],
        }
    }
}

/// Recense ces éléments du dossier `de`, sans rien changer. Un seul qui ne se lit pas, et la panne est rendue avec lui ; celui qui
/// n'est plus là n'y est pas.
pub fn recenser_les(
    session: &mut dyn Lointain,
    de: &CheminDistant,
    noms: &[NomDistant],
    jeton: &Jeton,
) -> Result<Vec<Partie>, (CheminDistant, Panne)> {
    let mut parties = Vec::with_capacity(noms.len());
    for nom in noms {
        let chemin = de.joindre(nom);
        let contenu = match session.etat(&chemin, jeton) {
            Ok(etat) if etat.genre == Genre::Dossier => {
                recenser(session, &chemin, jeton, &mut |_| {}).map(Some)
            }
            Ok(_) => Ok(None),
            Err(panne) => Err(panne),
        };
        match contenu {
            Ok(contenu) => parties.push(Partie { chemin, contenu }),
            // Un autre l'a effacé : c'est ce qu'on voulait.
            Err(Panne::Introuvable) => {}
            Err(panne) => return Err((chemin, panne)),
        }
    }
    Ok(parties)
}
