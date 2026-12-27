//! Le renommage sur place (dessin B), de l'interface au chantier : le panneau décide
//! ([`Panneau::valider_nom`](crate::panneau::Panneau::valider_nom)), la liaison montre le champ
//! et sa bulle, puis lance le renommage.
//!
//! Comme dans l'explorateur, un geste ailleurs que dans le champ (clic, raccourci, autre onglet,
//! barre d'actions) valide d'abord le nom saisi. Refusé, le geste n'a pas lieu : le champ
//! reprend le focus et sa bulle dit pourquoi. Le focus qui arrive dans la recherche ou la saisie
//! d'un chemin valide aussi, avant toute frappe ; une frappe destinée à un autre champ n'entre
//! jamais dans celui du renommage : un refus venu de là l'abandonne (R150). Ni le défilement ni
//! la taille de la fenêtre ne valident : la ligne du champ reste dans la vue (R151).

use std::time::Duration;

use recif_core::disposition::Cote;
use recif_core::distant::DemandeDistante;
use recif_ui::FenetrePrincipale;
use slint::SharedString;

use super::{Liaison, agir, cote_ui};
use crate::actions::Montre;
use crate::actions::ailleurs::PREMIER_NIVEAU_NE_SE_RENOMME_PAS;
use crate::actions::chantier::{ARenommer, NomVoulu, Origine, agir_au_chantier};
use crate::fenetre::rect_ui;
use crate::liste::{modifier_la_vue, vue_de};
use crate::panneau::Validation;

/// Le nom saisi est refusé : la bulle du champ dit pourquoi.
#[derive(Debug)]
pub(super) struct NomRefuse;

impl Liaison {
    /// F2, « Renommer », ou un élément créé qui arrive : le champ s'ouvre sur l'élément choisi
    /// seul, son nom sans l'extension présélectionné.
    pub(super) fn commencer_renommage(&mut self) {
        let distants = self.distants_choisis();
        if distants.is_some_and(|distants| distants.tiennent_a_la_racine()) {
            return self.dire(format!("{PREMIER_NIVEAU_NE_SE_RENOMME_PAS}."));
        }
        let Some((texte, plage)) = self.nav.panneau_mut().commencer_renommage() else {
            return;
        };
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        ui.set_texte_edite(texte.into());
        ui.set_erreur_nom(SharedString::default());
        self.montrer_renommage(&ui);
        let octet = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        ui.invoke_commencer_edition(octet(plage.start), octet(plage.end));
    }

    /// Le nom saisi, validé (Entrée, ou un geste ailleurs) : le panneau le juge. Une erreur
    /// s'affiche dans la bulle et le champ reste ; sinon il se ferme, et un nouveau nom part au
    /// chantier. Vrai si le champ s'est fermé.
    pub(super) fn valider_nom(&mut self, saisie: &str) -> bool {
        match self.juger_le_nom(saisie) {
            Ok(Some(voulu)) => {
                agir_au_chantier(move |c| c.renommer_l_element(voulu));
                true
            }
            Ok(None) => true,
            Err(NomRefuse) => false,
        }
    }

