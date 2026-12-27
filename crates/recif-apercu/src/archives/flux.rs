//! Un flux d'une archive : le fichier lui-même, ou un flux décompressé, borné. Tous deux consultent
//! le jeton.

use std::io::{self, Read, Seek, SeekFrom};

use recif_core::apercu::Jeton;

use crate::source::{Source, TAMPON, annulee};

/// Un flux dont on saute une partie.
pub(super) trait Flux: Read {
    fn avancer(&mut self, octets: u64) -> io::Result<()>;
}

impl<F: Flux + ?Sized> Flux for Box<F> {
    fn avancer(&mut self, octets: u64) -> io::Result<()> {
        (**self).avancer(octets)
    }
}

impl Flux for Source {
    /// Sans rien lire ; au-delà de la fin, le fichier est tronqué.
    fn avancer(&mut self, octets: u64) -> io::Result<()> {
        let position = self
            .stream_position()?
            .checked_add(octets)
            .filter(|&position| position <= self.longueur())
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        self.seek(SeekFrom::Start(position))?;
        Ok(())
    }
}

/// Un flux décompressé, dont `reste` octets se lisent encore.
pub(crate) struct Borne<R> {
    flux: R,
    reste: u64,
    jeton: Jeton,
}

impl<R: Read> Borne<R> {
    pub(crate) fn new(flux: R, octets_max: u64, jeton: Jeton) -> Self {
        Self {
            flux,
            reste: octets_max,
            jeton,
        }
    }

    /// Les octets qui se lisent encore.
    pub(crate) fn reste(&self) -> u64 {
        self.reste
    }
}

impl<R: Read> Read for Borne<R> {
    fn read(&mut self, sortie: &mut [u8]) -> io::Result<usize> {
        if self.jeton.perime() {
            return Err(annulee());
        }
        if self.reste == 0 {
            return Err(io::Error::other("borne des octets décompressés atteinte"));
        }
        let place = sortie
            .len()
            .min(usize::try_from(self.reste).unwrap_or(usize::MAX));
        let lus = self.flux.read(&mut sortie[..place])?;
        self.reste -= lus as u64;
        Ok(lus)
    }
}

impl<R: Read> Flux for Borne<R> {
    /// Décompresse ce qui est sauté.
    fn avancer(&mut self, mut octets: u64) -> io::Result<()> {
        let mut perdus = vec![0; TAMPON];
        while octets > 0 {
            let place = usize::try_from(octets).unwrap_or(TAMPON).min(TAMPON);
            match self.read(&mut perdus[..place])? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                lus => octets -= lus as u64,
            }
        }
        Ok(())
    }
}
