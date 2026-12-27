//! Des éléments relus sur le disque, un par un : ce qu'Everything en disait a pu changer. Un disque peut
//! ne pas répondre : chacun a ses fils, et la relecture entière ne dure pas plus de [`DELAI`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use recif_core::projet::Projet;
use recif_sys::disques::SansReveil;
pub use recif_sys::liste::Relu;
use recif_sys::liste::relire;
use recif_sys::projet;

use super::Exterieur;
use crate::incidents::signaler;
use crate::ouvriers::{Retour, lancer, volume_de};

#[cfg(test)]
mod tests;

/// Au-delà, ce qui n'a pas répondu est illisible, comme pour le presse-papiers : l'opération, qui se voit
/// et s'arrête, jugera (R1061).
const DELAI: Duration = Duration::from_secs(5);

/// Les fils d'un même disque, au plus : ce qui vient ensuite attend l'un d'eux.
const LECTEURS_AU_PLUS: usize = 4;

type Lire<T> = Arc<dyn Fn(&Path) -> T + Send + Sync>;
/// Le rang d'un élément demandé, et ce qui en a été lu.
type Lu<T> = (usize, T);

/// Les disques qui se relisent en ce moment.
static VOLUMES: LazyLock<Arc<Volumes>> = LazyLock::new(Arc::default);

/// Ceux dont la racine des projets se regarde, à part : un regard qui se bloque ne retient aucune relecture.
static REGARDS: LazyLock<Arc<Volumes>> = LazyLock::new(Arc::default);

/// Ce qui se passe sur chaque disque ou partage qu'un fil lit.
#[derive(Default)]
struct Volumes(Mutex<HashMap<OsString, Disque>>);

#[derive(Default)]
struct Disque {
    /// Ce que lit chacun de ses fils : si plus personne n'attend cette lecture, Windows ne lui répond pas.
    en_cours: Vec<Arc<Attendue>>,
    /// Ce que lira le premier fil libre.
    en_attente: VecDeque<Lecture>,
}

/// Faux une fois le délai passé : plus personne n'attend cette lecture, qui s'arrête dès que Windows répond.
struct Attendue(AtomicBool);

impl Attendue {
    fn encore(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Des éléments d'un même disque à lire, quoi qu'il faille y lire : un fil les prend l'une après l'autre.
struct Lecture {
    mener: Box<dyn FnOnce(&Attendue) + Send>,
    attendue: Arc<Attendue>,
}

impl Lecture {
    /// Lit `elements` par `lire`, et dit ce qu'est chacun par `envoi`.
    fn de<T: Send + 'static>(
        elements: Vec<(usize, PathBuf)>,
        lire: Lire<T>,
        envoi: Sender<Lu<T>>,
    ) -> Self {
        let mener = move |attendue: &Attendue| {
            for (rang, chemin) in elements {
                if !attendue.encore() {
                    break;
                }
                // Le destinataire est parti si le délai est passé.
                let _ = envoi.send((rang, lire(&chemin)));
            }
        };
        Self {
            mener: Box::new(mener),
            attendue: Arc::new(Attendue(AtomicBool::new(true))),
        }
    }

    fn mener(self) {
        (self.mener)(&self.attendue);
    }
}

/// La place d'un fil parmi ceux de son disque, rendue à sa fin.
struct Place {
    volumes: Arc<Volumes>,
    volume: OsString,
    attendue: Arc<Attendue>,
}

/// Ce que devient une lecture confiée à son disque.
enum Confiee {
    /// Il lui faut un fil de plus.
    AUnFil(Place, Lecture),
    /// Un des fils du disque la prendra.
    EnAttente,
    /// Le disque ne répond plus.
    Refusee,
}

impl Volumes {
    fn ouverts(&self) -> MutexGuard<'_, HashMap<OsString, Disque>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn confier(self: &Arc<Self>, volume: OsString, lecture: Lecture) -> Confiee {
        let mut ouverts = self.ouverts();
        let disque = ouverts.entry(volume.clone()).or_default();
        if disque.en_cours.iter().any(|lue| !lue.encore()) {
            return Confiee::Refusee;
        }
        if disque.en_cours.len() >= LECTEURS_AU_PLUS {
            disque.en_attente.push_back(lecture);
            return Confiee::EnAttente;
        }
        let attendue = lecture.attendue.clone();
        disque.en_cours.push(attendue.clone());
        let place = Place {
            volumes: self.clone(),
            volume,
            attendue,
        };
        Confiee::AUnFil(place, lecture)
    }

