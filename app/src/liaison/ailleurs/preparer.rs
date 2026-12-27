//! Un geste vers un lieu distant se prépare : ce qui se cherche hors du fil de l'interface, et ce qui se demande avant de commencer.
//! Sa place est gardée au chantier dès le geste. Les gestes d'une fenêtre se préparent l'un après l'autre : aucun n'en annule un
//! autre.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::DemandeDistante;

use crate::actions::chantier::{
    DuGlisser, Origine, agir_au_chantier, avec_chantier, chantier_libre,
};
use crate::incidents::sur_la_boucle;
use crate::liaison::actions::suivre_les_hotes_occupes;
use crate::liaison::avis::est_a_l_ecran;
use crate::liaison::boites::conflit::{Question, Reponse};
use crate::liaison::outils::archives::est_occupee;
use crate::liaison::{Liaison, agir, dire};
use crate::ouvriers::Retour;

const FENETRE_FERMEE: &str = "Rien n'a été fait : la fenêtre s'est fermée avant.";
/// Une question ne peut pas se poser.
const SANS_REPONSE: &str = "Rien n'a été fait : une autre question attend sa réponse.";

/// La place d'un geste qui se prépare. Elle passe d'une recherche à une question ; perdue sans que rien ne soit parti, quelle qu'en
/// soit la raison, rien ne se fait, ce qui l'attendait l'apprend, et le geste suivant se prépare.
pub(super) struct Place {
    fenetre: u64,
    id: u64,
    jeton: Jeton,
}

impl Drop for Place {
    fn drop(&mut self) {
        let (fenetre, id) = (self.fenetre, self.id);
        sur_la_boucle(
            || "la fin de ce qui se préparait",
            move || {
                agir_au_chantier(move |c| c.rendre_la_place(id));
                agir(fenetre, move |liaison| liaison.finir_la_preparation(id));
            },
        );
    }
}

type Commencer = Box<dyn FnOnce(&mut Liaison, Place)>;
type Suite = Box<dyn FnOnce(&mut Liaison, Place, Reponse)>;

/// Ce qui se prépare dans une fenêtre.
#[derive(Default)]
pub(in crate::liaison) struct Preparations {
    /// Le numéro de celle qui a la main.
    courante: Option<u64>,
    suivantes: VecDeque<(Place, Commencer)>,
    /// Sa question, qui attend que l'utilisateur ait fini autre chose.
    question: Option<(Place, Question, Suite)>,
}

impl Preparations {
    /// Une question qui attend l'utilisateur n'est pas du travail.
    pub(in crate::liaison) fn en_cours(&self) -> bool {
        self.courante.is_some() && self.question.is_none()
    }
}

impl Liaison {
    /// Garde la place de `visee`, telle qu'on la connaît au geste, puis fait `commencer` dès que les gestes d'avant sont prêts.
    pub(super) fn preparer(
        &mut self,
        origine: Origine,
        visee: DemandeDistante,
        commencer: impl FnOnce(&mut Self, Place) + 'static,
    ) {
        self.preparer_un_depot(origine, visee, DuGlisser::default(), commencer);
    }

    /// De même, pour ce qui vient de `glisser` : sa source apprend la fin, quoi qu'il arrive.
    pub(super) fn preparer_un_depot(
        &mut self,
        origine: Origine,
        visee: DemandeDistante,
        glisser: DuGlisser,
        commencer: impl FnOnce(&mut Self, Place) + 'static,
    ) {
        let numero = self.numero;
        if !chantier_libre() {
            slint::Timer::single_shot(Duration::ZERO, move || {
                let commencer: Commencer = Box::new(commencer);
                agir(numero, move |liaison| {
                    liaison.garder_la_place(origine, visee, glisser, commencer);
                });
            });
            return;
        }
        self.garder_la_place(origine, visee, glisser, Box::new(commencer));
    }

    fn garder_la_place(
        &mut self,
        origine: Origine,
        visee: DemandeDistante,
        glisser: DuGlisser,
        commencer: Commencer,
    ) {
        let fin = glisser.fin.clone();
        let Some((id, jeton)) = avec_chantier(|c| c.garder_la_place(origine, visee, glisser))
        else {
            if let Some(fin) = fin {
                fin.appeler(None);
            }
            return self.dire(SANS_REPONSE.to_owned());
        };
        let place = Place {
            fenetre: self.numero,
            id,
            jeton,
        };
        self.preparations.suivantes.push_back((place, commencer));
        self.montrer_operation();
        suivre_les_hotes_occupes();
        self.preparer_la_suivante();
    }

    /// `id` est prête, ou ne se fera pas. Sans effet si elle avait déjà passé la main.
    pub(in crate::liaison) fn finir_la_preparation(&mut self, id: u64) {
        if self.preparations.courante == Some(id) {
            self.preparations.courante = None;
            self.preparer_la_suivante();
        }
    }

    fn preparer_la_suivante(&mut self) {
        while self.preparations.courante.is_none()
            && let Some((place, commencer)) = self.preparations.suivantes.pop_front()
        {
            if self.tient_encore(&place) {
                self.preparations.courante = Some(place.id);
                commencer(self, place);
            }
        }
    }

