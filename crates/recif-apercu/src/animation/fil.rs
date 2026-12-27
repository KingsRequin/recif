//! Une animation trop lourde pour se garder (R267) : un ouvrier compose d'avance quelques images dans
//! une file bornée, puis dort jusqu'à ce qu'on en prenne une. Arrivé au bout du GIF, il le rouvre à
//! son début. Les images se composent l'une sur l'autre : aucune ne se saute.

use std::collections::VecDeque;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use recif_core::apercu::Jeton;
use recif_core::entree::attr;
use recif_core::image::ImageRgba;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

use super::decodeur;
use super::flux::Flux;
use super::lecture::{Composee, Lecture};
use crate::Echec;
use crate::com::ComDuFil;
use crate::image::ouvrir_en_partage;

/// Un GIF animé qui se déroule au fil de l'eau : sa première image, le délai de celle-ci (en ms), la
/// taille de sa toile, et de quoi composer la suite.
#[derive(Debug)]
pub struct Fil {
    pub premiere: ImageRgba,
    pub delai_ms: u32,
    pub taille_reelle: (u32, u32),
    pub source: Source,
}

/// De quoi composer les images d'un GIF, autant de fois qu'il le faut.
#[derive(Debug, Clone)]
pub struct Source {
    pub(super) chemin: PathBuf,
    pub(super) toile: (u32, u32),
    pub(super) taille: (u32, u32),
    pub(super) places: usize,
}

impl Source {
    /// Le GIF que l'ouvrier rouvre à chaque tour.
    pub fn chemin(&self) -> &Path {
        &self.chemin
    }

    /// Lance l'ouvrier. Il commence à la deuxième image, la première étant déjà montrée, et passe chacune
    /// à `preparer`, sur son fil.
    pub fn derouler<T: Send + 'static>(
        &self,
        preparer: impl Fn(&ImageRgba) -> T + Send + 'static,
    ) -> io::Result<Deroulement<T>> {
        let deroulement = Deroulement {
            partage: Arc::new(Partage::default()),
        };
        let fin = Fin(Arc::clone(&deroulement.partage));
        let source = self.clone();
        thread::Builder::new()
            .name("recif-gif".to_owned())
            .spawn(move || {
                // Une image en retard attend : le reste du PC passe d'abord, un jeu surtout.
                // SAFETY: le pseudo-handle du fil courant, qui ne se ferme pas.
                let _ =
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                // Un échec finit comme un GIF qui ne se lit plus : la dernière image reste.
                let _ = source.composer(&fin.0, preparer);
            })?;
        Ok(deroulement)
    }

    /// Le travail de l'ouvrier, jusqu'à ce qu'on l'arrête ou que le GIF ne bouge plus.
    fn composer<T>(
        &self,
        partage: &Partage<T>,
        preparer: impl Fn(&ImageRgba) -> T,
    ) -> Result<(), Echec> {
        let _com = ComDuFil::initialiser().map_err(|_| Echec::Illisible)?;
        let jeton = Jeton::new(Arc::clone(&partage.arret), 0);
        let mut lecture = Lecture::nouvelle(self.toile, self.taille, &jeton)?;
        let mut deja_montree = true;
        loop {
            let fichier = ouvrir_en_partage(&self.chemin)?;
            // Reparti dans le nuage, le lire le téléchargerait (R396).
            let meta = fichier.metadata().map_err(|_| Echec::Illisible)?;
            if attr::dans_le_nuage(meta.file_attributes()) {
                return Err(Echec::DansLeNuage);
            }
            let mut gif =
                decodeur(Flux::nouveau(&fichier, &jeton)).map_err(|_| Echec::Illisible)?;
            let mut lues = 0;
            // La place d'abord : l'image qui se compose compte dans la file.
            while partage.attendre_une_place(self.places)
                && let Some(Composee { image, delai_ms }) = lecture.suivante(&mut gif)?
            {
                lues += 1;
                if !std::mem::take(&mut deja_montree) {
                    partage.poser(preparer(&image), delai_ms);
                }
            }
            // Récrit entre-temps, il peut n'avoir plus rien à faire bouger.
            if jeton.perime() || lues < 2 {
                return Ok(());
            }
            lecture.recommencer()?;
        }
    }
}

/// Dit la fin de l'ouvrier quoi qu'il arrive, même s'il panique sur un fichier malformé.
struct Fin<T>(Arc<Partage<T>>);

impl<T> Drop for Fin<T> {
    fn drop(&mut self) {
        self.0.etat().fini = true;
    }
}

/// Les images qu'un ouvrier compose d'avance. Lâché, il s'arrête.
#[derive(Debug)]
pub struct Deroulement<T> {
    partage: Arc<Partage<T>>,
}

impl<T> Deroulement<T> {
    /// L'image suivante et son délai en ms ; `None` si elle n'est pas prête, ou s'il n'y en a plus.
    pub fn prendre(&self) -> Option<(T, u32)> {
        let prise = self.partage.etat().file.pop_front();
        self.partage.reveil.notify_one();
        prise
    }

    /// Vrai si aucune image n'est prête et que l'ouvrier en compose une.
    pub fn a_sec(&self) -> bool {
        let etat = self.partage.etat();
        etat.file.is_empty() && !etat.fini
    }

    /// Vrai si l'ouvrier est parti : il ne tient plus ni le fichier, ni la toile.
    pub fn est_fini(&self) -> bool {
        self.partage.etat().fini
    }

    /// Arrête l'ouvrier, sans l'attendre, et rend les images prêtes.
    pub fn arreter(&self) {
        let pretes = {
            // Sous le verrou : l'ouvrier ne peut pas s'endormir, ni poser une image, juste après.
            let mut etat = self.partage.etat();
            self.partage.arret.store(1, Ordering::Release);
            std::mem::take(&mut etat.file)
        };
        self.partage.reveil.notify_one();
        drop(pretes);
    }
}

impl<T> Drop for Deroulement<T> {
    fn drop(&mut self) {
        self.arreter();
    }
}

#[derive(Debug)]
struct Partage<T> {
    etat: Mutex<Etat<T>>,
    reveil: Condvar,
    /// La génération du jeton de l'ouvrier : 0 tant qu'il travaille.
    arret: Arc<AtomicU64>,
}

#[derive(Debug)]
struct Etat<T> {
    file: VecDeque<(T, u32)>,
    fini: bool,
}

impl<T> Default for Partage<T> {
    fn default() -> Self {
        Self {
            etat: Mutex::new(Etat {
                file: VecDeque::new(),
                fini: false,
            }),
            reveil: Condvar::new(),
            arret: Arc::default(),
        }
    }
}

impl<T> Partage<T> {
    fn etat(&self) -> MutexGuard<'_, Etat<T>> {
        // Rien ne panique verrou tenu : un verrou empoisonné reste utilisable.
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn est_arrete(&self) -> bool {
        self.arret.load(Ordering::Acquire) != 0
    }

    /// Dort tant que `places` images attendent ; faux si l'ouvrier doit s'arrêter.
    fn attendre_une_place(&self, places: usize) -> bool {
        let pleine = |etat: &mut Etat<T>| etat.file.len() >= places && !self.est_arrete();
        let _etat = (self.reveil)
            .wait_while(self.etat(), pleine)
            .unwrap_or_else(PoisonError::into_inner);
        !self.est_arrete()
    }

    /// Met une image dans la file, ou la rend si l'ouvrier est arrêté.
    fn poser(&self, image: T, delai_ms: u32) {
        let mut etat = self.etat();
        if !self.est_arrete() {
            etat.file.push_back((image, delai_ms));
        }
    }
}

#[cfg(test)]
mod tests;
