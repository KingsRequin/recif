//! Ce qui dit, au moment de Ctrl+Z, qu'un élément apparu est encore tel que l'opération l'a laissé.

use std::ffi::OsStr;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use recif_core::annulation::Inverse;
use recif_core::chemin::chemin_exact;

use super::Demande;
use crate::surveillance::Temoin;

/// Un élément et tout ce qu'il contient : les noms, les tailles et les dates. Aucun fichier ne s'ouvre, sauf l'élément lui-même.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Empreinte {
    temoin: Temoin,
    contenu: Somme,
}

/// Ce que contient un élément : les noms, les tailles et les dates. Elle ne dépend pas d'où il est.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Somme(u64);

impl Somme {
    /// `None` si tout ne se lit pas, ou dès que `arret` le demande. Lit le disque.
    pub fn de(chemin: &Path, arret: &dyn Fn() -> bool) -> Option<Self> {
        contenu(&chemin_exact(chemin), arret).map(Self)
    }
}

impl Empreinte {
    /// Celle de `chemin` ; `None` s'il n'est plus là ou ne se lit pas en entier. Lit le disque.
    pub fn de(chemin: &Path) -> Option<Self> {
        Self::posee(chemin, Somme::de(chemin, &|| false)?)
    }

    /// Celle de l'élément qui vient d'arriver en `chemin`, et dont le contenu était `contenu` juste avant.
    pub fn posee(chemin: &Path, contenu: Somme) -> Option<Self> {
        let temoin = Temoin::de(&chemin_exact(chemin))?;
        Some(Self { temoin, contenu })
    }
}

/// Une somme, pour que l'ordre du disque ne compte pas.
fn contenu(chemin: &Path, arret: &dyn Fn() -> bool) -> Option<u64> {
    let vu = fs::symlink_metadata(chemin).ok()?;
    let mut somme = resumer(OsStr::new(""), &vu);
    let mut a_voir: Vec<PathBuf> = Vec::new();
    if vu.is_dir() {
        a_voir.push(chemin.to_owned());
    }
    while let Some(dossier) = a_voir.pop() {
        for entree in fs::read_dir(&dossier).ok()? {
            let entree = entree.ok()?;
            if arret() {
                return None;
            }
            let vu = entree.metadata().ok()?;
            let trouve = entree.path();
            let relatif = trouve.strip_prefix(chemin).ok()?;
            somme = somme.wrapping_add(resumer(relatif.as_os_str(), &vu));
            if vu.is_dir() {
                a_voir.push(trouve);
            }
        }
    }
    Some(somme)
}

fn resumer(nom: &OsStr, vu: &fs::Metadata) -> u64 {
    let mut resume = DefaultHasher::new();
    nom.hash(&mut resume);
    // La date d'un dossier change dès qu'on touche à ce qu'il contient, que les autres noms disent déjà.
    let de_fichier = (!vu.is_dir()).then(|| (vu.file_size(), vu.last_write_time()));
    de_fichier.hash(&mut resume);
    resume.finish()
}

