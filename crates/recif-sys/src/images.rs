//! Les icônes des programmes et les vignettes des images et des vidéos, par
//! `IShellItemImageFactory`, sur un petit groupe de fils COM STA.
//!
//! Les demandes attendent dans une file rangée par génération : la plus récente d'abord, et
//! dans une génération la dernière demande d'abord (les lignes que l'on vient de faire
//! apparaître). Chaque plage de lignes demandée ouvre une génération ; `oublier_avant` jette
//! les demandes des précédentes qui attendent encore. Une image déjà en calcul va au bout et
//! est transmise : sa clé désigne le fichier, elle servira.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

pub use recif_core::image::ImageRgba;

pub use self::shell::vignette_dans;

use self::shell::calculer;
use crate::com::ComSta;
use crate::incidents::appeler;

mod echelle;
mod raccourci;
mod shell;

/// Ce que l'on demande à Windows pour un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenreImage {
    /// L'aperçu entier du contenu (images, vidéos), au plus près de la taille demandée : une vignette
    /// plus petite, mise en cache par un autre programme ou une autre vue, ne suffit pas, sauf pour un
    /// fichier du nuage. Une petite image n'est pas agrandie ; rien pour un fichier qui n'en a pas.
    Vignette,
    /// L'icône propre du fichier (programmes, raccourcis).
    IconeProgramme,
    /// L'aperçu du contenu qui couvre le carré demandé, rogné en son milieu ; plus petit
    /// seulement si l'image l'est.
    VignetteCarree,
    /// L'icône propre du fichier, à la taille demandée.
    GrandeIcone,
    /// L'aperçu du contenu à cette taille exacte, agrandi ou réduit : l'affiche d'une vidéo ; dans
    /// cette taille s'il n'a pas ses proportions.
    Affiche { largeur: u32, hauteur: u32 },
    /// L'aperçu du contenu pour ce cadre debout : une image debout le couvre, rognée en son milieu ; une autre y
    /// tient entière. Trop petite, elle double au plus.
    Jaquette { largeur: u32, hauteur: u32 },
    /// L'aperçu entier du contenu, aussi grand que ce cadre le permet, jamais agrandi.
    Entiere { largeur: u32, hauteur: u32 },
}

/// Une image à calculer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemandeImage {
    /// Numéro qui ne fait que croître (un par plage de lignes demandée) : voir
    /// [`ServiceImages::oublier_avant`].
    pub generation: u64,
    /// Identifie le **fichier** (pas la ligne qui l'affiche) ; rendue telle quelle dans la
    /// réponse. Une clé demandée de nouveau dans la même génération remplace sa demande encore
    /// en attente ; une clé en cours de calcul n'est pas redemandée avant que sa réponse parte.
    pub cle: u64,
    /// Chemin ordinaire, sans le préfixe `\\?\` (que le shell refuse).
    pub chemin: PathBuf,
    pub genre: GenreImage,
    /// Côté du carré dans lequel l'image doit tenir, en pixels ; ses proportions sont gardées.
    pub taille_px: u32,
}

/// La réponse à une demande ; `image` vaut `None` quand Windows n'en donne pas (fichier
/// absent, sans vignette, taille nulle) ou que l'image est vide (entièrement transparente).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReponseImage {
    pub generation: u64,
    pub cle: u64,
    pub image: Option<ImageRgba>,
}

pub type Calcul = dyn Fn(&DemandeImage) -> Option<ImageRgba> + Send + Sync;
type Rappel = dyn Fn(ReponseImage) + Send + Sync;

/// Calcule les images demandées sur quelques fils ouvriers et remet chaque réponse au rappel.
///
/// Le rappel est appelé depuis un fil ouvrier : qu'il se contente de mettre la réponse en forme et de
/// la transmettre (au fil de l'interface, par exemple). S'il panique, la panique est signalée et
/// l'ouvrier continue.
///
/// Le lâcher vide la file et rend la main tout de suite, sans attendre un calcul en cours :
/// les fils finissent seuls leur image, puis s'arrêtent sans appeler le rappel.
pub struct ServiceImages {
    partage: Arc<Partage>,
}

impl ServiceImages {
    /// Lance `fils` fils ouvriers (au moins un), chacun en COM STA.
    pub fn nouveau(fils: usize, rappel: Arc<dyn Fn(ReponseImage) + Send + Sync>) -> Self {
        Self::avec_calcul(fils, Arc::new(calculer), rappel)
    }

    /// Comme [`nouveau`](Self::nouveau), avec le calcul injecté (pour les tests).
    pub fn avec_calcul(fils: usize, calcul: Arc<Calcul>, rappel: Arc<Rappel>) -> Self {
        // Construit avant les fils : si un `spawn` échoue en cours de route, la panique lâche
        // le service, et les fils déjà lancés voient l'arrêt et sortent.
        let service = Self {
            partage: Arc::new(Partage::default()),
        };
        for _ in 0..fils.max(1) {
            let partage = Arc::clone(&service.partage);
            let calcul = Arc::clone(&calcul);
            let rappel = Arc::clone(&rappel);
            // Fil détaché : à l'arrêt, il finit seul l'image en cours.
            thread::Builder::new()
                .name("recif-images".into())
                .spawn(move || ouvrier(&partage, &*calcul, &*rappel))
                .expect("impossible de créer un fil d'images");
        }
        service
    }

