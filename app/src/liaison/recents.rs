//! Les Récents, vus d'une fenêtre : ce qui s'y lance entre dans l'historique, et l'historique qui change se
//! remontre.

use std::path::PathBuf;
use std::sync::Arc;

use recif_core::format::{accorder, elements};
use recif_core::pages::GesteDePage;
use recif_core::recents::Retrait;
use recif_ui::EnteteRecentsUi;

use super::actions::rafraichir_les_actions;
use super::avis::{GesteDit, avis_d_un_lancement};
use super::boites::Boite;
use super::{Liaison, a_chaque_fenetre};
use crate::actions::chantier::{Suite, agir_au_chantier};
use crate::exterieur::{Issue, Programme};
use crate::incidents::sur_la_boucle;
use crate::panneau::Panneau;
use crate::recents;

const RIEN_A_RENDRE: &str =
    "Rien à annuler : les Récents ont été effacés, ou ces éléments y sont déjà revenus.";
const QUESTION: &str = "Récif oublie tout ce qu'il a ouvert. Tes fichiers et tes dossiers restent où ils \
     sont. L'historique, lui, ne reviendra pas.";
const EFFACES: &str = "Les Récents sont effacés. Aucun fichier n'a été touché.";

/// L'élément qu'un programme lancé fait entrer dans l'historique, et vrai pour un dossier.
fn a_noter(quoi: &Programme, vscode_sur_un_dossier: bool) -> Option<(PathBuf, bool)> {
    match quoi {
        Programme::Ouvrir(fichier) => Some((fichier.clone(), false)),
        Programme::ClaudeCode(dossier)
        | Programme::Codex(dossier)
        | Programme::Terminal(dossier) => Some((dossier.clone(), true)),
        Programme::VsCode(chemin) => Some((chemin.clone(), vscode_sur_un_dossier)),
        // « Ouvrir avec » fermé sans rien choisir ne se distingue pas d'un fichier ouvert.
        Programme::OuvrirAvec(_)
        // La copie d'un fichier d'ailleurs.
        | Programme::OuvrirTexte(_)
        | Programme::Adresse(_)
        | Programme::Jeu(_)
        // L'historique ne retient que ce qui est sur ce PC.
        | Programme::Distant { .. }
        | Programme::Proprietes(_)
        // Donné à la soundboard, un son n'est pas ouvert.
        | Programme::Soundboard(_)
        | Programme::MenuWindows(_) => None,
    }
}

/// Ce que devient `quoi`, lancé depuis la fenêtre `numero` : raté, il s'y dit ; parti, il entre dans
/// l'historique.
pub(super) fn issue_de(numero: u64, quoi: &Programme, vscode_sur_un_dossier: bool) -> Issue {
    let moment = recents::maintenant();
    let reussie = a_noter(quoi, vscode_sur_un_dossier).map(|(chemin, est_dossier)| {
        Arc::new(move |()| {
            let chemin = chemin.clone();
            sur_la_boucle(
                || "l'historique",
                move || recents::noter(moment, &chemin, est_dossier),
            );
        }) as _
    });
    Issue {
        ratee: avis_d_un_lancement(numero),
        reussie,
    }
}

/// L'historique a changé : chaque fenêtre qui le montre le suit.
pub(crate) fn recents_changes() {
    a_chaque_fenetre(|liaison| {
        if liaison.nav.recents_changes() {
            liaison.montrer_les_panneaux();
        }
    });
}

/// Ce que dit l'en-tête des Récents ; vide ailleurs.
pub(super) fn entete(panneau: &Panneau) -> EnteteRecentsUi {
    if !panneau.montre_les_recents() {
        return EnteteRecentsUi::default();
    }
    EnteteRecentsUi {
        compte: match panneau.nombre_de_recents() {
            0 => String::new(),
            n => elements(n),
        }
        .into(),
        a_effacer: recents::reste_a_effacer(),
    }
}

/// Défait un retrait ; l'avis le dit s'il n'en reste rien à défaire.
pub(super) fn rendre_aux_recents(fenetre: u64, retrait: Retrait) {
    if !recents::rendre(retrait) {
        agir_au_chantier(move |_| {
            let texte = RIEN_A_RENDRE.to_owned();
            vec![Suite::Avis { fenetre, texte }]
        });
    }
}

impl Liaison {
    /// Suppr : les lignes choisies quittent l'historique, jamais les éléments. L'avis offre de les rendre, et
    /// Ctrl+Z aussi.
    pub(super) fn retirer_des_recents(&mut self) {
        let Some(retrait) = recents::retirer(&self.chemins_choisis()) else {
            return;
        };
        let combien = retrait.combien();
        let retires = accorder(combien as u64, "retiré", "retirés");
        let geste = GesteDePage::Recents(retrait);
        let note = geste.clone();
        agir_au_chantier(move |c| {
            c.noter_sur_la_page(note);
            Vec::new()
        });
        // Sans attendre le tour où toutes les fenêtres suivront : l'avis part quand le choix change.
        if self.nav.recents_changes() {
            self.montrer_les_panneaux();
        }
        self.dire(format!(
            "{} {retires} des Récents. Rien n'est supprimé.",
            elements(combien)
        ));
        self.offrir_un_bouton(GesteDit::Page(geste));
        rafraichir_les_actions();
    }

    /// « Tout effacer… » : la question se pose, puis [`Self::effacer_les_recents`].
    pub(super) fn demander_a_effacer_les_recents(&mut self) {
        self.demander_confirmation(
            Boite::EffacerLesRecents,
            "Effacer tous les Récents ?".to_owned(),
            QUESTION.to_owned(),
            "Effacer",
        );
    }

    /// L'historique se vide, pour toutes les fenêtres, et son fichier avec lui. Aucun retrait n'en revient.
    pub(super) fn effacer_les_recents(&mut self) {
        recents::effacer_tout();
        agir_au_chantier(|c| {
            c.oublier_les_recents();
            Vec::new()
        });
        a_chaque_fenetre(Liaison::oublier_l_avis_des_recents);
        self.nav.recents_changes();
        self.montrer_les_panneaux();
        self.dire(EFFACES.to_owned());
        rafraichir_les_actions();
    }
}
