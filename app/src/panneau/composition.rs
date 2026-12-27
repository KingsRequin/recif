//! La liste montrée, composée en un seul endroit ([`Panneau::composer`]) : le dossier entier ; avec une
//! recherche « Ici », ce qu'il en reste puis les étages ; avec « Partout », les étages seuls. Le dossier
//! reste entier derrière elle.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;

use recif_core::entree::Entree;
use recif_core::tri::fusionner;

use super::Panneau;
use super::a_plat::Emportes;
use super::en_place::EnPlace;
use super::page::PageMontree;
use crate::contenu::reporter;

/// Ce qui change dans ce que la liste montre.
pub(super) enum Apport<'a> {
    /// Tout le dossier, trié, à la place de celui d'avant.
    Dossier(Vec<Entree>),
    /// La recherche ou ses étages : le dossier est le même.
    Recherche,
    /// Un lot du dossier, trié.
    Lot(Vec<Entree>),
    /// Ce que le parcours d'une recherche vient de trouver, trié comme la liste.
    Trouves(Vec<Entree>),
    /// Une salve de la surveillance (voir [`reporter`]).
    Salve {
        partis: &'a HashSet<OsString>,
        arrivees: Vec<Entree>,
        anciens: &'a HashMap<OsString, OsString>,
    },
    /// De grands dossiers d'une vue à plat s'en vont ou changent de nom.
    Emportes(Emportes<'a>),
}

impl Panneau {
    /// Compose la liste avec `apport`, et rend les entrées qu'elle montrait si elle se refait d'un bloc.
    /// En « Partout », ce qui arrive au dossier ne la touche pas.
    pub(super) fn composer(&mut self, apport: Apport) -> Vec<Entree> {
        let anciennes = self.composer_les_entrees(apport);
        let fiches = (!self.en_partout())
            .then(|| {
                let page = self.page_montree().and_then(PageMontree::fiches);
                page.or_else(|| self.recents_montres()?.fiches())
            })
            .flatten()
            .cloned();
        self.contenu.borrow_mut().poser_les_fiches(fiches);
        anciennes
    }

    fn composer_les_entrees(&mut self, apport: Apport) -> Vec<Entree> {
        let (tri, tri_montre) = (self.du_dossier.tri, self.tri_montre());
        let mut contenu = self.contenu.borrow_mut();
        let Some(resultats) = self.resultats.as_ref().filter(|r| r.actifs()) else {
            match apport {
                Apport::Dossier(dossier) => {
                    self.tout = None;
                    return contenu.remplacer(dossier);
                }
                Apport::Recherche => {
                    if let Some(dossier) = self.tout.take() {
                        return contenu.remplacer(dossier);
                    }
                }
                Apport::Lot(lot) => contenu.refaire(|v| fusionner(v, lot, &tri)),
                // Sans recherche, rien ne se parcourt.
                Apport::Trouves(_) => {}
                Apport::Salve {
                    partis,
                    arrivees,
                    anciens,
                } => contenu.reporter(partis, arrivees, &tri, anciens),
                Apport::Emportes(emportes) => {
                    contenu.refaire_en_renommant(|v, suivre| emportes.du_dossier(v, suivre));
                }
            }
            return Vec::new();
        };

        let partout = resultats.partout();
        let fiches = self.page_montree().and_then(PageMontree::fiches).cloned();
        let montre = |entree: &Entree| match &fiches {
            Some(fiches) => (fiches.get(&entree.nom))
                .is_some_and(|fiche| resultats.montre_de_la_page(entree, &fiche.nom)),
            None => resultats.montre_du_dossier(entree),
        };
        let visibles = |entrees: &[Entree]| -> Vec<Entree> {
            let visibles = entrees.iter().filter(|e| montre(e));
            visibles.cloned().collect()
        };
        match apport {
            Apport::Dossier(dossier) if partout => self.tout = Some(dossier),
            Apport::Dossier(_) | Apport::Recherche => {
                let dossier = match apport {
                    Apport::Dossier(dossier) => dossier,
                    // Sans recherche, la liste était le dossier.
                    _ => (self.tout.take()).unwrap_or_else(|| contenu.remplacer(Vec::new())),
                };
                let mut entrees = visibles(&dossier);
                for etage in resultats.etages() {
                    entrees.extend_from_slice(&etage.entrees);
                }
                self.tout = Some(dossier);
                return contenu.remplacer(entrees);
            }
            Apport::Lot(lot) => {
                let montrees = visibles(&lot);
                fusionner(self.tout.get_or_insert_default(), lot, &tri);
                if !partout {
                    contenu.refaire(|v| fusionner(v, montrees, &tri_montre));
                }
            }
            Apport::Trouves(lot) => contenu.refaire(|v| fusionner(v, lot, &tri_montre)),
            Apport::Salve {
                partis,
                arrivees,
                anciens,
            } => {
                let montrees = visibles(&arrivees);
                let dossier = self.tout.get_or_insert_default();
                reporter(dossier, partis, arrivees, &tri, anciens, &mut |_| {});
                if !partout {
                    contenu.reporter(partis, montrees, &tri_montre, anciens);
                }
            }
            Apport::Emportes(emportes) => {
                emportes.du_dossier(self.tout.get_or_insert_default(), &mut |_, _| {});
                if !partout {
                    contenu.refaire_en_renommant(|v, suivre| emportes.d_une_liste(v, suivre));
                }
            }
        }
        Vec::new()
    }

    /// La recherche, ses étages ou leur ordre ont changé : la liste se refait, et ce qu'on y regardait
    /// reste en place.
    pub(super) fn recomposer(&mut self) {
        let anciennes = self.composer(Apport::Recherche);
        let tri = self.tri_montre();
        EnPlace::apres_la_relecture(&anciennes, &mut self.contenu.borrow_mut(), &tri);
        self.liste_changee();
    }

    /// Range un lot dans la liste.
    pub(super) fn ajouter(&mut self, lot: Vec<Entree>) {
        // Une vue à plat se lit longtemps : ce qu'on y regarde déjà ne bouge pas.
        if self.a_plat() && !self.en_partout() {
            self.composer_en_place(Apport::Lot(lot));
        } else {
            self.composer(Apport::Lot(lot));
        }
    }

    /// Ajoute à la liste ce que le parcours d'une recherche vient de trouver ; ce qu'on y regarde ne bouge
    /// pas.
    pub(super) fn ajouter_des_trouves(&mut self, trouves: Vec<Entree>) {
        if !trouves.is_empty() {
            self.composer_en_place(Apport::Trouves(trouves));
            self.liste_changee();
        }
    }

    fn composer_en_place(&mut self, apport: Apport) {
        let tri = self.tri_montre();
        let en_place = EnPlace::au_rangement(&self.contenu.borrow(), &tri);
        self.composer(apport);
        if let Some(en_place) = en_place {
            en_place.reposer(&mut self.contenu.borrow_mut(), &tri);
        }
    }
}
