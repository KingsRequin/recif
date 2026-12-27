//! La lecture de la corbeille, un ouvrier par disque : un disque muet ne retient que ses propres lignes.
//! Chacun cherche sa corbeille, surveille, puis lit, et relit tout son disque à chaque salve : rien de ce qui change
//! pendant une lecture ne se perd, et une salve ne vaut jamais plus d'une relecture. Au plus une lecture en
//! cours, et une en attente.
//!
//! Aucun nom ni chemin de ce que l'utilisateur a jeté ne va au journal.

use std::collections::BTreeSet;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use recif_core::corbeille::{Jete, fiche_de};
use recif_core::entree::{Entree, Provenance};
use recif_sys::corbeille::{Bilan, Orphelins, Racine, effacer_la_fiche_du_parti};
use recif_sys::surveillance::Surveillant;
use recif_sys::temps::date_locale_de_ms;

use super::{Retour, lancer};
use crate::exterieur::Corbeille;
use crate::incidents::signaler;
use crate::journal;

/// Ce qu'un ouvrier dit de la corbeille.
#[derive(Debug)]
pub enum DeLaCorbeille {
    /// Les disques qui peuvent en avoir une ; `None` si Windows ne l'a pas dit.
    Racines(Option<Vec<Racine>>),
    /// Des éléments de cette racine (son dossier), lus à mesure.
    Lot {
        racine: PathBuf,
        entrees: Vec<Entree>,
    },
    /// Cette racine a répondu.
    Lue { racine: PathBuf, issue: Issue },
}

/// Ce qu'une lecture a donné.
#[derive(Debug)]
pub enum Issue {
    Lue(Lu),
    /// Ce disque n'a pas de corbeille, ou pas encore.
    Absente,
    Illisible,
}

/// Une racine lue jusqu'au bout.
#[derive(Debug)]
pub struct Lu {
    pub orphelins: Orphelins,
    /// Tout ce qu'elle contient, d'un bloc ; `None` quand les lots sont partis à mesure.
    pub toutes: Option<Vec<Entree>>,
}

/// Cherche les disques qui peuvent avoir une corbeille, sans en toucher un seul ; la réponse vient toujours.
pub fn chercher_les_racines(corbeille: Corbeille, retour: Retour<DeLaCorbeille>) {
    let pour_l_ouvrier = retour.clone();
    let ouvrier = move || {
        let racines = catch_unwind(AssertUnwindSafe(|| corbeille.possibles()));
        if let Ok(Err(e)) = &racines {
            signaler(format_args!(
                "Où est la corbeille, Windows ne le dit pas : {e}"
            ));
        }
        pour_l_ouvrier(DeLaCorbeille::Racines(racines.ok().and_then(Result::ok)));
    };
    if let Err(e) = lancer("recif-corbeille", ouvrier) {
        signaler(format_args!(
            "Le fil de la corbeille n'a pas pu naître : {e}"
        ));
        retour(DeLaCorbeille::Racines(None));
    }
}

/// Ce que contient une corbeille à vider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuCompte {
    pub racine: Racine,
    /// `None` : le disque ne l'a pas dit, ou son volume n'a pas de lettre et ne se vide pas d'ici (R1421).
    pub bilan: Option<Bilan>,
}

/// Ce qu'un disque a pour dire combien il contient : Windows y passe parfois dix secondes la première fois.
/// Celui qui se tait plus longtemps ne se vide pas cette fois.
const PATIENCE: Duration = Duration::from_secs(12);

/// Compte ce que chaque corbeille contient, juste avant de demander si elle se vide ; `None` si Windows ne
/// dit pas où elles sont. La réponse vient toujours, sur le fil de l'ouvrier.
pub fn compter(
    corbeille: Corbeille,
    rendre: impl Fn(Option<Vec<AuCompte>>) + Send + Sync + 'static,
) {
    let rendre = Arc::new(rendre);
    let de_l_ouvrier = Arc::clone(&rendre);
    let ouvrier = move || {
        let comptes = || compter_chaque_disque(&corbeille);
        de_l_ouvrier(catch_unwind(AssertUnwindSafe(comptes)).unwrap_or_default());
    };
    if let Err(e) = lancer("recif-corbeille", ouvrier) {
        signaler(format_args!(
            "Le fil de la corbeille n'a pas pu naître : {e}"
        ));
        rendre(None);
    }
}

