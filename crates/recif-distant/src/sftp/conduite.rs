//! Faire passer les paquets : un fil lit ceux du serveur, et chaque réponse retrouve sa demande par son numéro.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::Panne;
use recif_core::distant::sftp::{
    Demande, Illisible, Reponse, bonjour, longueur, numero, panne, panne_d_un_changement,
};

use super::Flux;
use super::envoi::{Attente, Envoi, TOUR};

/// Le plus de demandes en vol (R2204).
pub const EN_VOL_MAX: usize = 32;

/// Ce qui s'écrit sans être encore confirmé, au plus : de quoi remplir une ligne lointaine, et pas la mémoire. Un arrêt attend qu'il
/// soit passé.
pub const EN_VOL_OCTETS: usize = 2 << 20;

/// Les paquets lus d'avance ; au-delà, le fil attend, et le serveur avec lui.
const D_AVANCE: usize = 4;

/// Ce qu'un arrêt laisse encore à un changement déjà parti pour dire s'il est fait.
const GRACE: Duration = Duration::from_millis(400);

/// Le corps d'un paquet, ou ce qui a fini la lecture.
type Paquet = Result<Vec<u8>, Panne>;

struct EnVol {
    /// Sa réponse est une poignée, à refermer même si plus personne n'en veut.
    ouvre: bool,
    /// Plus personne ne l'attend.
    oubliee: bool,
}

/// Ce qu'un arrêt fait d'une [rafale](Conduite::rafale).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Elan {
    /// Il l'abandonne aussitôt : elle ne donne aucun nom.
    Libre,
    /// Plus rien ne part, et ce qui est parti a [`GRACE`] pour répondre.
    Tenu,
    /// Tout part quand même, et doit répondre dans [`GRACE`].
    MalgreLArret,
}

/// Ce qu'est devenue l'une de ses demandes.
pub enum Rendu<R> {
    PasPartie,
    SansReponse,
    Dit(Result<R, Panne>),
}

pub struct Conduite {
    /// Lâché en premier : la connexion se ferme, et les deux fils avec elle.
    flux: Box<dyn Flux>,
    envoi: Envoi,
    paquets: Receiver<Paquet>,
    /// Les octets que le serveur a envoyés en tout.
    arrives: Arc<AtomicU64>,
    /// Celui de la prochaine demande.
    numero: u32,
    en_vol: HashMap<u32, EnVol>,
    /// Sans aucun octet pendant ce temps, le serveur est muet. Au compte-gouttes, il ne l'est donc jamais : « Arrêter » suffit.
    pub patience: Duration,
    /// Une panne a fermé la session.
    pub morte: bool,
    /// Un changement est parti : un arrêt lui laisse [`GRACE`], une fois pour tout le geste, au lieu de l'abandonner.
    pub tient: bool,
    /// Quand cet arrêt s'est vu.
    pub arret: Option<Instant>,
}

/// Arrêter tout de suite, ou pas encore. Passé [`GRACE`], on ne sait pas ce qui est fait : l'hôte est dit muet.
fn juger(jeton: &Jeton, tient: bool, arret: &mut Option<Instant>) -> Result<(), Panne> {
    if !jeton.perime() {
        return Ok(());
    }
    if !tient {
        return Err(Panne::Arretee);
    }
    match arret.get_or_insert_with(Instant::now).elapsed() < GRACE {
        true => Ok(()),
        false => Err(Panne::Muet),
    }
}

/// Une connexion : ce qui la tient, où l'on écrit, et ce que le serveur envoie.
pub struct Bouts {
    pub flux: Box<dyn Flux>,
    pub entree: Box<dyn Write + Send>,
    pub sortie: Box<dyn Read + Send>,
}

impl From<Illisible> for Fin {
    fn from(_: Illisible) -> Self {
        Self(Panne::ReponseIllisible)
    }
}

impl From<io::Error> for Fin {
    fn from(_: io::Error) -> Self {
        Self(Panne::Coupee)
    }
}

/// Ce qui finit la lecture du flux.
struct Fin(Panne);

/// Le corps d'un paquet ; sa longueur se juge avant qu'aucune place lui soit faite.
fn lire_un_paquet(sortie: &mut dyn Read) -> Result<Vec<u8>, Fin> {
    let mut entete = [0; 4];
    sortie.read_exact(&mut entete)?;
    let longueur = longueur(entete)?;
    let mut corps = Vec::with_capacity(longueur);
    sortie.take(longueur as u64).read_to_end(&mut corps)?;
    match corps.len() == longueur {
        true => Ok(corps),
        false => Err(Fin(Panne::Coupee)),
    }
}

/// Ce qui vient du serveur, compté à mesure.
struct Compte {
    sortie: Box<dyn Read + Send>,
    arrives: Arc<AtomicU64>,
}

impl Read for Compte {
    fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
        let lus = self.sortie.read(place)?;
        self.arrives.fetch_add(lus as u64, Ordering::Relaxed);
        Ok(lus)
    }
}

