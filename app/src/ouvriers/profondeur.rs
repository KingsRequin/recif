//! Comparer deux dossiers en profondeur (R619) : un ouvrier tient l'arbre à jour, un autre lit les contenus, en fond.
//! Le premier surveille les deux dossiers avant de les lister : rien de ce qui change ensuite ne lui échappe. Un
//! changement ne refait que son dossier, au plus une fois par seconde (R684).

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::fs;
use std::hash::BuildHasher;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::chemin::chemin_exact;
use recif_core::comparaison::Difference;
use recif_core::comparaison::profonde::{
    ALire, Bilan, Ecarts, Lecture, Lus, Octets, Raison, Source, Trouve,
};
use recif_sys::contenu::{Etat, PasLu, Saut, en_fond, pareils, sans_lien};
use recif_sys::liste::{lister_tout, vraie_casse};
use recif_sys::surveillance::{Changement, Identite, Surveillant, identite_de, surveiller};

use super::{Retour, lancer, nouvelle_generation};
use crate::incidents::signaler;
use crate::liste::est_nom_court;

/// Au-delà, le reste n'est pas comparé : environ 350 Mio.
const ELEMENTS_AU_PLUS: usize = 1_000_000;

/// Ce qui sépare au moins deux reprises de dossiers changés, et au plus quand elles durent.
const REPOS: Duration = Duration::from_secs(1);
const REPOS_AU_PLUS: Duration = Duration::from_secs(60);

/// Ce qui sépare au moins deux réponses tant que tout n'est pas fini.
const PAS_DES_REPONSES: Duration = Duration::from_millis(250);

/// Le dossier regardé, une fois listé, un rang par côté.
#[derive(Debug, Clone)]
pub struct Ici {
    /// Son chemin depuis le dossier comparé.
    pub chemins: [PathBuf; 2],
    /// Ce que dit chacun de ses éléments, par son nom.
    pub tables: [HashMap<OsString, Difference>; 2],
    /// Pourquoi il n'a pas été vu en entier : ce que les tables ne nomment pas ne le sera jamais.
    pub manque: Option<Raison>,
}

/// Où en est la comparaison, et ce que dit le dossier regardé.
#[derive(Debug, Clone)]
pub struct Vue {
    /// Le numéro du regard auquel elle répond.
    pub regard: u64,
    /// `None` s'il n'est pas encore listé, ou si rien n'y a changé depuis la dernière réponse.
    pub ici: Option<Ici>,
    pub bilan: Bilan,
    pub octets: Octets,
    /// Tout est vu, et rien n'a changé depuis.
    pub finie: bool,
    /// Un des dossiers ne se surveille pas : ce qui y change ne se verra pas.
    pub aveugle: bool,
    /// Rien ne dit que ce sont deux dossiers différents.
    pub doute: bool,
}

/// Ce que dit l'ouvrier.
#[derive(Debug, Clone)]
pub enum DeLaComparaison {
    Vue(Box<Vue>),
    /// Le dossier du regard `0` n'est pas, ou plus, des deux côtés.
    Absent(u64),
    /// Le dossier du regard `0` est des deux côtés, mais pas comparé.
    PasCompare(u64),
    /// Les deux chemins mènent au même dossier.
    Meme,
    /// Un des deux dossiers a été déplacé.
    Perdue,
    /// L'ouvrier s'est arrêté.
    Arretee,
}

enum Ordre {
    Regarder {
        regard: u64,
        chemin: PathBuf,
    },
    /// Ce qui a changé de ce côté.
    Changes(usize, Vec<Changement>),
    /// Les octets déjà lus du fichier en lecture.
    Avance(u64),
    Lu(u64, Result<Lus, Raison>),
    ToutLire,
    Reveil,
}

/// La comparaison en cours ; lâchée, ses ouvriers s'arrêtent et rendent les dossiers et les fichiers.
pub struct Comparateur {
    pub numero: u64,
    courante: Arc<AtomicU64>,
    ordres: Sender<Ordre>,
}

