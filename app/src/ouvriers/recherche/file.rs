//! Les demandes qui attendent l'ouvrier de la recherche : une par onglet, la dernière.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{DemandeRecherche, Trouvailles};
use crate::ouvriers::Retour;

/// Une demande n'est prise qu'après ce temps sans nouvelle frappe.
pub(super) const REPOS: Duration = Duration::from_millis(50);

/// Le chemin réel du dossier d'une demande.
pub(super) enum Reel {
    /// Pas encore lu, si elle en a besoin.
    ALire,
    Lu(PathBuf),
    /// Il ne se lit pas.
    Inconnu,
}

pub(super) struct Attente {
    pub(super) demande: DemandeRecherche,
    pub(super) retour: Retour<Trouvailles>,
    pub(super) reel: Reel,
    prete: Instant,
}

/// Dans l'ordre des dernières frappes, qui est aussi celui où elles sont prêtes : un onglet où l'on tape
/// sans cesse repasse derrière les autres.
#[derive(Default)]
pub(super) struct File(VecDeque<Attente>);

impl File {
    /// Ajoute `demande`, à la place de celle du même onglet.
    pub(super) fn poser(
        &mut self,
        demande: DemandeRecherche,
        retour: Retour<Trouvailles>,
        maintenant: Instant,
    ) {
        self.0.retain(|a| a.demande.onglet != demande.onglet);
        self.0.push_back(Attente {
            demande,
            retour,
            reel: Reel::ALire,
            prete: maintenant + REPOS,
        });
    }

    /// Remet devant une demande déjà prise, son chemin réel cherché entre-temps ; rien si son onglet en a
    /// fait une autre.
    pub(super) fn reprendre(
        &mut self,
        demande: DemandeRecherche,
        retour: Retour<Trouvailles>,
        reel: Reel,
        maintenant: Instant,
    ) {
        if !self.attend(demande.onglet) {
            self.0.push_front(Attente {
                demande,
                retour,
                reel,
                prete: maintenant,
            });
        }
    }

    /// Le temps avant que la première demande soit prête ; `None` si aucune n'attend.
    pub(super) fn reste(&self, maintenant: Instant) -> Option<Duration> {
        let premiere = self.0.front()?;
        Some(premiere.prete.saturating_duration_since(maintenant))
    }

    pub(super) fn prendre(&mut self) -> Option<Attente> {
        self.0.pop_front()
    }

    pub(super) fn est_vide(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn attend(&self, onglet: u64) -> bool {
        self.0.iter().any(|a| a.demande.onglet == onglet)
    }
}
