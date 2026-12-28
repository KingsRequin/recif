//! L'assistant Android est une boîte d'outil. Sa fermeture invalide le retour en vol.
use recif_core::distant::{Ailleurs, Hote};
use recif_core::historique::Lieu;
use recif_ui::{AjoutTelephone, FenetrePrincipale, GenreBoite, SectionAilleurs};
use slint::ComponentHandle;

use super::outil::BoiteDOutil;
use crate::ailleurs::adresse::retenir_les_telephones;
use crate::exterieur::{
    self, Exterieur,
    telephone::{Demande, Suite},
};
use crate::incidents::sur_la_boucle;
use crate::liaison::{Liaison, agir};
use crate::ouvriers::{lancer, nouvelle_generation};

struct Assistant {
    generation: u64,
    occupe: bool,
}

impl BoiteDOutil for Assistant {
    fn fermer(self: Box<Self>, _: &mut Liaison) {}
    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}

impl Liaison {
    pub(in crate::liaison) fn ajouter_telephone(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let assistant = Assistant {
            generation: nouvelle_generation(),
            occupe: false,
        };
        if !self.ouvrir_la_boite(GenreBoite::Telephone, Box::new(assistant)) {
            return;
        }
        let ajout = ui.global::<AjoutTelephone>();
        ajout.set_message(Default::default());
        ajout.set_occupe(false);
        ajout.set_associe(false);
        ajout.set_installe(self.barre.hotes().telephone());
    }

    fn demander_au_telephone(&mut self, demande: Demande) {
        self.dans_la_boite(|assistant: &mut Assistant, liaison| {
            let Some(ui) = liaison.ui.upgrade() else {
                return false;
            };
            if assistant.occupe {
                return true;
            }
            let ajout = ui.global::<AjoutTelephone>();
            if !exterieur::avec(Exterieur::hotes_reels) {
                ajout.set_message("Aucune connexion dans la fenêtre d’essai.".into());
                return true;
            }
            let generation = assistant.generation;
            let numero = liaison.numero;
            assistant.occupe = true;
            ajout.set_occupe(true);
            ajout.set_message(
                match demande {
                    Demande::Installer => "Installation des outils Android en cours…",
                    Demande::Verifier => "Recherche des outils Android…",
                    Demande::Associer(..) => "Association et recherche du téléphone…",
                    Demande::Connecter(_) => "Connexion au téléphone…",
                }
                .into(),
            );
            if lancer("recif-telephone", move || {
                let suite = demande.executer();
                sur_la_boucle(
                    || "Ajout du téléphone",
                    move || {
                        agir(numero, move |l| l.reponse_du_telephone(generation, suite));
                    },
                );
            })
            .is_err()
            {
                assistant.occupe = false;
                ajout.set_occupe(false);
                ajout.set_message("Impossible de démarrer la tâche. Réessaie.".into());
            }
            true
        });
    }

    fn reponse_du_telephone(&mut self, generation: u64, suite: Suite) {
        let mut ouvrir = None;
        self.dans_la_boite(|assistant: &mut Assistant, liaison| {
            if assistant.generation != generation {
                return true;
            }
            let Some(ui) = liaison.ui.upgrade() else {
                return false;
            };
            let ajout = ui.global::<AjoutTelephone>();
            assistant.occupe = false;
            ajout.set_occupe(false);
            let message = match suite {
                Suite::Pret => {
                    liaison.barre.relire_les_hotes();
                    ajout.set_installe(true);
                    ""
                }
                Suite::Associe => {
                    ajout.set_associe(true);
                    "Association réussie. La détection automatique n’a pas abouti. Utilise maintenant le port de connexion."
                }
                Suite::Echec(message) => message,
                Suite::Ouvrir(appareil) => {
                    ouvrir = Some(appareil);
                    return false;
                }
            };
            ajout.set_message(message.into());
            true
        });
        if let Some(appareil) = ouvrir {
            retenir_les_telephones(std::iter::once((appareil.serie.clone(), appareil.nom)));
            let lieu = Ailleurs::Depart(Hote::Telephone(appareil.serie));
            self.ouvrir_le_lieu(Lieu::ailleurs(lieu), false);
        }
    }
}

#[cfg(test)]
pub(crate) fn retour_du_telephone(numero: u64) -> impl Fn(Suite) {
    let mut generation = None;
    super::super::essais::changer(numero, |l| {
        l.dans_la_boite(|assistant: &mut Assistant, _| {
            generation = Some(assistant.generation);
            true
        });
    });
    let generation = generation.expect("assistant Android ouvert");
    move |suite| agir(numero, move |l| l.reponse_du_telephone(generation, suite))
}

pub(in crate::liaison) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    ui.global::<SectionAilleurs>()
        .on_ajouter_telephone(move || agir(numero, Liaison::ajouter_telephone));
    let ajout = ui.global::<AjoutTelephone>();
    ajout.on_installer(move || agir(numero, |l| l.demander_au_telephone(Demande::Installer)));
    ajout.on_verifier(move || agir(numero, |l| l.demander_au_telephone(Demande::Verifier)));
    ajout.on_soumettre(move |adresse, code, connexion| {
        let demande = if connexion {
            Demande::Connecter(adresse.into())
        } else {
            Demande::Associer(adresse.into(), code.into())
        };
        agir(numero, move |l| l.demander_au_telephone(demande));
    });
}
