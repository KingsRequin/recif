//! La corbeille de Windows, d'après la forme des chemins : sur chaque volume, le dossier
//! `$Recycle.Bin` à sa racine, puis un dossier par utilisateur (son SID), où chaque élément jeté
//! est un contenu `$R…` accompagné de sa fiche `$I…` (l'origine, la taille et la date). La seule
//! définition de « dans la corbeille » de Récif. Logique pure : aucun accès au disque.

mod fiche;

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

pub use fiche::{Defaut, Fiche};

use crate::chemin::meme_chemin;

/// Le dossier de la corbeille, à la racine de chaque volume.
pub const DOSSIER: &str = "$Recycle.Bin";

/// Vrai si `nom` est celui du dossier de la corbeille (sans casse : `D:` l'écrit parfois
/// `$RECYCLE.BIN`).
fn est_le_dossier(nom: &OsStr) -> bool {
    meme_chemin(nom, DOSSIER)
}

/// Vrai si `relatif` est dans la corbeille de son volume : son premier dossier sous la racine
/// du volume est `$Recycle.Bin`. `relatif` part de la racine de son volume, comme le rend
/// `GetFinalPathNameByHandleW(…, VOLUME_NAME_NONE)` (`\$Recycle.Bin\S-1-5-21-…\$R0A1B2C`) :
/// seule cette écriture situe la racine d'un volume monté dans un dossier, dont le chemin avec
/// lettre (`C:\Montages\Sauvegarde\$Recycle.Bin\…`) met la corbeille plus bas que la racine de
/// `C:`. Un chemin avec son volume (`C:\…`, `\\serveur\partage\…`) n'est pas de cette écriture :
/// faux. Un dossier `$Recycle.Bin` plus bas n'est pas la corbeille (R230).
pub fn dans_la_corbeille(relatif: &Path) -> bool {
    let mut composants = relatif.components();
    composants.next() == Some(Component::RootDir)
        && matches!(composants.next(), Some(Component::Normal(nom)) if est_le_dossier(nom))
}

/// Vrai si un dossier de `chemin` a le nom de la corbeille, où qu'il soit : dans le doute, ce qui a été jeté ne
/// se nomme ni ne se retient.
pub fn passe_par_elle(chemin: &Path) -> bool {
    (chemin.components()).any(|c| matches!(c, Component::Normal(nom) if est_le_dossier(nom)))
}

/// Un élément jeté, tel que la corbeille le garde.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jete {
    /// Son contenu, le chemin de son `$R…` : le seul nom par lequel agir sur lui.
    pub contenu: PathBuf,
    /// Le chemin d'où il vient.
    pub origine: PathBuf,
    /// Quand il a été jeté, en millisecondes Unix UTC.
    pub supprime_ms: i64,
    /// Sa taille en octets ; pour un dossier, celle de tout ce qu'il contient.
    pub taille: u64,
    pub est_dossier: bool,
}

impl Jete {
    /// L'élément dont `contenu` est le `$R…`, décrit par sa fiche.
    pub fn nouveau(contenu: PathBuf, est_dossier: bool, fiche: Fiche) -> Self {
        Self {
            contenu,
            origine: fiche.origine,
            supprime_ms: fiche.supprime_ms,
            taille: fiche.taille,
            est_dossier,
        }
    }
}

/// Le nom de la fiche (`$I…`) du contenu nommé `contenu` (`$R…`) ; `None` si ce n'en est pas un.
pub fn nom_de_la_fiche(contenu: &OsStr) -> Option<OsString> {
    autre_moitie(contenu, b'R', b'I')
}

/// Le nom du contenu (`$R…`) que décrit la fiche nommée `fiche` (`$I…`) ; `None` si ce n'en est
/// pas une.
pub fn nom_du_contenu(fiche: &OsStr) -> Option<OsString> {
    autre_moitie(fiche, b'I', b'R')
}

/// `nom`, sa lettre `de` changée en `vers` ; `None` s'il n'est pas de la forme `$<de>…`. Unité par
/// unité : l'extension vient du nom d'origine, qui peut ne pas être de l'Unicode valide.
fn autre_moitie(nom: &OsStr, de: u8, vers: u8) -> Option<OsString> {
    let mut unites: Vec<u16> = nom.encode_wide().collect();
    let [dollar, lettre, _, ..] = unites.as_mut_slice() else {
        return None;
    };
    let est = |unite: u16, c: u8| u8::try_from(unite).is_ok_and(|u| u.eq_ignore_ascii_case(&c));
    if !est(*dollar, b'$') || !est(*lettre, de) {
        return None;
    }
    *lettre = vers.into();
    Some(OsString::from_wide(&unites))
}