/// `demande`, sans ce qui a changé depuis son empreinte, ou n'en a pas : cela reste où c'est. Seul l'inverse d'une copie en a.
pub(super) fn ecarter_les_modifies(
    mut demande: Demande,
    empreintes: &[(PathBuf, Option<Empreinte>)],
) -> (Demande, Vec<PathBuf>) {
    let mut modifies = Vec::new();
    if let Demande::Inverse(Inverse::Corbeille(cibles)) = &mut demande {
        cibles.retain(|cible| {
            let attendue = empreintes.iter().find(|(chemin, _)| chemin == cible);
            // Ce qui n'est plus là n'a pas changé : le moteur dira qu'il manque.
            let change = attendue.is_some_and(|(_, attendue)| {
                fs::symlink_metadata(chemin_exact(cible)).is_ok()
                    && (attendue.is_none() || Empreinte::de(cible) != *attendue)
            });
            if change {
                modifies.push(cible.clone());
            }
            !change
        });
    }
    (demande, modifies)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

    #[test]
    fn tout_changement_se_voit() {
        let dossier = tempfile::tempdir().unwrap();
        let racine = dossier.path().join("d");
        let fichier = racine.join(r"a\b.txt");
        fs::create_dir_all(fichier.parent().unwrap()).unwrap();
        fs::write(&fichier, "un").unwrap();
        let avant = Empreinte::de(&racine).unwrap();
        assert_eq!(Empreinte::de(&racine), Some(avant.clone()));

        let ajoute = racine.join("neuf.txt");
        fs::write(&ajoute, "").unwrap();
        assert_ne!(Empreinte::de(&racine), Some(avant.clone()), "ajouté");
        fs::remove_file(&ajoute).unwrap();
        assert_eq!(Empreinte::de(&racine), Some(avant.clone()), "revenu");

        let ouvert = fs::File::options().write(true).open(&fichier).unwrap();
        let date = SystemTime::now() + Duration::from_secs(60);
        ouvert.set_modified(date).unwrap();
        assert_ne!(Empreinte::de(&racine), Some(avant), "modifié");
        assert_eq!(Empreinte::de(&dossier.path().join("absent")), None);
    }

    /// Un dossier de 100 000 fichiers ne retient pas l'arrêt.
    #[test]
    fn une_somme_s_arrete_en_route() {
        let dossier = tempfile::tempdir().unwrap();
        for i in 0..10 {
            fs::write(dossier.path().join(format!("{i}.txt")), "").unwrap();
        }
        let vus = std::cell::Cell::new(0);
        let arret = || {
            vus.set(vus.get() + 1);
            vus.get() == 3
        };
        assert_eq!(Somme::de(dossier.path(), &arret), None);
        assert_eq!(vus.get(), 3);
    }

    fn ecartes(cible: &Path, empreinte: Option<Empreinte>) -> usize {
        let demande = Demande::Inverse(Inverse::Corbeille(vec![cible.to_owned()]));
        ecarter_les_modifies(demande, &[(cible.to_owned(), empreinte)])
            .1
            .len()
    }

    /// Ce qu'un autre programme change entre la mise en place et la lecture de l'empreinte compte comme un changement.
    #[test]
    fn un_changement_juste_apres_la_mise_en_place_se_voit() {
        let dossier = tempfile::tempdir().unwrap();
        let (avant, apres) = (dossier.path().join("avant"), dossier.path().join("après"));
        fs::create_dir(&avant).unwrap();
        fs::write(avant.join("a.txt"), "un").unwrap();
        let somme = Somme::de(&avant, &|| false).unwrap();
        fs::rename(&avant, &apres).unwrap();
        assert_eq!(ecartes(&apres, Empreinte::posee(&apres, somme.clone())), 0);
        fs::write(apres.join("b.txt"), "").unwrap();
        assert_eq!(ecartes(&apres, Empreinte::posee(&apres, somme)), 1);
    }

    #[test]
    fn sans_empreinte_l_arrivee_reste() {
        let dossier = tempfile::tempdir().unwrap();
        assert_eq!(ecartes(dossier.path(), None), 1);
        assert_eq!(ecartes(&dossier.path().join("absent"), None), 0);
    }

    /// « d. » n'est pas « d ».
    #[test]
    fn un_nom_fini_par_un_point_a_sa_propre_empreinte() {
        let dossier = tempfile::tempdir().unwrap();
        let simple = dossier.path().join("d");
        fs::create_dir(&simple).unwrap();
        fs::write(simple.join("a.txt"), "un").unwrap();
        let pointe = PathBuf::from(format!("{}.", simple.display()));
        let exact = PathBuf::from(format!(r"\\?\{}", pointe.display()));
        fs::create_dir(&exact).unwrap();
        let vue = Empreinte::de(&pointe);
        let vraie = Empreinte::de(&exact);
        fs::remove_dir(&exact).unwrap();
        assert!(vraie.is_some());
        assert_eq!(vue, vraie);
    }
}