impl Comparateur {
    /// Compare `racines` ; `rendre` reçoit ce qui se trouve, avec son numéro, d'abord pour
    /// les dossiers eux-mêmes (regard 0). `tout_lire` : même taille et même date ne suffisent pas.
    pub fn lancer(
        racines: [PathBuf; 2],
        tout_lire: bool,
        rendre: Retour<(u64, DeLaComparaison)>,
    ) -> io::Result<Self> {
        let numero = nouvelle_generation();
        let rendre: Retour<DeLaComparaison> = Arc::new(move |dit| rendre((numero, dit)));
        let courante = Arc::new(AtomicU64::new(numero));
        let jeton = Jeton::new(Arc::clone(&courante), numero);
        let (ordres, boite) = channel();
        let retour = ordres.clone();
        lancer("recif-profondeur", move || {
            let fin = Arc::clone(&rendre);
            let conduite = AssertUnwindSafe(|| {
                Conducteur::nouveau(racines, tout_lire, jeton, retour, rendre).conduire(&boite);
            });
            if catch_unwind(conduite).is_err() {
                fin(DeLaComparaison::Arretee);
            }
        })?;
        Ok(Self {
            numero,
            courante,
            ordres,
        })
    }

    /// Le dossier montré, par son chemin d'un côté ou de l'autre depuis celui qui est comparé.
    pub fn regarder(&self, regard: u64, chemin: PathBuf) {
        // Arrêté, il l'a déjà dit.
        let _ = self.ordres.send(Ordre::Regarder { regard, chemin });
    }

    /// Ce qui n'était que supposé pareil se lit aussi. Ce qui l'a déjà été ne se relit pas.
    pub fn tout_lire(&self) {
        let _ = self.ordres.send(Ordre::ToutLire);
    }
}

impl Drop for Comparateur {
    fn drop(&mut self) {
        self.courante.store(0, Ordering::Release);
        let _ = self.ordres.send(Ordre::Reveil);
    }
}

/// Quand reprendre les dossiers changés.
#[derive(Default)]
struct Rythme {
    prochaine: Option<Instant>,
}

impl Rythme {
    /// Ce qui reste à attendre.
    fn attente(&self, maintenant: Instant) -> Duration {
        (self.prochaine).map_or(Duration::ZERO, |p| p.saturating_duration_since(maintenant))
    }

    /// Une reprise commencée à `debut` finit : la prochaine attend au moins autant qu'elle a duré.
    fn reprise(&mut self, debut: Instant, fin: Instant) {
        let duree = fin.saturating_duration_since(debut);
        self.prochaine = Some(debut + (duree * 2).clamp(REPOS, REPOS_AU_PLUS));
    }
}

struct Conducteur {
    racines: [PathBuf; 2],
    jeton: Jeton,
    ordres: Sender<Ordre>,
    rendre: Retour<DeLaComparaison>,
    tout_lire: bool,
    ecarts: Ecarts,
    regard: u64,
    ici: PathBuf,
    lecteur: Option<Sender<ALire>>,
    lit: bool,
    /// Les octets lus du fichier en lecture.
    avance: u64,
    /// Trop de changements pour les suivre un à un.
    tout_refaire: bool,
    rythme: Rythme,
    reprise: Option<Instant>,
    /// Ce qui a été trouvé et pas encore rendu, et quand la dernière réponse est partie.
    a_rendre: bool,
    /// Dont le dossier regardé.
    ici_a_rendre: bool,
    rendue: Option<Instant>,
    aveugle: bool,
    doute: bool,
    perdue: bool,
}

