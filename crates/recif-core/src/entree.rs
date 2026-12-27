//! Une entrée de dossier telle que la liste la manipule (données brutes, sans Windows).

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::distant::{EntreeDistante, Genre, noms};
use crate::requete::Endroit;

/// Date et heure locales (heure d'été comprise), calculées par `recif-sys`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DateLocale {
    pub annee: u16,
    pub mois: u8,
    pub jour: u8,
    pub heure: u8,
    pub minute: u8,
}

/// Écart entre l'époque Windows (1601) et l'époque Unix (1970).
const ECART_EPOQUES_MS: i64 = 11_644_473_600_000;

/// Un `FILETIME` de Windows (intervalles de 100 ns depuis 1601, UTC) en millisecondes Unix UTC.
pub fn millisecondes_unix(filetime_utc: u64) -> i64 {
    (filetime_utc / 10_000) as i64 - ECART_EPOQUES_MS
}

/// L'inverse de [`millisecondes_unix`] ; ce qui précède 1601 rend 1601.
pub fn filetime_de_ms(ms: i64) -> u64 {
    let depuis_1601 = ms.saturating_add(ECART_EPOQUES_MS).max(0);
    depuis_1601.unsigned_abs().saturating_mul(10_000)
}

/// Bits `FILE_ATTRIBUTE_*` utiles à Récif.
pub mod attr {
    pub const CACHE: u32 = 0x2;
    pub const SYSTEME: u32 = 0x4;
    pub const POINT_ANALYSE: u32 = 0x400;
    pub const DOSSIER: u32 = 0x10;
    pub const HORS_LIGNE: u32 = 0x1000;
    const RAPPEL_A_L_OUVERTURE: u32 = 0x4_0000;
    const RAPPEL_A_LA_LECTURE: u32 = 0x40_0000;

    /// Vrai si le contenu n'est pas (entier) sur le disque, mais dans le nuage ou sur une
    /// archive : le lire le ferait télécharger.
    pub fn dans_le_nuage(attributs: u32) -> bool {
        attributs & (HORS_LIGNE | RAPPEL_A_L_OUVERTURE | RAPPEL_A_LA_LECTURE) != 0
    }

    /// Un élément protégé de Windows (`desktop.ini`, `$Recycle.Bin`, les jonctions de compatibilité
    /// comme `Application Data`) : à la fois caché et système.
    pub fn est_protege(attributs: u32) -> bool {
        let masque = CACHE | SYSTEME;
        attributs & masque == masque
    }

    pub fn est_cache(attributs: u32) -> bool {
        attributs & CACHE != 0
    }

    /// Une liste montre cet élément : un caché seulement avec `voir_caches`, un protégé jamais (R828).
    pub fn est_montre(attributs: u32, voir_caches: bool) -> bool {
        !est_protege(attributs) && (voir_caches || !est_cache(attributs))
    }
}

/// D'où vient un élément de la corbeille, et quand il a été jeté.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Provenance {
    pub origine: PathBuf,
    /// En millisecondes Unix UTC, et en heure locale.
    pub supprime_ms: i64,
    pub supprime: DateLocale,
}

/// Quand un élément des Récents a servi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ouverture {
    /// Combien d'éléments ont servi depuis : l'ordre, que les heures ne disent pas quand l'horloge a reculé.
    pub depuis: usize,
    pub ouvert: DateLocale,
    /// Son disque a dit ce qu'il est : sa taille, ses attributs.
    pub lu: bool,
}

