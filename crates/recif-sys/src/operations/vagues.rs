//! L'ordre des éléments d'une demande quand l'un est dans un autre : un étage après l'autre, chacun dans sa propre
//! opération de Windows. Un dossier jeté revient avant ce qui en fut jeté plus tôt : le recréer prendrait la place du
//! vrai. À l'inverse, ce qui est dans un dossier s'efface avant lui : Windows compte tout avant d'agir, et chercherait
//! encore dans le dossier ce qui vient d'en partir (constaté sur Windows 11).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use recif_core::annulation::Inverse;
use recif_core::chemin::CleDeChemin;

use super::Demande;

#[derive(Debug, Default)]
pub(super) struct Vagues {
    /// Le rang de chaque élément de la demande, étage par étage ; jamais aucun étage. Une demande sans ordre à tenir
    /// n'en a qu'un, vide.
    pub(super) etages: Vec<Vec<usize>>,
    /// Les éléments du lot qui peuvent en contenir d'autres.
    dossiers: HashSet<CleDeChemin>,
}

impl Vagues {
    /// `est_un_dossier` lit le contenu d'un élément jeté.
    pub(super) fn de(demande: &Demande, est_un_dossier: impl Fn(&Path) -> bool) -> Self {
        match demande {
            Demande::Inverse(Inverse::Restaurer(elements)) => {
                let dossiers = elements
                    .iter()
                    .filter(|e| est_un_dossier(&e.dans_la_corbeille));
                Self::ranger(
                    elements.iter().map(|e| &e.origine),
                    dossiers.map(|e| &e.origine),
                )
            }
            Demande::Corbeille { cibles }
            | Demande::Supprimer { cibles }
            | Demande::Inverse(Inverse::Corbeille(cibles)) => {
                let mut vagues = Self::ranger(cibles.iter(), cibles.iter());
                vagues.etages.reverse();
                vagues
            }
            _ => Self::ranger([].iter(), [].iter()),
        }
    }

    fn ranger<'a>(
        chemins: impl Iterator<Item = &'a PathBuf>,
        dossiers: impl Iterator<Item = &'a PathBuf>,
    ) -> Self {
        let mut vagues = Self {
            etages: vec![Vec::new()],
            dossiers: dossiers.map(CleDeChemin::de).collect(),
        };
        // Beaucoup viennent des mêmes dossiers.
        let mut connus: HashMap<Option<&Path>, usize> = HashMap::new();
        for (rang, chemin) in chemins.enumerate() {
            let etage = connus.entry(chemin.parent());
            let etage = *etage.or_insert_with(|| vagues.au_dessus(chemin).count());
            if vagues.etages.len() <= etage {
                vagues.etages.resize_with(etage + 1, Vec::new);
            }
            vagues.etages[etage].push(rang);
        }
        vagues
    }

    /// Les dossiers du lot au-dessus de `chemin`, du plus proche au plus lointain.
    pub(super) fn au_dessus<'b>(&self, chemin: &'b Path) -> impl Iterator<Item = &'b Path> {
        let dossiers = chemin.ancestors().skip(1);
        dossiers.filter(|d| self.dossiers.contains(&CleDeChemin::de(d)))
    }
}

#[cfg(test)]
mod tests {
    use recif_core::annulation::ALaCorbeille;

    use super::*;

    #[test]
    fn chaque_dossier_avant_ce_qui_en_fut_jete_et_apres_pour_effacer() {
        let chemins = [
            r"C:\P\a\b\note.txt",
            r"C:\Pas\x.txt",
            r"C:\P\a",
            r"C:\P\seul.txt",
            r"c:\p",
            r"C:\P\a\b\autre.txt",
        ];
        let est_un_dossier = |c: &Path| c.extension().is_none();
        let restaurer = Demande::Inverse(Inverse::Restaurer(
            (chemins.iter())
                .map(|chemin| ALaCorbeille {
                    origine: chemin.into(),
                    dans_la_corbeille: chemin.into(),
                })
                .collect(),
        ));
        let etages = |demande: &Demande| Vagues::de(demande, est_un_dossier).etages;
        assert_eq!(etages(&restaurer), [vec![1, 4], vec![2, 3], vec![0, 5]]);
        // Un fichier n'est au-dessus de rien.
        assert_eq!(Vagues::de(&restaurer, |_| false).etages.len(), 1);

        let cibles: Vec<PathBuf> = chemins.iter().map(PathBuf::from).collect();
        let effacer = Demande::Inverse(Inverse::Corbeille(cibles.clone()));
        assert_eq!(etages(&effacer), [vec![0, 5], vec![2, 3], vec![1, 4]]);

        // Toujours un étage, même sans rien à ranger.
        let copier = Demande::Copier {
            sources: cibles,
            dossier: "C:".into(),
        };
        assert_eq!(etages(&copier), [Vec::<usize>::new()]);
    }
}
