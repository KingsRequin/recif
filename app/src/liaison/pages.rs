//! Les fenêtres suivent les pages (`crate::pages`).

use recif_core::historique::Lieu;
use recif_core::pages::{Couleur, IdPage, Picto};
use recif_ui::{FenetrePrincipale, SectionLieux, SectionPages, SigneUi};
use slint::ComponentHandle;

use super::{Liaison, a_chaque_fenetre, agir};
use crate::barre_laterale::ailleurs::{signe_de_docker, signe_de_l_hote};
use crate::barre_laterale::lieux;
use crate::barre_laterale::pages::signe;
use crate::pages;
use crate::panneau::Panneau;

/// Le signe de la page de l'onglet, de son lieu ou de son hôte ; vide pour un dossier de ce PC. Celui de « Projets »,
/// gris, tant que les pages ne se sont pas laissé lire.
pub(super) fn signe_de(panneau: &Panneau) -> SigneUi {
    if panneau.docker().is_some() {
        return signe_de_docker();
    }
    if let Some(ailleurs) = panneau.ailleurs() {
        return signe_de_l_hote(ailleurs.hote().as_ref());
    }
    let lieu = panneau.lieu().page;
    let Some(id) = &lieu else {
        return SigneUi::default();
    };
    if let Some(signe) = lieux::signe_de(id) {
        return signe;
    }
    let lu = pages::avec(|pages| pages.page(id).map(|page| (page.picto, page.couleur)));
    let (picto, couleur) = (lu.ok().flatten()).unwrap_or((Picto::Projets, Couleur::Systeme));
    signe(picto, couleur)
}

impl Liaison {
    /// Une page de la barre latérale : dans l'onglet, ou dans un nouvel onglet.
    pub(super) fn ouvrir_la_page(&mut self, id: IdPage, nouvel_onglet: bool) {
        self.ouvrir_le_lieu(Lieu::page(id), nouvel_onglet);
    }

    /// Va à `lieu`, dans l'onglet ou dans un nouvel onglet.
    pub(super) fn ouvrir_le_lieu(&mut self, lieu: Lieu, nouvel_onglet: bool) {
        self.faire(|nav| {
            if nouvel_onglet {
                nav.nouvel_onglet_a(lieu);
            } else {
                nav.aller_a(lieu);
            }
        });
    }

    /// La barre latérale marque la page, ou le lieu, que montre l'actif.
    pub(super) fn marquer_la_page_ouverte(&self, ui: &FenetrePrincipale) {
        let lieu = self.nav.panneau().lieu().page;
        let id = lieu.as_ref();
        let marque =
            |rang: Option<usize>| rang.and_then(|rang| i32::try_from(rang).ok()).unwrap_or(-1);
        let page = id.and_then(|id| self.barre.pages().rang(id));
        ui.global::<SectionPages>().set_ouverte(marque(page));
        let lieu = id.and_then(lieux::rang);
        ui.global::<SectionLieux>().set_ouvert(marque(lieu));
    }
}

/// Ouvre cette page dans l'onglet de la fenêtre `numero`, comme un clic dans la barre latérale (essai d'une page).
pub fn ouvrir_une_page(numero: u64, id: IdPage) {
    agir(numero, move |liaison| liaison.ouvrir_la_page(id, false));
}

/// Les pages ont changé, ou viennent de se lire. Une fenêtre qui travaille encore les suit au tour suivant de
/// la boucle.
pub(crate) fn pages_changees() {
    a_chaque_fenetre(|liaison| {
        liaison.barre.suivre_les_pages();
        if liaison.nav.pages_changees() {
            liaison.montrer_les_panneaux();
        } else if let Some(ui) = liaison.ui.upgrade() {
            // Les pages ont pu changer de rang.
            liaison.marquer_la_page_ouverte(&ui);
        }
        liaison.suivre_la_page_de_la_boite();
        liaison.suivre_la_page_du_menu();
        liaison.remontrer_les_reglages();
        if liaison.genre_du_menu().is_some() {
            liaison.montrer_actions();
        }
    });
}
