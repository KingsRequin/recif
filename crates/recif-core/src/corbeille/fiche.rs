//! Les octets d'une fiche `$I…`. Microsoft ne documente pas ce format, stable depuis Windows 10 :
//! version à l'octet 0, taille à 8, date de suppression (`FILETIME`, UTC) à 16 ; puis, en version 2, la
//! longueur du chemin à 24 et le chemin à 28 ; en version 1 (Windows Vista à 8.1), 260 unités à 24.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use crate::entree::{filetime_de_ms, millisecondes_unix};

/// Ce qu'une fiche dit de l'élément jeté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fiche {
    /// Le chemin d'où il vient, ses unités UTF-16 gardées.
    pub origine: PathBuf,
    /// Quand il a été jeté, en millisecondes Unix UTC.
    pub supprime_ms: i64,
    /// Sa taille en octets ; pour un dossier, celle de tout ce qu'il contient.
    pub taille: u64,
}

/// Pourquoi une fiche ne se lit pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defaut {
    /// Une version que Récif ne connaît pas : le shell saura peut-être la lire.
    VersionInconnue,
    /// Vide, coupée ou incohérente ; peut-être en train de s'écrire.
    Abimee,
}

impl Fiche {
    /// Ce qu'aucune fiche ne dépasse, en octets : l'en-tête et le plus long chemin de Windows.
    pub const TAILLE_MAX: usize = 28 + 2 * 32_768;

    /// Lit les octets d'une fiche. Le chemin doit finir par son zéro dans la place annoncée : une
    /// longueur trop courte donnerait une autre origine, où une restauration irait.
    pub fn lire(octets: &[u8]) -> Result<Self, Defaut> {
        let chemin = match nombre(octets, 0)? {
            1 => octets.get(24..24 + 2 * 260),
            2 => {
                let longueur = octets.get(24..28).and_then(|o| o.try_into().ok());
                let unites = u32::from_le_bytes(longueur.ok_or(Defaut::Abimee)?) as usize;
                octets.get(28..).and_then(|suite| suite.get(..2 * unites))
            }
            _ => return Err(Defaut::VersionInconnue),
        };
        let (unites, _) = chemin.ok_or(Defaut::Abimee)?.as_chunks::<2>();
        let mut unites: Vec<u16> = unites.iter().map(|&u| u16::from_le_bytes(u)).collect();
        let fin = unites.iter().position(|&u| u == 0);
        unites.truncate(fin.filter(|&fin| fin > 0).ok_or(Defaut::Abimee)?);
        Ok(Self {
            origine: OsString::from_wide(&unites).into(),
            supprime_ms: millisecondes_unix(nombre(octets, 16)?),
            taille: nombre(octets, 8)?,
        })
    }

    /// Les octets de cette fiche, comme les écrit Windows (version 2) : de quoi fabriquer une fausse
    /// corbeille.
    pub fn octets(&self) -> Vec<u8> {
        let origine = self.origine.as_os_str().encode_wide();
        let unites: Vec<u16> = origine.chain([0]).collect();
        let en_tete = [2, self.taille, filetime_de_ms(self.supprime_ms)];
        let mut octets: Vec<u8> = en_tete.iter().flat_map(|n| n.to_le_bytes()).collect();
        octets.extend((unites.len() as u32).to_le_bytes());
        octets.extend(unites.iter().flat_map(|u| u.to_le_bytes()));
        octets
    }
}

