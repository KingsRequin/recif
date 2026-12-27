//! Les noms que porte vraiment un dossier d'un téléphone. Regardé sous une autre casse, un nom y répond encore longtemps après
//! que son élément en a changé, et mène à cet élément : seule la liste du dossier dit que plus rien ne le porte (R2600).

use std::collections::HashSet;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::noms::sans_casse;
use recif_core::distant::{CheminDistant, NomDistant, Panne};
use recif_distant::Lointain;

pub struct NomsPortes(HashSet<String>);

impl NomsPortes {
    pub fn lire(
        lointain: &mut dyn Lointain,
        dossier: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<Self, Panne> {
        let mut noms = HashSet::new();
        lointain.lister(dossier, jeton, &mut |lot| {
            noms.extend(lot.iter().map(|entree| sans_casse(entree.nom.octets())));
            ControlFlow::Continue(())
        })?;
        Ok(Self(noms))
    }

    /// Vrai si un élément porte ce nom, à la casse et à l'écriture des accents près.
    pub fn a(&self, nom: &NomDistant) -> bool {
        self.0.contains(&sans_casse(nom.octets()))
    }
}