impl Conducteur {
    fn nouveau(
        racines: [PathBuf; 2],
        tout_lire: bool,
        jeton: Jeton,
        ordres: Sender<Ordre>,
        rendre: Retour<DeLaComparaison>,
    ) -> Self {
        Self {
            racines,
            jeton,
            ordres,
            rendre,
            tout_lire,
            ecarts: Ecarts::nouveaux(ELEMENTS_AU_PLUS, tout_lire),
            regard: 0,
            ici: PathBuf::new(),
            lecteur: None,
            lit: false,
            avance: 0,
            tout_refaire: false,
            rythme: Rythme::default(),
            reprise: None,
            a_rendre: true,
            ici_a_rendre: true,
            rendue: None,
            aveugle: false,
            doute: false,
            perdue: false,
        }
    }

    fn conduire(mut self, boite: &Receiver<Ordre>) {
        match le_meme_dossier(&self.racines) {
            Some(true) => {
                (self.rendre)(DeLaComparaison::Meme);
                return;
            }
            Some(false) => {}
            None => self.doute = true,
        }
        // Avant la première liste.
        let gardes = [0, 1].map(|cote| self.surveiller(cote));
        self.aveugle = gardes.iter().any(Option::is_none);
        self.lancer_le_lecteur();
        while !self.jeton.perime() && !self.perdue {
            match boite.try_recv() {
                Ok(ordre) => {
                    self.suivre(ordre);
                    continue;
                }
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {}
            }
            self.aveugle |= gardes.iter().flatten().any(Surveillant::arretee);
            self.reprendre();
            if self.lister_un_dossier() {
                self.rendre_si_besoin(false);
                continue;
            }
            self.finir_la_reprise();
            self.donner_a_lire();
            self.rendre_si_besoin(self.est_finie());
            match self.attente() {
                None => match boite.recv() {
                    Ok(ordre) => self.suivre(ordre),
                    Err(_) => break,
                },
                Some(attente) => match boite.recv_timeout(attente) {
                    Ok(ordre) => self.suivre(ordre),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                },
            }
        }
        if self.perdue {
            (self.rendre)(DeLaComparaison::Perdue);
        }
    }

    fn surveiller(&self, cote: usize) -> Option<Surveillant> {
        let ordres = self.ordres.clone();
        let rappel = move |changes| {
            let _ = ordres.send(Ordre::Changes(cote, changes));
        };
        surveiller(&self.racines[cote], true, Box::new(rappel)).ok()
    }

    fn suivre(&mut self, ordre: Ordre) {
        match ordre {
            Ordre::Regarder { regard, chemin } => {
                (self.regard, self.ici) = (regard, chemin);
                self.trouve();
                self.rendue = None;
            }
            Ordre::Changes(cote, changes) => {
                changes.into_iter().for_each(|c| self.noter(cote, c));
                if self.a_reprendre() {
                    self.trouve();
                }
            }
            Ordre::Avance(octets) => {
                self.avance = octets;
                self.a_rendre = true;
            }
            Ordre::Lu(numero, resultat) => {
                self.lit = false;
                self.avance = 0;
                self.ecarts.lu(numero, resultat);
                self.trouve();
            }
            Ordre::ToutLire => {
                self.tout_lire = true;
                self.tout_refaire = true;
                // Une reprise en cours ne vaut plus rien : la finir ferait attendre le repos qui la suit.
                self.reprise = None;
                self.rythme = Rythme::default();
            }
            Ordre::Reveil => {}
        }
    }

    /// L'arbre dit autre chose, ou un autre dossier est regardé.
    fn trouve(&mut self) {
        self.a_rendre = true;
        self.ici_a_rendre = true;
    }

    fn noter(&mut self, cote: usize, change: Changement) {
        match change {
            Changement::Ajoute(nom) | Changement::Supprime(nom) => self.toucher(cote, nom, true),
            Changement::Modifie(nom) => self.toucher(cote, nom, false),
            Changement::Renomme { ancien, nouveau } => {
                self.toucher(cote, ancien, true);
                self.toucher(cote, nouveau, true);
            }
            Changement::Deplace(_) => self.perdue = true,
            Changement::ARelire => self.tout_refaire = true,
        }
    }