/// Le nombre de huit octets à la place `debut`.
fn nombre(octets: &[u8], debut: usize) -> Result<u64, Defaut> {
    let lus = octets.get(debut..debut + 8).and_then(|o| o.try_into().ok());
    lus.map(u64::from_le_bytes).ok_or(Defaut::Abimee)
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use essais_par_regles::prelude::*;

    use super::*;

    /// Le 25 décembre 2026 à midi, UTC, en `FILETIME` et en millisecondes Unix.
    const NOEL: (u64, i64) = (134_426_736_000_000_000, 1_798_200_000_000);

    fn en_tete(version: u64, taille: u64) -> Vec<u8> {
        [version, taille, NOEL.0]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect()
    }

    fn v2(origine: &Path, taille: u64) -> Vec<u8> {
        let unites: Vec<u16> = origine.as_os_str().encode_wide().chain([0]).collect();
        let mut octets = en_tete(2, taille);
        octets.extend((unites.len() as u32).to_le_bytes());
        octets.extend(unites.iter().flat_map(|u| u.to_le_bytes()));
        octets
    }

    fn v1(origine: &Path, taille: u64) -> Vec<u8> {
        let mut unites: Vec<u16> = origine.as_os_str().encode_wide().collect();
        unites.resize(260, 0);
        let mut octets = en_tete(1, taille);
        octets.extend(unites.iter().flat_map(|u| u.to_le_bytes()));
        octets
    }

    fn attendue(origine: &Path, taille: u64) -> Result<Fiche, Defaut> {
        Ok(Fiche {
            origine: origine.to_path_buf(),
            supprime_ms: NOEL.1,
            taille,
        })
    }

    /// Un chemin dont un nom porte une demi-paire UTF-16.
    fn casse() -> PathBuf {
        Path::new(r"C:\t").join(OsString::from_wide(&[0x61, 0xD800, 0x2E, 0x74]))
    }

    #[test]
    fn les_deux_versions_disent_l_origine_la_taille_et_la_date() {
        let gros = 5 * 1024 * 1024 * 1024;
        for origine in [PathBuf::from(r"D:\Été\plage.jpg"), casse()] {
            // Celle que Récif fabrique est celle de Windows, à l'octet près.
            let fabriquee = attendue(&origine, gros).unwrap().octets();
            assert_eq!(fabriquee, v2(&origine, gros));
            assert_eq!(Fiche::lire(&v2(&origine, gros)), attendue(&origine, gros));
            assert_eq!(Fiche::lire(&v1(&origine, 0)), attendue(&origine, 0));
        }
        // Un chemin plus long que l'ancienne limite.
        let long = Path::new(r"C:\")
            .join("a".repeat(200))
            .join("b".repeat(200));
        assert_eq!(Fiche::lire(&v2(&long, 1)), attendue(&long, 1));
    }

    #[test]
    fn coupee_a_n_importe_quel_octet_une_fiche_est_abimee() {
        for entiere in [v2(&casse(), 7), v1(&casse(), 7)] {
            assert!(Fiche::lire(&entiere).is_ok());
            for fin in 0..entiere.len() {
                assert_eq!(
                    Fiche::lire(&entiere[..fin]),
                    Err(Defaut::Abimee),
                    "coupée à {fin}"
                );
            }
        }
    }

    #[test]
    fn une_longueur_menteuse_ne_donne_jamais_un_chemin_coupe() {
        let origine = PathBuf::from(r"C:\a\b.txt");
        let juste = origine.as_os_str().len() as u32 + 1;
        let avec = |longueur: u32| {
            let mut octets = v2(&origine, 7);
            octets[24..28].copy_from_slice(&longueur.to_le_bytes());
            Fiche::lire(&octets)
        };
        // Trop courte : le chemin s'arrêterait avant sa fin, et une restauration irait ailleurs.
        for longueur in 0..juste {
            assert_eq!(avec(longueur), Err(Defaut::Abimee), "{longueur}");
        }
        assert_eq!(avec(juste), attendue(&origine, 7));
        // Trop longue : la fiche n'a pas tout ce qu'elle annonce.
        for longueur in [juste + 1, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
            assert_eq!(avec(longueur), Err(Defaut::Abimee), "{longueur}");
        }
    }

    #[test]
    fn une_version_inconnue_se_distingue_d_une_fiche_abimee() {
        let mut octets = v2(Path::new(r"C:\a"), 7);
        for version in [0u64, 3, u64::MAX] {
            octets[..8].copy_from_slice(&version.to_le_bytes());
            assert_eq!(Fiche::lire(&octets), Err(Defaut::VersionInconnue));
        }
        // Sans origine, il n'y a rien à montrer.
        assert_eq!(Fiche::lire(&v2(Path::new(""), 7)), Err(Defaut::Abimee));
        assert_eq!(Fiche::lire(&v1(Path::new(""), 7)), Err(Defaut::Abimee));
    }

    proptest::proptest! {
        #![proptest_config(reglages(512))]

        /// N'importe quels octets, sous une version et une longueur plausibles : une réponse, jamais une
        /// panique, et jamais une origine vide.
        #[test]
        fn aucun_octet_ne_fait_paniquer(
            version in 0u8..4,
            longueur in 0u32..400,
            mut octets in vec(prop_oneof![Just(0), any::<u8>()], 0..700),
        ) {
            if let Some(debut) = octets.get_mut(..8) {
                debut.copy_from_slice(&u64::from(version).to_le_bytes());
            }
            if let Some(place) = octets.get_mut(24..28) {
                place.copy_from_slice(&longueur.to_le_bytes());
            }
            if let Ok(fiche) = Fiche::lire(&octets) {
                prop_assert!(!fiche.origine.as_os_str().is_empty());
            }
        }
    }
}
