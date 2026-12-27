//! Les doublons que leur boîte jette : à la corbeille ou rien, jamais d'effacement ni de confirmation. La boîte
//! suit cette opération jusqu'à sa fin ; fermée, l'opération continue, et la barre d'état dit la suite.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use recif_sys::operations::{Bilan, Demande, Garants};

use super::{Chantier, Nature, Operation, Origine, Promesse, Suite};

/// Ce que la boîte apprend de son opération.
#[derive(Clone, Debug, PartialEq)]
pub enum DesJetes {
    /// La part faite, de 0 à 1.
    Avance(f32),
    Fin(Arc<FinDesJetes>),
}

/// La fin de l'opération.
#[derive(Clone, Debug, PartialEq)]
pub struct FinDesJetes {
    pub bilan: Bilan,
    /// Ce qu'en dit la barre d'état.
    pub avis: Option<String>,
    /// Ctrl+Z la défera, tant qu'elle tient ([`Chantier::tient`]).
    pub promesse: Promesse,
}

impl Chantier {
    /// Le numéro de la dernière opération demandée : tant qu'il ne change pas, Récif n'a touché à aucun fichier.
    pub fn derniere_demandee(&self) -> u64 {
        self.dernier
    }

    /// Met `cibles` à la corbeille pour la boîte des doublons, tant que leurs `garants` tiennent ; `marque` lui dira que les nouvelles sont pour elle.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn jeter_des_doublons(
        &mut self,
        origine: Origine,
        cibles: Vec<PathBuf>,
        garants: Garants,
        marque: u64,
    ) -> Vec<Suite> {
        self.suivre(|chantier| {
            let id = chantier.numeroter();
            let demande = Demande::Corbeille { cibles };
            let nature = Nature::Corbeille;
            let mut operation = Operation::nouvelle(id, origine, demande, nature, Instant::now());
            operation.des_doublons = Some(marque);
            operation.garants = garants;
            chantier.inscrire(operation);
            Vec::new()
        })
    }

    /// Arrête celle que `marque` désigne, si elle court encore.
    pub fn arreter_les_doublons(&mut self, marque: u64) {
        let mut operations = self.operations.iter();
        let elle = operations.find(|o| o.des_doublons == Some(marque));
        if let Some(id) = elle.map(|o| o.id) {
            self.arreter(id);
        }
    }

    /// La fin de l'opération `id`, pour la boîte ; `suites` : ce que les fenêtres en apprennent.
    pub(super) fn fin_des_doublons(
        (id, fenetre, marque): (u64, u64, u64),
        bilan: Bilan,
        suites: &[Suite],
    ) -> Suite {
        let avis = suites.iter().find_map(|suite| match suite {
            Suite::Avis { texte, .. } => Some(texte.clone()),
            _ => None,
        });
        Suite::Doublons {
            fenetre,
            marque,
            quoi: DesJetes::Fin(Arc::new(FinDesJetes {
                bilan,
                avis,
                promesse: Promesse::nouvelle(id, &Nature::Corbeille),
            })),
        }
    }
}