/// Un fil par disque : celui qui se tait ne retient pas les autres. Les disques sans corbeille n'y sont pas.
fn compter_chaque_disque(corbeille: &Corbeille) -> Option<Vec<AuCompte>> {
    let racines = corbeille.possibles().ok()?;
    let (envoi, recues) = mpsc::channel();
    // `None` : il n'a pas répondu.
    let mut reponses: Vec<Option<(bool, Option<Bilan>)>> = vec![None; racines.len()];
    for (rang, racine) in racines.iter().cloned().enumerate() {
        let (sienne, envoi) = (corbeille.clone(), envoi.clone());
        let compter = move || {
            // Un disque qui ne se lit pas n'a rien dit : sa corbeille n'est pas vide pour autant.
            let compter = || match sienne.presence(&racine) {
                Ok(true) if racine.se_vide() => {
                    let bilan = sienne.bilan(&racine.volume);
                    let bilan = bilan.inspect_err(|e| {
                        signaler(format_args!("Une corbeille ne se compte pas : {e}"));
                    });
                    (true, bilan.ok())
                }
                Ok(la) => (la, None),
                Err(e) => {
                    noter_une_presence_illisible(&e);
                    (true, None)
                }
            };
            // Un défaut laisse ce disque comme il est.
            let reponse = catch_unwind(AssertUnwindSafe(compter)).unwrap_or((true, None));
            let _ = envoi.send((rang, reponse));
        };
        if let Err(e) = lancer("recif-corbeille", compter) {
            signaler(format_args!(
                "Le fil de la corbeille n'a pas pu naître : {e}"
            ));
            reponses[rang] = Some((true, None));
        }
    }
    let limite = Instant::now() + PATIENCE;
    loop {
        let muets = racines.iter().zip(&reponses);
        let muets = muets.filter(|(_, reponse)| reponse.is_none());
        let muets: Vec<Racine> = muets.map(|(racine, _)| racine.clone()).collect();
        if muets.is_empty() {
            break;
        }
        let Some((rang, reponse)) = corbeille.attendre_une_reponse(&recues, &muets, limite) else {
            break;
        };
        reponses[rang] = Some(reponse);
    }
    let comptes = racines.into_iter().zip(reponses);
    let comptes = comptes.filter_map(|(racine, reponse)| {
        let (la, bilan) = reponse.unwrap_or((true, None));
        la.then_some(AuCompte { racine, bilan })
    });
    Some(comptes.collect())
}

fn noter_une_presence_illisible(erreur: &io::Error) {
    signaler(format_args!(
        "Une corbeille ne dit pas si elle existe : {erreur}"
    ));
}

/// Un disque à vider, et ce que l'utilisateur a lu qu'il contenait en confirmant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AVider {
    pub racine: Racine,
    pub attendu: Bilan,
}

/// Comment finit le vidage d'un disque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueDuVidage {
    Vide,
    /// Il ne contient plus ce que l'utilisateur a confirmé : rien n'y est effacé.
    Change,
    /// Une partie a pu s'effacer ; ce qui reste, si Windows le dit.
    Rate {
        erreur: String,
        reste: Option<Bilan>,
    },
}

/// Vide ces `disques` l'un après l'autre, chacun seulement s'il contient encore, juste avant, ce qui en était
/// attendu. Un disque qui échoue, ou qui a changé, n'arrête pas les suivants. Une issue par disque, dans
/// l'ordre.
pub fn vider(corbeille: Corbeille, disques: Vec<AVider>, retour: Retour<Vec<IssueDuVidage>>) {
    let de_l_ouvrier = retour.clone();
    let nombre = disques.len();
    let ouvrier = move || {
        let issues = disques.iter().map(|disque| {
            let vidage = || vider_un_disque(&corbeille, disque);
            catch_unwind(AssertUnwindSafe(vidage)).unwrap_or_else(|_| IssueDuVidage::Rate {
                erreur: "défaut de Récif".to_owned(),
                reste: None,
            })
        });
        de_l_ouvrier(issues.collect());
    };
    if let Err(e) = lancer("recif-corbeille", ouvrier) {
        signaler(format_args!(
            "Le fil de la corbeille n'a pas pu naître : {e}"
        ));
        let rate = IssueDuVidage::Rate {
            erreur: e.to_string(),
            reste: None,
        };
        retour(vec![rate; nombre]);
    }
}

