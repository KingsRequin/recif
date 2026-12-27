//! Où est `adb.exe` : dans le SDK Android, sinon chez WinGet. Jamais ailleurs, ni par le PATH : celui d'un émulateur ou d'un
//! autre outil serait d'une version au hasard (R2208).

use std::fs;
use std::path::{Path, PathBuf};

const ADB: &str = r"platform-tools\adb.exe";

/// Les paquets de WinGet portent la source après leur nom.
const PAQUET: &str = "Google.PlatformTools_";

/// Celui de l'utilisateur dont voici `AppData\Local`.
pub fn adb(local: &Path) -> Option<PathBuf> {
    let sdk = local.join(r"Android\Sdk").join(ADB);
    let paquets = fs::read_dir(local.join(r"Microsoft\WinGet\Packages"));
    let paquets = paquets.into_iter().flatten().flatten();
    let siens = paquets.filter(|p| p.file_name().to_string_lossy().starts_with(PAQUET));
    let siens = siens.map(|paquet| paquet.path().join(ADB));
    std::iter::once(sdk).chain(siens).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_sdk_puis_winget_et_rien_d_autre() {
        let dossier = tempfile::tempdir().unwrap();
        let local = dossier.path();
        let poser = |ou: &str| {
            let programme = local.join(ou);
            fs::create_dir_all(programme.parent().unwrap()).unwrap();
            fs::write(&programme, "").unwrap();
            programme
        };
        assert_eq!(adb(local), None);
        poser(r"Android\Sdk\autre\adb.exe");
        poser(r"Microsoft\WinGet\Packages\Un.Autre_x\platform-tools\adb.exe");
        assert_eq!(adb(local), None);
        let winget =
            r"Microsoft\WinGet\Packages\Google.PlatformTools_Source_x\platform-tools\adb.exe";
        let winget = poser(winget);
        assert_eq!(adb(local), Some(winget));
        let sdk = poser(r"Android\Sdk\platform-tools\adb.exe");
        assert_eq!(adb(local), Some(sdk));
    }
}