/// Un fichier ou un dossier listé.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Entree {
    /// Le nom tel que Windows le donne : ses unités UTF-16 sont gardées, même isolées. Dans une vue à
    /// plat, le chemin depuis le dossier montré (`été\plage.jpg`) : deux fichiers du même nom y sont
    /// deux éléments, et le dossier montré suivi de ce nom reste le vrai chemin.
    pub nom: OsString,
    pub est_dossier: bool,
    /// Taille en octets. Celle d'un dossier est celle de tout ce qu'il contient, quand Everything l'a
    /// dite ; 0 sinon ([`Entree::taille_connue`]).
    pub taille: u64,
    /// Dernière modification, en millisecondes Unix UTC.
    pub modifie_ms: i64,
    /// Dernière modification, en heure locale.
    pub modifie: DateLocale,
    /// Bits `FILE_ATTRIBUTE_*` (voir [`attr`]).
    pub attributs: u32,
    /// D'où elle vient : le dossier montré, ou un étage d'une recherche, que son nom ne dit pas.
    pub endroit: Endroit,
    /// Un élément de la corbeille : `nom` est alors le chemin entier de son contenu `$R…`, par lequel agir
    /// sur lui ; il se montre, se trie et se cherche sous son nom d'origine.
    pub jete: Option<Box<Provenance>>,
    /// Un élément des Récents : `nom` est alors son chemin entier.
    pub recent: Option<Box<Ouverture>>,
    /// Un élément d'un lieu distant, tel que son hôte le dit : `nom` en est alors l'écriture de
    /// [`noms::en_liste`], jamais un nom à donner à Windows.
    pub ailleurs: Option<Box<EntreeDistante>>,
}

/// D'un élément distant, sans son nom.
impl fmt::Debug for Entree {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(ailleurs) = &self.ailleurs {
            return write!(f, "Entree({ailleurs:?})");
        }
        f.debug_struct("Entree")
            .field("nom", &self.nom)
            .field("est_dossier", &self.est_dossier)
            .field("taille", &self.taille)
            .field("modifie_ms", &self.modifie_ms)
            .field("modifie", &self.modifie)
            .field("attributs", &self.attributs)
            .field("endroit", &self.endroit)
            .field("jete", &self.jete)
            .field("recent", &self.recent)
            .finish()
    }
}

impl Entree {
    /// La taille, si elle est connue : un dossier de 0 octet est un dossier que rien n'a mesuré, et des Récents se
    /// montrent sans que leur disque ait rien dit. Ailleurs, seul un vrai fichier en a une.
    pub fn taille_connue(&self) -> Option<u64> {
        let fichier_lu = !self.est_dossier
            && self.recent.as_ref().is_none_or(|recent| recent.lu)
            && (self.ailleurs.as_ref()).is_none_or(|la| la.etat.genre == Genre::Fichier);
        (fichier_lu || self.taille > 0 || self.jete.is_some()).then_some(self.taille)
    }

    /// Le nom à montrer : emprunté quand il est de l'Unicode valide, sinon chaque unité isolée
    /// devient « \u{FFFD} ». À réserver au texte de l'interface : jamais pour agir sur le fichier.
    pub fn nom_affiche(&self) -> Cow<'_, str> {
        let nom = self.nom_seul().to_string_lossy();
        match self.ailleurs {
            Some(_) => noms::lisible(nom),
            None => nom,
        }
    }

    /// Le nom sans le sous-dossier qui le précède dans une vue à plat ; d'un élément jeté, celui d'origine.
    pub fn nom_seul(&self) -> &OsStr {
        match &self.jete {
            Some(jete) => jete.origine.file_name().unwrap_or(jete.origine.as_os_str()),
            None => nom_seul(&self.nom),
        }
    }

    /// Dans une vue à plat, le chemin de son dossier depuis le dossier montré, où l'élément n'est pas
    /// directement. Un élément jeté n'en a pas : son contenu est dans la corbeille.
    pub fn sous_dossier(&self) -> Option<&OsStr> {
        sous_dossier(&self.nom).filter(|_| self.jete.is_none())
    }

    /// Le dossier d'où vient un élément jeté.
    pub fn dossier_d_origine(&self) -> Option<&Path> {
        self.jete.as_ref()?.origine.parent()
    }

    /// Ce que dit la colonne de l'emplacement, à la corbeille et dans les Récents.
    pub fn emplacement(&self) -> Option<&Path> {
        match self.recent {
            Some(_) => Path::new(&self.nom).parent(),
            None => self.dossier_d_origine(),
        }
    }

    /// Le jour qui range cet élément dans un groupe par date : dans les Récents, celui où il a servi.
    pub fn jour_du_groupe(&self) -> &DateLocale {
        (self.recent.as_ref()).map_or(&self.modifie, |recent| &recent.ouvert)
    }

    /// Le chemin où une recherche le trouve : son nom, ou d'où il vient s'il a été jeté.
    pub fn chemin_a_chercher(&self) -> Cow<'_, str> {
        let jete = self.jete.as_ref();
        jete.map_or(self.nom.as_os_str(), |jete| jete.origine.as_os_str())
            .to_string_lossy()
    }
}

