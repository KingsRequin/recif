//! Où vit la porte que Windows appelle, et qui a le droit de toucher à ses clés.

use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

/// Le nom de l'instance installée. Sous un autre (`RECIF_INSTANCE`), rien ne s'écrit dans Windows.
const INSTALLEE: &str = "recif";

/// Le dossier de la porte de ce processus ; en erreur pour une instance d'essai.
pub fn dossier_de_la_porte() -> io::Result<PathBuf> {
    let (local, instance) = (env::var_os("LOCALAPPDATA"), env::var_os("RECIF_INSTANCE"));
    dossier(local.as_deref(), instance.as_deref())
}

pub fn dossier(local: Option<&OsStr>, instance: Option<&OsStr>) -> io::Result<PathBuf> {
    if instance.is_some_and(|nom| !nom.is_empty() && nom != INSTALLEE) {
        return Err(io::Error::other(
            "une instance d'essai (RECIF_INSTANCE) ne touche pas aux clés de Windows",
        ));
    }
    let local = local.map(Path::new).filter(|local| local.is_absolute());
    let local = local.ok_or_else(|| io::Error::other("LOCALAPPDATA manque"))?;
    Ok(local.join(r"Recif\porte"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_instance_d_essai_n_a_pas_de_porte() {
        let dossier = |local: Option<&str>, instance: Option<&str>| {
            dossier(local.map(OsStr::new), instance.map(OsStr::new)).ok()
        };
        let local = Some(r"C:\Local");
        let ici = Some(PathBuf::from(r"C:\Local\Recif\porte"));
        for instance in [None, Some(""), Some("recif")] {
            assert_eq!(dossier(local, instance), ici);
        }
        for instance in ["essai", "Recif", "recif "] {
            assert_eq!(dossier(local, Some(instance)), None, "{instance}");
        }
        assert_eq!(dossier(None, None), None);
        assert_eq!(dossier(Some("Local"), None), None);
    }
}
