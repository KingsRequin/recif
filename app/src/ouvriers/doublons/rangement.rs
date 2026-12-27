//! Ce qu'est devenu chaque fichier que la boîte des doublons a envoyé à la corbeille, d'après la fin de l'opération.
//! Rien n'est tenu pour parti sans preuve : ce que Windows ne dit pas se regarde sur le disque.

use std::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use recif_core::annulation::Faite;
use recif_core::chemin::CleDeChemin;
use recif_sys::liste::chemin_etendu;
use recif_sys::operations::Bilan;

use super::relecture::Partant;

/// Des fichiers, et leurs noms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compte {
    pub fichiers: usize,
    pub noms: usize,
}

impl Compte {
    fn ajouter(&mut self, partant: &Partant) {
        self.fichiers += 1;
        self.noms += partant.chemins.len();
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rangement {
    /// De chaque groupe, les rangs de ceux qui n'y sont plus.
    pub partis: Vec<(usize, Vec<usize>)>,
    /// À la corbeille, sous tous leurs noms.
    pub jetes: Compte,
    /// À la corbeille sous une partie de leurs noms seulement.
    pub a_moitie: usize,
    /// Encore là, sous un de leurs noms au moins, et aucun à la corbeille.
    pub restes: usize,
    /// Ni l'un ni l'autre.
    pub perdus: usize,
}

/// Compare ce qui devait partir au bilan. Peut toucher au disque : sur un ouvrier.
pub fn ranger(partants: &[Partant], bilan: &Bilan) -> Rangement {
    let elements = match &bilan.faite {
        Some(Faite::Corbeille { elements }) => &elements[..],
        _ => &[],
    };
    let jetes: HashSet<_> = (elements.iter())
        .map(|e| CleDeChemin::de(&e.origine))
        .collect();
    let restes: HashSet<_> = bilan.restes.iter().map(CleDeChemin::de).collect();
    // Windows peut écrire autrement le dossier qu'on lui a donné (un nom court, une jonction).
    let mut dossiers = Dossiers::default();
    let jetes_reels: LazyCell<HashSet<_>, _> = LazyCell::new(|| {
        let mut dossiers = Dossiers::default();
        let reels = elements.iter().map(|e| dossiers.cle(&e.origine));
        reels.collect()
    });
    let mut rangement = Rangement::default();
    for partant in partants {
        let (mut partis, mut encore_la) = (0, 0);
        for chemin in &partant.chemins {
            let cle = CleDeChemin::de(chemin);
            if jetes.contains(&cle) {
                partis += 1;
            } else if restes.contains(&cle) {
                encore_la += 1;
            } else if jetes_reels.contains(&dossiers.cle(chemin)) {
                partis += 1;
            } else if est_la(chemin) {
                encore_la += 1;
            }
        }
        if partis == partant.chemins.len() {
            rangement.jetes.ajouter(partant);
        } else if partis > 0 {
            rangement.a_moitie += 1;
        } else if encore_la > 0 {
            rangement.restes += 1;
        } else {
            rangement.perdus += 1;
        }
        // Un seul de ses noms parti, il n'est plus celui que la recherche a vu.
        if encore_la < partant.chemins.len() {
            match rangement.partis.last_mut() {
                Some((groupe, rangs)) if *groupe == partant.groupe => rangs.push(partant.rang),
                _ => (rangement.partis).push((partant.groupe, vec![partant.rang])),
            }
        }
    }
    rangement
}

/// Le vrai chemin des dossiers déjà demandés.
#[derive(Default)]
struct Dossiers(HashMap<PathBuf, PathBuf>);

impl Dossiers {
    /// La clé de `chemin`, qui n'est peut-être plus là, par le vrai chemin de son dossier.
    fn cle(&mut self, chemin: &Path) -> CleDeChemin {
        let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.file_name()) else {
            return CleDeChemin::de(chemin);
        };
        let reel = self.0.entry(dossier.to_path_buf()).or_insert_with(|| {
            fs::canonicalize(chemin_etendu(dossier)).unwrap_or_else(|_| dossier.to_path_buf())
        });
        CleDeChemin::de(reel.join(nom))
    }
}

/// Dans le doute, il y est.
fn est_la(chemin: &Path) -> bool {
    let lu = fs::symlink_metadata(chemin_etendu(chemin));
    !lu.is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use recif_core::annulation::ALaCorbeille;

    use super::*;

    /// Chacun de ces cas, un nom après l'autre : à la corbeille, resté, resté sans que Windows le dise, disparu.
    #[test]
    fn chaque_nom_compte_et_le_doute_garde_le_fichier() {
        let tmp = tempfile::tempdir().unwrap();
        let au = |nom: &str| tmp.path().join(nom);
        for nom in ["muet", "muet bis"] {
            fs::write(au(nom), nom).unwrap();
        }
        let partant = |groupe, rang, noms: &[&str]| Partant {
            groupe,
            rang,
            chemins: noms.iter().map(|nom| au(nom)).collect(),
        };
        let partants = [
            partant(0, 0, &["jeté", "jeté bis"]),
            partant(0, 2, &["resté"]),
            partant(0, 3, &["disparu"]),
            partant(2, 0, &["muet"]),
            partant(4, 1, &["jeté ter", "muet bis"]),
            partant(4, 2, &["jeté quater", "disparu bis"]),
        ];
        let jete = |nom: &str| ALaCorbeille {
            origine: au(nom),
            dans_la_corbeille: PathBuf::new(),
        };
        let bilan = Bilan {
            faite: Some(Faite::Corbeille {
                elements: ["jeté", "JETÉ bis", "jeté ter", "jeté quater"]
                    .map(jete)
                    .into(),
            }),
            restes: vec![au("resté")],
            ..Bilan::default()
        };
        let attendu = Rangement {
            partis: vec![(0, vec![0, 3]), (4, vec![1, 2])],
            jetes: Compte {
                fichiers: 1,
                noms: 2,
            },
            a_moitie: 2,
            restes: 2,
            perdus: 1,
        };
        assert_eq!(ranger(&partants, &bilan), attendu);
    }
}
