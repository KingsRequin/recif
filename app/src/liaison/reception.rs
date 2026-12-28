//! Ce que les ouvriers d'une fenêtre lui rapportent, et ce qu'elle en remontre.

use recif_apercu::office::EvenementOffice;
use recif_apercu::video::EvenementLecteur;
use recif_core::disposition::Cote;

use super::comparaison::Comparee;
use super::docker::suivre_docker_partout;
use super::{Liaison, a_chaque_fenetre};
use crate::ailleurs::tenus;
use crate::apercu::ReponseApercu;
use crate::barre_laterale::Rapport;
use crate::essai::arrets;
use crate::liste::ReponseListe;
use crate::navigation::Evenement;
use crate::pixels::ImagePrete;

/// Ce que les ouvriers d'une fenêtre lui rapportent.
pub(super) enum Message {
    Navigation(Evenement),
    /// Un ouvrier de la liste de ce côté.
    Liste(Cote, ReponseListe),
    Barre(Rapport),
    Apercu(ReponseApercu),
    ImageApercu(ImagePrete),
    Lecteur(EvenementLecteur),
    /// Ce que l'hôte des documents Office de cette fenêtre annonce.
    Office(EvenementOffice),
    Comparaison(Comparee),
}

impl Message {
    /// Son nom, pour dire ce que faisait l'interface pendant un arrêt.
    fn nom(&self) -> &'static str {
        match self {
            Self::Navigation(evenement) => evenement.nom(),
            Self::Liste(..) => "une réponse pour la liste",
            Self::Barre(_) => "les disques",
            Self::Apercu(_) => "une réponse pour l'aperçu",
            Self::ImageApercu(_) => "une image de l'aperçu",
            Self::Lecteur(_) => "le lecteur de vidéo",
            Self::Office(_) => "un document Office",
            Self::Comparaison(_) => "la comparaison",
        }
    }
}

impl Liaison {
    /// Une réponse d'ouvrier : seul ce qu'elle a changé se remontre, dans son panneau, et seulement
    /// pour l'onglet qu'il montre.
    pub(super) fn recevoir(&mut self, message: Message) {
        let nom = message.nom();
        arrets::pendant(|| nom, || self.recevoir_ce(message));
    }

    fn recevoir_ce(&mut self, message: Message) {
        let evenement = match message {
            Message::Liste(cote, reponse) => {
                self.recevoir_de_la_liste(cote, reponse);
                return;
            }
            Message::Apercu(reponse) => {
                self.recevoir_apercu(reponse);
                return;
            }
            Message::ImageApercu(reponse) => {
                self.recevoir_l_image(reponse);
                return;
            }
            Message::Lecteur(evenement) => {
                self.recevoir_du_lecteur(evenement);
                return;
            }
            Message::Office(evenement) => {
                self.recevoir_d_office(&evenement);
                return;
            }
            Message::Comparaison(comparee) => {
                self.recevoir_la_comparaison(comparee);
                return;
            }
            Message::Barre(rapport) => {
                let reseau = matches!(rapport, Rapport::Reseau(_));
                let des_serveurs = matches!(rapport, Rapport::Serveurs(_));
                let apparus = self.barre.recevoir(rapport).unwrap_or_else(|message| {
                    self.dire(message.to_owned());
                    None
                });
                if (reseau || des_serveurs)
                    && let Some(ui) = self.ui.upgrade()
                {
                    self.marquer_l_hote_ouvert(&ui);
                }
                if apparus.is_some() || des_serveurs {
                    // La page des réglages montre chaque disque et chaque serveur.
                    self.remontrer_les_reglages();
                }
                // Un onglet dont le disque est parti, ou revenu, se relit (sauf fenêtre
                // cachée : elle relira tout en se remontrant) ; sinon, seul l'espace libre du
                // disque du dossier a pu changer.
                if let Some(apparus) = apparus
                    && self
                        .nav
                        .volumes_changes(|l| self.barre.a_le_disque(l), &apparus)
                {
                    self.montrer_les_panneaux();
                } else if let Some(ui) = self.ui.upgrade() {
                    for cote in Cote::TOUS {
                        self.montrer_etat(&ui, cote);
                    }
                }
                return;
            }
            Message::Navigation(evenement) => evenement,
        };
        if evenement.dit_everything_lance() {
            a_chaque_fenetre(|liaison| liaison.nav.mesurer_everything_lance());
        }
        let de_docker = evenement.vient_de_docker();
        let tenus = tenus::combien();
        let effets = self.naviguer(evenement);
        if de_docker {
            suivre_docker_partout();
        }
        if tenus::combien() != tenus {
            a_chaque_fenetre(Self::montrer_les_panneaux);
        }
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if effets.chemin {
            self.montrer_onglets(&ui, effets.cote);
            self.montrer_adresse(&ui, effets.cote);
            self.montrer_segments(effets.cote);
        }
        if effets.liste {
            self.montrer_liste(&ui, effets.cote);
        }
        if effets.menu {
            self.montrer_menu(&ui);
        }
        if effets.chemin || effets.surveillance {
            self.suivre_espace(effets.cote, effets.surveillance);
        }
    }
}
