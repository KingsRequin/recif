//! Ce que les magasins écrivent dans le registre, en lecture seule. Un programme 32 bits écrit dans l'autre moitié
//! d'un Windows 64 bits : la vue se dit à chaque lecture.

use std::io;

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
    ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_WOW64_32KEY,
    KEY_WOW64_64KEY, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY, RegCloseKey,
    RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::core::{HSTRING, PWSTR};

/// Une clé forgée n'en fait pas lire davantage.
const SOUS_CLES_MAX: u32 = 10_000;

/// Les parties du registre où les magasins écrivent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Partie {
    Machine64,
    Machine32,
    /// Celle de l'utilisateur, la même pour les programmes 32 et 64 bits.
    Utilisateur,
}

pub(super) trait Registre {
    /// La valeur `nom`, un texte, de cette clé ; `None` si elle n'existe pas, ou n'est pas un texte. En erreur si
    /// Windows refuse de la lire.
    fn texte(&self, partie: Partie, cle: &str, nom: &str) -> io::Result<Option<String>>;
    /// Les noms de ses clés ; vide si elle n'existe pas.
    fn sous_cles(&self, partie: Partie, cle: &str) -> io::Result<Vec<String>>;
}

/// Le vrai.
pub(super) struct RegistreDeWindows;

impl Registre for RegistreDeWindows {
    fn texte(&self, partie: Partie, cle: &str, nom: &str) -> io::Result<Option<String>> {
        let (racine, vue) = match partie {
            Partie::Machine64 => (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6464KEY),
            Partie::Machine32 => (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY),
            Partie::Utilisateur => (HKEY_CURRENT_USER, RRF_SUBKEY_WOW6464KEY),
        };
        let mut tampon = [0u16; 2048];
        let mut octets = size_of_val(&tampon) as u32;
        // SAFETY: chaînes terminées par 0 ; le tampon et sa taille en octets vont ensemble et vivent pendant
        // l'appel. Lecture seule.
        let lue = unsafe {
            RegGetValueW(
                racine,
                &HSTRING::from(cle),
                &HSTRING::from(nom),
                RRF_RT_REG_SZ | vue,
                None,
                Some(tampon.as_mut_ptr().cast()),
                Some(&mut octets),
            )
        };
        // Une autre sorte de valeur, ou un texte plus long que tout chemin, n'est pas d'un magasin.
        if !presente(lue, &[ERROR_UNSUPPORTED_TYPE, ERROR_MORE_DATA])? {
            return Ok(None);
        }
        let fin = tampon.iter().position(|&c| c == 0);
        Ok(fin.and_then(|fin| String::from_utf16(&tampon[..fin]).ok()))
    }

    fn sous_cles(&self, partie: Partie, cle: &str) -> io::Result<Vec<String>> {
        let Some(cle) = CleOuverte::ouvrir(partie, cle)? else {
            return Ok(Vec::new());
        };
        (0..SOUS_CLES_MAX)
            .map_while(|rang| cle.nom(rang).transpose())
            .collect()
    }
}

/// Faux si Windows dit qu'il n'y a rien, par un code ordinaire ou l'un de `rien`. Tout autre code est un refus : la
/// clé est peut-être là.
fn presente(rendu: WIN32_ERROR, rien: &[WIN32_ERROR]) -> io::Result<bool> {
    if rendu == ERROR_SUCCESS {
        return Ok(true);
    }
    let absente = [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].contains(&rendu);
    if absente || rien.contains(&rendu) {
        return Ok(false);
    }
    Err(io::Error::from_raw_os_error(rendu.0 as i32))
}

/// Une clé ouverte pour énumérer les siennes, fermée à son lâcher.
struct CleOuverte(HKEY);

impl CleOuverte {
    /// `None` si elle n'existe pas.
    fn ouvrir(partie: Partie, cle: &str) -> io::Result<Option<Self>> {
        let (racine, vue) = match partie {
            Partie::Machine64 => (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
            Partie::Machine32 => (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
            Partie::Utilisateur => (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
        };
        let mut ouverte = HKEY::default();
        let droits = KEY_ENUMERATE_SUB_KEYS | vue;
        // SAFETY: chaîne terminée par 0 ; `ouverte` reçoit une clé que ce type ferme. Lecture seule.
        let rendu =
            unsafe { RegOpenKeyExW(racine, &HSTRING::from(cle), None, droits, &mut ouverte) };
        Ok(presente(rendu, &[])?.then(|| Self(ouverte)))
    }

    /// Le nom de sa clé de ce rang ; `None` après la dernière. Un nom qui n'est pas de l'Unicode se rend abîmé :
    /// aucun magasin n'en écrit.
    fn nom(&self, rang: u32) -> io::Result<Option<String>> {
        // 255 caractères au plus, et le zéro.
        let mut nom = [0u16; 256];
        let mut longueur = nom.len() as u32;
        // SAFETY: clé ouverte ; le tampon et sa longueur en caractères vont ensemble et vivent pendant l'appel.
        let rendu = unsafe {
            RegEnumKeyExW(
                self.0,
                rang,
                Some(PWSTR(nom.as_mut_ptr())),
                &mut longueur,
                None,
                None,
                None,
                None,
            )
        };
        let lu = presente(rendu, &[ERROR_NO_MORE_ITEMS])?;
        Ok(lu.then(|| String::from_utf16_lossy(&nom[..longueur as usize])))
    }
}

impl Drop for CleOuverte {
    fn drop(&mut self) {
        // SAFETY: clé ouverte par `ouvrir`, fermée une seule fois.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

    use super::*;

    /// Des clés que tout Windows a, dans chaque partie.
    #[test]
    fn le_vrai_registre_se_lit() {
        let cle = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let texte = |partie, nom| RegistreDeWindows.texte(partie, cle, nom).unwrap();
        for partie in [Partie::Machine64, Partie::Machine32] {
            let systeme = texte(partie, "SystemRoot").unwrap();
            assert!(Path::new(&systeme).is_dir(), "{systeme}");
            assert_eq!(texte(partie, "Récif"), None);
            assert_eq!(texte(partie, "InstallDate"), None, "un nombre");
        }
        for partie in [Partie::Machine64, Partie::Machine32, Partie::Utilisateur] {
            let sous_cles = |cle| RegistreDeWindows.sous_cles(partie, cle).unwrap();
            let cles = sous_cles(r"SOFTWARE\Microsoft");
            assert!(cles.iter().any(|cle| cle == "Windows"), "{partie:?}");
            assert!(sous_cles(r"SOFTWARE\Récif\Absente").is_empty());
        }
    }

    #[test]
    fn une_cle_refusee_n_est_pas_une_cle_absente() {
        assert!(presente(ERROR_SUCCESS, &[]).unwrap());
        assert!(!presente(ERROR_FILE_NOT_FOUND, &[]).unwrap());
        assert!(!presente(ERROR_NO_MORE_ITEMS, &[ERROR_NO_MORE_ITEMS]).unwrap());
        let refus = presente(ERROR_ACCESS_DENIED, &[ERROR_NO_MORE_ITEMS]);
        assert_eq!(refus.unwrap_err().raw_os_error(), Some(5));
    }
}
