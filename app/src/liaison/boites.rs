//! La boîte ouverte d'une fenêtre (`app/ui/boites.slint`) : une seule à la fois, et tant qu'elle attend sa
//! réponse, aucune action ne se fait derrière elle.

pub(super) mod conflit;
pub(super) mod details;
pub(super) mod docker;
pub(super) mod licences;
pub(super) mod outil;
pub(super) mod page;
mod suppression;
pub(super) mod telephone;

use recif_core::pages::IdPage;
use recif_ui::{Boites, GenreBoite, SigneDeBoite};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use self::docker::QuestionDeDocker;
use self::outil::BoiteDOutil;
use self::page::Edition;
use self::suppression::rendre_la_reserve;
use super::corbeille::QuestionDuVidage;
use super::{Liaison, Regard};
use crate::actions::chantier::agir_au_chantier;

/// Le bouton d'une suppression.
pub(super) const SUPPRIMER: &str = "Supprimer";

/// Ce que la boîte ouverte attend.
pub(super) enum Boite {
    /// La réponse à une suppression définitive (Maj+Suppr, dessin C) : la réserve que le chantier en tient
    /// (R725), et ce qu'elle suppose. Un autre onglet, un autre dossier, une relecture ou un autre choix
    /// ferment la boîte sans rien effacer.
    Suppression { regard: Box<Regard>, reserve: u64 },
    /// La réponse à la suppression d'une page.
    SuppressionDePage(IdPage),
    /// La réponse à « Vider la corbeille ? ».
    ViderLaCorbeille(QuestionDuVidage),
    /// La réponse à « Effacer tous les Récents ? ».
    EffacerLesRecents,
    /// La réponse à « Arrêter « web » ? », ou à son redémarrage.
    Docker(QuestionDeDocker),
    /// Le nom et le signe d'une page.
    Edition(Edition),
    /// Celle d'un outil, qui la mène lui-même.
    Outil(Box<dyn BoiteDOutil>),
}

impl Boite {
    fn signe(&self) -> SigneDeBoite {
        match self {
            Self::EffacerLesRecents => SigneDeBoite::Gomme,
            Self::Docker(question) => question.signe(),
            Self::Suppression { .. }
            | Self::SuppressionDePage(_)
            | Self::ViderLaCorbeille(_)
            | Self::Edition(_)
            | Self::Outil(_) => SigneDeBoite::Corbeille,
        }
    }
}

impl Liaison {
    /// Une boîte va s'ouvrir. Un menu ou la vue en grand, ouverts pendant qu'elle se préparait, lui prendraient le
    /// clavier : ils se ferment.
    fn laisser_le_clavier_a_la_boite(&mut self) {
        self.passer_a_autre_chose();
        self.fermer_menu_actions();
        self.fermer_en_grand();
    }

    /// `bouton` : ce que dit celui qui confirme.
    pub(super) fn demander_confirmation(
        &mut self,
        boite: Boite,
        titre: String,
        message: String,
        bouton: &str,
    ) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        self.laisser_le_clavier_a_la_boite();
        let boites = ui.global::<Boites>();
        boites.set_signe(boite.signe());
        self.boite = Some(boite);
        boites.set_titre(titre.into());
        boites.set_message(message.into());
        boites.set_bouton(bouton.into());
        boites.set_choix(ModelRc::default());
        boites.set_genre(GenreBoite::Confirmation);
    }

    /// « Vider la corbeille ? », avec de quoi n'en vider qu'un disque s'il y en a plusieurs.
    pub(super) fn demander_le_vidage(&mut self, question: QuestionDuVidage) {
        let choix = question.choix().into_iter().map(SharedString::from);
        let choix = ModelRc::new(VecModel::from(choix.collect::<Vec<_>>()));
        let boite = Boite::ViderLaCorbeille(question);
        let titre = "Vider la corbeille ?".to_owned();
        self.demander_confirmation(boite, titre, String::new(), "Vider");
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Boites>().set_choix(choix);
        }
        self.montrer_la_question();
    }

    /// Ce que la question du vidage dit du disque choisi.
    pub(super) fn montrer_la_question(&self) {
        if let (Some(Boite::ViderLaCorbeille(question)), Some(ui)) =
            (&self.boite, self.ui.upgrade())
        {
            let boites = ui.global::<Boites>();
            boites.set_message(question.message().into());
            boites.set_choisi(question.choisi() as i32);
        }
    }

    /// « Supprimer », ou « Vider », dans une confirmation.
    pub(super) fn confirmer(&mut self) {
        match self.fermer_la_boite() {
            Some(Boite::Suppression { regard, reserve }) => {
                self.supprimer_la_reserve(&regard, reserve);
            }
            Some(Boite::SuppressionDePage(id)) => self.supprimer_la_page(&id),
            Some(Boite::ViderLaCorbeille(question)) => {
                let quoi = question.a_vider(self.numero);
                agir_au_chantier(move |c| c.vider_la_corbeille(quoi));
            }
            Some(Boite::EffacerLesRecents) => self.effacer_les_recents(),
            Some(Boite::Docker(QuestionDeDocker { alias, action })) => {
                self.lancer_sur_docker(alias, action);
            }
            Some(Boite::Outil(boite)) => boite.fermer(self),
            Some(Boite::Edition(_)) | None => {}
        }
    }

    /// « Annuler », Échap, ou un clic sur le voile d'une confirmation : la boîte se ferme, rien n'est fait.
    pub(super) fn renoncer(&mut self) {
        match self.fermer_la_boite() {
            Some(Boite::Suppression { reserve, .. }) => rendre_la_reserve(reserve),
            Some(Boite::Outil(boite)) => boite.fermer(self),
            Some(
                Boite::SuppressionDePage(_)
                | Boite::ViderLaCorbeille(_)
                | Boite::EffacerLesRecents
                | Boite::Docker(_)
                | Boite::Edition(_),
            )
            | None => {}
        }
    }

    /// Ferme la boîte, et rend ce qu'elle attendait.
    fn fermer_la_boite(&mut self) -> Option<Boite> {
        let boite = self.boite.take();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Boites>().set_genre(GenreBoite::Aucune);
        }
        self.reprendre_les_reglages();
        boite
    }

    /// La boîte C se ferme d'elle-même, sans rien effacer, quand ce qu'elle confirme a changé
    /// (onglet, dossier, choix) : une relecture qui retrouve le même choix la laisse ouverte. Celle du
    /// vidage, quand l'onglet n'est plus sur la corbeille ; ce qu'elle contient se recompte en la vidant. Celle
    /// des Récents, de même. Celle d'un outil en juge seule.
    pub(super) fn garder_la_confirmation(&mut self) {
        self.suivre_la_boite_d_outil();
        let tient = match &self.boite {
            Some(Boite::Suppression { regard, .. }) => regard.tient(&self.nav),
            Some(Boite::ViderLaCorbeille(_)) => self.nav.panneau().montre_la_corbeille(),
            Some(Boite::EffacerLesRecents) => self.nav.panneau().montre_les_recents(),
            // Celle de Docker porte ce qui partira, quoi qui se relise derrière elle.
            Some(
                Boite::SuppressionDePage(_)
                | Boite::Docker(_)
                | Boite::Edition(_)
                | Boite::Outil(_),
            )
            | None => true,
        };
        if !tient {
            self.renoncer();
        }
    }
}
