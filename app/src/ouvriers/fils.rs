//! Des fils pour ce qui peut attendre un disque sans fin (un partage coupé, un disque endormi) : un seul par
//! onglet et par disque. Un travail remplace celui qui attendait encore derrière le même : un disque muet
//! ne retient ni les autres onglets, ni cet onglet passé sur un autre disque, et les fils ne s'accumulent
//! pas.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::lancer;

type Travail = Box<dyn FnOnce() + Send>;
/// Un onglet, et un disque ou un partage.
type Cle = (u64, OsString);

/// Les fils en vie, et le travail qui attend derrière chacun.
#[derive(Default)]
pub(super) struct Fils(Mutex<HashMap<Cle, Option<Travail>>>);

impl Fils {
    fn vivants(&self) -> MutexGuard<'_, HashMap<Cle, Option<Travail>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Fait `travail`, qui lira `chemin` pour `onglet`, sur le fil de cet onglet pour ce disque, une fois
    /// fini ce qu'il fait. Une erreur si le fil n'a pas pu naître.
    pub(super) fn confier(
        self: &Arc<Self>,
        onglet: u64,
        chemin: &Path,
        travail: impl FnOnce() + Send + 'static,
    ) -> io::Result<()> {
        let cle = (onglet, volume_de(chemin));
        let mut vivants = self.vivants();
        if let Some(suivant) = vivants.get_mut(&cle) {
            let remplace = suivant.replace(Box::new(travail));
            // Ce qu'il emporte se lâche hors du verrou.
            drop(vivants);
            drop(remplace);
            return Ok(());
        }
        vivants.insert(cle.clone(), None);
        drop(vivants);
        let (tous, la_sienne) = (Arc::clone(self), cle.clone());
        let ne = lancer("recif-dossier", move || {
            let mut travail: Travail = Box::new(travail);
            loop {
                // Une panique a déjà été notée ; le suivant attend toujours.
                let _ = catch_unwind(AssertUnwindSafe(travail));
                let mut vivants = tous.vivants();
                match vivants.get_mut(&la_sienne).and_then(Option::take) {
                    Some(suivant) => travail = suivant,
                    None => {
                        vivants.remove(&la_sienne);
                        return;
                    }
                }
            }
        });
        if ne.is_err() {
            self.vivants().remove(&cle);
        }
        ne
    }

    #[cfg(test)]
    pub(super) fn nombre(&self) -> usize {
        self.vivants().len()
    }
}

/// Le disque ou le partage de `chemin`.
pub fn volume_de(chemin: &Path) -> OsString {
    let premier = chemin.components().next();
    premier.map_or_else(OsString::new, |c| c.as_os_str().to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// Contre un blocage seulement.
    const GARDE_FOU: Duration = Duration::from_secs(30);

    #[test]
    fn un_disque_muet_ne_retient_que_son_onglet() {
        let fils = Arc::<Fils>::default();
        let (reveil, sommeil) = mpsc::channel::<()>();
        let (dire, faits) = mpsc::channel();
        let (partage, disque) = (Path::new(r"\\serveur\p\a"), Path::new(r"C:\a"));
        fils.confier(1, partage, move || {
            let _ = sommeil.recv();
        })
        .unwrap();
        let confier = |onglet, chemin, quoi: &'static str| {
            let dire = dire.clone();
            let travail = move || dire.send(quoi).unwrap();
            fils.confier(onglet, chemin, travail).unwrap();
        };
        // Vingt frappes de plus : un seul fil, et la dernière seule compte.
        for _ in 0..20 {
            confier(1, partage, "remplacé");
        }
        confier(1, Path::new(r"\\SERVEUR\p\b"), "le dernier");
        assert_eq!(fils.nombre(), 1);
        for (onglet, chemin, quoi) in [
            (2, partage, "un autre onglet"),
            (1, disque, "un autre disque"),
        ] {
            confier(onglet, chemin, quoi);
            assert_eq!(faits.recv_timeout(GARDE_FOU), Ok(quoi));
        }
        reveil.send(()).unwrap();
        assert_eq!(faits.recv_timeout(GARDE_FOU), Ok("le dernier"));
        drop(dire);
        // Chaque fil fini lâche ce qu'il tenait.
        assert!(faits.recv_timeout(GARDE_FOU).is_err());
    }

    #[test]
    fn une_panique_laisse_la_place_au_suivant() {
        let fils = Arc::<Fils>::default();
        let (aller, depart) = mpsc::channel::<()>();
        let (dire, faits) = mpsc::channel();
        let chemin = Path::new(r"C:\a");
        fils.confier(1, chemin, move || {
            let _ = depart.recv();
            panic!("panique voulue");
        })
        .unwrap();
        fils.confier(1, chemin, move || dire.send(()).unwrap())
            .unwrap();
        aller.send(()).unwrap();
        assert_eq!(faits.recv_timeout(GARDE_FOU), Ok(()));
    }
}
