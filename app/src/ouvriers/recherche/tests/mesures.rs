//! Ce que l'ouvrier ajoute au temps d'Everything, sur deux étages pleins qui répondent aussitôt :
//!
//! ```text
//! cargo test -p recif --release -j 1 -- --ignored --nocapture mesure_d_une_recherche_pleine
//! ```

use super::*;

/// Une réponse pleine : des chemins de longueur ordinaire, du plus récent au plus ancien.
fn pleine() -> Vec<u8> {
    let resultats: Vec<Resultat> = (0..LIMITE)
        .map(|i| Resultat {
            drapeaux: u32::from(i % 7 == 0),
            date: 133_000_000_000_000_000 - u64::from(i) * 36_000_000_000,
            taille: i64::from(i) * 131,
            ..fichier(&format!(
                r"D:\Documents\Projets\dossier {}\config été {i}.json",
                i % 300
            ))
        })
        .collect();
    composer(LIMITE, &resultats)
}

#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_d_une_recherche_pleine() {
    let octets = pleine();
    let banc = Banc::nouveau(move |demande| Suite {
        apres: vec![(demande.numero as usize, octets.clone())],
        ..Suite::default()
    });
    for tri in [
        Tri {
            colonne: Colonne::Modifie,
            croissant: false,
            dossiers_d_abord: false,
            ..Tri::default()
        },
        Tri::default(),
    ] {
        let mut etages = [Vec::new(), Vec::new()];
        for _ in 0..9 {
            let demande = DemandeRecherche {
                tri,
                ..demande(1, "config")
            };
            banc.chercher_aussitot(&demande);
            let mut debut = Instant::now();
            for durees in &mut etages {
                assert!(matches!(banc.recue(), Trouvailles::Etage { .. }));
                durees.push(debut.elapsed());
                debut = Instant::now();
            }
        }
        for (rang, mut durees) in etages.into_iter().enumerate() {
            durees.sort();
            println!(
                "{:?}, étage {} : {:?} (médiane de 9), {:?} au plus",
                tri.colonne,
                rang + 1,
                durees[4],
                durees[8]
            );
        }
    }
}