    /// Le nom saisi, jugé par le panneau : refusé, la bulle dit pourquoi et le champ reste ;
    /// sinon il se ferme, avec le renommage à lancer s'il y a un nouveau nom.
    fn juger_le_nom(&mut self, saisie: &str) -> Result<Option<NomVoulu>, NomRefuse> {
        let (origine, resultat) = (self.origine(), self.parmi_des_resultats());
        let validation = self.nav.panneau_mut().valider_nom(saisie);
        let mut fiche = None;
        let renommage = match validation {
            Validation::Rien => None,
            Validation::Nommer { page, chemin, nom } => {
                fiche = Some((page, chemin, nom));
                None
            }
            Validation::Erreur(texte) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_erreur_nom(texte.into());
                }
                return Err(NomRefuse);
            }
            Validation::Renommer { chemin, nom } => Some(NomVoulu::Ici(ARenommer {
                origine,
                chemin,
                nom,
                resultat,
            })),
            Validation::RenommerAilleurs { dans, nom, nouveau } => {
                let origine = Origine::de(self.numero, Montre::Ailleurs);
                let demande = DemandeDistante::Renommer { dans, nom, nouveau };
                Some(NomVoulu::Ailleurs(origine, demande))
            }
        };
        if let Some(ui) = self.ui.upgrade() {
            self.montrer_renommage(&ui);
        }
        if let Some((page, chemin, nom)) = fiche {
            self.nommer_la_fiche(&page, &chemin, &nom);
        }
        Ok(renommage)
    }

    /// Le dépôt est un geste hors du champ : le nom saisi se valide, même la fenêtre inactive
    /// (le glissé vient d'une autre appli : le focus hors du champ n'y dit rien d'une frappe
    /// ailleurs). Refusé, sa ligne revient dans la vue, le champ reprend le focus (que le
    /// clavier retrouve au retour de la fenêtre) avec sa bulle, et le dépôt n'a pas lieu ;
    /// jamais abandonné. Accepté, le renommage à lancer, que le chantier fait passer avant le
    /// dépôt (R150, R215). Sans renommage en cours, rien.
    pub(super) fn valider_pour_le_depot(&mut self) -> Result<Option<NomVoulu>, NomRefuse> {
        if self.nav.panneau().renommage().is_none() {
            return Ok(None);
        }
        let Some(ui) = self.ui.upgrade() else {
            return Ok(None);
        };
        let saisie = ui.get_texte_edite();
        let jugement = self.juger_le_nom(&saisie);
        if jugement.is_err() {
            self.reprendre_le_renommage(&ui);
        }
        jugement
    }

    /// Échap : le champ se ferme, rien ne change.
    pub(super) fn abandonner_nom(&mut self) {
        self.nav.panneau_mut().abandonner_nom();
        if let Some(ui) = self.ui.upgrade() {
            self.montrer_renommage(&ui);
        }
    }

    /// Avant un geste hors du champ : le renommage en cours se valide. Faux s'il est refusé :
    /// sa ligne revient dans la vue, le champ reprend le focus avec sa bulle, et le geste n'a
    /// pas lieu. Vrai sans renommage en cours. Si le focus est ailleurs (la recherche, la
    /// saisie d'un chemin : le geste vient d'une frappe dans un autre champ), un nom refusé est
    /// abandonné et le geste a lieu : le champ ne reprend jamais le focus en pleine frappe.
    pub(super) fn quitter_le_renommage(&mut self) -> bool {
        if self.nav.panneau().renommage().is_none() {
            return true;
        }
        let Some(ui) = self.ui.upgrade() else {
            return true;
        };
        let saisie = ui.get_texte_edite();
        if self.valider_nom(&saisie) {
            return true;
        }
        if ui.get_focus_ailleurs() {
            self.abandonner_nom();
            return true;
        }
        self.reprendre_le_renommage(&ui);
        false
    }

    /// Le focus vient d'arriver dans la recherche ou la saisie d'un chemin, par un clic qui n'a
    /// pas passé par le Rust : le nom se valide avant toute frappe. Refusé, le champ reprend le
    /// focus avec sa bulle au tour suivant de la boucle d'événements, pas tout de suite : une
    /// touche déjà en route vers l'autre champ (même tour) y arrive, et son refus abandonne le
    /// renommage ([`Liaison::quitter_le_renommage`]). Faux s'il est refusé.
    pub(super) fn valider_a_l_arrivee(&mut self) -> bool {
        if self.nav.panneau().renommage().is_none() {
            return true;
        }
        let Some(ui) = self.ui.upgrade() else {
            return true;
        };
        let saisie = ui.get_texte_edite();
        if self.valider_nom(&saisie) {
            return true;
        }
        let numero = self.numero;
        slint::Timer::single_shot(Duration::ZERO, move || {
            agir(numero, |l| {
                if l.nav.panneau().renommage().is_some()
                    && let Some(ui) = l.ui.upgrade()
                {
                    l.reprendre_le_renommage(&ui);
                }
            });
        });
        false
    }

    /// Le nom refusé reste à corriger : sa ligne revient dans la vue (le focus ne va pas à un
    /// champ coupé), le champ reprend le focus et sa bulle se montre.
    fn reprendre_le_renommage(&mut self, ui: &FenetrePrincipale) {
        if let Ok(rang) = usize::try_from(ui.get_rang_edite()) {
            self.montrer_la_ligne(ui, self.nav.actif(), rang);
        }
        ui.invoke_reprendre_edition();
    }

    /// La place du champ : celle de son élément.
    fn placer_le_champ(&self, ui: &FenetrePrincipale) {
        let actif = self.nav.actif();
        if let Ok(rang) = usize::try_from(ui.get_rang_edite())
            && let Some(vue) = self.vue(actif)
        {
            let place = rect_ui(vue.liste.grille().place(rang));
            if vue_de(ui, actif).place_editee != place {
                modifier_la_vue(ui, actif, |vue| vue.place_editee = place);
            }
        }
    }

    /// Le champ suit sa ligne : son rang dans la liste (−1 sans renommage), et la vue qui
    /// montre la ligne quand ce rang change. Fermé, sa bulle part avec lui, et le clavier
    /// qu'il avait revient aux raccourcis.
    pub(super) fn montrer_renommage(&mut self, ui: &FenetrePrincipale) {
        let rang = {
            let panneau = self.nav.panneau();
            let contenu = panneau.contenu();
            panneau
                .renommage()
                .and_then(|nom| contenu.entrees().iter().position(|e| e.nom == nom))
        };
        let rang_ui = rang.map_or(-1, |i| i32::try_from(i).unwrap_or(-1));
        if rang.is_none() {
            ui.set_erreur_nom(SharedString::default());
            // Le clavier revient aux raccourcis avant que le champ ne se cache (R164).
            ui.invoke_lacher_le_champ();
        }
        let deplace = ui.get_rang_edite() != rang_ui;
        ui.set_rang_edite(rang_ui);
        self.placer_le_champ(ui);
        if let Some(rang) = rang.filter(|_| deplace) {
            self.montrer_la_ligne(ui, self.nav.actif(), rang);
        }
    }

    /// La liste de ce côté a défilé ou changé de taille. Pendant un renommage, rien ne la fait
    /// défiler (molette et barre éteintes dans Slint) ; si la ligne du champ n'y tient plus tout
    /// entière (fenêtre rapetissée, lignes arrivées au-dessus), la vue revient sur elle, sans
    /// rien valider : Slint retirerait le focus à un champ hors de la vue (R151). Pas dans une
    /// vue plus basse qu'une ligne, où elle ne tiendrait jamais.
    pub(super) fn vue_changee(&mut self, cote: Cote) {
        let actif = cote == self.nav.actif();
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let Some(vue) = self.vue_mut(cote) else {
            return;
        };
        // La vue d'aujourd'hui, pas celle de l'annonce : remise à plus tard, une annonce peut être
        // traitée après une plus récente.
        let placer = (vue.liste).vue_changee(&ui.invoke_vue_de_la_liste(cote_ui(cote)));
        if let Some(haut) = placer {
            ui.invoke_placer_liste(cote_ui(cote), haut);
        }
        self.rejouer_le_rectangle();
        // Le nom qui s'édite est dans le panneau actif.
        let Ok(rang) = usize::try_from(ui.get_rang_edite()) else {
            return;
        };
        if !actif {
            return;
        }
        let a_ramener = (self.vue(cote)).is_some_and(|vue| vue.liste.a_ramener(rang));
        self.placer_le_champ(&ui);
        if a_ramener {
            self.montrer_la_ligne(&ui, cote, rang);
        }
    }
}