/// La fiche `$I…` du contenu `$R…`, si `contenu` est bien un `$R…` rangé dans
/// `<volume>\$Recycle.Bin\<SID>\`. Seul le nom de ses deux dossiers compte : `contenu` est le
/// chemin avec lettre que rend le shell, où la racine d'un volume monté dans un dossier ne se
/// voit pas.
pub fn fiche_de(contenu: &Path) -> Option<PathBuf> {
    let fiche = nom_de_la_fiche(contenu.file_name()?)?;
    let sid = contenu.parent()?;
    let bac = sid.parent()?.file_name()?;
    est_le_dossier(bac).then(|| sid.join(fiche))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_corbeille_vue_depuis_la_racine_de_son_volume() {
        // L'écriture que rend `VOLUME_NAME_NONE`, aussi pour un volume monté dans un dossier.
        for chemin in [
            r"\$Recycle.Bin\S-1-5-21-1111111111-2222222222-3333333333-1001\$R4XK2Q1",
            r"\$RECYCLE.BIN\S-1-5-21-1\$RAB12CD\sous",
            r"\$recycle.bin\S-1\$R1",
            r"\$Recycle.Bin",
        ] {
            assert!(dans_la_corbeille(Path::new(chemin)), "{chemin}");
        }
        for chemin in [
            // Un dossier de ce nom plus bas, comme le chemin avec lettre d'un volume monté.
            r"\Users\moi\$Recycle.Bin\x",
            r"\Montages\Sauvegarde\$Recycle.Bin\S-1\$R1",
            r"\$Recycle.Bin.vieux\x",
            r"\Recycle.Bin\x",
            r"\",
            "",
            r"$Recycle.Bin\x",
            // Avec leur volume : une autre écriture.
            r"C:\$Recycle.Bin\S-1\$R1",
            r"\\serveur\partage\$Recycle.Bin\x",
            r"\\?\Volume{0b5c1f2e-0000-0000-0000-100000000000}\$Recycle.Bin\S-1\$R1",
        ] {
            assert!(!dans_la_corbeille(Path::new(chemin)), "{chemin}");
        }
    }

    #[test]
    fn fiche_d_un_contenu() {
        let sid = r"C:\$Recycle.Bin\S-1-5-21-1";
        assert_eq!(
            fiche_de(&Path::new(sid).join("$RHF21O0.txt")),
            Some(Path::new(sid).join("$IHF21O0.txt"))
        );
        // Un dossier mis à la corbeille n'a pas d'extension ; D: écrit le bac en majuscules.
        assert_eq!(
            fiche_de(Path::new(r"D:\$RECYCLE.BIN\S-1-5-21-1\$R07AREG")),
            Some(PathBuf::from(r"D:\$RECYCLE.BIN\S-1-5-21-1\$I07AREG"))
        );
        // Un volume monté dans un dossier : sa corbeille est sous le dossier de montage.
        assert_eq!(
            fiche_de(Path::new(
                r"C:\Montages\Sauvegarde\$Recycle.Bin\S-1\$RAB12CD"
            )),
            Some(PathBuf::from(
                r"C:\Montages\Sauvegarde\$Recycle.Bin\S-1\$IAB12CD"
            ))
        );
        // Rien d'autre n'a de fiche.
        assert_eq!(
            fiche_de(Path::new(r"C:\$Recycle.Bin\S-1-5-21-1\$IHF21O0.txt")),
            None
        );
        assert_eq!(
            fiche_de(Path::new(r"C:\Temp\S-1-5-21-1\$RHF21O0.txt")),
            None
        );
        assert_eq!(fiche_de(Path::new(r"C:\$Recycle.Bin\S-1-5-21-1\$R")), None);
        assert_eq!(fiche_de(Path::new("$RHF21O0.txt")), None);
    }

    #[test]
    fn un_contenu_et_sa_fiche_se_nomment_l_un_l_autre() {
        // L'extension garde sa demi-paire UTF-16.
        let nom = |lettre: u8| {
            let mut unites: Vec<u16> = "$xABCDEF.".encode_utf16().collect();
            unites[1] = lettre.into();
            unites.push(0xD800);
            OsString::from_wide(&unites)
        };
        assert_eq!(nom_de_la_fiche(&nom(b'R')), Some(nom(b'I')));
        assert_eq!(nom_du_contenu(&nom(b'I')), Some(nom(b'R')));
        assert_eq!(nom_du_contenu(&nom(b'R')), None);
        let sid = Path::new(r"C:\$Recycle.Bin\S-1");
        assert_eq!(fiche_de(&sid.join(nom(b'R'))), Some(sid.join(nom(b'I'))));
        for autre in ["$R", "$I", "desktop.ini", "", "$", "RABC", "é$RABC"] {
            assert_eq!(nom_de_la_fiche(OsStr::new(autre)), None, "{autre}");
            assert_eq!(nom_du_contenu(OsStr::new(autre)), None, "{autre}");
        }
    }
}
