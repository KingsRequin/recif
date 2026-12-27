//! Le sommeil d'un onglet : le second panneau refermé (F10), ses onglets ne lisent plus rien, ne
//! surveillent plus rien (un volume reste éjectable) et ne gardent aucune entrée en mémoire. Ils
//! gardent leur dossier, leur historique, leur vue, leur tri et leur recherche, et ce qui se repose à leur
//! réveil une fois le dossier relu : le choix et le défilement. Un onglet refait d'après sa
//! description naît endormi.

use std::ffi::OsString;
use std::mem;

use recif_core::historique::{Historique, Lieu};
use recif_core::selection::Selection;

use super::Panneau;
use super::a_plat::APlat;
use super::endroit::Emplacement;
use super::page::affichage_d_une_page;
use super::resultats::Resultats;
use crate::contenu::{Contenu, Defilement};
use crate::navigation::decrit::OngletDecrit;
use crate::ouvriers::{Lecture, Retour};
use crate::vues;

#[derive(Default)]
pub(super) struct Sommeil {
    dort: bool,
    /// Le choix et le défilement d'avant le sommeil, jusqu'à la fin de la relecture du réveil.
    garde: Option<(Selection, Defilement)>,
}

impl Sommeil {
    /// Le choix et le défilement de l'onglet : ceux qu'il garde, sauf si l'utilisateur a déjà choisi
    /// ou défilé dans `contenu`, montré à mesure pendant la lecture d'un réveil. L'un ou l'autre
    /// suffit : le choix d'avant serait hors de vue, ou la vue partirait loin du sien.
    fn garde_ou<'a>(&'a self, contenu: &'a Contenu) -> (&'a Selection, Defilement) {
        let touche = contenu.selection.bilan().0 > 0 || contenu.defilement.haut > 0.0;
        match &self.garde {
            Some((selection, defilement)) if !touche => (selection, *defilement),
            _ => (&contenu.selection, contenu.defilement),
        }
    }

    /// L'onglet cherche autre chose : il le montrera depuis le haut.
    pub(super) fn remonter(&mut self) {
        if let Some((_, defilement)) = &mut self.garde {
            defilement.haut = 0.0;
        }
    }

    /// L'onglet va ailleurs : ce qu'il gardait ne vaut plus.
    pub(super) fn oublier(&mut self) {
        self.garde = None;
    }
}

