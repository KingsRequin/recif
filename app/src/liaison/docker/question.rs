//! Avant d'arrêter ou de redémarrer : les conteneurs se relisent, avec ce que le geste entraînerait, puis la question s'ouvre
//! (R2573, R2670). L'attente se voit dès le clic, s'annule, et ne finit jamais sans un mot (R2671).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_core::apercu::Jeton;
use recif_core::distant::docker::GesteDocker;
use recif_core::distant::{Alias, Hote};

use super::gestes::{montrer_partout, refus_du_geste, refus_du_geste_entier};
use super::menu::partie_de_la;
use crate::exterieur;
use crate::incidents::sur_la_boucle;
use crate::liaison::avis::GesteDit;
use crate::liaison::boites::docker::QuestionDeDocker;
use crate::liaison::{Liaison, agir};
use crate::navigation::Navigation;
use crate::ouvriers::{DockerLu, nouvelle_generation, relire_docker};
use crate::panneau::IdDeLigne;
use crate::raccourcis::phrase_de_docker;

/// La question d'une fenêtre, tant que ses conteneurs se relisent.
pub(in crate::liaison) struct QuestionEnAttente {
    demande: u64,
    alias: Alias,
    visee: IdDeLigne,
    geste: GesteDocker,
    /// L'onglet d'où elle est partie.
    onglet: u64,
    _lecture: Lecture,
}

/// Lâchée, la lecture ne sert plus à personne, et s'arrête.
struct Lecture(Arc<AtomicU64>);

impl Lecture {
    fn jeton(&self) -> Jeton {
        Jeton::new(Arc::clone(&self.0), 0)
    }
}

impl Drop for Lecture {
    fn drop(&mut self) {
        self.0.store(1, Ordering::Relaxed);
    }
}

impl QuestionEnAttente {
    /// L'utilisateur est toujours devant la ligne qu'elle vise. Une relecture a pu l'ôter : la réponse le dira.
    fn tient(&self, nav: &Navigation) -> bool {
        let panneau = nav.panneau();
        nav.numero_onglet() == self.onglet
            && panneau.docker() == Some(&self.alias)
            && (panneau.ligne_de_docker()).is_none_or(|ligne| ligne.id() == self.visee)
    }
}

fn rien_n_est_fait(geste: GesteDocker) -> &'static str {
    match geste {
        GesteDocker::Demarrer => "Rien n'a été démarré",
        GesteDocker::Arreter => "Rien n'a été arrêté",
        GesteDocker::Redemarrer => "Rien n'a été redémarré",
    }
}

impl Liaison {
    /// La question de `geste` sur `visee` s'ouvrira une fois ses conteneurs relus.
    pub(super) fn relire_avant_la_question(
        &mut self,
        alias: Alias,
        visee: IdDeLigne,
        geste: GesteDocker,
    ) {
        let (demande, numero) = (nouvelle_generation(), self.numero);
        let lecture = Lecture(Arc::default());
        let jeton = lecture.jeton();
        let chez = alias.clone();
        let retour = move |lu: DockerLu| {
            let alias = chez.clone();
            sur_la_boucle(
                || "les conteneurs relus avant une question",
                move || {
                    if let Ok((parc, _)) = &lu {
                        montrer_partout(&alias, parc);
                    }
                    agir(numero, move |liaison| {
                        liaison.ouvrir_la_question(demande, lu)
                    });
                },
            );
        };
        self.dire(format!("Je relis {}…", alias.texte()));
        self.offrir_un_bouton(GesteDit::Question);
        self.question_de_docker = Some(QuestionEnAttente {
            demande,
            alias: alias.clone(),
            visee,
            geste,
            onglet: self.nav.numero_onglet(),
            _lecture: lecture,
        });
        relire_docker(alias, jeton, Arc::new(retour));
    }

    /// Tout est relu : la question s'ouvre, ou la barre d'état dit pourquoi elle ne s'ouvre pas.
    fn ouvrir_la_question(&mut self, demande: u64, lu: DockerLu) {
        let attendue = self.question_de_docker.take_if(|q| q.demande == demande);
        let Some(question) = attendue else {
            return;
        };
        self.oublier_l_avis_de_la_question();
        let (alias, geste) = (question.alias, question.geste);
        let (parc, reglages) = match lu {
            Ok(lu) => lu,
            Err(panne) => {
                return self.dire(format!(
                    "{}. {}",
                    rien_n_est_fait(geste),
                    phrase_de_docker(panne)
                ));
            }
        };
        let vise = match &question.visee {
            IdDeLigne::Conteneur(id) => (parc.conteneurs().find(|c| c.id == *id))
                .map(|c| (refus_du_geste(&alias, geste, c), parc.viser(geste, id))),
            IdDeLigne::Projet(nom) => (parc.projets.iter().find(|p| p.nom == *nom)).map(|p| {
                let refus = refus_du_geste_entier(&alias, geste, p);
                (refus, parc.viser_le_projet(geste, nom))
            }),
            IdDeLigne::Seuls => None,
        };
        match vise {
            Some(("", Some(action))) => {
                let action = action.eclairer(&parc, reglages);
                self.demander_a_docker(QuestionDeDocker { alias, action });
            }
            Some((refus, _)) if !refus.is_empty() => self.dire(format!("{refus}.")),
            _ => self.dire(partie_de_la(&question.visee).to_owned()),
        }
    }

    pub(in crate::liaison) fn prepare_une_question(&self) -> bool {
        self.question_de_docker.is_some()
    }

    /// Elle s'ouvrira d'elle-même : un essai ne fait pas taire son serveur.
    pub(in crate::liaison) fn une_question_viendra(&self) -> bool {
        self.question_de_docker.as_ref().is_some_and(|question| {
            let hote = Hote::Serveur(question.alias.clone());
            !exterieur::avec(|e| e.fictif().is_some_and(|f| f.lieux.se_tait(&hote)))
        })
    }

    /// La question qui se prépare ne s'ouvrira pas ; `pourquoi` finit la phrase qui le dit.
    fn laisser_la_question(&mut self, pourquoi: &str) {
        if let Some(question) = self.question_de_docker.take() {
            self.oublier_l_avis_de_la_question();
            self.dire(format!("{}{pourquoi}", rien_n_est_fait(question.geste)));
        }
    }

    /// « Annuler », ou Échap.
    pub(in crate::liaison) fn annuler_la_question(&mut self) {
        self.laisser_la_question(".");
    }

    /// Une boîte s'ouvre, ou l'utilisateur n'est plus devant ce qu'il visait : la question le surprendrait.
    pub(in crate::liaison) fn passer_a_autre_chose(&mut self) {
        self.laisser_la_question(" : tu es passé à autre chose.");
    }

    pub(in crate::liaison) fn suivre_la_question_de_docker(&mut self) {
        let question = self.question_de_docker.as_ref();
        if question.is_some_and(|question| !question.tient(&self.nav)) {
            self.passer_a_autre_chose();
        }
    }
}
