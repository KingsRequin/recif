//! Les processus de l'aperçu, des deux côtés : `recif.exe` relancé avec un argument à lui, et ce
//! qu'il fait alors.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::io::{AsHandle, BorrowedHandle};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use recif_apercu::processus::{Controle, Lancer, Processus};
use recif_apercu::{pdf, video};
use recif_sys::enfant::{Enfant, Lance, lancer};

/// Laissé à un processus tombé pour finir : ses tubes se ferment avant lui.
const FIN: Duration = Duration::from_secs(1);

struct Recif(Enfant);

impl Controle for Recif {
    fn numero(&self) -> u32 {
        self.0.numero()
    }

    fn tuer(&self) {
        self.0.tuer();
    }

    fn fini(&self) -> bool {
        self.0.fini()
    }

    fn code_de_fin(&self) -> Option<u32> {
        self.0.code_de_fin(FIN)
    }

    fn memoire(&self) -> Option<u64> {
        self.0.memoire()
    }
}

/// Lance l'exe que rend `exe`, un `recif.exe`, avec `arguments`.
pub fn lanceur(
    exe: impl Fn() -> io::Result<PathBuf> + Send + Sync + 'static,
    arguments: &[&str],
) -> Lancer {
    let arguments: Vec<OsString> = arguments.iter().map(Into::into).collect();
    Box::new(move || {
        let Lance {
            enfant,
            entree,
            sortie,
        } = lancer(&exe()?, &arguments)?;
        Ok(Processus {
            entree: Box::new(entree),
            sortie: Box::new(sortie),
            controle: Arc::new(Recif(enfant)),
        })
    })
}

/// Fait le travail qu'annonce le premier des `arguments`, sur les deux tubes reçus, jusqu'à la
/// fermeture de l'entrée ; `None` s'il n'en annonce aucun : c'est un Récif ordinaire.
pub fn servir(mut arguments: impl Iterator<Item = OsString>) -> Option<io::Result<()>> {
    let argument = arguments.next()?;
    if argument == pdf::atelier::ARGUMENT {
        Some(tubes().map(|(entree, sortie)| pdf::servir(entree, sortie)))
    } else if argument == video::ARGUMENT {
        let dll = video::chemin_de_la_dll();
        let muet = arguments.any(|a| a == video::SANS_SON);
        let cache = dossier_des_nuanceurs(std::env::var_os("LOCALAPPDATA"));
        Some(tubes().map(|(entree, sortie)| {
            video::servir(&dll, cache.as_deref(), muet, entree, sortie);
        }))
    } else {
        None
    }
}

/// `%LOCALAPPDATA%\Recif\nuanceurs` : ce que mpv y garde se refait, et ne nomme aucun fichier (R440).
/// Jamais un chemin relatif.
fn dossier_des_nuanceurs(local: Option<OsString>) -> Option<PathBuf> {
    let local = local.map(PathBuf::from).filter(|d| d.is_absolute())?;
    Some(local.join("Recif").join("nuanceurs"))
}

/// L'entrée et la sortie du processus, sans la couche de texte de `std`, qui cherche des lignes dans
/// les octets.
pub(crate) fn tubes() -> io::Result<(File, File)> {
    let brut = |poignee: BorrowedHandle<'_>| poignee.try_clone_to_owned().map(File::from);
    Ok((
        brut(io::stdin().as_handle())?,
        brut(io::stdout().as_handle())?,
    ))
}
