//! Un fichier lu par un tampon : une archive, un son. Ouvert avec tous les partages (il se renomme
//! et se supprime pendant la lecture), il cesse de se lire quand son jeton est périmé.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::FileExt;
use std::path::Path;

use recif_core::apercu::Jeton;

pub(crate) const TAMPON: usize = 64 << 10;

pub(crate) fn annulee() -> io::Error {
    // Pas `Interrupted` : la bibliothèque standard recommencerait la lecture.
    io::Error::other("lecture annulée")
}

/// Un fichier lu par un tampon qui reste bon quand on se déplace à l'intérieur (un
/// sommaire se lit par petits sauts en avant).
pub(crate) struct Source {
    fichier: File,
    longueur: u64,
    position: u64,
    /// Les octets du fichier à partir de `debut`.
    tampon: Vec<u8>,
    debut: u64,
    jeton: Jeton,
}

impl Source {
    pub(crate) fn ouvrir(chemin: &Path, jeton: &Jeton) -> io::Result<Self> {
        let fichier = File::open(chemin)?;
        Ok(Self {
            longueur: fichier.metadata()?.len(),
            fichier,
            position: 0,
            tampon: Vec::new(),
            debut: 0,
            jeton: jeton.clone(),
        })
    }

    pub(crate) fn longueur(&self) -> u64 {
        self.longueur
    }

    pub(crate) fn a_la_fin(&self) -> bool {
        self.position >= self.longueur
    }

    /// La partie du tampon à partir de la position, vide si elle est ailleurs.
    fn sous_la_main(&self) -> &[u8] {
        self.position
            .checked_sub(self.debut)
            .and_then(|decalage| usize::try_from(decalage).ok())
            .and_then(|decalage| self.tampon.get(decalage..))
            .unwrap_or_default()
    }
}

impl Read for Source {
    fn read(&mut self, sortie: &mut [u8]) -> io::Result<usize> {
        if self.sous_la_main().is_empty() {
            if self.jeton.perime() {
                return Err(annulee());
            }
            self.tampon.resize(TAMPON, 0);
            self.debut = self.position;
            let lus = self.fichier.seek_read(&mut self.tampon, self.position);
            self.tampon.truncate(*lus.as_ref().unwrap_or(&0));
            lus?;
        }
        let lus = self.sous_la_main().read(sortie)?;
        self.position += lus as u64;
        Ok(lus)
    }
}

impl Seek for Source {
    fn seek(&mut self, vers: SeekFrom) -> io::Result<u64> {
        let position = match vers {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(decalage) => self.longueur.checked_add_signed(decalage),
            SeekFrom::Current(decalage) => self.position.checked_add_signed(decalage),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}