/// Remet chaque paquet, jusqu'à la fin du flux ou de la session.
fn tout_lire(mut sortie: Compte, vers: &SyncSender<Paquet>) {
    loop {
        let paquet = lire_un_paquet(&mut sortie).map_err(|Fin(panne)| panne);
        let fini = paquet.is_err();
        if vers.send(paquet).is_err() || fini {
            return;
        }
    }
}

impl Conduite {
    /// Salue le serveur, et rend aussi le corps de son salut.
    pub fn ouvrir(
        Bouts {
            flux,
            entree,
            sortie,
        }: Bouts,
        patience: Duration,
        jeton: &Jeton,
    ) -> Result<(Self, Vec<u8>), Panne> {
        let (vers, paquets) = sync_channel(D_AVANCE);
        let arrives = Arc::<AtomicU64>::default();
        let sortie = Compte {
            sortie,
            arrives: arrives.clone(),
        };
        thread::Builder::new()
            .name("recif-sftp".into())
            .spawn(move || tout_lire(sortie, &vers))
            .map_err(|_| Panne::Interne)?;
        let mut conduite = Self {
            flux,
            envoi: Envoi::nouveau(entree)?,
            paquets,
            arrives,
            numero: 0,
            en_vol: HashMap::new(),
            patience,
            morte: false,
            tient: false,
            arret: None,
        };
        let salut = conduite
            .envoyer(bonjour(), Some(jeton))
            .and_then(|()| conduite.prochain(jeton));
        match salut {
            Ok(salut) => Ok((conduite, salut)),
            Err(Panne::Coupee) => Err(conduite.flux.cause()),
            Err(panne) => Err(panne),
        }
    }

    /// Sans `jeton`, n'attend qu'un tour : de quoi refermer, sans retenir personne.
    fn envoyer(&mut self, paquet: Vec<u8>, jeton: Option<&Jeton>) -> Result<(), Panne> {
        let patience = if jeton.is_some() { self.patience } else { TOUR };
        // Sans arrêt possible, ce qui arrive ne prolonge rien.
        let arrives = || jeton.map_or(0, |_| self.arrives.load(Ordering::Relaxed));
        let mut attente = Attente::nouvelle(patience, Instant::now(), arrives());
        let (tient, arret) = (self.tient, &mut self.arret);
        (self.envoi).envoyer(paquet, || {
            jeton.map_or(Ok(()), |jeton| juger(jeton, tient, arret))?;
            attente.tour(Instant::now(), arrives())
        })
    }

