//! Ce que les essais de l'exe prennent à la place du vrai processus des PDF.

use std::io;

use super::servir;
use crate::processus::Processus;
use crate::processus::essais::en_fil;

/// Un processus des PDF pour les essais : un fil de celui-ci, derrière de vrais tubes.
pub fn processus_en_fil() -> io::Result<Processus> {
    en_fil(servir)
}