fn vider_un_disque(corbeille: &Corbeille, disque: &AVider) -> IssueDuVidage {
    let (volume, debut) = (&disque.racine.volume, Instant::now());
    let essai = match corbeille.bilan(volume) {
        Ok(bilan) if bilan != disque.attendu => {
            journal::info(format_args!(
                "Vidage de {} écarté : sa corbeille a changé depuis la question",
                volume.display()
            ));
            return IssueDuVidage::Change;
        }
        Ok(_) => corbeille.vider(volume),
        Err(e) => Err(e),
    };
    match essai {
        Ok(()) => {
            journal::info(format_args!(
                "Corbeille de {} vidée : {} éléments en {} ms",
                volume.display(),
                disque.attendu.nombre,
                debut.elapsed().as_millis()
            ));
            IssueDuVidage::Vide
        }
        Err(e) => {
            signaler(format_args!(
                "La corbeille de {} ne s'est pas vidée : {e}",
                volume.display()
            ));
            IssueDuVidage::Rate {
                erreur: e.to_string(),
                reste: corbeille.bilan(volume).ok(),
            }
        }
    }
}

/// L'ouvrier d'une racine. Lâché, il se tait aussitôt, et sa surveillance s'arrête sur son fil.
#[derive(Debug)]
pub struct Suivi {
    ordres: Sender<()>,
    ecoute: Arc<AtomicBool>,
}

impl Drop for Suivi {
    fn drop(&mut self) {
        self.ecoute.store(false, Ordering::Relaxed);
        let _ = self.ordres.send(());
    }
}

impl Suivi {
    /// Suit `racine` : sa première lecture se remet à mesure, ou d'un bloc si `d_un_bloc`.
    pub fn lancer(
        corbeille: Corbeille,
        racine: Racine,
        d_un_bloc: bool,
        retour: Retour<DeLaCorbeille>,
    ) -> io::Result<Self> {
        let (ordres, recus) = mpsc::channel();
        let ecoute = Arc::new(AtomicBool::new(true));
        let ouvrier = Ouvrier {
            corbeille,
            racine,
            ecoute: Arc::clone(&ecoute),
            retour,
        };
        let signaux = ordres.clone();
        lancer("recif-corbeille", move || {
            ouvrier.suivre(d_un_bloc, &signaux, &recus);
        })?;
        Ok(Self { ordres, ecoute })
    }

    pub fn relire(&self) {
        let _ = self.ordres.send(());
    }
}

/// La surveillance d'une corbeille, ou du dossier où elle naîtra.
#[derive(Default)]
struct Guet {
    surveillant: Option<Surveillant>,
    de_la_corbeille: bool,
}

impl Guet {
    /// Surveille ce qu'il faut, si ce n'est déjà fait : une surveillance qui n'a pas pu s'armer, ou qui s'est
    /// arrêtée, se retente à chaque lecture. Vrai si elle vient de s'armer.
    fn armer(&mut self, ouvrier: &Ouvrier, la: bool, signaux: &Sender<()>) -> bool {
        let vivante = self.surveillant.as_ref().is_some_and(|s| !s.arretee());
        if vivante && self.de_la_corbeille == la {
            return false;
        }
        let signaux = signaux.clone();
        let rappel = Box::new(move |_| {
            let _ = signaux.send(());
        });
        let (corbeille, racine) = (&ouvrier.corbeille, &ouvrier.racine);
        self.de_la_corbeille = la;
        self.surveillant = match la {
            true => (corbeille.surveiller(racine, rappel))
                .inspect_err(|e| {
                    signaler(format_args!(
                        "La corbeille de {} n'est pas surveillée : {e}",
                        racine.volume.display()
                    ));
                })
                .ok(),
            // Un volume sans corbeille pour personne : sa naissance ne se verra qu'en actualisant.
            false => corbeille.surveiller_la_naissance(racine, rappel).ok(),
        };
        self.surveillant.is_some()
    }
}

/// Les contenus que Récif a donnés à un autre programme, coupés ou glissés : il peut les emporter aussitôt, ou
/// bien plus tard.
static DONNES: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// `chemins` partent vers un autre programme : la fiche de ceux qu'il emportera s'effacera à la lecture suivante
/// de leur corbeille, que leur départ provoque.
pub fn donner(chemins: &[PathBuf]) {
    let jetes = chemins.iter().filter(|c| fiche_de(c).is_some()).cloned();
    let mut donnes = DONNES.lock().unwrap_or_else(PoisonError::into_inner);
    donnes.extend(jetes);
}

