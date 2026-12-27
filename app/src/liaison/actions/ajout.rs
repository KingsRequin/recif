//! Ajouter des éléments à une page, ou les en retirer, d'où qu'ils viennent : le menu « Ajouter à une page », un
//! dépôt. Le vrai élément ne bouge pas (R1201).

use std::path::{Path, PathBuf};

use recif_core::chemin::meme_chemin;
use recif_core::citation::citer;
use recif_core::format::{accorder, elements};
use recif_core::pages::{
    Ajout, Element, GesteDeJeux, GesteDePage, IdPage, Pages, Presence, Retrait,
};

use super::jeux::ecarter;
use super::page::Change;
use crate::actions::Action;
use crate::actions::chantier::avis_des_disparus;
use crate::exterieur::Relu;
use crate::jeux;
use crate::liaison::boites::page::PAGE_PARTIE;
use crate::liaison::resultats::relire;
use crate::liaison::{Liaison, agir};
use crate::pages;

/// Ajoute `voulus` à la page ; ceux qu'elle a déjà ne se doublent pas, et l'avis le dit.
pub(super) fn ajouter(pages: &mut Pages, id: &IdPage, voulus: Vec<Element>) -> Change {
    let Some(page) = pages.page(id) else {
        return Change::rien(PAGE_PARTIE);
    };
    let (nom, combien) = (citer(&page.nom), voulus.len());
    let (arrives, geste) = if *id == IdPage::jeux() {
        let ajout = jeux::avec(|releve| pages.ajouter_des_jeux(releve, voulus));
        let arrives = ajout.as_ref().map_or(0, GesteDeJeux::arrives);
        (arrives, ajout.map(GesteDePage::Jeux))
    } else {
        let ajout = pages.ajouter(id, voulus);
        let arrives = ajout.as_ref().map_or(0, Ajout::combien);
        (arrives, ajout.map(GesteDePage::Ajout))
    };
    let deja = combien - arrives;
    let Some(geste) = geste else {
        return Change::rien(match combien {
            1 => format!("Déjà sur la page {nom}."),
            _ => format!("Ces {} sont déjà sur la page {nom}.", elements(combien)),
        });
    };
    let mut avis = format!(
        "{} {} à la page {nom}",
        elements(arrives),
        accorder(arrives as u64, "ajouté", "ajoutés")
    );
    if deja > 0 {
        let y_etaient = accorder(deja as u64, "y était", "y étaient");
        avis.push_str(&format!(", {deja} {y_etaient} déjà"));
    }
    avis.push('.');
    Change::dit(Some(geste), avis)
}

/// Vrai si la page a une coche pleine pour ces éléments : la choisir les en retire.
fn y_sont_tous(pages: &Pages, id: &IdPage, chemins: &[PathBuf]) -> bool {
    let presences = jeux::avec(|releve| pages.presences(chemins, releve));
    let rang = pages.toutes().iter().position(|page| page.id == *id);
    rang.is_some_and(|rang| presences[rang] == Presence::Tous)
}

/// Ces éléments quittent la page ; de celle des jeux, ceux qu'un relevé rendrait se masquent.
fn retirer(pages: &mut Pages, id: &IdPage, chemins: Vec<PathBuf>) -> Change {
    let Some(nom) = pages.page(id).map(|page| citer(&page.nom)) else {
        return Change::rien(PAGE_PARTIE);
    };
    let page = format!("la page {nom}");
    if *id == IdPage::jeux() {
        return jeux::avec(|releve| ecarter(pages, releve, &chemins, &page));
    }
    let retrait = pages.retirer(id, &chemins);
    let combien = retrait.as_ref().map_or(0, Retrait::combien);
    let retires = accorder(combien as u64, "retiré", "retirés");
    let avis = format!("{} {retires} de {page}.", elements(combien));
    Change::dit(retrait.map(GesteDePage::Retrait), avis)
}

