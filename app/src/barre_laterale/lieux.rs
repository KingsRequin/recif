//! La section « Lieux » de la barre latérale : ce qui s'ouvre comme une page sans en être une (R1403). Ils
//! sont toujours les mêmes, dans le même ordre, pour toutes les fenêtres.

use std::rc::Rc;

use recif_core::pages::{Couleur, IdPage};
use recif_core::texte::egaux_sans_casse_ni_accents;
use recif_ui::{FenetrePrincipale, PageDeLaBarre, SectionLieux, SigneUi};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::panneau::{corbeille, recents};
use crate::recents::HISTORIQUE;

struct Lieu {
    id: fn() -> IdPage,
    nom: &'static str,
    picto: &'static str,
}

const LIEUX: [Lieu; 2] = [
    Lieu {
        id: IdPage::recents,
        nom: recents::NOM,
        picto: "history",
    },
    Lieu {
        id: IdPage::corbeille,
        nom: corbeille::NOM,
        picto: "trash-2",
    },
];

/// Ceux d'un Récif qui a, ou non, un historique.
fn avec_historique(historique: bool) -> &'static [Lieu] {
    match historique {
        true => &LIEUX,
        false => &LIEUX[1..],
    }
}

fn lieux() -> &'static [Lieu] {
    avec_historique(HISTORIQUE)
}

impl Lieu {
    fn signe(&self) -> SigneUi {
        SigneUi {
            picto: self.picto.into(),
            couleur: Couleur::Systeme.nom().into(),
        }
    }
}

/// Pose les lieux dans `ui`, une fois pour toutes. Leur nombre d'éléments ne s'y dit pas : il faudrait lire
/// les disques pour une section que personne ne regarde.
pub fn montrer(ui: &FenetrePrincipale) {
    let vues = lieux().iter().map(|lieu| PageDeLaBarre {
        nom: lieu.nom.into(),
        signe: lieu.signe(),
        nombre: Default::default(),
        infobulle: lieu.nom.into(),
    });
    let modele = Rc::new(VecModel::from(vues.collect::<Vec<_>>()));
    (ui.global::<SectionLieux>()).set_lieux(ModelRc::from(modele));
}

/// Leurs pictogrammes.
#[cfg(test)]
pub fn pictos() -> impl Iterator<Item = &'static str> {
    lieux().iter().map(|lieu| lieu.picto)
}

pub fn nombre() -> usize {
    lieux().len()
}

pub fn id(rang: usize) -> Option<IdPage> {
    lieux().get(rang).map(|lieu| (lieu.id)())
}

pub fn rang(id: &IdPage) -> Option<usize> {
    lieux().iter().position(|lieu| (lieu.id)() == *id)
}

/// Le lieu de ce nom, comme il se tape dans la barre d'adresse.
pub fn nomme(nom: &str) -> Option<IdPage> {
    let sien = |lieu: &&Lieu| egaux_sans_casse_ni_accents(nom.trim(), lieu.nom);
    lieux().iter().find(sien).map(|lieu| (lieu.id)())
}

/// Le signe de ce lieu ; `None` si c'est une page.
pub fn signe_de(id: &IdPage) -> Option<SigneUi> {
    Some(lieux()[rang(id)?].signe())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sans_historique_les_recents_ne_sont_pas_dans_la_barre() {
        let ids = |historique| -> Vec<IdPage> {
            let lieux = avec_historique(historique).iter();
            lieux.map(|lieu| (lieu.id)()).collect()
        };
        assert_eq!(ids(true), [IdPage::recents(), IdPage::corbeille()]);
        assert_eq!(ids(false), [IdPage::corbeille()]);
    }
}
