//! Le registre de l'utilisateur, seul endroit d'où Récif écrit dans Windows. Une clé se dit par son chemin sous
//! `HKCU\Software\Classes`, sous notre propre clé, `HKCU\Software\Recif`, ou sous celles du démarrage : rien d'autre ne
//! peut s'écrire, ni ailleurs, ni pour toute la machine.

mod octets;

use std::io;

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE,
    REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW,
    RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryInfoKeyW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::cles::{Brut, Valeur};

const CLASSES: &str = r"Software\Classes";
const DEMARRAGE: &str = r"Software\Microsoft\Windows\CurrentVersion";
const A_NOUS: &str = r"Software\Recif";
pub(crate) const ESSAIS: &str = r"Software\Recif-Essais";

pub trait RegistreEcrit {
    /// `None` si la valeur ou sa clé n'existe pas ; en erreur si Windows refuse de la lire.
    fn lire(&self, v: &Valeur) -> io::Result<Option<Brut>>;
    /// Les noms des clés de `cle` ; `None` si elle n'existe pas.
    fn sous_cles(&self, cle: &str) -> io::Result<Option<Vec<String>>>;
    /// Crée la clé au besoin, et celles qui la portent.
    fn ecrire(&self, v: &Valeur, brut: &Brut) -> io::Result<()>;
    /// Sans effet si la valeur n'existe pas.
    fn supprimer(&self, v: &Valeur) -> io::Result<()>;
    /// Sans effet si la clé n'existe pas, porte une autre clé ou garde une valeur.
    fn supprimer_cle_vide(&self, cle: &str) -> io::Result<()>;
}

/// Le vrai.
pub struct RegistreDeWindows {
    racine: String,
}

impl RegistreDeWindows {
    /// Les clés que Windows lit.
    pub fn des_classes() -> Self {
        Self {
            racine: CLASSES.into(),
        }
    }

    /// Celles du démarrage avec la session (« Run »).
    pub fn du_demarrage() -> Self {
        Self {
            racine: DEMARRAGE.into(),
        }
    }

    /// Notre clé, que Windows ne lit pas.
    pub fn a_nous() -> Self {
        Self {
            racine: A_NOUS.into(),
        }
    }

    /// Une racine d'essai, que Windows ne lit pas.
    pub fn d_essai(numero: u32) -> Self {
        Self {
            racine: format!(r"{ESSAIS}\{numero}"),
        }
    }

    fn chemin(&self, cle: &str) -> HSTRING {
        // Sans nom, la racine elle-même.
        let chemin = format!(r"{}\{cle}", self.racine);
        HSTRING::from(chemin.trim_end_matches('\\'))
    }

    /// Le chemin d'une clé à écrire. Un essai n'écrit jamais que sous sa racine : il panique ici.
    #[track_caller]
    fn a_ecrire(&self, cle: &str) -> HSTRING {
        assert!(
            !crate::EN_ESSAI || self.racine.starts_with(ESSAIS),
            "garde-fou du registre : un essai allait écrire dans {cle}"
        );
        self.chemin(cle)
    }

    fn ouvrir(&self, chemin: &HSTRING, droits: REG_SAM_FLAGS) -> io::Result<Option<CleOuverte>> {
        ouvrir(HKEY_CURRENT_USER, chemin, droits)
    }
}

fn ouvrir(ruche: HKEY, chemin: &HSTRING, droits: REG_SAM_FLAGS) -> io::Result<Option<CleOuverte>> {
    let mut ouverte = HKEY::default();
    // SAFETY: chaîne terminée par 0 ; `ouverte` reçoit une clé que `CleOuverte` ferme.
    let rendu = unsafe { RegOpenKeyExW(ruche, chemin, None, droits, &mut ouverte) };
    Ok(presente(rendu)?.then(|| CleOuverte(ouverte)))
}

/// Une valeur de la machine : elle se lit, rien ne s'y écrit.
pub(crate) fn lire_de_la_machine(cle: &str, nom: &str) -> io::Result<Option<Brut>> {
    match ouvrir(HKEY_LOCAL_MACHINE, &HSTRING::from(cle), KEY_READ)? {
        Some(ouverte) => octets::lire(ouverte.0, nom),
        None => Ok(None),
    }
}

