//! La fin d'une opération, préparée sur son propre fil : ce qui se compte par élément (les listes à dire aux fenêtres, la
//! copie pour le journal) s'y fait, et le fil de l'interface n'a plus qu'à le distribuer. Cinquante mille éléments l'y
//! tenaient plus de 50 ms.

use std::collections::HashSet;
use std::path::PathBuf;

use recif_core::annulation::{Faite, Inverse};
use recif_core::chemin::CleDeChemin;
use recif_sys::operations::{Bilan, Demande};

use super::corbeille::est_jete;
use super::depart::changes_par;
use super::suivi::faite_et_en_route;
use crate::ouvriers;

/// Au-delà, rendre leur mémoire se fait hors du fil de l'interface.
const BEAUCOUP: usize = 5_000;

/// Une opération finie.
#[derive(Debug)]
pub struct FinDOperation {
    pub bilan: Bilan,
    pub(super) effets: Effets,
}

/// Ce que la fin d'une opération change.
#[derive(Debug, Default)]
pub(super) struct Effets {
    /// Ce qui a été fait, avec ce qui reste en route ([`faite_et_en_route`]).
    pub faite: Option<Faite>,
    /// Ce qui a changé de chemin, d'où vers où.
    pub deplaces: Vec<(PathBuf, PathBuf)>,
    /// Combien d'éléments déplacés sont entièrement partis d'où ils étaient.
    pub partis: usize,
    /// Ce qui n'existe plus d'où il était.
    pub effaces: Vec<PathBuf>,
    /// Parmi eux, ce qu'un effacement définitif a sorti de la corbeille.
    pub vides: Vec<CleDeChemin>,
    /// Ce que les listes doivent relire.
    pub touches: Vec<PathBuf>,
    /// Ce qui est apparu, à choisir.
    pub crees: Vec<PathBuf>,
}

impl FinDOperation {
    /// Celle de `demande`, à préparer hors du fil de l'interface.
    pub(super) fn de(demande: &Demande, bilan: Bilan) -> Self {
        let faite = faite_et_en_route(&bilan).map(|faite| faite.into_owned());
        let partis = (faite.as_ref()).map_or_else(Vec::new, |faite| faite.partis(&bilan.restes));
        let nombre = partis.len();
        let mut deplaces: Vec<_> = partis.into_iter().cloned().collect();
        if let Some(Faite::Renommage { avant, apres }) = &faite {
            deplaces.push((avant.clone(), apres.clone()));
        }
        let effaces = effaces_par(demande, &bilan);
        let vides = match demande {
            Demande::Supprimer { .. } => {
                let jetes = effaces.iter().filter(|chemin| est_jete(chemin));
                jetes.map(CleDeChemin::de).collect()
            }
            _ => Vec::new(),
        };
        let mut touches = changes_par(demande);
        touches.extend_from_slice(&bilan.crees);
        let effets = Effets {
            faite,
            deplaces,
            partis: nombre,
            effaces,
            vides,
            touches,
            crees: bilan.crees.clone(),
        };
        Self { bilan, effets }
    }

    /// Celle d'une opération qui n'a rien tenté : rien n'a changé.
    pub(super) fn sans_rien(bilan: Bilan) -> Self {
        Self {
            bilan,
            effets: Effets::default(),
        }
    }
}

/// Ce que `demande` a effacé d'où il était, et qui n'y est plus : ses cibles, sauf celles qui restent.
fn effaces_par(demande: &Demande, bilan: &Bilan) -> Vec<PathBuf> {
    let (Demande::Corbeille { cibles }
    | Demande::Supprimer { cibles }
    | Demande::Inverse(Inverse::Corbeille(cibles))) = demande
    else {
        return Vec::new();
    };
    let restes = bilan.restes.iter().chain(&bilan.modifies);
    let restes: HashSet<_> = restes.map(CleDeChemin::de).collect();
    let partis = cibles.iter();
    let partis = partis.filter(|c| restes.is_empty() || !restes.contains(&CleDeChemin::de(c)));
    partis.cloned().collect()
}

