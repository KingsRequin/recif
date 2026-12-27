//! Les volumes qui arrivent et partent, écoutés une fois pour toutes les fenêtres.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use recif_sys::peripheriques::{Ecouteur, ecouter_peripheriques};

use super::a_chaque_fenetre;
use crate::incidents::{self, signaler};
use crate::ouvriers::lancer;

/// Écoute les arrivées et départs de volumes pour toutes les fenêtres. Lancée avec la première,
/// sur un ouvrier (sa fenêtre se crée sur son propre fil, que l'interface n'attend pas) ;
/// l'écoute n'est jamais lâchée : son fil s'arrête avec l'appli. Après un échec, la fenêtre
/// suivante réessaie. Seulement avec l'extérieur réel : les disques fictifs ne bougent pas.
pub(super) fn ecouter_les_volumes() {
    static ECOUTEUR: OnceLock<Ecouteur> = OnceLock::new();
    static LANCEE: AtomicBool = AtomicBool::new(false);
    if LANCEE.swap(true, Ordering::AcqRel) {
        return;
    }
    let lancement = lancer("recif-ecoute-volumes", || {
        let rappel = Box::new(|| {
            incidents::sur_la_boucle(|| "le changement des volumes", volumes_changes);
        });
        match ecouter_peripheriques(rappel) {
            Ok(ecouteur) => {
                let _ = ECOUTEUR.set(ecouteur);
            }
            Err(e) => {
                signaler(format_args!("Écoute des volumes impossible : {e}"));
                LANCEE.store(false, Ordering::Release);
            }
        }
    });
    if let Err(e) = lancement {
        signaler(format_args!("Écoute des volumes impossible : {e}"));
        LANCEE.store(false, Ordering::Release);
    }
}

/// Un volume est arrivé ou parti : chaque fenêtre relit ses disques.
fn volumes_changes() {
    a_chaque_fenetre(|liaison| liaison.barre.relire_disques());
}
