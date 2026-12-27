//! La copie d'un fichier d'ailleurs qui s'ouvre sur ce PC, et son renvoi : des opérations comme les autres, qui s'arrêtent et se suivent
//! dans la barre, mais dont la fin va à [`ouverts`](crate::ailleurs::ouverts). Ctrl+Z ne les défait pas : la copie n'est pas un
//! élément que l'utilisateur a rangé quelque part.

use recif_core::distant::{BilanDistant, DemandeDistante};
use recif_sys::operations::{Bilan, Demande};

use super::la_bas::HoteChange;
use super::{Chantier, Operation, SansEffet, Suite};

/// Celle dont l'opération s'occupe.
#[derive(Clone, Debug)]
pub(super) struct Copie {
    pub numero: u64,
    pub libelle: String,
}

/// Comment elle a fini.
#[derive(Clone, Debug, PartialEq)]
pub struct FinDeCopie {
    /// Un renvoi ; sinon, elle arrive sur ce PC.
    pub renvoi: bool,
    pub arretee: bool,
    /// Pourquoi rien n'a été fait.
    pub raison: Option<String>,
    pub bilan: BilanDistant,
}

impl Chantier {
    /// L'opération `id`, qui se prépare, est celle de la copie `numero`.
    pub fn pour_une_copie(&mut self, id: u64, numero: u64, libelle: String) {
        if let Some(gardee) = self.reservees.iter_mut().find(|o| o.id == id) {
            gardee.copie = Some(Copie { numero, libelle });
        }
    }
}

impl Operation {
    /// Vrai si ce qu'elle fait s'inscrit au journal.
    pub(super) fn s_inscrit(&self) -> bool {
        self.copie.is_none() && self.nature.s_inscrit()
    }
}

pub(super) fn finir(operation: Operation, copie: &Copie, bilan: &Bilan) -> Vec<Suite> {
    let Operation {
        fenetre,
        demande,
        sans_effet,
        ..
    } = operation;
    let renvoi = matches!(
        &*demande,
        Demande::Distante(DemandeDistante::Envoyer { .. })
    );
    let fait = bilan.distant.clone().unwrap_or_default();
    let raison = match sans_effet {
        Some(SansEffet::PasCommencee(erreur)) => {
            Some(format!("l'opération n'a pas pu commencer ({erreur})."))
        }
        Some(SansEffet::Abandonnee(avis)) => Some(avis.to_owned()),
        Some(SansEffet::DejaFait) | None => {
            let manque = fait
                .manquants
                .first()
                .map(|manquant| manquant.raison.to_string());
            manque.or_else(|| bilan.erreurs.first().cloned())
        }
    };
    let mut suites = Vec::new();
    if renvoi {
        suites.push(Suite::HoteChange(HoteChange::de(&demande, bilan)));
    }
    let fin = FinDeCopie {
        renvoi,
        arretee: bilan.annulee,
        raison,
        bilan: fait,
    };
    let numero = copie.numero;
    suites.push(Suite::Copie {
        fenetre,
        numero,
        fin: Box::new(fin),
    });
    suites.push(Suite::Progression { fenetre });
    suites
}