/// Efface la fiche de ce qui a été donné et n'est plus dans `racine`.
fn oublier_les_emportes(racine: &Path) {
    let siens = |donne: &PathBuf| donne.parent() == Some(racine);
    let donnes = || DONNES.lock().unwrap_or_else(PoisonError::into_inner);
    let a_voir: Vec<PathBuf> = donnes().iter().filter(|d| siens(d)).cloned().collect();
    for donne in a_voir {
        if effacer_la_fiche_du_parti(&donne) {
            donnes().remove(&donne);
        }
    }
}

struct Ouvrier {
    corbeille: Corbeille,
    racine: Racine,
    ecoute: Arc<AtomicBool>,
    retour: Retour<DeLaCorbeille>,
}

impl Ouvrier {
    fn est_ecoute(&self) -> bool {
        self.ecoute.load(Ordering::Relaxed)
    }

    fn suivre(&self, mut d_un_bloc: bool, signaux: &Sender<()>, ordres: &Receiver<()>) {
        let mut guet = Guet::default();
        while self.est_ecoute() {
            // Ce qui s'est signalé jusqu'ici, la lecture qui commence le voit.
            while ordres.try_recv().is_ok() {}
            let mut presence = self.corbeille.presence(&self.racine);
            if !self.est_ecoute() {
                return;
            }
            let la = |presence: &io::Result<bool>| matches!(presence, Ok(true));
            if guet.armer(self, la(&presence), signaux) && !la(&presence) {
                // Née entre-temps, personne ne le dirait.
                presence = self.corbeille.presence(&self.racine);
                if la(&presence) {
                    continue;
                }
            }
            let issue = match presence {
                Ok(true) => catch_unwind(AssertUnwindSafe(|| self.lire(d_un_bloc)))
                    .unwrap_or_default()
                    .map_or(Issue::Illisible, Issue::Lue),
                Ok(false) => Issue::Absente,
                Err(e) => {
                    noter_une_presence_illisible(&e);
                    Issue::Illisible
                }
            };
            if !self.est_ecoute() {
                return;
            }
            (self.retour)(DeLaCorbeille::Lue {
                racine: self.racine.dossier.clone(),
                issue,
            });
            d_un_bloc = true;
            if ordres.recv().is_err() {
                return;
            }
        }
    }

    /// `None` si elle ne se lit pas.
    fn lire(&self, d_un_bloc: bool) -> Option<Lu> {
        oublier_les_emportes(&self.racine.dossier);
        let debut = Instant::now();
        let mut nombre = 0;
        let mut toutes = d_un_bloc.then(Vec::new);
        let lu = self.corbeille.lire(&self.racine, |lot| {
            nombre += lot.len();
            let lot = lot.into_iter().map(entree_de);
            match &mut toutes {
                Some(toutes) => toutes.extend(lot),
                None if self.est_ecoute() => (self.retour)(DeLaCorbeille::Lot {
                    racine: self.racine.dossier.clone(),
                    entrees: lot.collect(),
                }),
                None => {}
            }
            self.est_ecoute()
        });
        let volume = self.racine.volume.display();
        match lu {
            Ok(orphelins) => {
                journal::debug(format_args!(
                    "Corbeille de {volume} : {nombre} éléments lus en {} ms",
                    debut.elapsed().as_millis()
                ));
                Some(Lu { orphelins, toutes })
            }
            Err(e) => {
                journal::avertissement(format_args!(
                    "La corbeille de {volume} ne se lit pas : {e}"
                ));
                None
            }
        }
    }
}

/// L'élément jeté, tel qu'une liste le montre : nommé par son contenu, le seul nom par lequel agir sur lui.
fn entree_de(jete: Jete) -> Entree {
    Entree {
        nom: jete.contenu.into_os_string(),
        est_dossier: jete.est_dossier,
        taille: jete.taille,
        jete: Some(Box::new(Provenance {
            origine: jete.origine,
            supprime_ms: jete.supprime_ms,
            supprime: date_locale_de_ms(jete.supprime_ms),
        })),
        ..Entree::default()
    }
}
