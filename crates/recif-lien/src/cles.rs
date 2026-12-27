//! Une clé que Récif écrit, ses valeurs telles que le registre les garde, et ce qui les dit à nous.

use std::ffi::OsStr;
use std::iter::{once, successors};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use windows::Win32::System::Registry::{REG_DWORD, REG_EXPAND_SZ, REG_SZ};

/// Le programme que visent nos clés.
pub const PORTE: &str = "recif-porte.exe";

/// Une valeur telle que le registre la garde : son genre et ses octets, même mal formés.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brut {
    pub genre: u32,
    pub octets: Vec<u8>,
}

impl Brut {
    pub fn texte(texte: impl AsRef<OsStr>) -> Self {
        let unites = texte.as_ref().encode_wide().chain(once(0));
        Self {
            genre: REG_SZ.0,
            octets: unites.flat_map(u16::to_le_bytes).collect(),
        }
    }

    pub(crate) fn nombre(nombre: u32) -> Self {
        Self {
            genre: REG_DWORD.0,
            octets: nombre.to_le_bytes().to_vec(),
        }
    }

    pub(crate) fn en_nombre(&self) -> Option<u32> {
        let octets = self.octets.as_slice().try_into().ok()?;
        (self.genre == REG_DWORD.0).then(|| u32::from_le_bytes(octets))
    }

    pub(crate) fn en_texte(&self) -> Option<String> {
        if self.genre != REG_SZ.0 && self.genre != REG_EXPAND_SZ.0 {
            return None;
        }
        let (paires, _) = self.octets.as_chunks();
        let unites = paires.iter().map(|paire| u16::from_le_bytes(*paire));
        let unites: Vec<u16> = unites.take_while(|&unite| unite != 0).collect();
        Some(String::from_utf16_lossy(&unites))
    }

    /// Notre marque : une commande, ou une icône, dont le programme est une porte, où qu'elle soit. Une porte
    /// déplacée se reconnaît encore.
    pub(crate) fn vise_la_porte(&self) -> bool {
        self.vise(PORTE)
    }

    /// Vrai si le programme de cette commande, ou de cette icône, a ce nom, où qu'il soit.
    pub(crate) fn vise(&self, voulu: &str) -> bool {
        let Some(texte) = self.en_texte() else {
            return false;
        };
        let programme = match texte.strip_prefix('"') {
            Some(suite) => suite.split('"').next().unwrap_or_default(),
            // Une icône : « programme,rang ».
            None => {
                let seul = texte.rsplit_once(',').map_or(&*texte, |(avant, _)| avant);
                // Une commande sans guillemets : le programme finit au premier « .exe ».
                let fin = seul.to_ascii_lowercase().find(".exe ");
                fin.map_or(seul, |ici| &seul[..ici + ".exe".len()])
            }
        };
        let nom = Path::new(programme).file_name();
        nom.is_some_and(|nom| nom.eq_ignore_ascii_case(voulu))
    }
}

/// Une valeur d'une clé, par son chemin sous les classes de l'utilisateur ; sans nom, celle par défaut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Valeur {
    pub cle: String,
    pub nom: String,
}

impl Valeur {
    pub fn nouvelle(cle: &str, nom: &str) -> Self {
        Self {
            cle: cle.into(),
            nom: nom.into(),
        }
    }

    /// Le registre ignore la casse.
    pub(crate) fn est(&self, autre: &Valeur) -> bool {
        meme_nom(&self.cle, &autre.cle) && meme_nom(&self.nom, &autre.nom)
    }
}

/// Une clé que Récif écrit, et ce qu'il y met, dans l'ordre d'écriture ; le retour les défait dans l'ordre inverse.
///
/// Si la commande (la valeur par défaut) vise la porte, les autres valeurs n'ont de sens qu'avec elle : la commande
/// changée par un autre, elles sont à lui aussi. Elle s'écrit donc la première.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cle {
    pub chemin: String,
    pub valeurs: Vec<(&'static str, Brut)>,
    /// Ce qu'une version passée de Récif y mettait : à nous encore, même sans la sauvegarde.
    pub anciennes: Vec<(&'static str, Brut)>,
}

impl Cle {
    /// Son chemin et ceux des clés qui la portent, de la plus profonde à la première.
    pub(crate) fn niveaux(&self) -> impl Iterator<Item = &str> {
        successors(Some(&*self.chemin), |cle| {
            cle.rsplit_once('\\').map(|(mere, _)| mere)
        })
    }
}

/// Deux noms que nous écrivons, donc sans accent.
pub(crate) fn meme_nom(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_texte_se_garde_en_utf_16_termine_par_zero() {
        let brut = Brut::texte("é");
        assert_eq!((brut.genre, &*brut.octets), (1, &[0xE9, 0, 0, 0][..]));
        assert_eq!(Brut::nombre(4).en_nombre(), Some(4));
        assert_eq!(brut.en_nombre(), None);
    }

    #[test]
    fn la_marque_est_le_programme_vise() {
        for a_nous in [
            r#""C:\a b\recif-porte.exe" --claude "%V""#,
            r#""D:\ailleurs\RECIF-PORTE.EXE" "%1""#,
            r"C:\a, b\recif-porte.exe,0",
            // Écrite à la main, sans guillemets.
            r"C:\a b\Recif-Porte.exe --fond",
        ] {
            assert!(Brut::texte(a_nous).vise_la_porte(), "{a_nous}");
        }
        for a_un_autre in [
            "",
            "Ouvrir dans Claude Code",
            r#""C:\recif-porte.exe\autre.exe" "%V""#,
            r#""C:\autre.exe" "C:\recif-porte.exe""#,
            r"C:\autre-recif-porte.exe,0",
            r"C:\autre.exe C:\recif-porte.exe",
        ] {
            assert!(!Brut::texte(a_un_autre).vise_la_porte(), "{a_un_autre}");
        }
        let binaire = Brut {
            genre: 3,
            ..Brut::texte(r"C:\recif-porte.exe")
        };
        assert!(!binaire.vise_la_porte());
    }
}
