//! La taille des sous-dossiers d'un dossier, demandée à Everything sur le fil de la recherche, qui passe
//! toujours d'abord : une demande de tailles attend qu'aucune recherche n'attende, même pas prête ; en route,
//! elle s'arrête dès qu'il en vient une, et reprend après. Tout ce qui l'empêche (Everything arrêté, muet, un
//! disque hors de son index) rend des tailles vides, sans rien dire : la liste garde ses comptes.

use std::collections::HashMap;
use std::ffi::OsString;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_core::chemin::{lettre_du_chemin, rebaser};
use recif_core::requete::requete_des_tailles;
use recif_sys::everything::{Client, Erreur, TriIpc};

use super::conduite::Everything;
use super::{Etat, Ouvrier, Partage};
use crate::incidents::signaler;
use crate::ouvriers::Retour;

/// Un dossier de plus de sous-dossiers garde des comptes pour les suivants.
const LIMITE: u32 = 100_000;

/// Les tailles que veut un panneau.
#[derive(Debug, Clone)]
pub struct DemandeTailles {
    /// Le numéro du panneau, et du fil qui lit le chemin réel de son dossier : une demande y remplace la
    /// précédente. Ce n'est celui d'aucune recherche.
    pub numero: u64,
    pub generation: u64,
    /// La génération en cours du panneau : dès qu'elle n'est plus celle de la demande, rien n'est rendu.
    pub courante: Arc<AtomicU64>,
    /// Le dossier montré, tel que le panneau l'écrit : l'ouvrier en lit le chemin réel.
    pub dossier: PathBuf,
    /// L'interroger même s'il s'est tu il y a peu.
    pub insister: bool,
}

/// Les tailles connues, en octets, par nom de sous-dossier ; aucune quand Everything ne sait rien du dossier.
/// Zéro : il connaît le sous-dossier, pas sa taille.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tailles {
    pub generation: u64,
    pub tailles: HashMap<OsString, u64>,
}

/// Une demande qui attend l'ouvrier.
pub(super) struct Attente {
    demande: DemandeTailles,
    retour: Retour<Tailles>,
    /// Le chemin réel du dossier ; `None` : pas encore lu.
    reel: Option<PathBuf>,
}

impl Attente {
    fn rendre(self, tailles: HashMap<OsString, u64>) {
        (self.retour)(Tailles {
            generation: self.demande.generation,
            tailles,
        });
    }
}

/// Une demande par panneau, la dernière.
#[derive(Default)]
pub(super) struct File(Vec<Attente>);

impl File {
    fn poser(&mut self, attente: Attente) {
        self.0
            .retain(|a| a.demande.numero != attente.demande.numero);
        self.0.push(attente);
    }

    fn attend(&self, numero: u64) -> bool {
        self.0.iter().any(|a| a.demande.numero == numero)
    }

    pub(super) fn prendre(&mut self) -> Option<Attente> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }
}

impl Ouvrier {
    pub(super) fn mesurer(&self, demande: DemandeTailles, retour: Retour<Tailles>) {
        let attente = Attente {
            demande: demande.clone(),
            retour: retour.clone(),
            reel: None,
        };
        if self.deposer(|etat, _| etat.tailles.poser(attente)).is_err() {
            retour(Tailles {
                generation: demande.generation,
                tailles: HashMap::new(),
            });
        }
    }
}

impl Partage {
    /// Vrai tant que le panneau attend la réponse de `demande`, et d'aucune plus récente.
    fn tailles_a_jour(&self, demande: &DemandeTailles) -> bool {
        self.etat().tailles_a_jour(demande)
    }

    /// Remet devant une demande déjà prise ; dépassée entre-temps, elle prendrait la place de la suivante.
    fn reprendre_les_tailles(&self, attente: Attente) {
        let mut etat = self.etat();
        if etat.tailles_a_jour(&attente.demande) {
            etat.tailles.0.insert(0, attente);
        }
        drop(etat);
        self.reveil.notify_all();
    }
}

impl Etat {
    fn tailles_a_jour(&self, demande: &DemandeTailles) -> bool {
        demande.courante.load(Ordering::Relaxed) == demande.generation
            && !self.arret
            && !self.tailles.attend(demande.numero)
    }
}

