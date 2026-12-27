//! La veille des copies ouvertes : un seul fil surveille leur dossier commun, et relit celle qui change dès que plus aucun programme
//! ne la tient.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use recif_sys::copie_ouverte::{Etat, examiner};
use recif_sys::surveillance::{Changement, surveiller};

use crate::incidents::signaler;
use crate::ouvriers::{Retour, lancer};

/// La relire l'ouvre un instant en refusant l'écriture aux autres, ce qui ferait échouer l'enregistrement d'un éditeur : elle ne se relit
/// qu'après ce temps sans changement. Un enregistrement fait aussi plusieurs changements, et elle ne se lit alors qu'une fois.
const CALME: Duration = Duration::from_millis(500);
/// Windows ne dit pas quand un programme lâche un fichier : une copie tenue se relit à ce rythme, et elle seule.
const REESSAI: Duration = Duration::from_secs(2);
/// Une copie que Windows refuse de lire se relit après ce temps, puis deux fois plus à chaque fois. Après [`RELECTURES`], deux minutes en
/// tout, seul un changement la fait relire, ou [`SANS_SURVEILLANCE`] si Windows ne dit pas les changements.
const RELECTURES: u32 = 6;
/// Sans surveillance, toutes se relisent à celui-ci.
const SANS_SURVEILLANCE: Duration = Duration::from_secs(30);

pub(super) enum Ordre {
    /// Suivre la copie de ce numéro, et la lire.
    Suivre(u64, PathBuf),
    Oublier(u64),
    /// Quelque chose a changé dans son dossier.
    Regarder(u64),
    Tous,
    Finir,
}

/// Lâchée, elle s'arrête d'elle-même, sans que personne l'attende.
pub(super) struct Veille {
    ordres: Sender<Ordre>,
}

impl Drop for Veille {
    fn drop(&mut self) {
        self.ordonner(Ordre::Finir);
    }
}

impl Veille {
    /// `rendre` reçoit ce que chaque copie est devenue, jamais [`Etat::Tenue`] ; `None` : elle ne se lit plus, et ne se relira que si
    /// quelque chose y change.
    pub fn commencer(racine: PathBuf, rendre: Retour<(u64, Option<Etat>)>) -> io::Result<Self> {
        let (ordres, recus) = mpsc::channel();
        let a_l_ecoute = ordres.clone();
        lancer("recif-copies-ouvertes", move || {
            let dire = move |changements: Vec<Changement>| {
                for ordre in changements.iter().flat_map(a_regarder) {
                    let _ = a_l_ecoute.send(ordre);
                }
            };
            // Tenue par ce fil : la lâcher peut attendre.
            let surveillant = surveiller(&racine, true, Box::new(dire));
            if let Err(e) = &surveillant {
                signaler(format_args!(
                    "Les copies ouvertes ne se surveillent pas, elles se relisent de loin en loin : {e}"
                ));
            }
            Fil {
                rendre,
                suivies: HashMap::new(),
                a_voir: HashMap::new(),
                illisibles: HashMap::new(),
                surveillee: surveillant.is_ok(),
            }
            .servir(&recus);
        })?;
        Ok(Self { ordres })
    }

    pub fn ordonner(&self, ordre: Ordre) {
        let _ = self.ordres.send(ordre);
    }
}

/// Les noms sont relatifs à la racine : « 1766000000\notes.md ».
fn a_regarder(changement: &Changement) -> Vec<Ordre> {
    let de = |nom: &OsStr| {
        let premier = Path::new(nom).components().next()?;
        premier
            .as_os_str()
            .to_str()?
            .parse()
            .ok()
            .map(Ordre::Regarder)
    };
    match changement {
        Changement::Ajoute(nom) | Changement::Supprime(nom) | Changement::Modifie(nom) => {
            de(nom).into_iter().collect()
        }
        Changement::Renomme { ancien, nouveau } => {
            [de(ancien), de(nouveau)].into_iter().flatten().collect()
        }
        Changement::Deplace(_) | Changement::ARelire => vec![Ordre::Tous],
    }
}

struct Fil {
    rendre: Retour<(u64, Option<Etat>)>,
    suivies: HashMap<u64, PathBuf>,
    /// Quand relire chacune de celles qui le demandent.
    a_voir: HashMap<u64, Instant>,
    /// Combien de fois de suite chacune de celles-là n'a pas pu se lire.
    illisibles: HashMap<u64, u32>,
    surveillee: bool,
}