/// Ce qui suit le dernier « \ » d'un nom (voir [`Entree::nom`]).
pub fn nom_seul(nom: &OsStr) -> &OsStr {
    if !a_un_sous_dossier(nom) {
        return nom;
    }
    Path::new(nom).file_name().unwrap_or(nom)
}

/// Ce qui précède le dernier « \ » d'un nom ; `None` s'il n'en a pas.
pub fn sous_dossier(nom: &OsStr) -> Option<&OsStr> {
    let dossier = Path::new(nom).parent().filter(|_| a_un_sous_dossier(nom))?;
    Some(dossier.as_os_str())
}

/// Sans découper le chemin : la plupart des noms n'en sont pas un.
fn a_un_sous_dossier(nom: &OsStr) -> bool {
    nom.as_encoded_bytes().contains(&b'\\')
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn un_element_jete_se_nomme_par_son_origine() {
        let origine = PathBuf::from(r"D:\photos\été\plage.jpg");
        let jete = Entree {
            nom: r"D:\$Recycle.Bin\S-1\$RABCDEF.jpg".into(),
            jete: Some(Box::new(Provenance {
                origine,
                ..Provenance::default()
            })),
            ..Entree::default()
        };
        assert_eq!(jete.nom_affiche(), "plage.jpg");
        assert_eq!(jete.sous_dossier(), None);
        let dossier = Path::new(r"D:\photos\été");
        assert_eq!(jete.dossier_d_origine(), Some(dossier));
        assert_eq!(jete.chemin_a_chercher(), r"D:\photos\été\plage.jpg");
    }

    #[test]
    fn nom_affiche_emprunte_un_nom_valide_et_remplace_une_unite_isolee() {
        let valide = Entree {
            nom: "été.txt".into(),
            ..Entree::default()
        };
        assert!(matches!(valide.nom_affiche(), Cow::Borrowed("été.txt")));
        let casse = Entree {
            nom: OsString::from_wide(&[0x61, 0xD800, 0x62]),
            ..Entree::default()
        };
        assert_eq!(casse.nom_affiche(), "a\u{FFFD}b");
    }

    #[test]
    fn le_nom_seul_et_le_sous_dossier() {
        let de = |nom: OsString| Entree {
            nom,
            ..Entree::default()
        };
        let seule = de("été.txt".into());
        assert_eq!(seule.nom_seul(), "été.txt");
        assert_eq!(seule.sous_dossier(), None);
        assert!(matches!(seule.nom_affiche(), Cow::Borrowed("été.txt")));
        // Un point dans le nom d'un dossier n'est pas une extension.
        let dessous = de(r"photos.2026\été\plage".into());
        assert_eq!(dessous.nom_seul(), "plage");
        assert_eq!(dessous.sous_dossier(), Some(OsStr::new(r"photos.2026\été")));
        assert_eq!(dessous.nom_affiche(), "plage");
        // Une unité isolée, d'un côté et de l'autre du dernier « \ ».
        let mut unites = vec![0xD800];
        unites.extend(r"\b".encode_utf16());
        unites.push(0xDC00);
        let casse = de(OsString::from_wide(&unites));
        assert_eq!(casse.sous_dossier(), Some(&*OsString::from_wide(&[0xD800])));
        assert_eq!(casse.nom_seul(), &*OsString::from_wide(&[0x62, 0xDC00]));
        assert_eq!(casse.nom_affiche(), "b\u{FFFD}");
    }
}