#[cfg(test)]
thread_local! {
    /// Les onglets décrits en entier par ce fil : la session ne doit pas en demander.
    pub static DECRITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Panneau {
    /// L'onglet décrit, endormi : rien n'est lu ni surveillé avant [`Self::reveiller`].
    pub fn endormi(retour: Retour<Lecture>, decrit: &OngletDecrit) -> Self {
        let mut panneau = Self::new(retour);
        panneau.historique = Historique::depuis(decrit.pas.clone(), decrit.position);
        let montre = panneau.historique.actuel().cloned();
        let Lieu { choix, .. } = montre.clone().unwrap_or_default();
        panneau.emplacement = Emplacement::de(&montre.unwrap_or_default());
        if decrit.voulu_ailleurs {
            panneau.vouloir_ailleurs();
        }
        let de_la_page = panneau.page_de_l_onglet().map(affichage_d_une_page);
        let dossier = panneau.dossier_de_l_onglet().is_some();
        panneau.a_plat = (decrit.a_plat && dossier).then(APlat::default);
        panneau.tris = decrit.tris;
        panneau.docker = decrit.docker.clone();
        panneau.du_dossier = de_la_page.unwrap_or(decrit.affichage);
        panneau.sommeil = Sommeil {
            dort: true,
            garde: Some((Selection::de_noms(choix), decrit.defilement)),
        };
        // Une page a pu être supprimée depuis qu'il a été décrit.
        panneau.quitter_les_pages_parties();
        panneau
    }

    /// Ce qu'il faut pour refaire l'onglet ([`Self::endormi`]). Endormi, ou pas encore relu à son
    /// réveil, il dit ce qu'il garde.
    pub fn decrire(&self) -> OngletDecrit {
        #[cfg(test)]
        DECRITS.set(DECRITS.get() + 1);
        let (pas, position) = self.historique.pas();
        let (mut pas, position) = (pas.to_vec(), position.unwrap_or_default());
        if let Some(lieu) = pas.get_mut(position) {
            lieu.choix = self.choix_garde();
        }
        let mut defilement = self.sommeil.garde_ou(&self.contenu.borrow()).1;
        if self.resultats().is_some_and(Resultats::actifs) {
            // Celui des résultats ne vaut rien pour le dossier, que l'onglet refait montrera.
            defilement.haut = 0.0;
        }
        OngletDecrit {
            pas,
            position,
            affichage: self.du_dossier,
            tris: self.tris,
            docker: self.docker.clone(),
            a_plat: self.a_plat(),
            voulu_ailleurs: self.est_voulu_ailleurs(),
            defilement,
        }
    }

    /// Les noms choisis, celui du curseur d'abord ; endormi ou pas encore relu, ceux qu'il garde.
    pub(super) fn choix_garde(&self) -> Vec<OsString> {
        self.sommeil.garde_ou(&self.contenu.borrow()).0.noms()
    }

    /// Vrai entre [`Self::endormir`] et [`Self::reveiller`].
    pub fn dort(&self) -> bool {
        self.sommeil.dort
    }

    pub fn endormir(&mut self) {
        if self.sommeil.dort {
            return;
        }
        self.sommeil.dort = true;
        self.suspendre();
        self.tailles.oublier();
        self.renommage = None;
        self.oublier_les_attendus();
        self.oublier_la_lecture();
        self.oublier_les_conteneurs();
        self.oublier_les_caches();
        self.tout = None;
        if let Some(resultats) = &mut self.resultats {
            // La liste se vide plus bas.
            let _ = resultats.vider();
        }
        let mut contenu = self.contenu.borrow_mut();
        // Rendormi avant la fin de sa relecture, il garde ce qu'il n'a pas encore reposé.
        let (selection, defilement) = self.sommeil.garde_ou(&contenu);
        self.sommeil.garde = Some((selection.clone(), defilement));
        contenu.remplacer(Vec::new());
        contenu.poser_les_fiches(None);
        contenu.selection = Selection::default();
        contenu.defilement = Defilement::default();
        drop(contenu);
        if let Some(page) = self.page_montree_mut() {
            page.oublier();
        }
        if let Some(recents) = self.recents_montres_mut() {
            recents.oublier();
        }
    }

    /// Relit le dossier ; ce qu'il gardait se repose à la fin.
    pub fn reveiller(&mut self) {
        if mem::take(&mut self.sommeil.dort) {
            // L'onglet garde sa vue, sauf celle par défaut, qui a pu changer ; son dossier redevient le plus récent (R809).
            if let Some(dossier) = self.dossier_de_l_onglet() {
                vues::avec_retenues(|vues| vues.ouvrir(dossier));
                self.suivre_la_vue_par_defaut();
            }
            self.relire();
            self.demander();
        }
    }

    /// Tout ce que l'onglet montrait est revenu, dossier relu et recherche finie : son choix et son
    /// défilement d'avant le sommeil aussi. Vrai s'ils se posent.
    #[must_use = "la liste montrée a changé"]
    pub(super) fn reposer(&mut self) -> bool {
        let cherche = self.resultats().is_some_and(|r| !r.close());
        let manque = !self.en_partout() && (self.lit_encore() || self.erreur.is_some());
        if self.sommeil.garde.is_none() || self.sommeil.dort || cherche || manque {
            return false;
        }
        let mut contenu = self.contenu.borrow_mut();
        let (selection, defilement) = self.sommeil.garde_ou(&contenu);
        let selection = selection.clone();
        contenu.selection = selection;
        contenu.defilement = defilement;
        // La vue ne prend ce défilement que d'une liste refaite, et ses lots sont déjà montrés.
        contenu.refaire(|_| {});
        self.sommeil.garde = None;
        true
    }

    /// Vrai si une surveillance est armée.
    #[cfg(test)]
    pub fn surveille(&self) -> bool {
        self.suivi.vivante()
    }
}
