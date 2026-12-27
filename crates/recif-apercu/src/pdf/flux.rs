//! Le fichier d'un PDF, tel que Windows le lit : un flux COM à nous, sur un fichier ouvert avec tous
//! les partages et refermé dès que personne ne lit. Le document reste ainsi prêt tout le temps du
//! sujet sans que son fichier, ni le dossier qui le porte, soit retenu (R417).
//!
//! Récif ouvre le chemin lui-même : `StorageFile::GetFileFromPathAsync` refuse `\\?\`, et
//! n'ouvre pas tout ce que la liste montre.

use std::ffi::c_void;
use std::fs::{File, Metadata};
use std::io;
use std::os::windows::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Storage::Streams::IRandomAccessStream;
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, S_FALSE, S_OK, STG_E_ACCESSDENIED};
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM,
    STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::{GUID, HRESULT, Interface, Ref, Result, implement};

use crate::Echec;
use crate::image::ouvrir_en_partage;

/// Le fichier tel qu'il était à son ouverture : réécrit ou remplacé, ce n'est plus lui.
pub(super) type Empreinte = (u64, u64);

/// Un fichier qui se rouvre quand on le lit, partagé par le document et ceux qui le tiennent.
pub(super) struct Source {
    chemin: PathBuf,
    empreinte: Empreinte,
    etat: Mutex<Etat>,
    /// Les octets lus depuis le dernier [`Source::oublier_le_compte`].
    lus: AtomicU64,
}

#[derive(Default)]
struct Etat {
    fichier: Option<File>,
    /// Combien le gardent ouvert ([`Source::tenir`]).
    tenues: usize,
}

impl Source {
    /// Le fichier `chemin`, refermé aussitôt vu.
    pub(super) fn nouvelle(chemin: &Path) -> std::result::Result<Arc<Self>, Echec> {
        let vu = ouvrir_en_partage(chemin)?.metadata();
        let empreinte = empreinte(&vu.map_err(|_| Echec::Illisible)?);
        Ok(Arc::new(Self {
            chemin: chemin.to_owned(),
            empreinte,
            etat: Mutex::default(),
            lus: AtomicU64::new(0),
        }))
    }

    pub(super) fn empreinte(&self) -> Empreinte {
        self.empreinte
    }

    pub(super) fn taille(&self) -> u64 {
        self.empreinte.0
    }

    pub(super) fn lus(&self) -> u64 {
        self.lus.load(Ordering::Relaxed)
    }

    pub(super) fn oublier_le_compte(&self) {
        self.lus.store(0, Ordering::Relaxed);
    }

    /// Garde le fichier ouvert tant que la garde vit : une lecture en fait des centaines.
    pub(super) fn tenir(self: &Arc<Self>) -> Tenue {
        self.etat().tenues += 1;
        Tenue(Arc::clone(self))
    }

    /// Vrai si le fichier est ouvert en ce moment.
    #[cfg(test)]
    pub(super) fn est_ouvert(&self) -> bool {
        self.etat().fichier.is_some()
    }

