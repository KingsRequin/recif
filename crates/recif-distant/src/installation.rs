//! Installer les outils Android dans le compte Windows, uniquement à la demande.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use recif_sys::{dossiers, enfant::Autonome};

use crate::vrais::sdk;

// L'alias du paquet de Microsoft, sans recherche dans le PATH ni dans le dossier courant.
const WINGET: &str =
    r"Microsoft\WindowsApps\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\winget.exe";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Echec {
    SansWinGet,
    Accord,
    EnCours,
    Installation,
    Introuvable,
}

impl Echec {
    pub fn en_clair(self) -> &'static str {
        match self {
            Self::SansWinGet => {
                "Installe ou mets à jour « Programme d’installation d’application » dans le Microsoft Store, puis réessaie."
            }
            Self::Accord => {
                "WinGet demande ton accord. Dans le Terminal, lance « winget install Google.PlatformTools --source winget »."
            }
            Self::EnCours => {
                "WinGet installe encore les outils Android. Réessaie dans quelques instants."
            }
            Self::Installation => {
                "WinGet n’a pas pu installer les outils Android. Vérifie ta connexion Internet, puis réessaie."
            }
            Self::Introuvable => {
                "ADB reste introuvable. Réinstalle Google.PlatformTools pour ton compte Windows, puis réessaie."
            }
        }
    }
}

/// Sur un ouvrier et après un clic explicite. Une installation commencée va jusqu’au bout,
/// même si Récif se ferme. Les autres fenêtres ne la relancent pas.
pub fn installer() -> Result<(), Echec> {
    static EN_COURS: Mutex<Option<Autonome>> = Mutex::new(None);
    if cfg!(any(test, feature = "garde-essais")) {
        panic!("un essai a voulu installer les outils Android");
    }
    let mut en_cours = EN_COURS.try_lock().map_err(|_| Echec::EnCours)?;
    if en_cours
        .as_ref()
        .is_some_and(|p| p.code_de_fin(Duration::ZERO).is_none())
    {
        return Err(Echec::EnCours);
    }
    *en_cours = None;
    let local = dossiers::appdata_local().ok_or(Echec::SansWinGet)?;
    preparer(&local, |programme, arguments| {
        let ici = dossiers::systeme().ok_or(Echec::SansWinGet)?;
        let processus =
            Autonome::lancer(programme, arguments, &ici).map_err(|_| Echec::SansWinGet)?;
        match processus.code_de_fin(Duration::from_secs(120)) {
            Some(code) => Ok(code),
            None => {
                *en_cours = Some(processus);
                Err(Echec::EnCours)
            }
        }
    })
}

fn preparer(
    local: &Path,
    lancer: impl FnOnce(&Path, &[OsString]) -> Result<u32, Echec>,
) -> Result<(), Echec> {
    if sdk::adb(local).is_some() {
        return Ok(());
    }
    let arguments = [
        "install",
        "--id",
        "Google.PlatformTools",
        "--exact",
        "--source",
        "winget",
        "--scope",
        "user",
        "--silent",
        "--disable-interactivity",
        "--no-upgrade",
    ]
    .map(OsString::from);
    match lancer(&local.join(WINGET), &arguments)? {
        0 => sdk::adb(local).map(|_| ()).ok_or(Echec::Introuvable),
        // WinGet exige l'accord de la personne sur le paquet ou la source.
        0x8A15_0041 | 0x8A15_0046 => Err(Echec::Accord),
        _ => Err(Echec::Installation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn installer_une_seule_fois_et_relire_le_disque() {
        let dossier = tempfile::tempdir().unwrap();
        let ici = dossier.path();
        assert_eq!(preparer(ici, |_, _| Ok(0)), Err(Echec::Introuvable));
        preparer(ici, |programme, arguments| {
            assert_eq!(
                programme,
                ici.join(
                    r"Microsoft\WindowsApps\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\winget.exe"
                )
            );
            assert_eq!(
                arguments,
                [
                    "install",
                    "--id",
                    "Google.PlatformTools",
                    "--exact",
                    "--source",
                    "winget",
                    "--scope",
                    "user",
                    "--silent",
                    "--disable-interactivity",
                    "--no-upgrade"
                ]
                .map(OsString::from)
            );
            let outils =
                ici.join(r"Microsoft\WinGet\Packages\Google.PlatformTools_Source\platform-tools");
            fs::create_dir_all(&outils).unwrap();
            fs::write(outils.join("adb.exe"), "").unwrap();
            Ok(0)
        })
        .unwrap();
        preparer(ici, |_, _| panic!("déjà installé")).unwrap();
    }

    #[test]
    fn aucun_accord_automatique_et_aucune_relance() {
        let dossier = tempfile::tempdir().unwrap();
        let ici = dossier.path();
        for code in [0x8A15_0041, 0x8A15_0046] {
            assert_eq!(preparer(ici, |_, _| Ok(code)), Err(Echec::Accord));
        }
        assert_eq!(preparer(ici, |_, _| Ok(1)), Err(Echec::Installation));
        for probleme in [Echec::EnCours, Echec::SansWinGet] {
            assert_eq!(preparer(ici, |_, _| Err(probleme)), Err(probleme));
        }
    }
}
