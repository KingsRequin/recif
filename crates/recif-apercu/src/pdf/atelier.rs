//! Les PDF, lus par un processus à part (R423) : `Windows.Data.Pdf` garde pour toujours la mémoire
//! de ce qu'il a ouvert, et rien n'interrompt sa lecture d'un partage absent. Un processus rend
//! l'une quand il finit, et se tue pendant l'autre.
//!
//! Il naît à la première demande et sert les suivantes, une à la fois. Il finit dès que la
//! fenêtre se cache, ou un moment après le dernier PDF montré ([`Besoin`]) ; en panne, le suivant
//! naît à la demande d'après. Un fil par processus tient ses tubes : celui qui demande n'attend que sa
//! réponse, et renonce sans que Windows ait à lui rendre la main.

use std::io::{self, BufReader};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::image::ImageRgba;

use super::echange::{Demande, Reponse, echanger};
use super::ouvert::PdfOuvert;
use crate::Echec;
use crate::processus::incidents::{Carnet, Incident};
use crate::processus::{Controle, Lancer, Noter, Processus};

/// L'argument qui fait de `recif.exe` ce processus.
pub const ARGUMENT: &str = "--processus-des-pdf";

/// Ce que l'aperçu attend du processus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Besoin {
    /// Un PDF est montré : il reste.
    Montre,
    /// Autre chose est montré, ou l'aperçu est fermé : il reste un moment, pour le PDF suivant.
    Repos,
    /// La fenêtre ne se voit plus : il finit tout de suite.
    Aucun,
}

