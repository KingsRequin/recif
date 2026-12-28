//! Créer une page, la modifier, la supprimer : ce que leur boîte montre, et ce que sa réponse fait. Les vrais
//! dossiers et fichiers n'en savent rien (R1201).

use std::rc::Rc;

use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::format::{elements, nombre};
use recif_core::pages::{
    Apparence, Couleur, Element, GesteDePage, IdPage, NomRefuse, Pages, Picto,
};
use recif_ui::{Boites, ChoixUi, EditionDePage, FenetrePrincipale, GenreBoite};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Boite, SUPPRIMER};
use crate::actions::Action;
use crate::liaison::Liaison;
use crate::liaison::actions::page::Change;
use crate::pages::{self, PAS_ENCORE_LUES};

/// Une page que son menu ou sa boîte vise, supprimée entre-temps.
pub(in crate::liaison) const PAGE_PARTIE: &str = "Cette page n'existe plus.";

/// Ce que fera la boîte où une page se nomme.
#[derive(Clone)]
pub(in crate::liaison) enum Edition {
    /// Une page de plus, qui réunira ces éléments.
    Creation(Vec<Element>),
    Modification(IdPage),
}

/// Les pictogrammes et les couleurs, dans l'ordre des grilles : le rang d'une case est celui de `TOUS`.
pub(in crate::liaison) fn remplir_les_grilles(ui: &FenetrePrincipale) {
    let choix = |nom: &str, libelle: &str| ChoixUi {
        nom: nom.into(),
        libelle: libelle.into(),
    };
    let modele = |choix: Vec<ChoixUi>| ModelRc::from(Rc::new(VecModel::from(choix)));
    let edition = ui.global::<EditionDePage>();
    let pictos = Picto::TOUS.iter().map(|p| choix(p.nom(), p.libelle()));
    edition.set_pictos(modele(pictos.collect()));
    let couleurs = Couleur::TOUS.iter().map(|c| choix(c.nom(), c.libelle()));
    edition.set_couleurs(modele(couleurs.collect()));
}

/// Ce que l'on propose pour une page neuve : la première couleur qu'aucune page n'a encore.
fn apparence_neuve(pages: &Pages) -> Apparence {
    let prise = |c: &Couleur| pages.toutes().iter().any(|page| page.couleur == *c);
    let libre = Couleur::TOUS.iter().find(|c| !prise(c));
    Apparence {
        nom: String::new(),
        picto: Picto::default(),
        couleur: libre.copied().unwrap_or_default(),
    }
}

fn rang_ui<T: PartialEq>(tous: &[T], choix: &T) -> i32 {
    let rang = tous.iter().position(|c| c == choix);
    rang.and_then(|rang| i32::try_from(rang).ok()).unwrap_or(0)
}

fn choix_de<T: Copy + Default>(tous: &[T], rang: i32) -> T {
    let choix = usize::try_from(rang).ok().and_then(|rang| tous.get(rang));
    choix.copied().unwrap_or_default()
}

fn creer(pages: &mut Pages, voulue: &Apparence, voulus: Vec<Element>) -> Result<Change, NomRefuse> {
    let combien = voulus.len();
    let creation = pages.fonder(voulue, voulus)?;
    let nom = pages.page(creation.page()).map(|page| citer(&page.nom));
    let avec = match combien {
        0 => String::new(),
        n => format!(" avec {}", elements(n)),
    };
    let avis = format!("Page {} créée{avec}.", nom.unwrap_or_default());
    Ok(Change::dit(Some(GesteDePage::Creation(creation)), avis))
}

fn modifier(pages: &mut Pages, id: &IdPage, voulue: &Apparence) -> Result<Change, NomRefuse> {
    if pages.page(id).is_none() {
        return Ok(Change::rien(PAGE_PARTIE));
    }
    let modification = pages.retoucher(id, voulue)?;
    Ok(Change::sans_avis(
        modification.map(GesteDePage::Modification),
    ))
}

fn supprimer(pages: &mut Pages, id: &IdPage) -> Change {
    let Some(nom) = pages.page(id).map(|page| citer(&page.nom)) else {
        return Change::rien(PAGE_PARTIE);
    };
    let suppression = pages.effacer(id).map(GesteDePage::Suppression);
    Change::dit(suppression, format!("Page {nom} supprimée."))
}

/// Le message de la confirmation, pour une page de tant de fiches.
fn message_de_suppression(fiches: usize) -> String {
    let avec = match fiches {
        0 => "Elle est vide.".to_owned(),
        1 => "La page seule s'en va, avec sa fiche.".to_owned(),
        n => format!(
            "La page seule s'en va, avec ses {} fiches.",
            nombre(n as u64)
        ),
    };
    format!("{avec} Les dossiers et les fichiers ne bougent pas du disque.")
}