/// Sert une demande sur le fil de l'ouvrier.
pub(super) fn servir(partage: &Arc<Partage>, everything: &mut Everything, attente: Attente) {
    if !partage.tailles_a_jour(&attente.demande) {
        return;
    }
    let Some(reel) = attente.reel.clone() else {
        return lire_le_chemin_reel(partage, attente);
    };
    let continuer = || partage.tailles_a_jour(&attente.demande) && partage.etat().file.est_vide();
    let faites = catch_unwind(AssertUnwindSafe(|| {
        demander(
            partage,
            everything,
            &reel,
            attente.demande.insister,
            &continuer,
        )
    }));
    let tailles = match faites {
        Ok(Err(Erreur::Annule)) => {
            return partage.reprendre_les_tailles(attente);
        }
        Ok(faites) => faites.unwrap_or_default(),
        Err(_) => {
            signaler("Tailles des dossiers : panique, elles restent inconnues");
            HashMap::new()
        }
    };
    if partage.tailles_a_jour(&attente.demande) {
        // Un rappel qui panique ne prend pas le fil de la recherche avec lui.
        let _ = catch_unwind(AssertUnwindSafe(|| attente.rendre(tailles)));
    }
}

/// Lit le chemin réel du dossier sur le fil du panneau ; la demande reprend ensuite sa place.
fn lire_le_chemin_reel(partage: &Arc<Partage>, attente: Attente) {
    let (numero, dossier) = (attente.demande.numero, attente.demande.dossier.clone());
    let sans_fil = Attente {
        demande: attente.demande.clone(),
        retour: attente.retour.clone(),
        reel: None,
    };
    let travail = {
        let (partage, dossier) = (Arc::clone(partage), dossier.clone());
        move || {
            if !partage.tailles_a_jour(&attente.demande) {
                return;
            }
            match (partage.acces.chemin_reel)(&dossier) {
                Ok(reel) => partage.reprendre_les_tailles(Attente {
                    reel: Some(reel),
                    ..attente
                }),
                // La lecture du dossier dit déjà ce qui ne va pas.
                Err(_) => attente.rendre(HashMap::new()),
            }
        }
    };
    if let Err(e) = partage.fils.confier(numero, &dossier, travail) {
        signaler(format_args!(
            "Tailles des dossiers : le fil d'un dossier n'a pas pu naître : {e}"
        ));
        sans_fil.rendre(HashMap::new());
    }
}

/// Les tailles des dossiers que contient directement `reel`. [`Erreur::Annule`] : `continuer` a dit non.
fn demander(
    partage: &Partage,
    everything: &mut Everything,
    reel: &Path,
    insister: bool,
    continuer: &dyn Fn() -> bool,
) -> Result<HashMap<OsString, u64>, Erreur> {
    let (Some(requete), Some(lettre)) = (requete_des_tailles(reel), lettre_du_chemin(reel)) else {
        return Ok(HashMap::new());
    };
    let maintenant = &partage.acces.maintenant;
    if !insister && everything.tait_les_tailles(maintenant()) {
        return Ok(HashMap::new());
    }
    // Sans client pour lui parler, c'est tout comme : le rouvrir à chaque dossier remplirait le journal.
    let rendues = everything
        .client(partage)
        .map_err(|_| Erreur::Muet)
        .and_then(|client| interroger(client, &requete, lettre, reel, continuer));
    match rendues {
        Err(Erreur::Muet) => everything.noter_le_silence_des_tailles(Some(maintenant())),
        Ok(_) => everything.noter_le_silence_des_tailles(None),
        Err(_) => {}
    }
    rendues
}

fn interroger(
    client: &Client,
    requete: &str,
    lettre: char,
    reel: &Path,
    continuer: &dyn Fn() -> bool,
) -> Result<HashMap<OsString, u64>, Erreur> {
    if !client.indexe(lettre)? {
        return Ok(HashMap::new());
    }
    let reponse = client.chercher(requete, TriIpc::Nom, LIMITE, continuer)?;
    let dossiers = reponse.trouves.into_iter().filter(|t| t.est_dossier);
    let directs = dossiers.filter_map(|trouve| {
        let nom = rebaser(&trouve.chemin, reel, Path::new(""))?;
        let direct = nom.components().count() == 1;
        direct.then(|| (nom.into_os_string(), trouve.taille.unwrap_or_default()))
    });
    Ok(directs.collect())
}
