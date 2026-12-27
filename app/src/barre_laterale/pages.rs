//! La section « Pages » de la barre latérale, et la couleur qu'une page donne au favori de son nom.

use std::rc::Rc;

use recif_core::format::{self, accorder, elements};
use recif_core::pages::{Couleur, IdPage, Page, Pages, Picto};
use recif_ui::{FenetrePrincipale, PageDeLaBarre, SectionPages, SigneUi};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::jeux;
use crate::modeles::poser;

/// Le signe d'une page, par les noms que Slint en connaît.
pub fn signe(picto: Picto, couleur: Couleur) -> SigneUi {
    SigneUi {
        picto: picto.nom().into(),
        couleur: couleur.nom().into(),
    }
}

/// Les pages montrées, dans l'ordre de la section.
pub struct PagesMontrees {
    ids: Vec<IdPage>,
    modele: Rc<VecModel<PageDeLaBarre>>,
}

impl PagesMontrees {
    pub fn nouvelles(ui: &FenetrePrincipale) -> Self {
        let modele = Rc::new(VecModel::default());
        (ui.global::<SectionPages>()).set_pages(ModelRc::from(modele.clone()));
        Self {
            ids: Vec::new(),
            modele,
        }
    }

    /// `pages` : `None` tant que leur fichier ne s'est pas laissé lire. Projets et Jeux, qui existent toujours,
    /// se montrent alors en gris et sans nombre.
    pub fn montrer(&mut self, pages: Option<&Pages>) {
        let (ids, vues) = match pages {
            Some(pages) => (pages.toutes().iter())
                .map(|page| (page.id.clone(), vue_page(page, pages)))
                .unzip(),
            None => (Pages::default().toutes().iter())
                .map(|page| (page.id.clone(), pas_encore_lue(page)))
                .unzip(),
        };
        self.ids = ids;
        poser(&self.modele, vues);
    }

    pub fn nombre(&self) -> usize {
        self.ids.len()
    }

    pub fn id(&self, rang: usize) -> Option<&IdPage> {
        self.ids.get(rang)
    }

    pub fn rang(&self, id: &IdPage) -> Option<usize> {
        self.ids.iter().position(|montree| montree == id)
    }
}

fn vue_page(page: &Page, pages: &Pages) -> PageDeLaBarre {
    let signe = signe(page.picto, page.couleur);
    let (nombre, contenu) = if page.id == IdPage::jeux() {
        let Some(nombre) = jeux_montres(pages) else {
            return sans_nombre(page, signe);
        };
        let jeux = accorder(nombre as u64, "jeu", "jeux");
        (nombre, format!("{} {jeux}", format::nombre(nombre as u64)))
    } else {
        (page.elements.len(), elements(page.elements.len()))
    };
    let contenu = match nombre {
        0 => "vide",
        _ => &contenu,
    };
    PageDeLaBarre {
        nom: page.nom.as_str().into(),
        signe,
        nombre: format::nombre(nombre as u64).into(),
        infobulle: format!("{} : {contenu}", page.nom).into(),
    }
}

/// Combien la page Jeux montre de fiches ; `None` tant qu'elle n'en a aucune et que personne n'a cherché ceux de ce PC.
fn jeux_montres(pages: &Pages) -> Option<usize> {
    let (jeux, jamais) = jeux::avec(|releve| (pages.jeux(releve), releve.heure == 0));
    let montres = jeux.iter().filter(|jeu| !jeu.reglages.masque).count();
    (montres > 0 || !jamais).then_some(montres)
}

fn sans_nombre(page: &Page, signe: SigneUi) -> PageDeLaBarre {
    PageDeLaBarre {
        nom: page.nom.as_str().into(),
        signe,
        nombre: Default::default(),
        infobulle: page.nom.as_str().into(),
    }
}

fn pas_encore_lue(page: &Page) -> PageDeLaBarre {
    sans_nombre(page, signe(page.picto, Couleur::Systeme))
}

/// La couleur de la page du même nom que ce favori, sans regarder la casse (« PROJETS », « Projets »).
pub(super) fn couleur_du_favori(nom: &str, pages: &Pages) -> Option<Couleur> {
    let nom = nom.trim().to_lowercase();
    (pages.toutes().iter())
        .find(|page| page.nom.to_lowercase() == nom)
        .map(|page| page.couleur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_favori_prend_la_couleur_de_la_page_de_son_nom() {
        let mut pages = Pages::default();
        pages.creer("Été", Picto::Projets, Couleur::Ciel);
        for (nom, couleur) in [
            ("PROJETS", Some(Couleur::Mixage)),
            ("jeux", Some(Couleur::Jeux)),
            ("ÉTÉ", Some(Couleur::Ciel)),
            ("Projets 2", None),
            ("Images", None),
            ("", None),
        ] {
            assert_eq!(couleur_du_favori(nom, &pages), couleur, "{nom}");
        }
    }
}