impl Fil {
    fn servir(mut self, recus: &Receiver<Ordre>) {
        loop {
            let recu = match self.a_voir.values().min() {
                Some(&quand) => recus.recv_timeout(quand.saturating_duration_since(Instant::now())),
                None => recus.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match recu {
                Ok(Ordre::Finir) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(ordre) => self.suivre_l_ordre(ordre),
                Err(RecvTimeoutError::Timeout) => self.voir_les_calmes(),
            }
        }
    }

    fn suivre_l_ordre(&mut self, ordre: Ordre) {
        let quand = Instant::now() + CALME;
        match ordre {
            Ordre::Suivre(numero, copie) => {
                self.suivies.insert(numero, copie);
                self.illisibles.remove(&numero);
                self.a_voir.insert(numero, quand);
            }
            Ordre::Oublier(numero) => {
                self.suivies.remove(&numero);
                self.illisibles.remove(&numero);
                self.a_voir.remove(&numero);
            }
            Ordre::Regarder(numero) if self.suivies.contains_key(&numero) => {
                self.illisibles.remove(&numero);
                self.a_voir.insert(numero, quand);
            }
            Ordre::Tous => {
                self.illisibles.clear();
                let toutes = self.suivies.keys().map(|&numero| (numero, quand));
                self.a_voir.extend(toutes);
            }
            Ordre::Regarder(_) | Ordre::Finir => {}
        }
    }

    fn voir_les_calmes(&mut self) {
        let maintenant = Instant::now();
        let calmes = self
            .a_voir
            .iter()
            .filter(|(_, quand)| **quand <= maintenant);
        let calmes: Vec<u64> = calmes.map(|(&numero, _)| numero).collect();
        for numero in calmes {
            let suite = self.voir(numero);
            match suite {
                Some(attente) => self.a_voir.insert(numero, Instant::now() + attente),
                None => self.a_voir.remove(&numero),
            };
        }
    }

    /// Rend dans combien de temps la relire, même si rien ne change d'ici là.
    fn voir(&mut self, numero: u64) -> Option<Duration> {
        match examiner(self.suivies.get(&numero)?) {
            Ok(Etat::Tenue) => Some(REESSAI),
            Ok(etat) => {
                self.illisibles.remove(&numero);
                (self.rendre)((numero, Some(etat)));
                (!self.surveillee).then_some(SANS_SURVEILLANCE)
            }
            Err(_) => {
                let deja = self.illisibles.entry(numero).or_default();
                *deja += 1;
                if *deja <= RELECTURES {
                    return Some(REESSAI * 2_u32.pow(*deja - 1));
                }
                if *deja == RELECTURES + 1 {
                    (self.rendre)((numero, None));
                }
                (!self.surveillee).then_some(SANS_SURVEILLANCE)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Un dossier a pris sa place : elle ne se lira pas mieux la prochaine fois. Chaque relecture attend plus, puis elles s'arrêtent, et
    /// cela se dit une fois ; un changement la fait relire.
    #[test]
    fn une_copie_illisible_ne_se_relit_pas_sans_fin() {
        let ici = tempfile::tempdir().unwrap();
        let copie = ici.path().join("notes.md");
        fs::create_dir(&copie).unwrap();
        let dites = Arc::new(Mutex::new(Vec::new()));
        let recues = Arc::clone(&dites);
        let fil = RefCell::new(Fil {
            rendre: Arc::new(move |(numero, etat): (u64, Option<Etat>)| {
                recues.lock().unwrap().push((numero, etat.is_some()));
            }),
            suivies: HashMap::from([(1, copie.clone())]),
            a_voir: HashMap::new(),
            illisibles: HashMap::new(),
            surveillee: true,
        });
        let attentes = || -> Vec<u64> {
            std::iter::from_fn(|| fil.borrow_mut().voir(1))
                .map(|attente| attente.as_secs())
                .take(20)
                .collect()
        };
        assert_eq!(attentes(), [2, 4, 8, 16, 32, 64]);
        assert_eq!(std::mem::take(&mut *dites.lock().unwrap()), [(1, false)]);
        fil.borrow_mut().suivre_l_ordre(Ordre::Regarder(1));
        assert_eq!(attentes(), [2, 4, 8, 16, 32, 64]);
        fs::remove_dir(&copie).unwrap();
        fs::write(&copie, "abc").unwrap();
        fil.borrow_mut().suivre_l_ordre(Ordre::Regarder(1));
        assert_eq!(attentes(), [0; 0]);
        assert_eq!(*dites.lock().unwrap(), [(1, false), (1, true)]);
    }

    /// Windows ne dit rien de ce qui change : elle se relit encore, à la même cadence que les autres, et cela ne se dit qu'une fois.
    #[test]
    fn sans_surveillance_une_copie_illisible_se_relit_encore() {
        let ici = tempfile::tempdir().unwrap();
        let dites = Arc::new(Mutex::new(0));
        let recues = Arc::clone(&dites);
        let mut fil = Fil {
            rendre: Arc::new(move |_| *recues.lock().unwrap() += 1),
            suivies: HashMap::from([(1, ici.path().to_owned())]),
            a_voir: HashMap::new(),
            illisibles: HashMap::new(),
            surveillee: false,
        };
        let attentes: Vec<_> = (0..9).map_while(|_| fil.voir(1)).collect();
        assert_eq!(attentes[6..], [SANS_SURVEILLANCE; 3]);
        assert_eq!(*dites.lock().unwrap(), 1);
    }
}
