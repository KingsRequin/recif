//! Le fichier d'un GIF tel que le décodeur le lit : il s'arrête dès que le jeton est périmé. Entre deux
//! images, le décodeur saute seul autant de blocs que le fichier en a ; un GIF qui n'en finit pas
//! garderait sinon son fil et son fichier.

use std::fs::File;
use std::io::{self, Read};

use recif_core::apercu::Jeton;

use crate::Echec;

#[derive(Debug, Clone, Copy)]
pub(super) struct Flux<'a> {
    fichier: &'a File,
    jeton: &'a Jeton,
}

impl<'a> Flux<'a> {
    pub(super) fn nouveau(fichier: &'a File, jeton: &'a Jeton) -> Self {
        Self { fichier, jeton }
    }
}

impl Read for Flux<'_> {
    fn read(&mut self, tampon: &mut [u8]) -> io::Result<usize> {
        if self.jeton.perime() {
            // Pas `Interrupted`, que les lecteurs de la bibliothèque standard retentent.
            return Err(io::Error::other("lecture annulée"));
        }
        self.fichier.read(tampon)
    }
}

/// Ce que vaut une lecture qui n'a rien donné : `Annule` si le jeton est périmé, sinon `rien`.
pub(super) fn sauf_annule<T>(jeton: &Jeton, rien: Result<T, Echec>) -> Result<T, Echec> {
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    rien
}
