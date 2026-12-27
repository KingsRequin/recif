//! La décision d'un dépôt, sans Slint : ce qui est sous le pointeur, son dossier, et l'effet.

use std::path::PathBuf;

use recif_core::depot::{CarteDesCibles, Cible, EffetsDepot, Touches, cible_a, effet_permis};

/// Le point du pointeur et l'état du glissé, tels que la cible OLE les donne.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pointeur {
    pub x: i32,
    pub y: i32,
    pub touches: Touches,
    pub permis: EffetsDepot,
}

/// Ce qu'un dépôt au point du pointeur ferait.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Decision {
    /// Ce qui est sous le pointeur.
    pub cible: Option<Cible>,
    /// Le dossier où le dépôt irait.
    pub dossier: Option<PathBuf>,
    /// L'effet du dépôt de fichiers : `AUCUN` sans cible, sans fichiers, ou refusé d'avance.
    pub effet: EffetsDepot,
}

/// La décision d'un dépôt des fichiers `sources` au point `(x, y)` (pixels physiques du client,
/// à l'`echelle` de la fenêtre) : la cible ([`cible_a`]), son dossier (`chemin_de`), puis
/// l'effet que les `touches` demandent parmi ceux que la source `permis`, sur le même volume ou
/// non ; un dépôt refusé d'avance (un dossier dans lui-même, des fichiers déjà là) vaut `AUCUN`.
#[expect(
    clippy::too_many_arguments,
    reason = "le point, les touches et ce que la source permet, tels que la cible OLE les donne"
)]
pub(crate) fn decider(
    carte: &CarteDesCibles,
    chemin_de: impl FnOnce(Cible) -> Option<PathBuf>,
    echelle: f32,
    x: i32,
    y: i32,
    touches: Touches,
    permis: EffetsDepot,
    sources: &[PathBuf],
) -> Decision {
    let cible = cible_a(carte, echelle, x, y);
    let dossier = cible.and_then(chemin_de);
    let effet = dossier.as_deref().map_or(EffetsDepot::AUCUN, |dossier| {
        effet_permis(permis, touches, sources, dossier)
    });
    Decision {
        cible,
        dossier,
        effet,
    }
}
