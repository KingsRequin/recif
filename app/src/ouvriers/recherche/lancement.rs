//! « Lancer Everything » : le lancer s'il ne tourne pas, puis attendre qu'il réponde. Sur un fil à part :
//! l'ouvrier de la recherche sert tous les onglets.

use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use recif_sys::everything::{Client, EtatEverything};
use recif_sys::ouvrir;

use crate::ouvriers::{Retour, lancer};

/// Il lit son index bien plus vite d'habitude ; au-delà, la recherche redemande quand même.
const AU_PLUS: Duration = Duration::from_secs(30);
const ENTRE_DEUX_REGARDS: Duration = Duration::from_millis(100);

/// Le dernier processus que Récif a fait naître, tant que la fenêtre d'Everything n'est pas apparue. Commun à
/// tous les onglets : la recherche fermée puis rouverte ne sait plus rien de son clic.
#[derive(Default)]
struct Lancements(Mutex<Option<Instant>>);

static LANCEMENTS: Lancements = Lancements(Mutex::new(None));

impl Lancements {
    /// Everything est dans cet `etat`, qui revient tel quel : apparu, son lancement est fini, et le bouton le
    /// relancerait s'il s'arrêtait.
    fn regarder(&self, etat: EtatEverything) -> EtatEverything {
        if etat != EtatEverything::Absent {
            *self.verrou() = None;
        }
        etat
    }

    fn verrou(&self) -> MutexGuard<'_, Option<Instant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Fait naître Everything par `lancer`, sauf s'il tourne, ou s'il est né il y a moins d'[`AU_PLUS`].
    fn au_besoin(
        &self,
        maintenant: Instant,
        tourne: impl FnOnce() -> bool,
        lancer: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        // Tenu jusqu'au bout : deux clics ensemble n'en font pas naître deux.
        let mut ne = self.verrou();
        if tourne() {
            *ne = None;
        } else if ne.is_none_or(|ne| maintenant.saturating_duration_since(ne) >= AU_PLUS) {
            *ne = None;
            lancer()?;
            *ne = Some(maintenant);
        }
        Ok(())
    }
}

/// Lance Everything, et appelle `retour`, sur un ouvrier, dès qu'il répond, après [`AU_PLUS`], ou si le
/// lancement échoue. `attendu` rend faux quand plus personne n'attend : `retour` vient alors aussitôt.
///
/// Agit sur le vrai Everything : aucun essai ne passe par ici.
pub fn lancer_everything(
    attendu: impl Fn() -> bool + Send + 'static,
    retour: Retour<io::Result<()>>,
) {
    let echec = retour.clone();
    let ne = lancer("recif-lancement-everything", move || {
        let fait = Client::new().and_then(|client| {
            LANCEMENTS.au_besoin(
                Instant::now(),
                || client.tourne(),
                ouvrir::lancer_everything,
            )?;
            let fin = Instant::now() + AU_PLUS;
            attendre(
                || LANCEMENTS.regarder(client.etat()),
                || {
                    let continuer = attendu() && Instant::now() < fin;
                    if continuer {
                        thread::sleep(ENTRE_DEUX_REGARDS);
                    }
                    continuer
                },
            );
            Ok(())
        });
        retour(fait);
    });
    if let Err(e) = ne {
        echec(Err(e));
    }
}

/// Regarde `etat` jusqu'à ce qu'il soit prêt, ou que `patienter` rende faux.
fn attendre(mut etat: impl FnMut() -> EtatEverything, mut patienter: impl FnMut() -> bool) {
    while etat() != EtatEverything::Pret && patienter() {}
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::EtatEverything::{Absent, Charge, Pret};
    use super::*;

    /// La recherche fermée puis rouverte, ou un autre onglet : le bouton se reclique avant que la fenêtre
    /// d'Everything n'existe.
    #[test]
    fn un_second_clic_n_en_lance_pas_un_second() {
        let (lancements, nes) = (Lancements::default(), Cell::new(0));
        let depart = Instant::now();
        let cliquer = |secondes, tourne, fait: fn() -> io::Result<()>| {
            let maintenant = depart + Duration::from_secs(secondes);
            let lancer = || {
                nes.set(nes.get() + 1);
                fait()
            };
            let rendu = lancements.au_besoin(maintenant, || tourne, lancer);
            (rendu.is_ok(), nes.get())
        };
        let rate = || Err(io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(cliquer(0, false, rate), (false, 1));
        assert_eq!(cliquer(0, false, || Ok(())), (true, 2), "rien n'était né");
        assert_eq!(cliquer(1, false, || Ok(())), (true, 2));
        assert_eq!(cliquer(29, false, || Ok(())), (true, 2));
        // Il n'est jamais apparu.
        assert_eq!(cliquer(30, false, || Ok(())), (true, 3));
        // Il est apparu, puis s'est arrêté.
        assert_eq!(cliquer(31, true, || Ok(())), (true, 3));
        assert_eq!(cliquer(32, false, || Ok(())), (true, 4));
        // De même, vu par l'attente de son lancement : aussitôt relancé.
        assert_eq!(lancements.regarder(Absent), Absent);
        assert_eq!(cliquer(33, false, || Ok(())), (true, 4));
        assert_eq!(lancements.regarder(Charge), Charge);
        assert_eq!(cliquer(34, false, || Ok(())), (true, 5));
    }

    #[test]
    fn l_attente_finit_quand_il_repond_ou_que_plus_personne_n_attend() {
        // Il naît, lit son index, puis répond : combien de fois on a patienté.
        let patiences = |etats: &[EtatEverything], au_plus: usize| {
            let (vus, patiences) = (Cell::new(0), Cell::new(0));
            let etat = || {
                let rang = vus.replace(vus.get() + 1);
                etats[rang.min(etats.len() - 1)]
            };
            attendre(etat, || {
                let encore = patiences.get() < au_plus;
                patiences.set(patiences.get() + usize::from(encore));
                encore
            });
            patiences.get()
        };
        assert_eq!(patiences(&[Absent, Charge, Charge, Pret], 100), 3);
        assert_eq!(patiences(&[Pret], 100), 0);
        assert_eq!(patiences(&[Charge], 5), 5);
    }
}
