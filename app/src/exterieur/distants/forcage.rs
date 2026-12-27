//! Ce qui vient de s'écrire gagne le disque lui-même, sur plusieurs fils.

use std::fs::File;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use super::super::archives::suivi::Arret;
use super::ecriture::{Copie, ECRITURE_REFUSEE, oter};

/// Combien de fils attendent le disque, et combien de fichiers les attendent, ouverts.
const FILS_DU_DISQUE: usize = 8;
const FICHIERS_EN_ATTENTE: usize = 32;
const ENTRE_DEUX_REGARDS: Duration = Duration::from_millis(2);
/// `FILE_FLAG_BACKUP_SEMANTICS`, sans lequel un dossier ne s'ouvre pas.
pub(super) const OUVRIR_UN_DOSSIER: u32 = 0x0200_0000;

/// Un fichier écrit et vérifié, que le disque n'a peut-être pas encore.
pub(super) struct AForcer {
    pub rang: usize,
    pub taille: u64,
    pub fichier: File,
}

/// Ce qui attend qu'un fichier soit sur le disque ([`forcer`]).
pub(super) type Forcer<'a> = &'a (dyn Fn(&File) -> io::Result<()> + Sync);

impl Copie<'_, '_> {
    /// Écrit tout, et ne rend la main qu'une fois chaque fichier sur le disque lui-même : dit copié, il l'est encore si le
    /// courant se coupe. Un disque dur y met 50 ms par fichier : plusieurs fils s'en chargent pendant que les suivants arrivent.
    pub fn tout_ecrire(&mut self, contenu: &Path, forcer: Forcer) -> Result<(), Arret> {
        let laisser = AtomicBool::new(false);
        let (envoi, reception) = mpsc::sync_channel::<AForcer>(FICHIERS_EN_ATTENTE);
        let reception = Mutex::new(reception);
        let (jeton, forces) = (self.jeton.clone(), Arc::clone(&self.forces));
        let forcer_les_siens = || {
            let mut refuses = Vec::new();
            loop {
                let recu = reception.lock().unwrap_or_else(PoisonError::into_inner);
                let Ok(ici) = recu.recv() else {
                    return refuses;
                };
                drop(recu);
                let laisse = laisser.load(Ordering::Relaxed) || jeton.perime();
                if !laisse && forcer(&ici.fichier).is_err() {
                    refuses.push(ici.rang);
                }
                forces.fetch_add(ici.taille, Ordering::Relaxed);
            }
        };
        let recus = (self.arbre.octets).saturating_add(self.arbre.elements.len() as u64);
        let (ecrit, refuses) = thread::scope(|fils| {
            let mut ouvriers = Vec::with_capacity(FILS_DU_DISQUE);
            ouvriers.resize_with(FILS_DU_DISQUE, || fils.spawn(forcer_les_siens));
            let ecrit = self.ecrire_chacun(contenu, envoi);
            laisser.store(ecrit.is_err(), Ordering::Relaxed);
            while !ouvriers.iter().all(|ouvrier| ouvrier.is_finished()) {
                // Arrêtée, elle ne dit plus qu'elle avance : ce qui ne se force plus passerait pour fait.
                if ecrit.is_ok() && !self.jeton.perime() {
                    self.avancer(recus);
                }
                thread::sleep(ENTRE_DEUX_REGARDS);
            }
            let refuses = ouvriers.into_iter().flat_map(|ouvrier| {
                // Leur seul travail ne panique pas ; sinon, la copie entière échoue.
                ouvrier
                    .join()
                    .unwrap_or_else(|panique| resume_unwind(panique))
            });
            (ecrit, refuses.collect::<Vec<_>>())
        });
        ecrit?;
        if self.jeton.perime() {
            return Err(self.suivi.arret());
        }
        self.avancer(recus);
        for rang in refuses {
            if oter(&contenu.join(self.arbre.ici(rang))).is_err() {
                self.restes.push(rang);
            }
            self.arbre.abandonner(rang, ECRITURE_REFUSEE);
        }
        Ok(())
    }

    /// Donne ce fichier aux fils du disque, dès qu'ils ont de la place. `recus` : voir [`Copie::avancer`].
    pub(super) fn donner(
        &mut self,
        a_forcer: &SyncSender<AForcer>,
        mut ici: AForcer,
        recus: u64,
    ) -> Result<(), Arret> {
        while let Err(TrySendError::Full(rendu)) = a_forcer.try_send(ici) {
            ici = rendu;
            self.avancer(recus);
            if self.jeton.perime() {
                return Err(self.suivi.arret());
            }
            thread::sleep(ENTRE_DEUX_REGARDS);
        }
        // Ceux qui les reçoivent sont là jusqu'à la fin.
        Ok(())
    }
}

/// Attend que `fichier` soit sur le disque. Un disque qui ne sait pas le faire (certains lecteurs en ligne) n'y perd rien.
pub(super) fn forcer(fichier: &File) -> io::Result<()> {
    const ERROR_INVALID_FUNCTION: i32 = 1;
    const ERROR_NOT_SUPPORTED: i32 = 50;
    fichier.sync_all().or_else(|e| match e.raw_os_error() {
        Some(ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED) => Ok(()),
        _ => Err(e),
    })
}

/// De même, des noms que porte `dossier`.
pub(super) fn forcer_le_dossier(dossier: &Path) -> io::Result<()> {
    let ouvert = (File::options().write(true))
        .custom_flags(OUVRIR_UN_DOSSIER)
        .open(dossier)?;
    ouvert.sync_all()
}
