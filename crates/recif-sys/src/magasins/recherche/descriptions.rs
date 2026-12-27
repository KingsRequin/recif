//! Xbox et EA, dont chaque jeu se décrit dans son propre dossier.

use std::path::PathBuf;

use recif_core::magasins::{Magasin, Raison, TAILLE_MAX, XML_MAX, ea, xbox};

use super::super::declares::Ea;
use super::{Perte, Recherche, lire_s_il_existe};

impl Recherche {
    /// Les jeux de Xbox de ce disque, s'il est de ceux où il en installe.
    pub(super) fn disque_de_xbox(&mut self, racine: PathBuf) {
        self.demander(
            racine.clone(),
            Perte::sous(Magasin::Xbox, racine.clone()),
            |fichiers, racine| fichiers.est_local(racine),
            move |recherche, local, perte| {
                if local {
                    recherche.dossiers_de_xbox(racine, perte);
                }
            },
        );
    }

    fn dossiers_de_xbox(&mut self, racine: PathBuf, perte: Perte) {
        self.demander(
            racine.join(".GamingRoot"),
            perte,
            |fichiers, fichier| lire_s_il_existe(fichiers, fichier, TAILLE_MAX),
            move |recherche, lu, perte| {
                let octets = recherche.lu(lu, perte).flatten();
                let (dossiers, ecarts) = xbox::dossiers_de_jeux(octets.as_deref(), &racine);
                for raison in ecarts {
                    recherche.ecarter(Magasin::Xbox, raison);
                }
                for dossier in dossiers {
                    recherche.dossier_de_xbox(dossier);
                }
            },
        );
    }

    /// Chaque dossier de celui-ci est un jeu, s'il en a la description.
    fn dossier_de_xbox(&mut self, dossier: PathBuf) {
        self.demander(
            dossier.clone(),
            Perte::sous(Magasin::Xbox, dossier.clone()),
            |fichiers, dossier| fichiers.lister(dossier),
            move |recherche, lu, perte| {
                let elements = recherche.lu(lu, perte).unwrap_or_default();
                for element in elements.into_iter().filter(|element| element.est_dossier) {
                    let jeu = dossier.join(element.nom);
                    let fichier = jeu.join(r"Content\MicrosoftGame.config");
                    let perte = Perte::sous(Magasin::Xbox, jeu.clone());
                    recherche.fichier(fichier, perte, XML_MAX, move |octets| {
                        xbox::jeu(octets, &jeu)
                    });
                }
            },
        );
    }

    pub(super) fn jeu_d_ea(&mut self, declare: Ea) {
        let fichier = match ea::description(declare.entree()) {
            // L'appli d'EA, ou un de ses services : seul un jeu dit son dossier.
            None | Some(Err(Raison::Manque(_))) => return,
            Some(lu) => lu,
        };
        let Some(fichier) = self.garder(Magasin::Ea, fichier) else {
            return;
        };
        // La description est dans `<jeu>\__Installer`.
        let dossier = fichier.ancestors().nth(2).unwrap_or(&fichier);
        let perte = Perte::sous(Magasin::Ea, dossier.to_path_buf());
        self.fichier(fichier, perte, XML_MAX, move |octets| {
            ea::jeu(declare.entree(), octets)
        });
    }
}
