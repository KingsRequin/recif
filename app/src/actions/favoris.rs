//! « Épingler aux favoris » et « Retirer des favoris » : quand ces lignes se montrent.

use super::Contexte;

/// Ce qui est à dire du choix, pour ces deux lignes : une seule se montre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurLesFavoris {
    /// Ce n'est pas un dossier d'un disque, seul, dans une liste où il s'épingle.
    #[default]
    SansObjet,
    PasEpingle,
    Epingle,
}

/// « Épingler aux favoris » ; montrée, elle est allumée.
pub(super) fn epingler_se_montre(c: &Contexte) -> bool {
    c.favoris == SurLesFavoris::PasEpingle
}

/// « Retirer des favoris » ; montrée, elle est allumée.
pub(super) fn retirer_se_montre(c: &Contexte) -> bool {
    c.favoris == SurLesFavoris::Epingle
}
