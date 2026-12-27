//! Les dossiers de Windows d'un autre utilisateur, pour les essais. Windows trouve les vrais par l'identité de l'utilisateur :
//! mettre un autre registre à la place de `HKEY_CURRENT_USER` n'y change rien, et les vrais ne se déplacent pas.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use recif_core::reglages::origine::DossierDeWindows;

static DEPLACES: Mutex<Vec<(DossierDeWindows, PathBuf)>> = Mutex::new(Vec::new());

/// Tant qu'il vit, `dossiers::de_l_utilisateur` trouve ces dossiers où l'essai le dit.
pub struct ProfilDEssai(());

impl ProfilDEssai {
    pub fn avec(deplaces: &[(DossierDeWindows, &str)]) -> Self {
        let deplaces = deplaces.iter().map(|(dossier, ou)| (*dossier, ou.into()));
        *DEPLACES.lock().unwrap_or_else(PoisonError::into_inner) = deplaces.collect();
        Self(())
    }
}

impl Drop for ProfilDEssai {
    fn drop(&mut self) {
        DEPLACES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// Ce que répondrait `SHGetKnownFolderPath` d'un dossier déplacé : s'il doit le vérifier, rien d'un dossier absent ou dont le
/// disque n'est pas prêt.
pub(crate) fn deplace(dossier: DossierDeWindows, verifier: bool) -> Option<Option<PathBuf>> {
    let deplaces = DEPLACES.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, ou) = deplaces.iter().find(|(le_sien, _)| *le_sien == dossier)?;
    Some(Some(ou.clone()).filter(|ou| !verifier || ou.is_dir()))
}

/// Un disque qui n'est pas là : la racine d'une lettre libre.
pub fn disque_absent() -> String {
    let libre = ('E'..='Z')
        .rev()
        .find(|l| !Path::new(&format!(r"{l}:\")).exists());
    format!(r"{}:\", libre.expect("une lettre libre"))
}

/// Refait l'essai `nom`, entier et seul, dans un processus à lui ; faux s'il l'est déjà, et il reste à le faire. Les dossiers de
/// Windows ne se retiennent qu'une fois par processus : `cargo test` les laisse à qui passe le premier, nextest à chacun.
pub fn fait_a_part(nom: &str) -> bool {
    const A_PART: &str = "RECIF_ESSAI_A_PART";
    if std::env::var_os(A_PART).is_some() || std::env::var_os("NEXTEST").is_some() {
        return false;
    }
    let sortie = Command::new(std::env::current_exe().unwrap())
        .args([nom, "--exact"])
        .env(A_PART, "1")
        .output()
        .unwrap();
    let dit = String::from_utf8_lossy(&sortie.stdout);
    assert!(sortie.status.success(), "{dit}");
    assert!(dit.contains("1 passed"), "{nom} ne se trouve pas : {dit}");
    true
}