    /// Ajoute une demande à la file ; celle d'une génération oubliée est ignorée.
    pub fn demander(&self, demande: DemandeImage) {
        self.partage.file().ajouter(demande);
        self.partage.reveil.notify_one();
    }

    /// Oublie les générations inférieures à `generation` : leurs demandes qui attendent encore
    /// quittent la file. Une de leurs images déjà en calcul va au bout et est transmise.
    pub fn oublier_avant(&self, generation: u64) {
        self.partage.file().oublier_avant(generation);
    }
}

impl Drop for ServiceImages {
    fn drop(&mut self) {
        self.partage.file().arreter();
        self.partage.reveil.notify_all();
    }
}

/// Ce que le service partage avec ses ouvriers.
#[derive(Default)]
struct Partage {
    file: Mutex<File>,
    /// Signalé à chaque demande ajoutée, et à l'arrêt.
    reveil: Condvar,
}

impl Partage {
    fn file(&self) -> MutexGuard<'_, File> {
        // Aucune opération de la file ne panique verrou tenu (le calcul et le rappel se font
        // sans lui) : un verrou empoisonné reste utilisable.
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// La prochaine demande, en attendant qu'il y en ait une ; `None` à l'arrêt.
    fn attendre_demande(&self) -> Option<DemandeImage> {
        let mut file = self.file();
        loop {
            if file.arret {
                return None;
            }
            if let Some(demande) = file.prendre() {
                return Some(demande);
            }
            file = self
                .reveil
                .wait(file)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// La boucle d'un fil ouvrier.
fn ouvrier(partage: &Partage, calcul: &Calcul, rappel: &Rappel) {
    let _com = ComSta::initialiser();
    while let Some(demande) = partage.attendre_demande() {
        // Un calcul qui panique (signalé) rend `None` : le fil reste au service des suivantes.
        let image = appeler("Calcul d'une image", || calcul(&demande)).flatten();
        // Vérifié juste avant le rappel : un arrêt survenu pendant le calcul.
        if partage.file().arret {
            continue;
        }
        let reponse = ReponseImage {
            generation: demande.generation,
            cle: demande.cle,
            image,
        };
        appeler("Rappel des images", || rappel(reponse));
        partage.file().fini(demande.cle);
    }
}

/// Les demandes en attente, par génération ; dans une génération, par rang d'arrivée.
#[derive(Default)]
struct File {
    /// Aucune pile vide n'y reste.
    generations: BTreeMap<u64, Pile>,
    /// Les générations inférieures sont oubliées.
    plancher: u64,
    /// Rang de la prochaine demande, croissant pour toute la file.
    prochain_rang: u64,
    /// Les clés prises par un fil, jusqu'à ce que leur réponse parte.
    en_calcul: HashSet<u64>,
    arret: bool,
}

/// Les demandes d'une génération.
#[derive(Default)]
struct Pile {
    par_rang: BTreeMap<u64, DemandeImage>,
    rang_par_cle: HashMap<u64, u64>,
}

impl File {
    /// Range la demande au sommet de la pile de sa génération. Une demande de même clé encore
    /// en attente dans cette génération est remplacée ; une clé en calcul est ignorée.
    fn ajouter(&mut self, demande: DemandeImage) {
        if !self.attend_encore(demande.generation) || self.en_calcul.contains(&demande.cle) {
            return;
        }
        let rang = self.prochain_rang;
        self.prochain_rang += 1;
        let pile = self.generations.entry(demande.generation).or_default();
        if let Some(ancien) = pile.rang_par_cle.insert(demande.cle, rang) {
            pile.par_rang.remove(&ancien);
        }
        pile.par_rang.insert(rang, demande);
    }

    /// La dernière demande de la génération la plus récente.
    /// Une clé déjà en calcul (demandée aussi dans une autre génération) est passée.
    fn prendre(&mut self) -> Option<DemandeImage> {
        loop {
            let mut generation = self.generations.last_entry()?;
            let pile = generation.get_mut();
            let (_, demande) = pile.par_rang.pop_last()?;
            pile.rang_par_cle.remove(&demande.cle);
            if pile.par_rang.is_empty() {
                generation.remove();
            }
            if self.en_calcul.insert(demande.cle) {
                return Some(demande);
            }
        }
    }

    /// La réponse de `cle` est partie : elle peut être redemandée.
    fn fini(&mut self, cle: u64) {
        self.en_calcul.remove(&cle);
    }

    /// Jette les générations inférieures à `generation` ; le plancher ne redescend jamais.
    fn oublier_avant(&mut self, generation: u64) {
        self.plancher = self.plancher.max(generation);
        self.generations = self.generations.split_off(&self.plancher);
    }

    /// Vide la file et refuse toute demande à venir.
    fn arreter(&mut self) {
        self.arret = true;
        self.generations.clear();
    }

    /// Une image de `generation` est-elle encore attendue ?
    fn attend_encore(&self, generation: u64) -> bool {
        !self.arret && generation >= self.plancher
    }
}

#[cfg(test)]
mod tests;
