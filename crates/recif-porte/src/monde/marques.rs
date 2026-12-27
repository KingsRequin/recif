//! Deux sortes de marques, de petits fichiers à côté de la porte : « rendu à Windows », pour reconnaître un objet que
//! l'Explorateur nous renvoie sans que rien ne le relie à la porte d'avant, et « installation en cours », que pose
//! `scripts/install.ps1`.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use recif_sys::instance::naissance_du_processus;

use crate::passage::{Marque, empreinte};

const DEBUT: &str = "rendu-";
/// « <numéro du processus> <sa naissance, en FILETIME> ».
const INSTALLATION: &str = "installation.txt";

pub struct Marques<'a>(pub &'a Path);

impl Marques<'_> {
    pub fn lire(&self, objet: Option<&OsStr>) -> Option<Marque> {
        Marque::lire(&fs::read_to_string(self.fichier(objet)).ok()?)
    }

    pub fn ecrire(&self, objet: Option<&OsStr>, marque: Marque) -> io::Result<()> {
        self.oublier_les_vieilles(marque.heure);
        fs::write(self.fichier(objet), marque.ecrire())?;
        // Relue : une marque perdue laisserait une boucle.
        if self.lire(objet) == Some(marque) {
            Ok(())
        } else {
            Err(io::Error::other("la marque ne se relit pas"))
        }
    }

    /// Un fichier par objet : deux dossiers rendus à la fois ne s'effacent pas l'un l'autre. Son nom ne dit pas l'objet.
    fn fichier(&self, objet: Option<&OsStr>) -> PathBuf {
        self.0.join(format!("{DEBUT}{}.txt", empreinte(objet)))
    }

    fn oublier_les_vieilles(&self, maintenant: u64) {
        for fichier in fs::read_dir(self.0).into_iter().flatten().flatten() {
            if fichier.file_name().to_string_lossy().starts_with(DEBUT) {
                // Illisible, une autre porte est peut-être en train de l'écrire.
                let ecrite = fs::read_to_string(fichier.path()).unwrap_or_default();
                if Marque::lire(&ecrite).is_some_and(|marque| !marque.fraiche(maintenant)) {
                    let _ = fs::remove_file(fichier.path());
                }
            }
        }
    }

    /// Faux si l'installation qui a posé la marque est morte sans l'ôter.
    pub fn installation_en_cours(&self) -> bool {
        let ecrite = fs::read_to_string(self.0.join(INSTALLATION)).unwrap_or_default();
        let mut mots = ecrite.split_whitespace();
        let processus = mots.next().and_then(|mot| mot.parse().ok());
        let naissance = mots.next().and_then(|mot| mot.parse().ok());
        // Un numéro repris par un autre processus n'est pas l'installation.
        processus.is_some_and(|p| naissance.is_some() && naissance_du_processus(p) == naissance)
    }
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;
    use crate::passage::Passage;

    fn objet(nom: &str) -> Option<&OsStr> {
        Some(OsStr::new(nom))
    }

    fn marque(rang: usize, heure: u64) -> Marque {
        let passage = Passage {
            rang,
            ..Passage::default()
        };
        Marque { passage, heure }
    }

    #[test]
    fn chaque_objet_a_la_sienne_et_les_vieilles_s_en_vont() {
        let dossier = tempfile::tempdir().unwrap();
        let marques = Marques(dossier.path());
        let combien = || dossier.path().read_dir().unwrap().count();
        assert_eq!(marques.lire(objet(r"C:\Été")), None);
        marques.ecrire(objet(r"C:\Été"), marque(0, 1_000)).unwrap();
        marques.ecrire(objet(r"C:\b"), marque(1, 2_000)).unwrap();
        marques.ecrire(None, marque(1, 3_000)).unwrap();
        assert_eq!(marques.lire(objet(r"C:\ÉTÉ\")), Some(marque(0, 1_000)));
        assert_eq!(marques.lire(objet(r"C:\b")), Some(marque(1, 2_000)));
        assert_eq!(marques.lire(objet(r"C:\c")), None);
        assert_eq!(combien(), 3);
        marques.ecrire(None, marque(0, 100_000)).unwrap();
        assert_eq!(combien(), 1);
    }

    #[test]
    fn sans_place_la_marque_le_dit() {
        let marques = Marques(Path::new(r"C:\n'existe pas\porte"));
        assert!(marques.ecrire(None, marque(0, 0)).is_err());
    }

    #[test]
    fn une_installation_morte_ne_compte_plus() {
        let dossier = tempfile::tempdir().unwrap();
        let marques = Marques(dossier.path());
        let marque = dossier.path().join(INSTALLATION);
        assert!(!marques.installation_en_cours());
        let naissance = naissance_du_processus(process::id()).unwrap();
        fs::write(&marque, format!("{} {naissance}\r\n", process::id())).unwrap();
        assert!(marques.installation_en_cours());
        let autre = format!("{} {}", process::id(), naissance - 1);
        for morte in [
            &*autre,
            "4294967290 1",
            "",
            "x y",
            &process::id().to_string(),
        ] {
            fs::write(&marque, morte).unwrap();
            assert!(!marques.installation_en_cours(), "{morte}");
        }
    }
}