    /// Lit à `position` ; moins que demandé à la fin du fichier seulement. Le fichier s'ouvre au
    /// besoin ; un autre à sa place est refusé, ses octets ne vont pas avec le début déjà lu.
    pub(super) fn lire(&self, position: u64, mut tampon: &mut [u8]) -> io::Result<usize> {
        let mut etat = self.etat();
        let fichier = match etat.fichier.take() {
            Some(fichier) => fichier,
            None => {
                let fichier = ouvrir_en_partage(&self.chemin)
                    .map_err(|_| io::Error::from(io::ErrorKind::NotFound))?;
                if empreinte(&fichier.metadata()?) != self.empreinte {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                fichier
            }
        };
        let mut lus = 0;
        while !tampon.is_empty() {
            let n = fichier.seek_read(tampon, position + lus as u64)?;
            if n == 0 {
                break;
            }
            lus += n;
            tampon = &mut tampon[n..];
        }
        self.lus.fetch_add(lus as u64, Ordering::Relaxed);
        if etat.tenues > 0 {
            etat.fichier = Some(fichier);
        }
        Ok(lus)
    }

    fn etat(&self) -> MutexGuard<'_, Etat> {
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn empreinte(vu: &Metadata) -> Empreinte {
    (vu.len(), vu.last_write_time())
}

/// Voir [`Source::tenir`].
pub(super) struct Tenue(Arc<Source>);

impl Drop for Tenue {
    fn drop(&mut self) {
        let mut etat = self.0.etat();
        etat.tenues -= 1;
        if etat.tenues == 0 {
            etat.fichier = None;
        }
    }
}

/// Un curseur sur la source : ce que Windows prend pour un flux, en lecture seule.
#[implement(IStream)]
struct Flux {
    source: Arc<Source>,
    position: AtomicU64,
}

/// `source`, en flux WinRT.
pub(super) fn flux_de(source: &Arc<Source>) -> Result<IRandomAccessStream> {
    // Sa fonction de `windows` (`Win32_System_WinRT`) recompilerait Slint : la voici.
    windows::core::link!("api-ms-win-shcore-stream-winrt-l1-1-0.dll" "system" fn CreateRandomAccessStreamOverStream(flux: *mut c_void, options: i32, riid: *const GUID, sortie: *mut *mut c_void) -> HRESULT);
    let flux: IStream = Flux {
        source: Arc::clone(source),
        position: AtomicU64::new(0),
    }
    .into();
    let mut sortie = std::ptr::null_mut();
    // SAFETY: le flux vit pendant l'appel, et celui qui en sort en garde une référence ; `sortie`
    // reçoit une interface comptée, du type demandé.
    unsafe {
        CreateRandomAccessStreamOverStream(
            flux.as_raw(),
            0,
            &IRandomAccessStream::IID,
            &mut sortie,
        )
        .ok()?;
        Ok(IRandomAccessStream::from_raw(sortie))
    }
}

impl ISequentialStream_Impl for Flux_Impl {
    fn Read(&self, tampon: *mut c_void, demandes: u32, lus: *mut u32) -> HRESULT {
        let mut n = 0;
        let mut etat = S_OK;
        if demandes > 0 {
            // SAFETY: Windows donne `demandes` octets à remplir.
            let tampon =
                unsafe { std::slice::from_raw_parts_mut(tampon.cast::<u8>(), demandes as usize) };
            let position = self.position.load(Ordering::Relaxed);
            match self.source.lire(position, tampon) {
                Ok(lus) => n = lus as u32,
                Err(_) => etat = E_FAIL,
            }
            self.position
                .store(position + u64::from(n), Ordering::Relaxed);
        }
        if !lus.is_null() {
            // SAFETY: place donnée par l'appelant, non nulle.
            unsafe { *lus = n };
        }
        if etat == S_OK && n < demandes {
            S_FALSE
        } else {
            etat
        }
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Flux_Impl {
    fn Seek(&self, pas: i64, origine: STREAM_SEEK, nouvelle: *mut u64) -> Result<()> {
        let depart = match origine {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => self.position.load(Ordering::Relaxed),
            STREAM_SEEK_END => self.source.taille(),
            _ => return Err(E_FAIL.into()),
        };
        let position = depart.checked_add_signed(pas).ok_or(E_FAIL)?;
        self.position.store(position, Ordering::Relaxed);
        if !nouvelle.is_null() {
            // SAFETY: place donnée par l'appelant, non nulle.
            unsafe { *nouvelle = position };
        }
        Ok(())
    }

    fn Stat(&self, sortie: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        // SAFETY: Windows donne la place d'une structure.
        unsafe {
            *sortie = STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.source.taille(),
                ..Default::default()
            };
        }
        Ok(())
    }

    fn Clone(&self) -> Result<IStream> {
        Ok(Flux {
            source: Arc::clone(&self.source),
            position: AtomicU64::new(self.position.load(Ordering::Relaxed)),
        }
        .into())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
