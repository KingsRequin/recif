//! Une opération réelle tenue au milieu de son travail, dès qu'un de ses éléments est parti : elle dit sa progression
//! au premier élément fait, sur son propre fil, qui attend alors l'essai. Rien ne dépend de la vitesse du disque.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use recif_sys::operations::{Avancee, Retenue};

use super::Fictif;

/// Où tenir la prochaine opération réelle qui y passera.
#[derive(Debug)]
pub struct MiChemin {
    /// L'élément dont le départ la tient.
    parti: PathBuf,
    retenue: Retenue,
    arrivee: Sender<bool>,
}

impl Fictif {
    /// La prochaine opération réelle qui fait partir `parti` s'arrête là, jusqu'à ce que la retenue soit lâchée. Ce qui
    /// se reçoit dit si elle y est ; faux si une opération a fini avant.
    pub fn tenir_au_depart_de(&self, parti: PathBuf) -> (Retenue, Receiver<bool>) {
        let (arrivee, recue) = mpsc::channel();
        let retenue = Retenue::new();
        let ici = MiChemin {
            parti,
            retenue: retenue.clone(),
            arrivee,
        };
        *(self.mi_chemin.lock()).unwrap_or_else(PoisonError::into_inner) = Some(ici);
        (retenue, recue)
    }
}

/// Une opération dit `avancee`, sur son fil : elle attend si c'est là qu'un essai la tient.
pub(super) fn passer(ici: &Arc<Mutex<Option<MiChemin>>>, avancee: &Avancee) {
    let finie = matches!(avancee, Avancee::Fin(_));
    let ici = (ici.lock().unwrap_or_else(PoisonError::into_inner))
        .take_if(|ici| finie || !ici.parti.exists());
    if let Some(ici) = ici {
        let _ = ici.arrivee.send(!finie);
        if !finie {
            ici.retenue.attendre();
        }
    }
}
