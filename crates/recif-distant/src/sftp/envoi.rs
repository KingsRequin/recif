//! Attendre un serveur sans jamais lui appartenir : l'écriture se fait sur un fil à part, et chaque attente a une fin.

use std::io::Write;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::distant::Panne;

/// Combien de temps un arrêt demandé peut passer inaperçu.
pub const TOUR: Duration = Duration::from_millis(50);

/// Les paquets que le tube n'a pas encore pris ; au-delà, la session attend. Deux rafales : une lecture arrêtée laisse
/// toujours la place de refermer son fichier.
const EN_FILE_MAX: usize = 2 * super::conduite::EN_VOL_MAX;

/// Une attente, coupée en tours : elle finit si le serveur se tait trop longtemps.
pub struct Attente {
    patience: Duration,
    /// Le dernier signe de vie, et combien d'octets étaient alors arrivés.
    depuis: Instant,
    arrives: u64,
    commencee: bool,
}

impl Attente {
    pub fn nouvelle(patience: Duration, maintenant: Instant, arrives: u64) -> Self {
        Self {
            patience,
            depuis: maintenant,
            arrives,
            commencee: false,
        }
    }

    /// Combien attendre avant de redemander. `arrives` : les octets reçus en tout ; une ligne lente n'est pas un silence.
    pub fn tour(&mut self, maintenant: Instant, arrives: u64) -> Result<Duration, Panne> {
        if arrives != self.arrives {
            (self.arrives, self.depuis) = (arrives, maintenant);
        }
        let silence = maintenant.saturating_duration_since(self.depuis);
        let reste = self.patience.saturating_sub(silence);
        // Ce qui est déjà là se prend, même sans aucune patience.
        if reste.is_zero() && self.commencee {
            return Err(Panne::Muet);
        }
        self.commencee = true;
        Ok(reste.min(TOUR))
    }
}

/// Le bout où l'on écrit, tenu par un fil : un serveur qui ne lit plus ne bloque que lui, jusqu'à ce que la connexion se
/// ferme.
pub struct Envoi {
    vers: Sender<Vec<u8>>,
    ecrits: Receiver<()>,
    en_file: usize,
}

impl Envoi {
    pub fn nouveau(mut entree: Box<dyn Write + Send>) -> Result<Self, Panne> {
        let (vers, paquets) = channel::<Vec<u8>>();
        let (ecrit, ecrits) = channel();
        let tout_ecrire = move || {
            for paquet in paquets {
                let parti = entree.write_all(&paquet).and_then(|()| entree.flush());
                if parti.is_err() || ecrit.send(()).is_err() {
                    return;
                }
            }
        };
        thread::Builder::new()
            .name("recif-sftp-envoi".into())
            .spawn(tout_ecrire)
            .map_err(|_| Panne::Interne)?;
        Ok(Self {
            vers,
            ecrits,
            en_file: 0,
        })
    }

    /// Confie un paquet au fil ; n'attend que si la file est pleine, le temps que permet `tour`.
    pub fn envoyer(
        &mut self,
        paquet: Vec<u8>,
        mut tour: impl FnMut() -> Result<Duration, Panne>,
    ) -> Result<(), Panne> {
        self.en_file -= self.ecrits.try_iter().count();
        while self.en_file >= EN_FILE_MAX {
            match self.ecrits.recv_timeout(tour()?) {
                Ok(()) => self.en_file -= 1,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Panne::Coupee),
            }
        }
        self.vers.send(paquet).map_err(|_| Panne::Coupee)?;
        self.en_file += 1;
        Ok(())
    }
}