    #[cfg(test)]
    fn lecteurs(&self, chemin: &Path) -> usize {
        let ouverts = self.ouverts();
        ouverts
            .get(&volume_de(chemin))
            .map_or(0, |d| d.en_cours.len())
    }
}

impl Place {
    /// La lecture suivante du même disque ; `None` : il n'y en a plus, et la place est rendue.
    fn suivante(&mut self) -> Option<Lecture> {
        let mut ouverts = self.volumes.ouverts();
        let disque = ouverts.get_mut(&self.volume)?;
        disque.quitter(&self.attendue);
        while let Some(lecture) = disque.en_attente.pop_front() {
            if lecture.attendue.encore() {
                self.attendue = lecture.attendue.clone();
                disque.en_cours.push(self.attendue.clone());
                return Some(lecture);
            }
        }
        if disque.en_cours.is_empty() {
            ouverts.remove(&self.volume);
        }
        None
    }
}

impl Disque {
    fn quitter(&mut self, lue: &Arc<Attendue>) {
        self.en_cours.retain(|autre| !Arc::ptr_eq(autre, lue));
    }
}

impl Drop for Place {
    /// Après une panique, ou sans fil : ce qui attendait passe au suivant, ou à son délai.
    fn drop(&mut self) {
        let mut ouverts = self.volumes.ouverts();
        if let Some(disque) = ouverts.get_mut(&self.volume) {
            disque.quitter(&self.attendue);
            if disque.en_cours.is_empty() {
                ouverts.remove(&self.volume);
            }
        }
    }
}

/// Relit `chemins` par `lire`, un fil par disque au plus, et rend tout d'un coup ce qu'est chacun.
/// `prochain` attend la réponse suivante ; `None` une fois le délai passé : ce qui manque est `illisible`, et
/// ce qui arrivera n'est pour personne.
fn relire_en_fond<T: Clone + Send + 'static>(
    volumes: &Arc<Volumes>,
    chemins: Vec<PathBuf>,
    lire: &Lire<T>,
    illisible: T,
    mut prochain: impl FnMut(&Receiver<Lu<T>>) -> Option<Lu<T>> + Send + 'static,
    retour: Retour<Vec<T>>,
) {
    let mut relus = vec![illisible; chemins.len()];
    let mut par_volume: HashMap<OsString, Vec<(usize, PathBuf)>> = HashMap::new();
    for (rang, chemin) in chemins.into_iter().enumerate() {
        let volume = par_volume.entry(volume_de(&chemin)).or_default();
        volume.push((rang, chemin));
    }
    let (envoi, reception) = mpsc::channel();
    let mut confiees = Vec::new();
    let mut attendus: HashSet<usize> = HashSet::new();
    for (volume, elements) in par_volume {
        let rangs: Vec<_> = elements.iter().map(|(rang, _)| *rang).collect();
        let lecture = Lecture::de(elements, lire.clone(), envoi.clone());
        let attendue = lecture.attendue.clone();
        match volumes.confier(volume, lecture) {
            Confiee::Refusee => continue,
            Confiee::EnAttente => {}
            Confiee::AUnFil(mut place, lecture) => {
                let fil = move || {
                    let mut lecture = Some(lecture);
                    while let Some(une) = lecture {
                        une.mener();
                        lecture = place.suivante();
                    }
                };
                if let Err(e) = lancer("recif-relecture", fil) {
                    sans_fil(&e);
                    continue;
                }
            }
        }
        attendus.extend(&rangs);
        confiees.push((attendue, rangs));
    }
    drop(envoi);
    let rien = relus.clone();
    let pour_l_attente = retour.clone();
    let attente = move || {
        while !attendus.is_empty()
            && let Some((rang, relu)) = prochain(&reception)
        {
            relus[rang] = relu;
            attendus.remove(&rang);
        }
        // Le disque qui a tout dit n'est pas muet, même si son fil finit à peine.
        for (attendue, rangs) in confiees {
            if rangs.iter().any(|rang| attendus.contains(rang)) {
                attendue.0.store(false, Ordering::Relaxed);
            }
        }
        pour_l_attente(relus);
    };
    if let Err(e) = lancer("recif-attente-relecture", attente) {
        sans_fil(&e);
        retour(rien);
    }
}

fn sans_fil(e: &io::Error) {
    signaler(format_args!(
        "Le fil d'une relecture n'a pas pu naître : {e}"
    ));
}