impl Besoin {
    /// Ce qu'un processus sans travail attend avant de finir seul, `repos` au plus ; `None` : il
    /// ne finit que si on l'arrête.
    pub(super) fn sursis(self, repos: Duration) -> Option<Duration> {
        match self {
            Self::Montre | Self::Aucun => None,
            Self::Repos => Some(repos),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Delais {
    /// Entre deux regards au jeton, le temps d'une demande seulement.
    pub pas: Duration,
    /// Laissé à une réponse que plus personne n'attend : relancer le processus coûte plus.
    pub grace: Duration,
    /// Laissé à une réponse attendue ; un partage lent en prend sa part.
    pub reponse: Duration,
    /// Sans PDF montré, avant de finir ([`Besoin::Repos`]).
    pub repos: Duration,
}

const DELAIS: Delais = Delais {
    pas: Duration::from_millis(50),
    grace: Duration::from_millis(250),
    reponse: Duration::from_secs(30),
    repos: Duration::from_secs(10),
};

/// Au-delà, le PDF suivant s'ouvre dans un processus neuf : Windows ne rend rien de ce qu'il a lu, et
/// chaque document en ajoute. Au-dessus de ce que prend un seul gros document (R434).
pub(super) const MEMOIRE_AU_PLUS: u64 = 384 << 20;

pub struct Atelier {
    lancer: Lancer,
    delais: Delais,
    etat: Arc<Mutex<Etat>>,
    carnet: Arc<Carnet>,
}

struct Etat {
    besoin: Besoin,
    en_service: Option<EnService>,
    /// Combien sont nés.
    nes: u64,
}

struct EnService {
    /// Son rang parmi ceux qui sont nés.
    rang: u64,
    ordres: Sender<Ordre>,
    controle: Arc<dyn Controle>,
}

enum Ordre {
    Faire(Travail),
    /// Le besoin a changé.
    Revoir,
}

struct Travail {
    demande: Demande,
    retour: Sender<Result<Reponse, Echec>>,
}

/// Pourquoi une demande n'a pas sa réponse.
enum Panne {
    Echec(Echec),
    /// Le processus est tombé : la même demande le referait tomber.
    Chute,
    /// Il ne répond plus : un partage absent, qui peut revenir.
    SansReponse,
}

impl Atelier {
    /// `noter` écrit au journal ce qui arrive au processus (R435).
    pub fn nouveau(lancer: Lancer, noter: Noter) -> Self {
        Self::avec_delais(lancer, noter, DELAIS)
    }

    pub(super) fn avec_delais(lancer: Lancer, noter: Noter, delais: Delais) -> Self {
        Self {
            lancer,
            delais,
            etat: Arc::new(Mutex::new(Etat {
                besoin: Besoin::Montre,
                en_service: None,
                nes: 0,
            })),
            carnet: Arc::new(Carnet::nouveau("Processus des PDF", noter)),
        }
    }

    /// Ce que l'aperçu attend maintenant du processus ; ne fait jamais attendre.
    pub fn besoin(&self, besoin: Besoin) {
        let mut etat = etat(&self.etat);
        if etat.besoin == besoin {
            return;
        }
        etat.besoin = besoin;
        if besoin == Besoin::Aucun {
            if let Some(en_service) = etat.en_service.take() {
                en_service.controle.tuer();
            }
        } else if let Some(en_service) = &etat.en_service {
            let _ = en_service.ordres.send(Ordre::Revoir);
        }
    }

    /// Ouvre le PDF `chemin` dans le processus.
    pub fn ouvrir(&self, chemin: &Path, jeton: &Jeton) -> Result<PdfOuvert, Echec> {
        match self.demander(Demande::Ouvrir(chemin.to_owned()), jeton) {
            Ok(Reponse::Fiche(fiche)) => Ok(PdfOuvert::nouveau(chemin, fiche)),
            Err(Panne::Echec(echec)) => Err(echec),
            Ok(Reponse::Page(_)) | Err(Panne::Chute | Panne::SansReponse) => Err(Echec::Illisible),
        }
    }

    /// La page `numero` (depuis 0) de `document`, de `taille` pixels exactement.
    pub fn page(
        &self,
        document: &PdfOuvert,
        numero: u32,
        taille: (u32, u32),
        jeton: &Jeton,
    ) -> Result<ImageRgba, Echec> {
        let demande = document.demande(numero, taille).ok_or(Echec::Illisible)?;
        match self.demander(demande, jeton) {
            Ok(Reponse::Page(image)) => Ok(image),
            Err(Panne::Echec(echec)) => Err(echec),
            Ok(Reponse::Fiche(_)) | Err(Panne::SansReponse) => Err(Echec::Illisible),
            Err(Panne::Chute) => {
                document.noter_la_chute(numero);
                Err(Echec::Illisible)
            }
        }
    }

    fn demander(&self, demande: Demande, jeton: &Jeton) -> Result<Reponse, Panne> {
        if jeton.perime() {
            return Err(Panne::Echec(Echec::Annule));
        }
        let (retour, reponse) = mpsc::channel();
        let travail = Travail { demande, retour };
        let rang = self.confier(travail).map_err(Panne::Echec)?;
        self.attendre(rang, &reponse, jeton)
    }

    /// Donne `travail` au processus, un nouveau s'il n'y en a pas ; rend son rang.
    fn confier(&self, travail: Travail) -> Result<u64, Echec> {
        let ouverture = matches!(travail.demande, Demande::Ouvrir(_));
        let mut travail = Ordre::Faire(travail);
        {
            let mut etat = etat(&self.etat);
            if let Some(gros) = etat
                .en_service
                .take_if(|e| ouverture && e.controle.memoire() > Some(MEMOIRE_AU_PLUS))
            {
                gros.controle.tuer();
            }
            if let Some(tombe) = etat.en_service.take_if(|e| e.controle.fini()) {
                let code = tombe.controle.code_de_fin();
                self.carnet.noter(Incident::ChuteAuRepos(code));
            }
            if let Some(en_service) = &etat.en_service {
                match en_service.ordres.send(travail) {
                    Ok(()) => return Ok(en_service.rang),
                    Err(rendu) => travail = rendu.0,
                }
            }
            etat.en_service = None;
        }
        // Sans le verrou : l'interface l'attendrait.
        let processus = (self.lancer)().map_err(|e| self.sans_lancement(e))?;
        let mut etat = etat(&self.etat);
        if etat.besoin == Besoin::Aucun {
            processus.controle.tuer();
            return Err(Echec::Annule);
        }
        etat.nes += 1;
        let rang = etat.nes;
        let (ordres, recus) = mpsc::channel();
        let _ = ordres.send(travail);
        etat.en_service = Some(EnService {
            rang,
            ordres,
            controle: Arc::clone(&processus.controle),
        });
        drop(etat);
        let (partage, repos) = (Arc::clone(&self.etat), self.delais.repos);
        let carnet = Arc::clone(&self.carnet);
        thread::Builder::new()
            .name("recif-pdf-tubes".to_owned())
            .spawn(move || tenir(&partage, rang, processus, &recus, repos, &carnet))
            .map_err(|e| {
                self.retirer(rang);
                self.sans_lancement(e)
            })?;
        Ok(rang)
    }

    fn sans_lancement(&self, erreur: io::Error) -> Echec {
        self.carnet.noter(Incident::SansLancement(erreur));
        Echec::Illisible
    }

    fn attendre(
        &self,
        rang: u64,
        reponse: &Receiver<Result<Reponse, Echec>>,
        jeton: &Jeton,
    ) -> Result<Reponse, Panne> {
        let debut = Instant::now();
        let mut lache = None;
        loop {
            let recue = reponse.recv_timeout(self.delais.pas);
            let perime = jeton.perime();
            match recue {
                Ok(reponse) => {
                    self.carnet.repondu();
                    return reponse.map_err(Panne::Echec);
                }
                Err(RecvTimeoutError::Disconnected) if perime => {
                    return Err(Panne::Echec(Echec::Annule));
                }
                Err(RecvTimeoutError::Disconnected) => return Err(Panne::Chute),
                Err(RecvTimeoutError::Timeout) if perime => {
                    if lache.get_or_insert_with(Instant::now).elapsed() >= self.delais.grace {
                        self.retirer(rang);
                        return Err(Panne::Echec(Echec::Annule));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if debut.elapsed() >= self.delais.reponse {
                        self.retirer(rang);
                        let incident = Incident::SansReponse(self.delais.reponse);
                        self.carnet.noter(incident);
                        return Err(Panne::SansReponse);
                    }
                }
            }
        }
    }

    /// Tue le processus `rang` ; la prochaine demande en lance un autre.
    fn retirer(&self, rang: u64) {
        if let Some(retire) = etat(&self.etat).retirer(rang) {
            retire.controle.tuer();
        }
    }
}

impl Drop for Atelier {
    fn drop(&mut self) {
        self.besoin(Besoin::Aucun);
    }
}

impl Etat {
    fn retirer(&mut self, rang: u64) -> Option<EnService> {
        self.en_service.take_if(|e| e.rang == rang)
    }
}

// Rien ne panique verrou tenu : empoisonné, il reste utilisable.
fn etat(partage: &Mutex<Etat>) -> MutexGuard<'_, Etat> {
    partage.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Le fil d'un processus : fait ses échanges, et le lâche quand il ne sert plus.
fn tenir(
    partage: &Mutex<Etat>,
    rang: u64,
    processus: Processus,
    ordres: &Receiver<Ordre>,
    repos: Duration,
    carnet: &Carnet,
) {
    let Processus {
        mut entree,
        sortie,
        controle,
    } = processus;
    let mut sortie = BufReader::with_capacity(64 << 10, sortie);
    loop {
        let besoin = etat(partage).besoin;
        let recu = match besoin.sursis(repos) {
            Some(sursis) => ordres.recv_timeout(sursis),
            None => ordres.recv().map_err(RecvTimeoutError::from),
        };
        let ordre = match recu {
            Ok(ordre) => ordre,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                // Un ordre ne part que verrou tenu : après ce regard, il n'en viendra plus.
                let mut etat = etat(partage);
                match ordres.try_recv() {
                    Ok(ordre) => ordre,
                    Err(_) => {
                        etat.retirer(rang);
                        return;
                    }
                }
            }
        };
        let Ordre::Faire(travail) = ordre else {
            continue;
        };
        match echanger(&mut *entree, &mut sortie, &travail.demande) {
            Ok(reponse) => {
                let _ = travail.retour.send(reponse);
            }
            Err(erreur) => {
                // Avant que `travail` s'en aille, et avec lui l'attente : la demande suivante ne
                // doit plus trouver ce processus.
                let retire = etat(partage).retirer(rang);
                // Déjà retiré, c'est nous qui l'avons tué.
                if retire.is_some() {
                    // Une réponse fausse vient d'un processus qui vit encore.
                    let code = (erreur.kind() != io::ErrorKind::InvalidData)
                        .then(|| controle.code_de_fin())
                        .flatten();
                    carnet.noter(Incident::Chute(erreur, code));
                }
                controle.tuer();
                return;
            }
        }
    }
}
