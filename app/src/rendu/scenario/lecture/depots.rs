//! Les gestes d'un scénario qui déposent des fichiers.

use recif_core::depot::Touches;

use super::GesteLu;
use crate::liaison::depot::Lache;
use crate::rendu::scenario::Geste;

/// Ceux que dit cette table, avec Ctrl et Maj.
pub(super) fn gestes(lu: &GesteLu, ctrl: bool, maj: bool) -> impl Iterator<Item = Geste> {
    let touches = Touches {
        ctrl,
        maj,
        ..Touches::default()
    };
    let depot = |droit| move |[x, y]: [f32; 2]| Geste::Depot { x, y, droit };
    [
        (lu.cible_depot).map(|[x, y]| Geste::CibleDepot { x, y }),
        lu.depot.map(depot(false)),
        lu.depot_droit.map(depot(true)),
        (lu.lache).map(|[x, y]| Geste::Lache(Lache { x, y, touches })),
    ]
    .into_iter()
    .flatten()
}