    /// Un programme qui ouvre un fichier par son nom court le fait signaler ainsi : l'arbre n'a que les noms longs. Parti
    /// depuis, il ne se retrouve plus.
    fn toucher(&mut self, cote: usize, nom: OsString, lui_meme: bool) {
        let nom = PathBuf::from(nom);
        let inconnu = self.ecarts.inconnu(cote, &nom);
        if !inconnu.is_some_and(|nom| est_nom_court(&nom.to_string_lossy())) {
            self.ecarts.toucher(cote, &nom, lui_meme);
            return;
        }
        match nom_long(&self.racines[cote], &nom) {
            Some(long) => self.ecarts.toucher(cote, &long, lui_meme),
            None => self.tout_refaire = true,
        }
    }

    fn a_reprendre(&self) -> bool {
        self.tout_refaire || self.ecarts.a_refaire()
    }

    /// Le moment venu, les dossiers changés se relisent, et eux seuls.
    fn reprendre(&mut self) {
        let maintenant = Instant::now();
        if self.reprise.is_some()
            || !self.a_reprendre()
            || !self.rythme.attente(maintenant).is_zero()
        {
            return;
        }
        if std::mem::take(&mut self.tout_refaire) {
            self.ecarts = Ecarts::nouveaux(ELEMENTS_AU_PLUS, self.tout_lire);
        }
        self.ecarts.refaire();
        self.reprise = Some(maintenant);
    }

    fn finir_la_reprise(&mut self) {
        if let Some(debut) = self.reprise.take() {
            self.rythme.reprise(debut, Instant::now());
        }
    }

    /// Faux s'il n'en reste aucun.
    fn lister_un_dossier(&mut self) -> bool {
        self.ecarts.presser(&self.ici);
        let Some(a_lister) = self.ecarts.a_lister() else {
            return false;
        };
        let [ici, en_face] =
            [0, 1].map(|cote| self.lire_un_cote(cote, a_lister.dossier, &a_lister.chemins[cote]));
        // Arrêtée, plus personne n'attend la suite.
        if let (Some(ici), Some(en_face)) = (ici, en_face) {
            self.ecarts.remplir(a_lister.dossier, &ici, &en_face);
            self.trouve();
        }
        true
    }

    /// Un changement d'un côté ne réveille pas le disque de l'autre : sa dernière liste vaut encore, tant qu'il se
    /// surveille.
    fn lire_un_cote(&self, cote: usize, dossier: u64, chemin: &Path) -> Option<Lecture> {
        let garde = (!self.aveugle).then(|| self.ecarts.garde(dossier, cote));
        let suite = || !self.jeton.perime();
        (garde.flatten()).or_else(|| lister_tout(&self.racines[cote], chemin, &suite))
    }

    fn lancer_le_lecteur(&mut self) {
        let (demandes, boite) = channel::<ALire>();
        let ordres = self.ordres.clone();
        let mut lecteur = Lecteur::nouveau(self.racines.clone(), self.jeton.clone());
        let lancement = lancer("recif-profondeur-lecture", move || {
            let _fond = en_fond();
            while let Ok(a_lire) = boite.recv() {
                let (mut lus, mut dite) = (0, Instant::now());
                let mut avance = |octets| {
                    lus += octets;
                    if dite.elapsed() >= PAS_DES_REPONSES {
                        dite = Instant::now();
                        let _ = ordres.send(Ordre::Avance(lus));
                    }
                };
                let lecture = catch_unwind(AssertUnwindSafe(|| lecteur.lire(&a_lire, &mut avance)));
                let resultat = match lecture {
                    Ok(Err(PasLu::Arrete)) => return,
                    Ok(Ok(lus)) => Ok(lus),
                    Ok(Err(PasLu::Change)) => Err(Raison::Change),
                    Ok(Err(PasLu::Saute(Saut::Nuage))) => Err(Raison::Nuage),
                    Ok(Err(PasLu::Saute(Saut::Lien))) => Err(Raison::Lien),
                    Ok(Err(PasLu::Saute(Saut::DisqueArrete | Saut::Illisible))) | Err(_) => {
                        Err(Raison::Illisible)
                    }
                };
                if ordres.send(Ordre::Lu(a_lire.numero, resultat)).is_err() {
                    return;
                }
            }
        });
        match lancement {
            Ok(()) => self.lecteur = Some(demandes),
            Err(e) => signaler(format_args!("Lecture des contenus impossible : {e}")),
        }
    }

