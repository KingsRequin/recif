//! Une prise vers le serveur adb. Un fil lit et un autre écrit : ni un téléphone muet, ni un serveur qui n'écoute plus, ne
//! retiennent celui qui demande.

use std::io::{Read, Write};
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError, sync_channel,
};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::Panne;
use recif_core::distant::adb::BLOC_MAX;

/// Les blocs lus d'avance ; au-delà, le fil attend, et le téléphone avec lui.
const D_AVANCE: usize = 4;

/// Les demandes écrites d'avance. Un téléphone qui répond a lu ce qu'on lui demandait : il n'en reste jamais autant.
pub const A_ECRIRE: usize = 8;

/// Combien de temps un arrêt demandé peut passer inaperçu.
pub const TOUR: Duration = Duration::from_millis(50);

/// Les deux sens d'une connexion, et ce qui la ferme : lâché, il fait finir la lecture et l'écriture en cours.
pub struct Cable {
    pub vers: Box<dyn Write + Send>,
    pub de: Box<dyn Read + Send>,
    pub fermeture: Box<dyn Send>,
}

pub struct Prise {
    a_ecrire: SyncSender<Vec<u8>>,
    blocs: Receiver<Vec<u8>>,
    bloc: Vec<u8>,
    /// Combien d'octets de `bloc` ont servi.
    lus: usize,
    /// Le plus long silence permis.
    patience: Duration,
    /// Après cet instant, plus rien ne s'attend.
    fin: Option<Instant>,
    /// Une commande est partie : ce qu'un arrêt lui laisse pour dire si c'est fait, au lieu de l'abandonner.
    grace: Option<Duration>,
    /// Quand cet arrêt s'est vu.
    arret: Option<Instant>,
    /// Un signe après chaque écriture.
    ecrits: Receiver<()>,
    fermeture: Arc<Mutex<Option<Box<dyn Send>>>>,
}

impl Drop for Prise {
    fn drop(&mut self) {
        fermer(&self.fermeture);
    }
}

pub fn sur_un_fil(nom: &str, f: impl FnOnce() + Send + 'static) -> Result<(), Panne> {
    let fil = thread::Builder::new().name(nom.into()).spawn(f);
    fil.map(drop).map_err(|_| Panne::Interne)
}

/// Remet ce qui arrive, bloc par bloc, jusqu'à la fin de la connexion ou de la prise.
fn tout_lire(mut de: Box<dyn Read + Send>, vers: &SyncSender<Vec<u8>>) {
    let mut place = vec![0; BLOC_MAX];
    while let Ok(lus @ 1..) = de.read(&mut place) {
        if vers.send(place[..lus].to_vec()).is_err() {
            return;
        }
    }
}

/// Une écriture ratée, peut-être en son milieu, rompt la connexion : la lecture le dira, sans attendre sa patience.
fn tout_ecrire(
    mut vers: Box<dyn Write + Send>,
    demandes: &Receiver<Vec<u8>>,
    ecrits: &SyncSender<()>,
    fermeture: &Mutex<Option<Box<dyn Send>>>,
) {
    while let Ok(octets) = demandes.recv() {
        if vers.write_all(&octets).and_then(|()| vers.flush()).is_err() {
            fermer(fermeture);
            return;
        }
        // Un signe déjà en attente suffit.
        let _ = ecrits.try_send(());
    }
}

fn fermer(fermeture: &Mutex<Option<Box<dyn Send>>>) {
    let prise = fermeture
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    drop(prise);
}

impl Prise {
    pub fn nouvelle(cable: Cable, patience: Duration) -> Result<Self, Panne> {
        let Cable {
            vers,
            de,
            fermeture,
        } = cable;
        let (donner, blocs) = sync_channel(D_AVANCE);
        let (a_ecrire, demandes) = sync_channel(A_ECRIRE);
        let (ecrit, ecrits) = sync_channel(1);
        sur_un_fil("recif-adb-lit", move || tout_lire(de, &donner))?;
        let fermeture = Arc::new(Mutex::new(Some(fermeture)));
        let sienne = fermeture.clone();
        sur_un_fil("recif-adb-ecrit", move || {
            tout_ecrire(vers, &demandes, &ecrit, &sienne);
        })?;
        Ok(Self {
            a_ecrire,
            blocs,
            bloc: Vec::new(),
            lus: 0,
            patience,
            fin: None,
            grace: None,
            arret: None,
            ecrits,
            fermeture,
        })
    }

    /// Muette, au plus tard à cet instant, même si des octets arrivent encore.
    pub fn jusqu_a(mut self, fin: Option<Instant>) -> Self {
        self.fin = fin;
        self
    }

    /// N'attend jamais : c'est la réponse qui s'attend.
    pub fn envoyer(&self, octets: Vec<u8>) -> Result<(), Panne> {
        self.a_ecrire.try_send(octets).map_err(|e| match e {
            // Il répond à ce qu'il n'a pas lu.
            TrySendError::Full(_) => Panne::ReponseIllisible,
            TrySendError::Disconnected(_) => Panne::Coupee,
        })
    }

    pub fn patience(&self) -> Duration {
        self.patience
    }

