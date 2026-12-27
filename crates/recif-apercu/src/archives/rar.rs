//! Les en-têtes d'un RAR, par UnRAR (R281), qui passe d'un fichier à l'autre sans rien
//! décompresser. UnRAR ouvre l'archive sans partager la suppression : le temps de la lecture,
//! elle ne se renomme ni ne se supprime ; elle se referme dès que la liste est lue (R407).

use std::path::Path;

use recif_core::apercu::Jeton;
use unrar::Archive;
use unrar::error::{Code, UnrarError};

use super::{ListeArchive, Recolte};
use crate::Echec;

// UnRAR tire son hasard de `advapi32`, que son script de compilation oublie de lier.
#[link(name = "advapi32")]
unsafe extern "system" {}

const FORMAT: &str = "RAR";

pub(super) fn lister(chemin: &Path, jeton: &Jeton) -> Result<ListeArchive, Echec> {
    let mut archive = Archive::new(chemin).open_for_listing().map_err(echec)?;
    let mut recolte = Recolte::default();
    // Pas l'itérateur du paquet : il perd l'entrée dont la suite est dans un volume absent.
    loop {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let entree = match archive.read_header() {
            Ok(Some(entree)) => entree,
            Ok(None) => return Ok(recolte.finir(FORMAT, true)),
            Err(e) => return recolte.interrompre(FORMAT, echec(e)),
        };
        let entete = entree.entry();
        recolte.ajouter(
            &entete.filename.to_string_lossy(),
            entete.is_directory(),
            Some(entete.unpacked_size),
        );
        archive = match entree.skip() {
            Ok(suite) => suite,
            Err(e) => return recolte.interrompre(FORMAT, echec(e)),
        };
    }
}

fn echec(e: UnrarError) -> Echec {
    match e.code {
        Code::MissingPassword | Code::BadPassword => Echec::Protege,
        Code::NoMemory => Echec::TropGros,
        _ => Echec::Illisible,
    }
}