    fn donner_a_lire(&mut self) {
        while !self.lit
            && let Some(lecture) = self.ecarts.a_lire()
        {
            let numero = lecture.numero;
            let partie = (self.lecteur.as_ref()).is_some_and(|l| l.send(lecture).is_ok());
            if partie {
                self.lit = true;
            } else {
                self.ecarts.lu(numero, Err(Raison::Illisible));
                self.trouve();
            }
        }
    }

    fn est_finie(&self) -> bool {
        self.ecarts.finis() && !self.a_reprendre()
    }

    /// Ce qui se passera sans que personne n'écrive : une reprise, ou une réponse retenue.
    fn attente(&self) -> Option<Duration> {
        let maintenant = Instant::now();
        let reprise = self.a_reprendre().then(|| self.rythme.attente(maintenant));
        let reponse = (self.a_rendre).then(|| self.avant_de_rendre(maintenant));
        reprise.into_iter().chain(reponse).min()
    }

    fn avant_de_rendre(&self, maintenant: Instant) -> Duration {
        self.rendue.map_or(Duration::ZERO, |rendue| {
            (rendue + PAS_DES_REPONSES).saturating_duration_since(maintenant)
        })
    }

    fn rendre_si_besoin(&mut self, aussitot: bool) {
        let maintenant = Instant::now();
        if !self.a_rendre || (!aussitot && !self.avant_de_rendre(maintenant).is_zero()) {
            return;
        }
        let ici = match self.ecarts.trouver(&self.ici) {
            Trouve::Absent => {
                self.a_rendre = false;
                (self.rendre)(DeLaComparaison::Absent(self.regard));
                return;
            }
            Trouve::PasCompare => {
                self.a_rendre = false;
                (self.rendre)(DeLaComparaison::PasCompare(self.regard));
                return;
            }
            // Avant la reprise, rien de ce qui a été vu ne vaut plus.
            Trouve::Commun(chemins) if self.tout_refaire => Some(Ici {
                chemins,
                tables: Default::default(),
                manque: None,
            }),
            Trouve::Commun(chemins) if self.ici_a_rendre => {
                (self.ecarts.du_niveau(&self.ici)).map(|dits| Ici {
                    chemins,
                    tables: dits.map(|dits| dits.into_iter().collect()),
                    manque: self.ecarts.manque(&self.ici),
                })
            }
            Trouve::PasEncore | Trouve::Commun(_) => None,
        };
        let octets = self.ecarts.octets();
        (self.rendre)(DeLaComparaison::Vue(Box::new(Vue {
            regard: self.regard,
            ici,
            bilan: self.ecarts.bilan(),
            octets: Octets {
                lus: (octets.lus + self.avance).min(octets.total),
                ..octets
            },
            finie: self.est_finie(),
            aveugle: self.aveugle,
            doute: self.doute,
        })));
        self.a_rendre = false;
        self.ici_a_rendre = false;
        self.rendue = Some(Instant::now());
    }
}

