//! Les opérations simulées du fictif : retenues jusqu'à ce qu'un test les finisse, et le bilan de
//! celles qui ont tout fait.

use std::fmt;
use std::path::{Path, PathBuf};

use recif_core::annulation::{ALaCorbeille, Faite, Inverse};
use recif_sys::operations::{Annulation, Avancee, Bilan, Demande, departs};

/// Une opération simulée retenue : sa demande, son bilan, son arrêt et son rappel.
pub(super) struct Simulee {
    pub demande: Demande,
    pub bilan: Bilan,
    pub annulation: Annulation,
    pub rappel: Box<dyn Fn(Avancee) + Send>,
}

impl Simulee {
    pub fn finir(self) {
        let bilan = if self.annulation.est_levee() {
            Bilan {
                annulee: true,
                restes: departs(&self.demande),
                ..Bilan::default()
            }
        } else {
            self.bilan
        };
        (self.rappel)(Avancee::Fin(Box::new(bilan)));
    }
}

impl fmt::Debug for Simulee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Simulee")
            .field("bilan", &self.bilan)
            .finish_non_exhaustive()
    }
}

/// Le bilan d'une opération simulée qui a tout fait, calculé depuis la demande sans toucher au
/// disque, comme le moteur de Windows le récolterait.
pub(super) fn bilan_simule(demande: &Demande) -> Bilan {
    let dans = |dossier: &Path, source: &Path| dossier.join(source.file_name().unwrap_or_default());
    let (faite, crees) = match demande {
        Demande::Copier { sources, dossier } => {
            let copies: Vec<PathBuf> = sources.iter().map(|s| dans(dossier, s)).collect();
            let crees = copies.clone();
            (
                (!copies.is_empty()).then_some(Faite::Copie { copies }),
                crees,
            )
        }
        Demande::Deplacer { sources, dossier } => deplacement(
            sources
                .iter()
                .map(|s| (s.clone(), dans(dossier, s)))
                .collect(),
        ),
        Demande::Inverse(Inverse::Deplacer(paires)) => deplacement(paires.clone()),
        Demande::Corbeille { cibles } | Demande::Inverse(Inverse::Corbeille(cibles)) => {
            let elements: Vec<ALaCorbeille> = cibles
                .iter()
                .enumerate()
                .map(|(i, cible)| ALaCorbeille {
                    origine: cible.clone(),
                    dans_la_corbeille: format!(r"C:\$Recycle.Bin\Fictif\$R{i}").into(),
                })
                .collect();
            (
                (!elements.is_empty()).then_some(Faite::Corbeille { elements }),
                Vec::new(),
            )
        }
        // Une demande distante ne se simule pas : elle va aux faux lieux.
        Demande::Supprimer { .. }
        | Demande::Distante(_)
        | Demande::Inverse(Inverse::RenommageDistant { .. }) => (None, Vec::new()),
        Demande::Renommer { chemin, nom } => {
            let apres = chemin.with_file_name(nom);
            let faite = Faite::Renommage {
                avant: chemin.clone(),
                apres: apres.clone(),
            };
            (Some(faite), vec![apres])
        }
        Demande::RenommerEnLot { paires } | Demande::Inverse(Inverse::RenommerEnLot { paires }) => {
            let crees = paires.iter().map(|(_, apres)| apres.clone()).collect();
            let faite = Faite::RenommageEnLot {
                paires: paires.clone(),
            };
            ((!paires.is_empty()).then_some(faite), crees)
        }
        Demande::Compresser { archive, .. } => (
            Some(Faite::Copie {
                copies: vec![archive.clone()],
            }),
            vec![archive.clone()],
        ),
        Demande::Extraire { archive, dossier } => {
            let arrivee = dossier.join(archive.file_stem().unwrap_or_default());
            let copies = vec![arrivee.clone()];
            (Some(Faite::Copie { copies }), vec![arrivee])
        }
        Demande::Creer { dossier, nom, .. } => {
            let chemin = dossier.join(nom);
            let faite = Faite::Creation {
                chemin: chemin.clone(),
            };
            (Some(faite), vec![chemin])
        }
        Demande::Inverse(Inverse::Restaurer(elements)) => {
            let couple = |e: &ALaCorbeille| (e.dans_la_corbeille.clone(), e.origine.clone());
            let paires: Vec<_> = elements.iter().map(couple).collect();
            let crees = paires.iter().map(|(_, arrivee)| arrivee.clone()).collect();
            let faite = (!paires.is_empty()).then_some(Faite::Restauration { paires });
            (faite, crees)
        }
    };
    Bilan {
        faite,
        crees,
        avance: !departs(demande).is_empty(),
        ..Bilan::default()
    }
}

/// La `Faite` d'un déplacement simulé, et les éléments arrivés.
fn deplacement(paires: Vec<(PathBuf, PathBuf)>) -> (Option<Faite>, Vec<PathBuf>) {
    let crees = paires.iter().map(|(_, apres)| apres.clone()).collect();
    (
        (!paires.is_empty()).then_some(Faite::Deplacement { paires }),
        crees,
    )
}