impl Exterieur {
    /// Relit `chemins` et rend par `retour` ce qu'est chacun, dans l'ordre. Le réel lit sur des ouvriers, et
    /// répond en [`DELAI`] au plus : ce qui n'a pas pu l'être est illisible. Le fictif lit aussitôt.
    pub fn relire(&self, chemins: Vec<PathBuf>, retour: Retour<Vec<Relu>>) {
        match self {
            Exterieur::Reel => {
                lire_en_fond(chemins, relire, Relu::Illisible, retour);
            }
            Exterieur::Fictif(fictif) => {
                let presents = fictif.presents.borrow();
                let lu = |c: &PathBuf| match presents.get(c) {
                    Some(entree) => Relu::La(entree.clone()),
                    None if fictif.invente(c) => Relu::Illisible,
                    None => relire(c),
                };
                let relus = chemins.iter().map(lu).collect();
                fictif.relectures_demandees.borrow_mut().push(chemins);
                fictif.rendre_les_relus(relus, retour);
            }
        }
    }

    /// Relit ces `chemins`, tous d'un même disque, comme [`Self::relire`], mais sans rien réveiller : si ce
    /// disque est au réseau ou endormi, ils sont tous illisibles. Un lien vers un tel disque l'est aussi.
    pub fn relire_sans_reveiller(&self, chemins: Vec<PathBuf>, retour: Retour<Vec<Relu>>) {
        match self {
            Exterieur::Reel => {
                let mut su = SansReveil::default();
                // Un dossier présent fait compter ce qu'il contient, et `repond` ne suit pas le dernier nom.
                let lire = si_rien_ne_dort(move |c| su.repond(&c.join("x")), relire);
                lire_en_fond(chemins, lire, Relu::Illisible, retour);
            }
            Exterieur::Fictif(fictif) => {
                let dort = (chemins.first())
                    .is_some_and(|c| fictif.endormis.borrow().contains(&volume_de(c)));
                if dort {
                    fictif.rendre_les_relus(vec![Relu::Illisible; chemins.len()], retour);
                } else {
                    self.relire(chemins, retour);
                }
            }
        }
    }

    /// Un coup d'œil à la racine de chacun de ces `dossiers`, comme [`Self::relire`] : ce qu'elle dit d'un
    /// projet, ou `None` si elle n'a pas pu se lire.
    pub fn regarder_les_projets(
        &self,
        dossiers: Vec<PathBuf>,
        retour: Retour<Vec<Option<Projet>>>,
    ) {
        let regarder = |dossier: &Path| projet::regarder(dossier).ok();
        match self {
            Exterieur::Reel => relire_pour_de_vrai(&REGARDS, dossiers, regarder, None, retour),
            Exterieur::Fictif(fictif) => {
                let lu = |c: &PathBuf| match fictif.invente(c) {
                    true => None,
                    false => regarder(c),
                };
                let vus = dossiers.iter().map(lu).collect();
                fictif.projets_regardes.borrow_mut().push(dossiers);
                fictif.rendre_les_projets(vus, retour);
            }
        }
    }
}

/// `lire`, sauf pour ce qui ne `repond` pas sans réveil : illisible, sans que rien n'y touche.
fn si_rien_ne_dort(
    repond: impl FnMut(&Path) -> bool + Send,
    lire: impl Fn(&Path) -> Relu + Send + Sync,
) -> impl Fn(&Path) -> Relu + Send + Sync {
    let repond = Mutex::new(repond);
    move |chemin| {
        let reveillerait = !repond.lock().unwrap_or_else(PoisonError::into_inner)(chemin);
        match reveillerait {
            true => Relu::Illisible,
            false => lire(chemin),
        }
    }
}

/// Lit chacun de ces `chemins` par `lire`, comme [`Exterieur::relire`].
pub(super) fn lire_en_fond<T: Clone + Send + 'static>(
    chemins: Vec<PathBuf>,
    lire: impl Fn(&Path) -> T + Send + Sync + 'static,
    illisible: T,
    retour: Retour<Vec<T>>,
) {
    relire_pour_de_vrai(&VOLUMES, chemins, lire, illisible, retour);
}

fn relire_pour_de_vrai<T: Clone + Send + 'static>(
    volumes: &Arc<Volumes>,
    chemins: Vec<PathBuf>,
    lire: impl Fn(&Path) -> T + Send + Sync + 'static,
    illisible: T,
    retour: Retour<Vec<T>>,
) {
    let fin = Instant::now() + DELAI;
    let prochain = move |lus: &Receiver<Lu<T>>| {
        let reste = fin.saturating_duration_since(Instant::now());
        lus.recv_timeout(reste).ok()
    };
    let lire: Lire<T> = Arc::new(lire);
    relire_en_fond(volumes, chemins, &lire, illisible, prochain, retour);
}