    /// Attend désormais chaque réponse, et chaque écriture, jusqu'à `patience`.
    pub fn patienter(&mut self, patience: Duration) {
        self.patience = patience;
    }

    /// Ce qui part ensuite change le téléphone : un arrêt lui laisse encore `grace`. Passé ce délai, on ne sait pas ce qui est
    /// fait : le téléphone est dit muet.
    pub fn tenir(&mut self, grace: Duration) {
        self.grace = Some(grace);
    }

    /// Confie un bloc d'un envoi, en attendant son tour. Faux si le téléphone a déjà répondu, alors que l'envoi n'est pas fini :
    /// il refuse, et sa réponse est à lire.
    pub fn pousser(&mut self, octets: Vec<u8>, jeton: &Jeton) -> Result<bool, Panne> {
        self.donner(octets, true, jeton)
    }

    /// De même, sans rien conclure des réponses qui arrivent : elles se gardent.
    pub fn confier(&mut self, octets: Vec<u8>, jeton: &Jeton) -> Result<(), Panne> {
        self.donner(octets, false, jeton).map(drop)
    }

    /// Ce qui est arrivé, et ne s'est pas encore lu.
    pub fn en_attente(&self) -> &[u8] {
        &self.bloc[self.lus..]
    }

    /// Prend tout ce qui est déjà arrivé, sans l'attendre.
    fn ecouter(&mut self) -> Result<(), Panne> {
        loop {
            match self.blocs.try_recv() {
                Ok(bloc) => {
                    self.bloc.drain(..self.lus);
                    self.lus = 0;
                    self.bloc.extend(bloc);
                }
                Err(TryRecvError::Empty) => return Ok(()),
                // Ce qui est arrivé avant se lit encore.
                Err(TryRecvError::Disconnected) if self.en_attente().is_empty() => {
                    return Err(Panne::Coupee);
                }
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
    }

    /// Faux, et rien ne part, s'il y a une réponse à lire alors que c'est un `refus`.
    fn donner(&mut self, mut octets: Vec<u8>, refus: bool, jeton: &Jeton) -> Result<bool, Panne> {
        let fin = Instant::now() + self.patience;
        loop {
            if jeton.perime() {
                return Err(Panne::Arretee);
            }
            self.ecouter()?;
            if refus && !self.en_attente().is_empty() {
                return Ok(false);
            }
            octets = match self.a_ecrire.try_send(octets) {
                Ok(()) => return Ok(true),
                Err(TrySendError::Full(octets)) => octets,
                Err(TrySendError::Disconnected(_)) => return Err(Panne::Coupee),
            };
            let reste = fin.saturating_duration_since(Instant::now());
            match self.ecrits.recv_timeout(reste.min(TOUR)) {
                Err(RecvTimeoutError::Timeout) if reste.is_zero() => return Err(Panne::Muet),
                // Lâché, l'écriture a raté : le tour suivant dit si une réponse est arrivée avant.
                Err(RecvTimeoutError::Disconnected) => thread::yield_now(),
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Le bloc suivant, attendu tant que le jeton vaut et que la patience dure.
    fn attendre(&mut self, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
        let fin = Instant::now() + self.patience;
        let fin = self.fin.map_or(fin, |autre| autre.min(fin));
        loop {
            if jeton.perime() {
                let Some(grace) = self.grace else {
                    return Err(Panne::Arretee);
                };
                if self.arret.get_or_insert_with(Instant::now).elapsed() >= grace {
                    return Err(Panne::Muet);
                }
            }
            let reste = fin.saturating_duration_since(Instant::now());
            match self.blocs.recv_timeout(reste.min(TOUR)) {
                Ok(bloc) => return Ok(bloc),
                Err(RecvTimeoutError::Disconnected) => return Err(Panne::Coupee),
                Err(RecvTimeoutError::Timeout) if reste.is_zero() => return Err(Panne::Muet),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Les prochains octets arrivés : un au moins, `au_plus` (qui n'est pas nul) au plus.
    pub fn prendre(&mut self, au_plus: usize, jeton: &Jeton) -> Result<&[u8], Panne> {
        if self.lus == self.bloc.len() {
            self.bloc = self.attendre(jeton)?;
            self.lus = 0;
        }
        let debut = self.lus;
        self.lus = self.bloc.len().min(debut.saturating_add(au_plus));
        Ok(&self.bloc[debut..self.lus])
    }

    /// Exactement `longueur` octets ; l'appelant l'a bornée.
    pub fn octets(&mut self, longueur: usize, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
        let mut octets = Vec::with_capacity(longueur);
        while octets.len() < longueur {
            octets.extend_from_slice(self.prendre(longueur - octets.len(), jeton)?);
        }
        Ok(octets)
    }

    pub fn fixe<const N: usize>(&mut self, jeton: &Jeton) -> Result<[u8; N], Panne> {
        let mut place = [0; N];
        let mut faits = 0;
        while faits < N {
            let recus = self.prendre(N - faits, jeton)?;
            place[faits..faits + recus.len()].copy_from_slice(recus);
            faits += recus.len();
        }
        Ok(place)
    }

    pub fn nombre(&mut self, jeton: &Jeton) -> Result<usize, Panne> {
        Ok(u32::from_le_bytes(self.fixe(jeton)?) as usize)
    }
}
