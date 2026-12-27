//! La boîte qui demande quoi faire avant une copie : des noms déjà pris, un dossier entier (`app/ui/boite-conflit.slint`).

use recif_core::distant::SiPris;
use recif_ui::{Conflit, FenetrePrincipale, GenreBoite};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::outil::BoiteDOutil;
use crate::liaison::{Liaison, agir};

pub(in crate::liaison) type Reponse = SiPris;

/// Ce que la boîte demande.
#[derive(Debug, PartialEq)]
pub(in crate::liaison) struct Question {
    pub titre: String,
    pub message: String,
    /// De gauche à droite ; sans réponse, il renonce.
    pub boutons: Vec<(&'static str, Option<Reponse>)>,
    /// Le rang de celui qui a le clavier d'abord.
    pub office: usize,
    /// Continuer mérite qu'on y pense : un triangle le dit.
    pub prudent: bool,
    /// Le rang de celui qui efface sans retour : rouge, avec la corbeille (R160).
    pub danger: Option<usize>,
}

/// Ce que la réponse fait.
type Suite = Box<dyn FnOnce(&mut Liaison, Reponse)>;

/// Elle porte tout ce qu'il faut pour continuer : ce que la liste devient derrière elle n'y change rien.
struct BoiteConflit {
    reponses: Vec<Option<Reponse>>,
    suite: Option<Suite>,
}

impl BoiteConflit {
    /// Le bouton de ce `rang`. Faux : la boîte se ferme.
    fn repondre(&mut self, liaison: &mut Liaison, rang: usize) -> bool {
        let reponse = self.reponses.get(rang).copied().flatten();
        if let (Some(reponse), Some(suite)) = (reponse, self.suite.take()) {
            suite(liaison, reponse);
        }
        false
    }
}

impl BoiteDOutil for BoiteConflit {
    fn fermer(self: Box<Self>, _: &mut Liaison) {}

    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}

impl Liaison {
    /// Pose `question`, et fait `suite` avec la réponse ; rien si l'utilisateur renonce. Faux si elle ne peut pas se poser.
    pub(in crate::liaison) fn demander(&mut self, question: Question, suite: Suite) -> bool {
        let boite = BoiteConflit {
            reponses: question.boutons.iter().map(|(_, r)| *r).collect(),
            suite: Some(suite),
        };
        let ouverte = self.ouvrir_la_boite(GenreBoite::Conflit, Box::new(boite));
        if let Some(ui) = self.ui.upgrade().filter(|_| ouverte) {
            let boutons = question.boutons.iter();
            let boutons = boutons.map(|(libelle, _)| SharedString::from(*libelle));
            let conflit = ui.global::<Conflit>();
            conflit.set_titre(question.titre.into());
            conflit.set_message(question.message.into());
            conflit.set_boutons(ModelRc::new(VecModel::from_iter(boutons)));
            conflit.set_office(i32::try_from(question.office).unwrap_or_default());
            conflit.set_prudent(question.prudent);
            let danger = question.danger.and_then(|rang| i32::try_from(rang).ok());
            conflit.set_danger(danger.unwrap_or(-1));
            conflit.set_question(conflit.get_question().wrapping_add(1));
        }
        ouverte
    }
}

pub(in crate::liaison) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    ui.global::<Conflit>().on_repondre(move |rang| {
        agir(numero, move |liaison| {
            liaison.dans_la_boite(|boite: &mut BoiteConflit, liaison| {
                boite.repondre(liaison, usize::try_from(rang).unwrap_or(usize::MAX))
            });
        });
    });
}