/// Rend la mémoire de `reste`, qui parle de `nombre` éléments : à part s'il y en a beaucoup.
pub(super) fn lacher(nombre: usize, reste: impl Send + 'static) {
    if nombre > BEAUCOUP {
        // Sans fil, elle se rend ici.
        let _ = ouvriers::lancer("recif-memoire", move || drop(reste));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(chemin: &str) -> PathBuf {
        PathBuf::from(chemin)
    }

    #[test]
    fn une_suppression_dit_ce_qui_est_parti() {
        let jete = p(r"C:\$Recycle.Bin\S-1-5-21-1\$RABCDEF.txt");
        let cibles = vec![p(r"C:\a\x"), p(r"C:\a\Reste"), p(r"C:\a\change"), jete];
        let demande = Demande::Supprimer {
            cibles: cibles.clone(),
        };
        let bilan = Bilan {
            restes: vec![p(r"c:\A\reste")],
            modifies: vec![p(r"C:\a\change")],
            ..Bilan::default()
        };
        let fin = FinDOperation::de(&demande, bilan).effets;
        assert_eq!(fin.effaces, [cibles[0].clone(), cibles[3].clone()]);
        assert_eq!(fin.vides, [CleDeChemin::de(&cibles[3])]);
        assert_eq!(fin.touches, cibles);
        assert_eq!((fin.faite, fin.partis), (None, 0));
    }

    /// Mis à la corbeille, un élément qui en venait n'est pas effacé pour de bon.
    #[test]
    fn seul_un_effacement_definitif_vide_la_corbeille() {
        let demande = Demande::Corbeille {
            cibles: vec![p(r"C:\$Recycle.Bin\S-1-5-21-1\$RABCDEF.txt")],
        };
        let fin = FinDOperation::de(&demande, Bilan::default()).effets;
        assert_eq!((fin.effaces.len(), fin.vides.len()), (1, 0));
    }

    #[test]
    fn un_deplacement_dit_ce_qui_est_entierement_parti() {
        let paires = vec![(p(r"C:\a\x"), p(r"C:\b\x")), (p(r"C:\a\y"), p(r"C:\b\y"))];
        let demande = Demande::Deplacer {
            sources: vec![p(r"C:\a\x"), p(r"C:\a\y")],
            dossier: p(r"C:\b"),
        };
        let faite = Faite::Deplacement {
            paires: paires.clone(),
        };
        let bilan = Bilan {
            faite: Some(faite.clone()),
            crees: vec![p(r"C:\b\x"), p(r"C:\b\y")],
            restes: vec![p(r"C:\a\y")],
            ..Bilan::default()
        };
        let fin = FinDOperation::de(&demande, bilan.clone()).effets;
        assert_eq!((&fin.deplaces[..], fin.partis), (&paires[..1], 1));
        assert_eq!(fin.crees, bilan.crees);
        assert_eq!(fin.faite, Some(faite));
        assert!(fin.effaces.is_empty());
        for chemin in [r"C:\a\x", r"C:\a\y", r"C:\b\x", r"C:\b\y"] {
            assert!(fin.touches.contains(&p(chemin)), "{chemin}");
        }
    }

    /// `cargo test --release -p recif --bin recif preparer_la_fin -- --ignored --nocapture`.
    #[test]
    #[ignore = "mesure, à lancer à la main"]
    fn preparer_la_fin_de_cinquante_mille_elements_mesure() {
        let ou = |i| p(&format!(r"C:\Photos\Téléphone\{}\IMG_{i:08}.jpg", i % 300));
        let demande = Demande::Corbeille {
            cibles: (0..50_000).map(ou).collect(),
        };
        let debut = std::time::Instant::now();
        let fin = FinDOperation::de(&demande, Bilan::default());
        let preparer = debut.elapsed();
        assert_eq!(fin.effets.effaces.len(), 50_000);
        println!("MESURE préparer la fin, sur le fil de l'opération : {preparer:?}");
    }

    /// Un renommage fait suivre son élément, sans compter parmi les éléments partis d'un déplacement.
    #[test]
    fn un_renommage_se_suit() {
        let (avant, apres) = (p(r"C:\a\x"), p(r"C:\a\y"));
        let demande = Demande::Renommer {
            chemin: avant.clone(),
            nom: "y".into(),
        };
        let bilan = Bilan {
            faite: Some(Faite::Renommage {
                avant: avant.clone(),
                apres: apres.clone(),
            }),
            ..Bilan::default()
        };
        let fin = FinDOperation::de(&demande, bilan).effets;
        assert_eq!((fin.deplaces, fin.partis), (vec![(avant, apres)], 0));
    }
}