    /// Faux si `place` a été arrêtée, ou si ce qu'elle attendait la rend dangereuse : c'est alors dit.
    fn tient_encore(&mut self, place: &Place) -> bool {
        let etat = avec_chantier(|c| (c.se_prepare(place.id), c.refus_de(place.id)));
        match etat {
            Some((true, None)) => true,
            Some((true, Some(refus))) => {
                self.dire(refus.to_owned());
                false
            }
            Some((false, _)) | None => false,
        }
    }

    /// Fait chercher par `demander`, puis fait `suite` avec ce qui revient, dans cette fenêtre. Fermée ou arrêtée entre-temps, elle
    /// ne le reçoit pas : rien ne s'est encore fait.
    pub(super) fn chercher_puis<T: Send + 'static>(
        &mut self,
        place: Place,
        demander: impl FnOnce(Jeton, Retour<T>),
        suite: impl FnOnce(&mut Self, Place, T) + Send + 'static,
    ) {
        let numero = self.numero;
        let jeton = place.jeton.clone();
        let suite = Mutex::new(Some((place, suite)));
        let retour: Retour<T> = Arc::new(move |trouve| {
            let suite = suite.lock().unwrap_or_else(PoisonError::into_inner).take();
            let Some((place, suite)) = suite else {
                return;
            };
            sur_la_boucle(
                || "ce qu'un geste vers un lieu distant attendait",
                move || {
                    if !est_a_l_ecran(numero) {
                        return dire(numero, FENETRE_FERMEE.to_owned());
                    }
                    agir(numero, move |liaison| {
                        if liaison.tient_encore(&place) {
                            suite(liaison, place, trouve);
                        }
                    });
                },
            );
        });
        demander(jeton, retour);
    }

    /// Pose `question`, et fait `suite` avec la réponse. Sans réponse, rien ne se fait. L'utilisateur tape, choisit dans un menu
    /// ou répond à une autre : elle attend qu'il ait fini.
    pub(super) fn poser_la_question(
        &mut self,
        place: Place,
        question: Question,
        suite: impl FnOnce(&mut Self, Place, Reponse) + 'static,
    ) {
        if est_occupee(self) {
            self.preparations.question = Some((place, question, Box::new(suite)));
            return;
        }
        let id = place.id;
        let en_question = move |ouverte| {
            agir_au_chantier(move |c| {
                c.mettre_en_question(id, ouverte);
                Vec::new()
            });
        };
        let suite = move |liaison: &mut Self, reponse| {
            en_question(false);
            suite(liaison, place, reponse);
        };
        match self.demander(question, Box::new(suite)) {
            true => en_question(true),
            false => self.dire(SANS_REPONSE.to_owned()),
        }
    }

    /// La question qui attendait se pose, si l'utilisateur a fini, une fois fait ce que ce geste a commencé. Appelée souvent.
    pub(in crate::liaison) fn reprendre_la_question(&self) {
        if self.preparations.question.is_none() {
            return;
        }
        let numero = self.numero;
        sur_la_boucle(
            || "une question qui attendait l'utilisateur",
            move || {
                agir(numero, |liaison| {
                    if !est_occupee(liaison)
                        && let Some((place, question, suite)) = liaison.preparations.question.take()
                        && liaison.tient_encore(&place)
                    {
                        liaison.poser_la_question(place, question, suite);
                    }
                });
            },
        );
    }

    /// Tout est répondu : `remplir` complète la demande, qui part.
    pub(super) fn laisser_partir(
        &self,
        place: Place,
        remplir: impl FnOnce(&mut DemandeDistante) + 'static,
    ) {
        agir_au_chantier(move |c| {
            let suites = c.lancer_la_preparee(place.id, remplir);
            drop(place);
            suites
        });
    }

    /// [`Self::laisser_partir`], pour la copie ouverte `numero` : sa fin ira à `ouvrir::finir`.
    pub(super) fn laisser_partir_la_copie(
        &self,
        place: Place,
        numero: u64,
        libelle: String,
        remplir: impl FnOnce(&mut DemandeDistante) + 'static,
    ) {
        let id = place.id;
        agir_au_chantier(move |c| {
            c.pour_une_copie(id, numero, libelle);
            Vec::new()
        });
        self.laisser_partir(place, remplir);
    }

    /// Les sources de cet envoi, telles que ce qui a fini depuis le geste les a laissées.
    pub(super) fn sources_de(&self, place: &Place) -> Vec<PathBuf> {
        avec_chantier(|c| c.sources_de(place.id)).unwrap_or_default()
    }

    /// Relues, ces sources de l'envoi ne sont plus là.
    pub(super) fn retirer_les_absentes(&self, place: &Place, absentes: Vec<PathBuf>) {
        let id = place.id;
        if !absentes.is_empty() {
            agir_au_chantier(move |c| c.retirer_les_absentes(id, absentes));
        }
    }
}
