//! Le processus de la vidéo, vu de Récif (R437) : `recif.exe` relancé avec [`ARGUMENT`], qui charge
//! mpv et dessine dans une fenêtre de Récif. Le tuer rend tout d'un coup, la DLL, le pilote
//! graphique et un fichier coincé sur un partage.
//!
//! Rien n'attend ici : un fil lance le processus et lui écrit les ordres, un autre lit ce qu'il dit.
//! Un troisième tâte la fenêtre de mpv : Windows ferait attendre celle de Récif après elle (R438).

use std::io::{self, BufReader, Read};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::EvenementLecteur;
use super::echange::{Nouvelle, Ordre, lire_nouvelle};
use super::pouls::{Battements, repond};
use crate::processus::incidents::{Carnet, Incident};
use crate::processus::{Controle, Lancer, Noter, Processus};

/// L'argument qui fait de `recif.exe` ce processus.
pub const ARGUMENT: &str = "--processus-de-la-video";
/// Après [`ARGUMENT`] : mpv ne fait rien entendre, quoi qu'on lui demande.
pub const SANS_SON: &str = "--sans-son";

/// Entre deux battements du pouls.
const PAS_DU_POULS: Duration = Duration::from_millis(500);

/// De quoi ouvrir des postes.
#[derive(Clone)]
pub struct Postes(Arc<Moyens>);

struct Moyens {
    lancer: Lancer,
    carnet: Carnet,
    pouls: Pouls,
}

pub(super) struct Pouls {
    pub pas: Duration,
    /// Faux si la fenêtre du processus de ce numéro, sous celle-ci, ne répond pas.
    pub repond: Box<dyn Fn(isize, u32) -> bool + Send + Sync>,
}

/// Un processus de la vidéo ; lâché, il est tué. [`Nouvelle::Fini`] vient toujours, en dernier.
pub struct Poste {
    ordres: Sender<Ordre>,
    prise: Arc<Prise>,
}

/// De quoi tuer le processus, né ou à naître.
#[derive(Default)]
struct Prise(Mutex<Tenu>);

#[derive(Default)]
struct Tenu {
    /// On n'en veut plus : sa fin n'est pas un incident.
    lache: bool,
    controle: Option<Arc<dyn Controle>>,
}

type Dire = Arc<dyn Fn(Nouvelle) + Send + Sync>;

impl Postes {
    /// `noter` écrit au journal ce qui arrive au processus, et ce qu'il en dit (R439).
    pub fn nouveau(lancer: Lancer, noter: Noter) -> Self {
        let pouls = Pouls {
            pas: PAS_DU_POULS,
            repond: Box::new(repond),
        };
        Self::avec_pouls(lancer, noter, pouls)
    }

    pub(super) fn avec_pouls(lancer: Lancer, noter: Noter, pouls: Pouls) -> Self {
        Self(Arc::new(Moyens {
            lancer,
            carnet: Carnet::nouveau("Lecteur vidéo", noter),
            pouls,
        }))
    }

    /// Un processus neuf, qui dessine sur le fond `fond` (`#RRGGBB`) et parle par `nouvelles`, sur un
    /// autre fil. Rend la main avant même qu'il soit lancé.
    pub fn ouvrir(
        &self,
        fond: String,
        nouvelles: impl Fn(Nouvelle) + Send + Sync + 'static,
    ) -> Poste {
        let (ordres, recus) = mpsc::channel();
        let _ = ordres.send(Ordre::Fond(fond));
        let prise = Arc::new(Prise::default());
        let dire: Dire = Arc::new(nouvelles);
        let tenir = {
            let (moyens, prise, dire) =
                (Arc::clone(&self.0), Arc::clone(&prise), Arc::clone(&dire));
            move || tenir(&moyens, &prise, &recus, &dire)
        };
        if let Err(e) = fil("recif-video-ordres", tenir) {
            self.0.carnet.noter(Incident::SansLancement(e));
            dire(Nouvelle::Fini);
        }
        Poste { ordres, prise }
    }

    /// Écrit une ligne au journal, au nom du lecteur.
    pub fn noter(&self, incident: &str) {
        self.0.carnet.noter(incident);
    }
}

impl Poste {
    /// Lit `chemin` depuis le début, muet : une vidéo dans la fenêtre `wid`, la même pour toute la vie
    /// du processus, ou un son sans fenêtre. `chargement` le désigne dans les nouvelles : un numéro
    /// neuf, jamais 0.
    pub fn charger(&self, chargement: u64, chemin: PathBuf, wid: Option<isize>) {
        self.ordonner(Ordre::Charger {
            chargement,
            chemin,
            wid,
        });
    }

    pub fn pause(&self, oui: bool) {
        self.ordonner(Ordre::Pause(oui));
    }

    /// Va à `secondes` du début ; sans effet tant que le fichier n'est pas ouvert.
    pub fn chercher(&self, secondes: f64) {
        self.ordonner(Ordre::Chercher(secondes));
    }

    pub fn son(&self, oui: bool) {
        self.ordonner(Ordre::Son(oui));
    }

    pub fn arreter(&self) {
        self.ordonner(Ordre::Arreter);
    }

