//! Les dossiers connus de Windows (`SHGetKnownFolderPath`) : ils ne dépendent pas des variables
//! d'environnement, qu'un lancement par un autre programme peut retirer.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use recif_core::reglages::origine::DossierDeWindows;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
    FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Programs,
    FOLDERID_RoamingAppData, FOLDERID_System, KF_FLAG_DEFAULT, KF_FLAG_DONT_VERIFY,
    KNOWN_FOLDER_FLAG, SHGetKnownFolderPath,
};
use windows::core::GUID;

/// `AppData\Roaming` de l'utilisateur, tel que Windows le connaît ; `None` s'il ne le donne
/// pas.
pub fn appdata() -> Option<PathBuf> {
    dossier_connu(&FOLDERID_RoamingAppData)
}

/// `AppData\Local` de l'utilisateur.
pub fn appdata_local() -> Option<PathBuf> {
    dossier_connu(&FOLDERID_LocalAppData)
}

/// Le dossier de l'utilisateur (`C:\Users\…`), où `ssh.exe` cherche `.ssh`.
pub fn profil() -> Option<PathBuf> {
    dossier_connu(&FOLDERID_Profile)
}

/// Les programmes de l'utilisateur dans le menu Démarrer.
pub fn menu_demarrer() -> Option<PathBuf> {
    dossier_connu(&FOLDERID_Programs)
}

/// `C:\Windows\System32`.
pub fn systeme() -> Option<PathBuf> {
    dossier_connu(&FOLDERID_System)
}

/// Où Windows range les dossiers de l'utilisateur, que leur disque soit prêt ou non : à l'ouverture de la session, un disque
/// externe, chiffré ou réseau peut ne pas l'être encore. Les vérifier ôterait leurs favoris jusqu'au prochain départ de Récif, et
/// attendrait leur disque.
pub fn de_l_utilisateur() -> Vec<(DossierDeWindows, PathBuf)> {
    let connus = [
        (DossierDeWindows::Profil, &FOLDERID_Profile),
        (DossierDeWindows::Bureau, &FOLDERID_Desktop),
        (DossierDeWindows::Telechargements, &FOLDERID_Downloads),
        (DossierDeWindows::Documents, &FOLDERID_Documents),
        (DossierDeWindows::Images, &FOLDERID_Pictures),
        (DossierDeWindows::Musique, &FOLDERID_Music),
    ];
    let la = |(dossier, id)| Some((dossier, la_ou_est(dossier, id, KF_FLAG_DONT_VERIFY)?));
    connus.into_iter().filter_map(la).collect()
}

fn la_ou_est(dossier: DossierDeWindows, id: &GUID, comment: KNOWN_FOLDER_FLAG) -> Option<PathBuf> {
    #[cfg(any(test, feature = "garde-essais"))]
    if let Some(place) = crate::essais::deplace(dossier, comment != KF_FLAG_DONT_VERIFY) {
        return place;
    }
    let _ = dossier;
    demander(id, comment)
}

/// Le dossier connu `id` (une constante `FOLDERID_…`) ; `None` si Windows ne le donne pas, ou s'il n'existe pas.
pub(crate) fn dossier_connu(id: &GUID) -> Option<PathBuf> {
    demander(id, KF_FLAG_DEFAULT)
}

fn demander(id: &GUID, comment: KNOWN_FOLDER_FLAG) -> Option<PathBuf> {
    // SAFETY: `id` vit pendant l'appel ; sans jeton, l'utilisateur courant.
    let chemin = unsafe { SHGetKnownFolderPath(id, comment, None) }.ok()?;
    // SAFETY: en cas de succès, `chemin` est une chaîne terminée par un zéro, allouée par
    // CoTaskMemAlloc : lue une fois, puis rendue à son allocateur.
    let dossier = unsafe {
        let texte = OsString::from_wide(chemin.as_wide());
        CoTaskMemFree(Some(chemin.0.cast()));
        texte
    };
    Some(PathBuf::from(dossier)).filter(|d| d.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::{ProfilDEssai, disque_absent};

    #[test]
    fn appdata_connu_absolu_et_present() {
        let dossier = appdata().expect("Windows connaît AppData\\Roaming");
        assert!(dossier.is_absolute());
        assert!(dossier.is_dir());
        if let Some(variable) = std::env::var_os("APPDATA") {
            let (a, b) = (dossier.to_string_lossy(), variable.to_string_lossy());
            assert!(a.eq_ignore_ascii_case(&b), "{a} ≠ {b}");
        }
    }

    /// Au départ de la session, un disque dort encore, ou OneDrive n'a rien créé : Windows sait quand même où il range.
    #[test]
    fn un_disque_pas_pret_ne_fait_disparaitre_aucun_dossier() {
        let loin = disque_absent();
        let documents = format!("{loin}Documents");
        let nuage = tempfile::tempdir().unwrap();
        let bureau = nuage.path().join(r"OneDrive\Bureau");
        let bureau = bureau.to_str().unwrap();
        let _profil = ProfilDEssai::avec(&[
            (DossierDeWindows::Documents, &documents),
            (DossierDeWindows::Bureau, bureau),
        ]);
        let dossiers = de_l_utilisateur();
        let ou = |voulu| {
            let sien = dossiers.iter().find(|(dossier, _)| *dossier == voulu);
            sien.map(|(_, chemin)| chemin.to_str().unwrap())
        };
        assert_eq!(ou(DossierDeWindows::Documents), Some(documents.as_str()));
        assert_eq!(ou(DossierDeWindows::Bureau), Some(bureau));
        assert_eq!(dossiers.len(), 6);
    }

    #[test]
    fn profil_et_systeme_sont_ceux_de_windows() {
        let (profil, systeme) = (profil().unwrap(), systeme().unwrap());
        assert!(appdata().unwrap().starts_with(&profil));
        assert!(appdata_local().unwrap().starts_with(profil));
        assert!(systeme.join("kernel32.dll").is_file());
    }
}
