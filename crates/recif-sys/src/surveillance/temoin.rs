//! Ce qui dit, un moment plus tard, qu'un chemin mène encore à l'élément que l'on a choisi (R955).

use std::fs::{self, Metadata};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::HANDLE;

use super::identite::{Identite, identite, numeros_surs, ouvrir};
use crate::liste::chemin_etendu;

/// Un élément tel qu'on l'a vu. Son numéro suffit sur un disque qui n'en redonne jamais un ; ailleurs (une
/// clé USB en FAT ou en exFAT, certains partages), il peut manquer, ou passer au fichier suivant du même
/// nom : l'allure de l'élément compte aussi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Temoin {
    numero: Option<Identite>,
    allure: Option<Allure>,
}

impl Temoin {
    /// Celui de l'élément `chemin` (d'un lien, le sien) ; `None` s'il n'est pas là ou ne se lit pas. Lit le
    /// disque : jamais sur le fil de l'interface.
    pub fn de(chemin: &Path) -> Option<Self> {
        let Some(element) = ouvrir(chemin) else {
            // Tenu par un autre programme, il se lit encore dans son dossier.
            let vu = fs::symlink_metadata(chemin_etendu(chemin)).ok()?;
            return Some(Self::compose(None, false, &vu));
        };
        let numero = identite(HANDLE(element.as_raw_handle()));
        let vu = element.metadata().ok()?;
        Some(Self::compose(numero, numeros_surs(&element), &vu))
    }

    /// Celui d'un élément simulé, qui ne change pas.
    pub const fn simule() -> Self {
        Self {
            numero: Some((0, [1; 16])),
            allure: None,
        }
    }

    fn compose(numero: Option<Identite>, sur: bool, vu: &Metadata) -> Self {
        let suffit = sur && numero.is_some();
        Self {
            numero,
            allure: (!suffit).then(|| Allure::de(vu)),
        }
    }
}

/// Ce qui se voit d'un élément sans l'ouvrir.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Allure {
    dossier: bool,
    cree: u64,
    /// Sa date de modification et sa taille. Un dossier change dès qu'on touche à ce qu'il contient, même par
    /// l'opération que la suppression attendait : il s'en passe, s'il a une date de création.
    contenu: Option<(u64, u64)>,
}

impl Allure {
    fn de(vu: &Metadata) -> Self {
        let contenu = (vu.last_write_time(), vu.file_size());
        Self::nouvelle(vu.is_dir(), vu.creation_time(), contenu)
    }

    fn nouvelle(dossier: bool, cree: u64, contenu: (u64, u64)) -> Self {
        Self {
            dossier,
            cree,
            contenu: (!dossier || cree == 0).then_some(contenu),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::surveillance::identite_de;

    #[test]
    fn sur_un_disque_sur_le_numero_suffit() {
        let dossier = tempfile::tempdir().unwrap();
        let x = dossier.path().join("x");
        assert_eq!(Temoin::de(&x), None, "absent");
        fs::write(&x, "x").unwrap();
        let avant = Temoin::de(&x).unwrap();
        assert!(avant.numero.is_some() && avant.numero == identite_de(&x));
        // Un journal qui s'écrit pendant que la boîte est ouverte se supprime encore.
        fs::write(&x, "plus long").unwrap();
        assert_eq!(Temoin::de(&x), Some(avant.clone()));
        fs::remove_file(&x).unwrap();
        fs::write(&x, "x").unwrap();
        assert_ne!(Temoin::de(&x), Some(avant));
    }

    /// Le numéro de ce disque, s'il en a un, passe au fichier suivant du même nom ; Windows lui redonne même
    /// la date de création du précédent, quelques secondes durant.
    #[test]
    fn ailleurs_un_autre_fichier_du_meme_nom_se_reconnait() {
        let dossier = tempfile::tempdir().unwrap();
        let x = dossier.path().join("x");
        let date = SystemTime::now() - Duration::from_secs(1000);
        let ecrire = |contenu: &str, date| {
            let _ = fs::remove_file(&x);
            fs::write(&x, contenu).unwrap();
            let fichier = File::options().write(true).open(&x).unwrap();
            fichier.set_modified(date).unwrap();
        };
        for numero in [None, Some((7, [1; 16]))] {
            let vu = || Temoin::compose(numero, false, &fs::symlink_metadata(&x).unwrap());
            ecrire("abc", date);
            let avant = vu();
            assert_eq!(vu(), avant);
            ecrire("abcd", date);
            assert_ne!(vu(), avant, "une autre taille");
            ecrire("abc", date + Duration::from_secs(10));
            assert_ne!(vu(), avant, "une autre date");
        }
    }

    #[test]
    fn l_allure_d_un_dossier_ne_suit_pas_ce_qu_il_contient() {
        let allure = Allure::nouvelle;
        assert_eq!(allure(true, 5, (6, 0)), allure(true, 5, (7, 0)));
        assert_ne!(allure(true, 5, (6, 0)), allure(true, 8, (6, 0)));
        assert_ne!(allure(true, 5, (6, 0)), allure(false, 5, (6, 0)));
        // Sans date de création, il ne reste qu'elle.
        assert_ne!(allure(true, 0, (6, 0)), allure(true, 0, (7, 0)));
    }
}
