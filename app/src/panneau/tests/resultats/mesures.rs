//! Ce qu'une recherche prend au fil de l'interface, hors dessin :
//!
//! ```text
//! cargo test -p recif --release -j 1 -- --ignored --nocapture mesure_de_la_recherche_sur_le_fil
//! ```

use super::*;

fn entrees(nombre: usize, prefixe: &str, endroit: Endroit) -> Vec<Entree> {
    let entree = |i: usize| Entree {
        nom: format!(r"{prefixe}fichier abc été {i}.txt").into(),
        taille: i as u64 * 131,
        modifie_ms: 1_700_000_000_000 - i as i64 * 3_600_000,
        endroit,
        ..Entree::default()
    };
    (0..nombre).map(entree).collect()
}

/// La médiane et le pire de neuf passages.
fn dire(quoi: &str, mut mesurer: impl FnMut() -> Duration) {
    let mut durees: Vec<Duration> = (0..9).map(|_| mesurer()).collect();
    durees.sort();
    println!(
        "{quoi} : {:?} (médiane de 9), {:?} au plus",
        durees[4], durees[8]
    );
}

#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_de_la_recherche_sur_le_fil() {
    dire("une lettre dans un dossier de 10 000 fichiers", || {
        let mut b = banc(&[]);
        b.p.contenu
            .borrow_mut()
            .remplacer(entrees(10_000, "", Dossier));
        let debut = Instant::now();
        b.p.filtrer("a");
        debut.elapsed()
    });
    for (rang, endroit) in [Courant, Technique].into_iter().enumerate() {
        let quoi = format!("« Partout », étage {} de 10 000 résultats", rang + 1);
        dire(&quoi, || {
            let mut b = banc(&[]);
            b.p.chercher(Recherche {
                texte: "a".into(),
                portee: Portee::Partout,
                ..Recherche::default()
            });
            let demande = b.demande();
            if rang == 1 {
                let premier = entrees(10_000, r"D:\Documents\", Courant);
                demande.rendre(Courant, 10_000, premier, false);
                b.recevoir();
            }
            demande.rendre(
                endroit,
                10_000,
                entrees(10_000, r"C:\Windows\", endroit),
                rang == 1,
            );
            let debut = Instant::now();
            b.recevoir();
            debut.elapsed()
        });
    }
}
