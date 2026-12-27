//! Les gestes propres à la page Jeux : masquer, remontrer, trier. Comme ceux des autres pages, ils ne changent
//! qu'elle, et Ctrl+Z les défait.

mod choisir;
mod lancer;

use std::path::PathBuf;

use recif_core::format::{accorder, elements};
use recif_core::magasins::releve::Releve;
use recif_core::pages::{GesteDePage, JeuMontre, OrdreDesFiches, Pages};
use recif_ui::BoutonDeJeu;

use super::page::Change;
use crate::actions::{Action, JeuSeul, SurLesJeux};
use crate::liaison::Liaison;
use crate::pages;

/// Un jeu trouvé se masque, un jeu ajouté à la main quitte la page ; l'avis dit lesquels. `page` : ce qui la nomme.
pub(super) fn ecarter(
    pages: &mut Pages,
    releve: &Releve,
    chemins: &[PathBuf],
    page: &str,
) -> Change {
    let Some(geste) = pages.ecarter_des_jeux(releve, chemins) else {
        return Change::sans_avis(None);
    };
    let (masques, retires) = geste.ecartes();
    let mut dits = Vec::new();
    if masques > 0 {
        let accord = accorder(masques as u64, "jeu masqué", "jeux masqués");
        dits.push(format!("{masques} {accord}"));
    }
    if retires > 0 {
        let accord = accorder(retires as u64, "retiré", "retirés");
        dits.push(format!("{} {accord} de {page}", elements(retires)));
    }
    Change::dit(
        Some(GesteDePage::Jeux(geste)),
        format!("{}.", dits.join(", ")),
    )
}

impl Liaison {
    /// Ce qui est à dire de la page Jeux, si la liste la montre.
    pub(super) fn sur_les_jeux(&self) -> Option<SurLesJeux> {
        let panneau = self.nav.panneau();
        if !panneau.montre_les_jeux() {
            return None;
        }
        let ordre = pages::avec(Pages::ordre_des_jeux);
        let mut sur = SurLesJeux {
            masques_de_la_page: panneau.jeux_masques(),
            masques_montres: panneau.montre_les_masques(),
            par_nom: ordre != Ok(OrdreDesFiches::Choisi),
            seul: self.jeu_choisi().map(|jeu| JeuSeul {
                a_lancer: jeu.a_lancer().is_some(),
                sans_magasin: jeu.releve.is_none(),
                sauvegardes: jeu.reglages.sauvegardes.is_some(),
            }),
            ..SurLesJeux::default()
        };
        let contenu = panneau.contenu();
        for entree in contenu.selection.choisies(contenu.entrees()) {
            let jeu = contenu.fiche(&entree.nom).and_then(|f| f.jeu.as_deref());
            match jeu {
                Some(jeu) if jeu.reglages.masque => sur.masques += 1,
                Some(jeu) if jeu.releve.is_some() => sur.a_masquer += 1,
                _ => sur.a_retirer += 1,
            }
        }
        Some(sur)
    }

    /// Une action qui vise le jeu choisi, seul.
    pub(super) fn agir_sur_le_jeu(&mut self, action: Action) {
        let Some(jeu) = self.jeu_choisi() else {
            return;
        };
        match action {
            Action::LancerLeJeu => self.bouton_de_jeu(&jeu, BoutonDeJeu::Lancer),
            Action::OuvrirLesSauvegardes => self.bouton_de_jeu(&jeu, BoutonDeJeu::Sauvegardes),
            Action::ChoisirLeProgramme => self.bouton_de_jeu(&jeu, BoutonDeJeu::Programme),
            Action::ChoisirLesSauvegardes => self.choisir_les_sauvegardes(&jeu),
            Action::ChoisirUneImage => self.choisir_une_image(&jeu),
            _ => {}
        }
    }

    /// Un bouton de la carte de `jeu`. Le choix ne bouge pas.
    pub(in crate::liaison) fn bouton_de_jeu(&mut self, jeu: &JeuMontre, bouton: BoutonDeJeu) {
        if !self.quitter_le_renommage() {
            return;
        }
        match bouton {
            BoutonDeJeu::Lancer => self.lancer_le_jeu(jeu),
            BoutonDeJeu::Programme => self.choisir_le_programme(jeu),
            BoutonDeJeu::Dossier => self.ouvrir_le_dossier_du_jeu(jeu),
            BoutonDeJeu::Sauvegardes => {
                if let Some(dossier) = jeu.reglages.sauvegardes.clone() {
                    self.ouvrir_les_sauvegardes(dossier);
                }
            }
        }
    }

    pub(super) fn ecarter_les_jeux(&mut self) {
        let releve = self.nav.panneau().releve_des_jeux();
        let chemins = self.chemins_choisis();
        self.changer_la_page(|pages| ecarter(pages, &releve, &chemins, "la page"));
    }

    pub(super) fn remontrer_les_jeux(&mut self) {
        let releve = self.nav.panneau().releve_des_jeux();
        let chemins = self.chemins_choisis();
        self.changer_la_page(|pages| {
            let geste = pages.remontrer_des_jeux(&releve, &chemins);
            let revenus = geste.as_ref().map_or(0, |geste| geste.revenus());
            let jeux = accorder(revenus as u64, "jeu", "jeux");
            let montres = accorder(revenus as u64, "montré", "montrés");
            let avis = format!("{revenus} {jeux} de nouveau {montres}.");
            Change::dit(geste.map(GesteDePage::Jeux), avis)
        });
    }

    /// Les jeux masqués se montrent aussi, ou se cachent de nouveau. Cet onglet seul le retient.
    pub(super) fn basculer_les_masques(&mut self) {
        let montres = self.nav.panneau().montre_les_masques();
        if self.nav.panneau_mut().montrer_les_masques(!montres) {
            self.montrer_panneau(self.nav.actif());
        }
        self.montrer_actions();
    }

    /// Par nom, ou dans l'ordre choisi. Les pages le retiennent, pour toutes les fenêtres.
    pub(super) fn trier_les_jeux(&mut self) {
        self.changer_la_page(|pages| {
            let ordre = match pages.ordre_des_jeux() {
                OrdreDesFiches::Choisi => OrdreDesFiches::ParNom,
                OrdreDesFiches::ParNom => OrdreDesFiches::Choisi,
            };
            Change::sans_avis(pages.trier_les_jeux(ordre).map(GesteDePage::Jeux))
        });
    }
}