/// Vrai si les deux chemins mènent au même dossier, par une lettre de `subst`, une jonction ou un partage : l'original
/// serait pris pour sa sauvegarde. `None` si Windows ne le dit pas.
pub(super) fn le_meme_dossier(racines: &[PathBuf; 2]) -> Option<bool> {
    // À la lettre : Windows prendrait « d. » pour « d ».
    let [un, deux] = [0, 1].map(|cote| fs::canonicalize(chemin_exact(&racines[cote])).ok());
    let (un, deux) = (un?, deux?);
    les_memes([&un, &deux], [&un, &deux].map(|chemin| identite_de(chemin)))
}

/// Vrai si ces deux chemins, déjà résolus, sont ceux du même dossier. Un serveur peut donner à chacun de ses partages son
/// propre volume : entre deux partages, deux volumes ne prouvent pas deux dossiers.
fn les_memes(chemins: [&Path; 2], identites: [Option<Identite>; 2]) -> Option<bool> {
    if chemins[0] == chemins[1] {
        return Some(true);
    }
    let [Some(un), Some(deux)] = identites else {
        return None;
    };
    if un == deux {
        return Some(true);
    }
    let volumes_differents = un.0 != deux.0;
    let sans_preuve = volumes_differents && chemins.into_iter().all(sur_un_partage);
    (!sans_preuve).then_some(false)
}

pub(super) fn sur_un_partage(chemin: &Path) -> bool {
    let Some(Component::Prefix(prefixe)) = chemin.components().next() else {
        return false;
    };
    matches!(prefixe.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
}

/// `nom`, un chemin depuis `racine`, avec le nom long de chacun de ses noms ; `None` s'il n'est plus là.
fn nom_long(racine: &Path, nom: &Path) -> Option<PathBuf> {
    let vrai = vraie_casse(&racine.join(nom)).ok()?;
    let noms: Vec<_> = vrai.components().collect();
    let debut = noms.len().checked_sub(nom.components().count())?;
    Some(noms[debut..].iter().collect())
}

/// Lit les contenus, un fichier à la fois.
struct Lecteur {
    racines: [PathBuf; 2],
    jeton: Jeton,
    /// D'où a été lu ce qui est pareil. Sa clé : les deux chemins, l'état des deux fichiers et si le disque même était
    /// demandé, réduits à deux empreintes de 64 bits. Quand tout se refait, un fichier que rien n'a touché ne se relit
    /// pas ; lu sans demander le disque, il se relit pour « Tout lire ».
    pareils: HashMap<[u64; 2], Source>,
    empreintes: [RandomState; 2],
}

impl Lecteur {
    fn nouveau(racines: [PathBuf; 2], jeton: Jeton) -> Self {
        Self {
            racines,
            jeton,
            pareils: HashMap::new(),
            empreintes: Default::default(),
        }
    }

    fn lire(&mut self, a_lire: &ALire, avance: &mut dyn FnMut(u64)) -> Result<Lus, PasLu> {
        let ALire {
            chemins, du_disque, ..
        } = a_lire;
        let [un, deux] = [0, 1].map(|cote| self.racines[cote].join(&chemins[cote]));
        sans_lien(&self.racines[0], &un)?;
        sans_lien(&self.racines[1], &deux)?;
        // Ailleurs que sur NTFS et ReFS, un fichier peut changer sans que son état le dise.
        let cle = |etats: &[Etat; 2]| {
            let surs = etats
                .iter()
                .all(|etat| etat.numero_sur && etat.identite.is_some());
            surs.then(|| [0, 1].map(|i| self.empreintes[i].hash_one((chemins, etats, du_disque))))
        };
        let deja = |etats: &[Etat; 2]| self.pareils.get(&cle(etats)?).copied();
        let (dit, etats) = pareils(&un, &deux, *du_disque, &self.jeton, &deja, avance)?;
        if let Lus::Pareils(source) = dit
            && let Some(cle) = cle(&etats)
        {
            self.pareils.insert(cle, source);
        }
        Ok(dit)
    }
}

#[cfg(test)]
mod tests;
