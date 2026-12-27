//! Le fichier où s'écrit une archive : borné, et muet une fois abandonné.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::rc::Rc;

/// Écrits d'un seul coup à la fin, des gigaoctets retiendraient l'arrêt.
const TRANCHE: u64 = 32 << 20;

pub(super) struct Sortie {
    fichier: BufWriter<File>,
    position: u64,
    place: u64,
    /// Les octets écrits que le disque n'a peut-être pas encore.
    en_attente: u64,
    /// Au-delà, ils y vont.
    tranche: u64,
    abandon: Rc<Cell<bool>>,
}

/// Lâché, plus rien ne s'écrit, et rien ne dit d'erreur : un zip lâché après lui voudrait encore écrire son sommaire. Une écriture
/// ratée fait de même.
pub(super) struct Abandon(Rc<Cell<bool>>);

impl Drop for Abandon {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

impl Sortie {
    pub(super) fn new(fichier: File, place: u64) -> Self {
        Self {
            fichier: BufWriter::with_capacity(256 << 10, fichier),
            position: 0,
            place,
            en_attente: 0,
            tranche: TRANCHE,
            abandon: Rc::default(),
        }
    }

    pub(super) fn abandon(&self) -> Abandon {
        Abandon(Rc::clone(&self.abandon))
    }

    /// Coupe le fichier à la position, tout juste reprise : ce qui suit est à une entrée retirée.
    pub(super) fn couper(&self) -> io::Result<()> {
        self.fichier.get_ref().set_len(self.position)
    }

    fn ecrire(&mut self, octets: &[u8]) -> io::Result<usize> {
        if self.position.saturating_add(octets.len() as u64) > self.place {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let ecrits = self.fichier.write(octets)?;
        self.position += ecrits as u64;
        self.en_attente += ecrits as u64;
        if self.en_attente >= self.tranche {
            self.fichier.flush()?;
            self.fichier.get_ref().sync_data()?;
            self.en_attente = 0;
        }
        Ok(ecrits)
    }

    /// Écrit ce qui attend encore, jusqu'au disque : l'archive va prendre son nom.
    pub(super) fn fermer(mut self) -> io::Result<()> {
        if self.abandon.get() {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.fichier.flush()?;
        self.fichier.get_ref().sync_all()
    }
}

impl Write for Sortie {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        if self.abandon.get() {
            return Ok(octets.len());
        }
        let ecrits = self.ecrire(octets);
        ecrits.inspect_err(|_| self.abandon.set(true))
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.abandon.get() {
            return Ok(());
        }
        let vide = self.fichier.flush();
        vide.inspect_err(|_| self.abandon.set(true))
    }
}

impl Seek for Sortie {
    fn seek(&mut self, vers: SeekFrom) -> io::Result<u64> {
        if !self.abandon.get() {
            let lue = self.fichier.seek(vers);
            self.position = lue.inspect_err(|_| self.abandon.set(true))?;
        }
        Ok(self.position)
    }

    /// Sans vider le tampon, contrairement à `seek`.
    fn stream_position(&mut self) -> io::Result<u64> {
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_disque_recoit_l_archive_au_fil_de_l_eau() {
        let mut sortie = Sortie::new(tempfile::tempfile().unwrap(), u64::MAX);
        sortie.tranche = 1000;
        for _ in 0..50 {
            sortie.write_all(&[1; 300]).unwrap();
            assert!(sortie.en_attente < 1000, "{}", sortie.en_attente);
        }
        assert_eq!(
            sortie.fichier.get_ref().metadata().unwrap().len(),
            15_000 - sortie.en_attente
        );
    }
}
