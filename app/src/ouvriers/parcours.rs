//! La recherche « Ici » sans Everything : le dossier et ses sous-dossiers se lisent un par un, et ce qui
//! correspond arrive par lots. Les dossiers techniques et cachés passent en dernier : la limite s'épuise
//! d'abord sur le reste.

use std::cell::Cell;
use std::ops::ControlFlow;
use std::path::Path;

use recif_core::entree::{Entree, attr};
use recif_core::requete::{Endroit, est_a_jamais_exclu, est_technique};
use recif_sys::liste::{Entrer, ErreurListe, fouiller};

use super::envoi::Envoi;
use super::recherche::{DemandeRecherche, Filtre, LIMITE, Trouvailles};

/// Où le parcours s'arrête.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bornes {
    pub(super) resultats: usize,
    pub(super) regardes: usize,
}

pub(super) const BORNES: Bornes = Bornes {
    resultats: LIMITE as usize,
    regardes: 100_000,
};

/// Ce qui a arrêté un parcours avant la fin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arret {
    /// Assez de résultats.
    Resultats,
    /// Tant d'éléments regardés.
    Regardes(usize),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanDuParcours {
    pub arret: Option<Arret>,
    /// Les sous-dossiers que Windows n'a pas laissé lire en entier.
    pub illisibles: usize,
}

/// Cherche ce que veut `demande` dans les sous-dossiers de son dossier, `reel` son chemin réel s'il est
/// connu. Le dossier même est à Récif, qui l'a déjà lu. S'arrête vite dès que `a_jour` rend faux. Une erreur
/// si son dossier ne se lit pas.
pub(super) fn parcourir(
    demande: &DemandeRecherche,
    reel: Option<&Path>,
    bornes: Bornes,
    a_jour: &dyn Fn() -> bool,
    rendre: &dyn Fn(Trouvailles),
) -> Result<(), ErreurListe> {
    let filtre = Filtre::de(demande);
    // La règle des dossiers techniques vaut pour le vrai chemin, comme chez Everything.
    let base = reel.unwrap_or(demande.dossier());
    let deja_technique = est_technique(base);
    let technique = |entree: &Entree| !deja_technique && est_technique(&base.join(&entree.nom));
    let lot = |entrees| {
        rendre(Trouvailles::Lot {
            onglet: demande.onglet,
            generation: demande.generation,
            entrees,
        });
    };
    let envoi = Envoi::d_une_recherche(demande.tri, &lot, a_jour);
    let suite = || {
        let a_jour = a_jour();
        if a_jour {
            envoi.a_l_heure();
        }
        a_jour
    };
    let entrer = |dossier: &Entree| {
        if est_a_jamais_exclu(&dossier.nom_affiche()) {
            Entrer::Non
        } else if dossier.attributs & attr::CACHE != 0 || technique(dossier) {
            Entrer::Apres
        } else {
            Entrer::Maintenant
        }
    };
    let trouves = Cell::new(0);
    let trop = Cell::new(false);
    let mut rappel = |mut entree: Entree| {
        if entree.sous_dossier().is_none() || !filtre.montre(&entree) {
            return ControlFlow::Continue(());
        }
        if trouves.get() == bornes.resultats {
            trop.set(true);
            return ControlFlow::Break(());
        }
        trouves.set(trouves.get() + 1);
        entree.endroit = match technique(&entree) {
            true => Endroit::Technique,
            false => Endroit::SousDossiers,
        };
        envoi.ajouter(vec![entree]);
        ControlFlow::Continue(())
    };
    let fouille = fouiller(
        demande.dossier(),
        bornes.regardes,
        &suite,
        &entrer,
        &mut rappel,
    );
    let bilan = fouille?;
    if !a_jour() {
        return Ok(());
    }
    envoi.tout_envoyer();
    let regardes = || {
        bilan
            .limite_atteinte
            .then_some(Arret::Regardes(bilan.regardes))
    };
    rendre(Trouvailles::Parcouru {
        onglet: demande.onglet,
        generation: demande.generation,
        bilan: BilanDuParcours {
            arret: trop.get().then_some(Arret::Resultats).or_else(regardes),
            illisibles: bilan.illisibles,
        },
    });
    Ok(())
}

#[cfg(test)]
mod tests;