/// Les noms des clés de `cle` telles que Windows les voit, celles de la machine et de l'utilisateur réunies ; aucun si
/// elle n'existe pas.
pub(crate) fn sous_cles_vues(cle: &str) -> io::Result<Vec<String>> {
    match ouvrir(HKEY_CLASSES_ROOT, &HSTRING::from(cle), KEY_READ)? {
        Some(ouverte) => ouverte.sous_cles(),
        None => Ok(Vec::new()),
    }
}

impl RegistreEcrit for RegistreDeWindows {
    fn lire(&self, v: &Valeur) -> io::Result<Option<Brut>> {
        let Some(cle) = self.ouvrir(&self.chemin(&v.cle), KEY_READ)? else {
            return Ok(None);
        };
        octets::lire(cle.0, &v.nom)
    }

    fn sous_cles(&self, cle: &str) -> io::Result<Option<Vec<String>>> {
        let ouverte = self.ouvrir(&self.chemin(cle), KEY_READ)?;
        ouverte.map(|cle| cle.sous_cles()).transpose()
    }

    fn ecrire(&self, v: &Valeur, brut: &Brut) -> io::Result<()> {
        let mut cle = HKEY::default();
        // SAFETY: chaîne terminée par 0 ; `cle` reçoit une clé que `CleOuverte` ferme.
        let rendu = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &self.a_ecrire(&v.cle),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut cle,
                None,
            )
        };
        faite(rendu)?;
        let cle = CleOuverte(cle);
        octets::ecrire(cle.0, &v.nom, brut)
    }

    fn supprimer(&self, v: &Valeur) -> io::Result<()> {
        let Some(cle) = self.ouvrir(&self.a_ecrire(&v.cle), KEY_SET_VALUE)? else {
            return Ok(());
        };
        // SAFETY: clé ouverte ; le nom vit pendant l'appel.
        presente(unsafe { RegDeleteValueW(cle.0, &HSTRING::from(&v.nom)) }).map(drop)
    }

    fn supprimer_cle_vide(&self, cle: &str) -> io::Result<()> {
        let chemin = self.a_ecrire(cle);
        let Some(ouverte) = self.ouvrir(&chemin, KEY_READ)? else {
            return Ok(());
        };
        if !ouverte.est_vide()? {
            return Ok(());
        }
        drop(ouverte);
        // SAFETY: chaîne terminée par 0. Windows refuse lui-même une clé qui en porte une autre.
        presente(unsafe { RegDeleteKeyExW(HKEY_CURRENT_USER, &chemin, 0, None) }).map(drop)
    }
}

/// Faux si Windows dit qu'il n'y a rien. Tout autre code est un refus : la clé est peut-être là.
fn presente(rendu: WIN32_ERROR) -> io::Result<bool> {
    match rendu {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        autre => faite(autre).map(|()| true),
    }
}

fn faite(rendu: WIN32_ERROR) -> io::Result<()> {
    if rendu == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rendu.0 as i32))
    }
}

struct CleOuverte(HKEY);

impl CleOuverte {
    fn est_vide(&self) -> io::Result<bool> {
        let (mut cles, mut valeurs) = (0, 0);
        // SAFETY: clé ouverte ; deux sorties locales.
        let rendu = unsafe {
            RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                Some(&mut cles),
                None,
                None,
                Some(&mut valeurs),
                None,
                None,
                None,
                None,
            )
        };
        faite(rendu)?;
        Ok(cles == 0 && valeurs == 0)
    }

    fn sous_cles(&self) -> io::Result<Vec<String>> {
        let mut noms = Vec::new();
        loop {
            // 255 caractères au plus, et le zéro.
            let mut nom = [0u16; 256];
            let mut longueur = nom.len() as u32;
            // SAFETY: clé ouverte ; le tampon et sa longueur vont ensemble et vivent pendant l'appel.
            let rendu = unsafe {
                RegEnumKeyExW(
                    self.0,
                    noms.len() as u32,
                    Some(PWSTR(nom.as_mut_ptr())),
                    &mut longueur,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if rendu == ERROR_NO_MORE_ITEMS {
                return Ok(noms);
            }
            faite(rendu)?;
            noms.push(String::from_utf16_lossy(&nom[..longueur as usize]));
        }
    }
}

impl Drop for CleOuverte {
    fn drop(&mut self) {
        // SAFETY: notre clé, fermée une seule fois.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

#[cfg(test)]
mod tests;