impl Liaison {
    /// « Nouvelle page », dans la barre latérale (`elements` vide), ou dans « Ajouter à une page » : elle
    /// naîtra avec eux.
    pub(in crate::liaison) fn creer_une_page(&mut self, voulus: Vec<Element>) {
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return;
        }
        let Ok(neuve) = pages::avec(apparence_neuve) else {
            return self.dire(PAS_ENCORE_LUES.to_owned());
        };
        let annonce = match voulus.len() {
            0 => String::new(),
            n => format!("Avec {}.", elements(n)),
        };
        self.ouvrir_l_edition(Edition::Creation(voulus), &neuve, annonce);
    }

    /// « Nouvelle page… » du menu « Ajouter à une page » : des résultats se relisent avant.
    pub(in crate::liaison) fn creer_une_page_avec_les_choisis(&mut self) {
        self.fermer_menu_actions();
        if !self.peut_agir(Action::AjouterAUnePage) {
            return;
        }
        self.relire_les_choisis_puis(|liaison, choisis| {
            let voulus = choisis.into_iter();
            let voulus: Vec<_> = voulus
                .map(|(c, dossier)| Element::nouveau(c, dossier))
                .collect();
            if !voulus.is_empty() {
                liaison.creer_une_page(voulus);
            }
        });
    }

    pub(in crate::liaison) fn modifier_la_page(&mut self, id: IdPage) {
        if self.boite.is_some() {
            return;
        }
        match pages::avec(|pages| pages.page(&id).map(Apparence::from)) {
            Ok(Some(apparence)) => {
                self.ouvrir_l_edition(Edition::Modification(id), &apparence, String::new());
            }
            Ok(None) => self.dire(PAGE_PARTIE.to_owned()),
            Err(_) => self.dire(PAS_ENCORE_LUES.to_owned()),
        }
    }

    fn ouvrir_l_edition(&mut self, quoi: Edition, apparence: &Apparence, annonce: String) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        self.laisser_le_clavier_a_la_boite();
        let edition = ui.global::<EditionDePage>();
        edition.set_modification(matches!(quoi, Edition::Modification(_)));
        edition.set_nom(apparence.nom.as_str().into());
        edition.set_picto(rang_ui(Picto::TOUS, &apparence.picto));
        edition.set_couleur(rang_ui(Couleur::TOUS, &apparence.couleur));
        edition.set_erreur(Default::default());
        edition.set_annonce(annonce.into());
        self.boite = Some(Boite::Edition(quoi));
        ui.global::<Boites>().set_genre(GenreBoite::Page);
    }

    /// « Créer » ou « Enregistrer » : un nom refusé le dit sous le champ, et la boîte reste.
    pub(in crate::liaison) fn valider_la_page(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let edition = ui.global::<EditionDePage>();
        let voulue = Apparence {
            nom: edition.get_nom().into(),
            picto: choix_de(Picto::TOUS, edition.get_picto()),
            couleur: choix_de(Couleur::TOUS, edition.get_couleur()),
        };
        let Some(Boite::Edition(quoi)) = &self.boite else {
            return;
        };
        let quoi = quoi.clone();
        let mut refus = None;
        self.changer_la_page(|pages| {
            let change = match quoi {
                Edition::Creation(voulus) => creer(pages, &voulue, voulus),
                Edition::Modification(id) => modifier(pages, &id, &voulue),
            };
            change.unwrap_or_else(|refuse| {
                refus = Some(sans_delimiteurs(&refuse.texte()));
                Change::sans_avis(None)
            })
        });
        match refus {
            Some(texte) => edition.set_erreur(texte.into()),
            None => {
                self.fermer_la_boite();
            }
        }
    }

    /// « Supprimer la page » : la boîte le demande, et dit que rien ne bouge sur le disque.
    pub(in crate::liaison) fn demander_la_suppression_de_la_page(&mut self, id: IdPage) {
        if self.boite.is_some() {
            return;
        }
        let page = pages::avec(|pages| {
            let p = pages.page(&id)?;
            let message = if id == IdPage::jeux() {
                concat!(
                    "La page et ses réglages seront supprimés. Les jeux resteront installés. ",
                    "Ctrl+Z permet de rétablir la page."
                )
                .to_owned()
            } else {
                message_de_suppression(p.elements.len())
            };
            Some((p.nom.clone(), message))
        });
        match page {
            Ok(Some((nom, message))) => self.demander_confirmation(
                Boite::SuppressionDePage(id),
                format!("Supprimer la page « {nom} » ?"),
                message,
                SUPPRIMER,
            ),
            Ok(None) => self.dire(PAGE_PARTIE.to_owned()),
            Err(_) => self.dire(PAS_ENCORE_LUES.to_owned()),
        }
    }

    pub(super) fn supprimer_la_page(&mut self, id: &IdPage) {
        self.changer_la_page(|pages| supprimer(pages, id));
    }

    /// Les pages ont changé : la boîte d'une page qui n'existe plus se ferme, et le dit.
    pub(in crate::liaison) fn suivre_la_page_de_la_boite(&mut self) {
        let Some(Boite::Edition(Edition::Modification(id)) | Boite::SuppressionDePage(id)) =
            &self.boite
        else {
            return;
        };
        if pages::avec(|pages| pages.page(id).is_none()) == Ok(true) {
            self.renoncer();
            self.dire(PAGE_PARTIE.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_page_neuve_prend_une_couleur_que_les_autres_n_ont_pas() {
        let mut pages = Pages::default();
        let mut vues = Vec::new();
        for n in 0..Couleur::TOUS.len() - 2 {
            let neuve = apparence_neuve(&pages);
            assert!(!vues.contains(&neuve.couleur));
            vues.push(neuve.couleur);
            pages.creer(&format!("Page {n}"), neuve.picto, neuve.couleur);
        }
        // Toutes prises : celle de toujours.
        assert_eq!(apparence_neuve(&pages).couleur, Couleur::default());
    }

    #[test]
    fn la_suppression_compte_les_fiches_et_rassure() {
        let disque = "Les dossiers et les fichiers ne bougent pas du disque.";
        for (fiches, debut) in [
            (0, "Elle est vide."),
            (1, "La page seule s'en va, avec sa fiche."),
            (4, "La page seule s'en va, avec ses 4 fiches."),
        ] {
            assert_eq!(message_de_suppression(fiches), format!("{debut} {disque}"));
        }
    }
}