    // Un processus fini ne reçoit plus rien : il l'a déjà dit.
    pub(super) fn ordonner(&self, ordre: Ordre) {
        let _ = self.ordres.send(ordre);
    }
}

impl Drop for Poste {
    fn drop(&mut self) {
        self.prise.lacher();
    }
}

impl Prise {
    // Rien ne panique verrou tenu : empoisonné, il reste utilisable.
    fn tenu(&self) -> MutexGuard<'_, Tenu> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tue le processus, ou dès qu'il naîtra ; faux s'il était déjà lâché.
    fn lacher(&self) -> bool {
        let mut tenu = self.tenu();
        if let Some(controle) = &tenu.controle {
            controle.tuer();
        }
        !std::mem::replace(&mut tenu.lache, true)
    }

    fn lachee(&self) -> bool {
        self.tenu().lache
    }

    fn prendre(&self, controle: Arc<dyn Controle>) {
        let mut tenu = self.tenu();
        if tenu.lache {
            controle.tuer();
        }
        tenu.controle = Some(controle);
    }
}

fn fil(nom: &str, travail: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let fil = thread::Builder::new().name(nom.to_owned());
    fil.spawn(travail).map(drop)
}

/// Le fil des ordres : lance le processus, puis lui écrit chaque ordre.
fn tenir(moyens: &Arc<Moyens>, prise: &Arc<Prise>, ordres: &Receiver<Ordre>, dire: &Dire) {
    if prise.lachee() {
        return dire(Nouvelle::Fini);
    }
    let sans_lancement = |erreur| {
        moyens.carnet.noter(Incident::SansLancement(erreur));
        dire(Nouvelle::Fini);
    };
    let Processus {
        mut entree,
        sortie,
        controle,
    } = match (moyens.lancer)() {
        Ok(processus) => processus,
        Err(erreur) => return sans_lancement(erreur),
    };
    prise.prendre(Arc::clone(&controle));
    let ecouter = {
        let (moyens, prise, dire) = (Arc::clone(moyens), Arc::clone(prise), Arc::clone(dire));
        let controle = Arc::clone(&controle);
        move || ecouter(&moyens, &prise, sortie, &*controle, &dire)
    };
    if let Err(erreur) = fil("recif-video-nouvelles", ecouter) {
        controle.tuer();
        return sans_lancement(erreur);
    }
    // Le pouls bat tant que ce bout vit.
    let mut pouls = None;
    for ordre in ordres {
        if let Ordre::Charger { wid: Some(wid), .. } = ordre {
            pouls.get_or_insert_with(|| tater(moyens, prise, wid, controle.numero()));
        }
        let ecrit = entree.write_all(&ordre.en_octets());
        if ecrit.and_then(|()| entree.flush()).is_err() {
            // Il est tombé : l'autre fil le voit, et le dit.
            return;
        }
    }
}

/// Le fil des nouvelles, jusqu'à la fin du processus.
fn ecouter(
    moyens: &Moyens,
    prise: &Prise,
    sortie: Box<dyn Read + Send>,
    controle: &dyn Controle,
    dire: &Dire,
) {
    let mut sortie = BufReader::new(sortie);
    let erreur = loop {
        match lire_nouvelle(&mut sortie) {
            Ok(Nouvelle::Note(note)) => moyens.carnet.noter(note),
            Ok(nouvelle) => {
                if let Nouvelle::Dit {
                    evenement: EvenementLecteur::Pret,
                    ..
                } = nouvelle
                {
                    moyens.carnet.repondu();
                }
                dire(nouvelle);
            }
            Err(erreur) => break erreur,
        }
    };
    if !prise.lachee() {
        // Une réponse fausse vient d'un processus qui vit encore.
        let code = (erreur.kind() != io::ErrorKind::InvalidData)
            .then(|| controle.code_de_fin())
            .flatten();
        moyens.carnet.noter(Incident::Chute(erreur, code));
    }
    controle.tuer();
    // Sa fenêtre part avec ses fils, avant lui : passé ce délai, il n'en reste rien (R295).
    controle.code_de_fin();
    dire(Nouvelle::Fini);
}

/// Tâte la fenêtre de mpv, sous `wid`, et tue le processus `numero` si elle ne répond plus.
fn tater(moyens: &Arc<Moyens>, prise: &Arc<Prise>, wid: isize, numero: u32) -> Sender<()> {
    let (vie, fin) = mpsc::channel();
    let battre = {
        let (moyens, prise) = (Arc::clone(moyens), Arc::clone(prise));
        move || {
            let depart = Instant::now();
            let mut battements = Battements::default();
            while fin.recv_timeout(moyens.pouls.pas) == Err(RecvTimeoutError::Timeout) {
                let repond = (moyens.pouls.repond)(wid, numero);
                if battements.figee(depart.elapsed(), repond) {
                    if prise.lacher() {
                        moyens.carnet.noter("affichage figé, tué");
                    }
                    return;
                }
            }
        }
    };
    if let Err(erreur) = fil("recif-video-pouls", battre) {
        let note = format!("aucun fil pour tâter son affichage ({erreur})");
        moyens.carnet.noter(note);
    }
    vie
}
