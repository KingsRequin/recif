//! Un dépôt sur une page (dans la barre latérale, sur son onglet, dans sa liste) : ce qui arrive s'y ajoute, et
//! reste où il est.

use recif_core::depot::{Cible, EffetsDepot};
use recif_core::pages::IdPage;

use super::ordre;
use crate::actions::Montre;
use crate::liaison::Liaison;
use crate::pages::{self, PasEncoreLues};

/// La page que le dépôt annonce : c'est elle qu'il aura, même si la barre latérale change sous le pointeur.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::liaison) struct VersUnePage {
    pub page: IdPage,
    /// `None` tant que les pages ne se laissent pas lire : le dépôt le dira (R1251).
    pub nom: Option<String>,
    /// Ce que la source en voit : un lien, ou à défaut une copie. Jamais un déplacement : elle effacerait ce
    /// qu'elle a donné.
    pub effet: EffetsDepot,
}

/// L'effet annoncé d'un ajout, parmi ceux que la source permet. Les touches n'y changent rien.
fn effet_de_l_ajout(permis: EffetsDepot) -> Option<EffetsDepot> {
    [EffetsDepot::LIEN, EffetsDepot::COPIE]
        .into_iter()
        .find(|&effet| permis.contient(effet))
}

impl Liaison {
    /// La page où s'ajouterait un dépôt sur `cible`, qui n'a pas de dossier où l'écrire.
    pub(super) fn ajout_vise(&self, cible: Cible, permis: EffetsDepot) -> Option<VersUnePage> {
        // Une page ne garde pas ce qui est à la corbeille : son contenu n'y a pas de nom, et n'y restera pas.
        if ordre::d_ou_il_vient() == Montre::Corbeille {
            return None;
        }
        let page = match cible {
            Cible::Page(rang) => self.barre.pages().id(rang),
            Cible::Onglet(cote, rang) => {
                let panneau = self.nav.rangee(cote)?.panneaux().nth(rang)?;
                panneau.page_de_l_onglet()
            }
            Cible::Liste(cote) | Cible::Ligne(cote, _) => {
                self.nav.rangee(cote)?.panneau().page_de_la_liste()
            }
            Cible::Segment(..) | Cible::Favori(_) | Cible::Lieu(_) | Cible::Disque(_) => None,
        }?;
        let nom = match pages::avec(|pages| pages.page(page).map(|page| page.nom.clone())) {
            Ok(nom) => Some(nom?),
            Err(PasEncoreLues) => None,
        };
        Some(VersUnePage {
            page: page.clone(),
            nom,
            effet: effet_de_l_ajout(permis)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_ajout_n_annonce_jamais_un_deplacement() {
        use EffetsDepot as E;
        for (permis, effet) in [
            (E::TOUS, Some(E::LIEN)),
            (E::SANS_DEPLACER, Some(E::LIEN)),
            (E(E::COPIE.0 | E::DEPLACEMENT.0), Some(E::COPIE)),
            (E::DEPLACEMENT, None),
            (E::AUCUN, None),
        ] {
            assert_eq!(effet_de_l_ajout(permis), effet, "{permis:?}");
        }
    }
}