/// Vrai si cet élément est un dossier, d'après la fiche qu'une page en a déjà ; `None` si aucune n'en a.
fn dossier_selon_les_pages(pages: &Pages, chemin: &Path) -> Option<bool> {
    let mut fiches = pages.toutes().iter().flat_map(|page| &page.elements);
    fiches
        .find(|e| meme_chemin(e.chemin.as_os_str(), chemin.as_os_str()))
        .map(|e| e.est_dossier)
}

/// Ce qu'un dépôt n'a pas pu ajouter ; `None` si tout y est.
fn avis_des_laisses(absents: usize, illisibles: usize) -> Option<String> {
    let illisibles = (illisibles > 0).then(|| {
        let verifie = accorder(
            illisibles as u64,
            "n'a pas pu être vérifié",
            "n'ont pas pu être vérifiés",
        );
        format!("{} {verifie}.", elements(illisibles))
    });
    let avis = [avis_des_disparus(absents), illisibles];
    let avis: Vec<_> = avis.into_iter().flatten().collect();
    (!avis.is_empty()).then(|| avis.join(" "))
}

/// Ajoute à la page `chemins`, devenus `relus`. Une fiche dit déjà si l'élément est un dossier, quand son disque
/// ne répond pas.
fn ajouter_les_relus(
    pages: &mut Pages,
    id: &IdPage,
    chemins: Vec<PathBuf>,
    relus: Vec<Relu>,
) -> Change {
    let (mut voulus, mut absents, mut illisibles) = (Vec::new(), 0, 0);
    for (chemin, relu) in chemins.into_iter().zip(relus) {
        let est_dossier = match relu {
            Relu::La(entree) => Some(entree.est_dossier),
            Relu::Absent => {
                absents += 1;
                continue;
            }
            Relu::Illisible | Relu::Refuse => dossier_selon_les_pages(pages, &chemin),
        };
        match est_dossier {
            Some(est_dossier) => voulus.push(Element::nouveau(chemin, est_dossier)),
            None => illisibles += 1,
        }
    }
    let laisses = avis_des_laisses(absents, illisibles);
    if voulus.is_empty() {
        return Change {
            geste: None,
            avis: laisses,
        };
    }
    let mut change = ajouter(pages, id, voulus);
    if let (Some(avis), Some(laisses)) = (&mut change.avis, laisses) {
        avis.push(' ');
        avis.push_str(&laisses);
    }
    change
}

impl Liaison {
    /// Des éléments lâchés sur la page `id`. Ce qu'ils sont se lit hors du fil de l'interface.
    pub(in crate::liaison) fn ajouter_ces_chemins(&mut self, id: IdPage, chemins: Vec<PathBuf>) {
        let numero = self.numero;
        relire(chemins.clone(), move |relus| {
            agir(numero, move |liaison| {
                liaison.changer_la_page(|pages| ajouter_les_relus(pages, &id, chemins, relus));
            });
        });
    }

    /// Une page du menu « Ajouter à une page » : les éléments choisis s'y ajoutent, ou la quittent s'ils y
    /// sont tous. Des résultats se relisent avant ; ceux qui ont disparu ne changent pas ce que la coche annonçait.
    pub(in crate::liaison) fn cocher_la_page(&mut self, id: IdPage) {
        if !self.peut_agir(Action::AjouterAUnePage) {
            return;
        }
        let chemins = self.chemins_choisis();
        let retrait = pages::avec(|pages| y_sont_tous(pages, &id, &chemins)) == Ok(true);
        self.relire_les_choisis_puis(move |liaison, choisis| {
            if choisis.is_empty() {
                return;
            }
            let choisis = choisis.into_iter();
            liaison.changer_la_page(|pages| match retrait {
                true => retirer(pages, &id, choisis.map(|(chemin, _)| chemin).collect()),
                false => {
                    let voulus = choisis.map(|(c, dossier)| Element::nouveau(c, dossier));
                    ajouter(pages, &id, voulus.collect())
                }
            });
        });
    }
}