    /// Le paquet suivant, attendu tant que le jeton vaut et que la patience dure.
    fn prochain(&mut self, jeton: &Jeton) -> Paquet {
        let arrives = || self.arrives.load(Ordering::Relaxed);
        let mut attente = Attente::nouvelle(self.patience, Instant::now(), arrives());
        loop {
            juger(jeton, self.tient, &mut self.arret)?;
            let tour = attente.tour(Instant::now(), arrives())?;
            match self.paquets.recv_timeout(tour) {
                Ok(paquet) => return paquet,
                Err(RecvTimeoutError::Disconnected) => return Err(Panne::Coupee),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Envoie une demande, et rend son numéro.
    pub fn demander(&mut self, demande: &Demande, jeton: &Jeton) -> Result<u32, Panne> {
        self.partir(demande, Some(jeton))
    }

    fn partir(&mut self, demande: &Demande, jeton: Option<&Jeton>) -> Result<u32, Panne> {
        let numero = self.numero;
        self.numero = numero.wrapping_add(1);
        let en_vol = EnVol {
            ouvre: demande.ouvre(),
            oubliee: false,
        };
        // Pas partie, elle n'aura pas de réponse.
        self.envoyer(demande.ecrire(numero), jeton)?;
        self.en_vol.insert(numero, en_vol);
        Ok(numero)
    }

    /// La prochaine réponse que l'on attend encore : son numéro, et son corps.
    pub fn recevoir(&mut self, jeton: &Jeton) -> Result<(u32, Vec<u8>), Panne> {
        loop {
            let corps = self.prochain(jeton)?;
            let illisible = |_| Panne::ReponseIllisible;
            let numero = numero(&corps).map_err(illisible)?;
            // Un numéro que personne n'a demandé : les réponses ne sont plus sûres.
            let en_vol = self.en_vol.remove(&numero);
            let en_vol = en_vol.ok_or(Panne::ReponseIllisible)?;
            if !en_vol.oubliee {
                return Ok((numero, corps));
            }
            if en_vol.ouvre
                && let (_, Reponse::Poignee(poignee)) = Reponse::lire(&corps).map_err(illisible)?
            {
                self.fermer(poignee)?;
            }
        }
    }

    /// Une demande et sa réponse, dont `lire` prend ce qu'il attendait. Un refus rend sa panne ; toute autre réponse est
    /// illisible.
    pub fn poser<R>(
        &mut self,
        demande: &Demande,
        jeton: &Jeton,
        lire: impl FnOnce(&Reponse) -> Option<R>,
    ) -> Result<R, Panne> {
        let numero = self.demander(demande, jeton)?;
        self.attendre(numero, jeton, panne, lire)
    }

    /// De même, pour ce qui change quelque chose. Arrêté avant, rien ne part ; une fois parti, sa réponse s'attend encore un
    /// peu. Une panne qui ne ferme pas la session est donc un refus : rien n'a changé. L'autre ne dit pas si c'est fait.
    pub fn changer<R>(
        &mut self,
        demande: &Demande,
        jeton: &Jeton,
        lire: impl FnOnce(&Reponse) -> Option<R>,
    ) -> Result<R, Panne> {
        self.tient = false;
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        let numero = self.demander(demande, jeton)?;
        self.tient = true;
        self.attendre(numero, jeton, panne_d_un_changement, lire)
    }

    /// Plusieurs demandes, [`EN_VOL_MAX`] à la fois, et ce que chacune est devenue, dans leur ordre ; puis ce qui a tout arrêté. Aucune ne
    /// doit compter sur l'effet d'une autre.
    pub fn rafale<R>(
        &mut self,
        demandes: Vec<Demande>,
        elan: Elan,
        jeton: &Jeton,
        lire: impl Fn(&Reponse) -> Result<R, Panne>,
    ) -> (Vec<Rendu<R>>, Result<(), Panne>) {
        let mut rendus: Vec<_> = demandes.iter().map(|_| Rendu::PasPartie).collect();
        self.tient = elan != Elan::Libre;
        let fin = self.mener(&demandes, &mut rendus, elan, jeton, lire);
        if fin == Err(Panne::Arretee) {
            // Les réponses qui manquent se jetteront à leur arrivée.
            self.oublier();
        }
        (rendus, fin)
    }

    fn mener<R>(
        &mut self,
        demandes: &[Demande],
        rendus: &mut [Rendu<R>],
        elan: Elan,
        jeton: &Jeton,
        lire: impl Fn(&Reponse) -> Result<R, Panne>,
    ) -> Result<(), Panne> {
        let poids = |rang: usize| match demandes.get(rang) {
            Some(Demande::Ecrire { octets, .. }) => octets.len(),
            _ => 0,
        };
        let mut attendues = HashMap::new();
        let (mut parties, mut octets) = (0, 0);
        let mut arretee = false;
        loop {
            while parties < demandes.len()
                && attendues.len() < EN_VOL_MAX
                && octets + poids(parties) <= EN_VOL_OCTETS
                && !arretee
            {
                if jeton.perime() && elan != Elan::MalgreLArret {
                    arretee = true;
                    break;
                }
                attendues.insert(self.demander(&demandes[parties], jeton)?, parties);
                rendus[parties] = Rendu::SansReponse;
                octets += poids(parties);
                parties += 1;
            }
            if attendues.is_empty() || arretee && elan == Elan::Libre {
                return match arretee {
                    true => Err(Panne::Arretee),
                    false => Ok(()),
                };
            }
            let (numero, corps) = self.recevoir(jeton)?;
            let rang = attendues.remove(&numero).ok_or(Panne::ReponseIllisible)?;
            octets -= poids(rang);
            let (_, reponse) = Reponse::lire(&corps).map_err(|_| Panne::ReponseIllisible)?;
            match lire(&reponse) {
                Err(panne) if panne.ferme_la_session() => return Err(panne),
                dit => rendus[rang] = Rendu::Dit(dit),
            }
        }
    }

    fn attendre<R>(
        &mut self,
        numero: u32,
        jeton: &Jeton,
        panne: fn(u32) -> Panne,
        lire: impl FnOnce(&Reponse) -> Option<R>,
    ) -> Result<R, Panne> {
        let (recu, corps) = self.recevoir(jeton)?;
        if recu != numero {
            return Err(Panne::ReponseIllisible);
        }
        let (_, reponse) = Reponse::lire(&corps).map_err(|_| Panne::ReponseIllisible)?;
        lire(&reponse).ok_or(match reponse {
            Reponse::Statut(statut) => panne(statut),
            _ => Panne::ReponseIllisible,
        })
    }

    /// Referme une poignée, sans attendre ce que le serveur en dit.
    pub fn fermer(&mut self, poignee: &[u8]) -> Result<(), Panne> {
        let numero = self.partir(&Demande::Fermer(poignee), None)?;
        if let Some(en_vol) = self.en_vol.get_mut(&numero) {
            en_vol.oubliee = true;
        }
        Ok(())
    }

    /// Plus personne n'attend ce qui est en vol : ces réponses se jetteront à leur arrivée.
    pub fn oublier(&mut self) {
        self.en_vol.values_mut().for_each(|v| v.oubliee = true);
    }
}
