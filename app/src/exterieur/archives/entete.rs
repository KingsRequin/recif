//! L'en-tête d'un RAR : son nom peut être celui d'un volume sans qu'il en soit un.

use std::fs::{self, File};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use recif_core::chemin::chemin_exact;
use recif_core::entree::attr;
use recif_core::extraction::volumes::{self, DEBUT};

use crate::exterieur::Exterieur;
use crate::exterieur::relecture::lire_en_fond;
use crate::ouvriers::Retour;

/// Vrai si `archive` est un RAR qui n'est pas un volume. Faux dans le doute : illisible, ou resté dans le nuage.
pub(in crate::exterieur) fn est_un_rar_entier(archive: &Path) -> bool {
    let archive = chemin_exact(archive);
    let en_ligne = |vu: fs::Metadata| attr::dans_le_nuage(vu.file_attributes());
    if fs::metadata(&archive).map_or(true, en_ligne) {
        return false;
    }
    let mut debut = Vec::with_capacity(DEBUT);
    let lu = File::open(&archive).and_then(|f| f.take(DEBUT as u64).read_to_end(&mut debut));
    lu.is_ok() && volumes::est_entiere(&debut)
}

impl Exterieur {
    /// Rend par `retour`, dans l'ordre, si chacune de ces `archives` est un RAR entier. Comme pour [`Self::relire`], le réel lit
    /// sur des ouvriers ; le fictif, aussitôt.
    pub fn reconnaitre_les_rar_entiers(&self, archives: Vec<PathBuf>, retour: Retour<Vec<bool>>) {
        match self {
            Exterieur::Reel => lire_en_fond(archives, est_un_rar_entier, false, retour),
            Exterieur::Fictif(fictif) => {
                let lu = |c: &PathBuf| !fictif.invente(c) && est_un_rar_entier(c);
                retour(archives.iter().map(lu).collect());
            }
        }
    }
}
