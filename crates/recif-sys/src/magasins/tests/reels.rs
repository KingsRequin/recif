//! Les vrais magasins de ce PC, en lecture seule. Rien d'autre que des nombres et des durées ne s'affiche.

use std::collections::BTreeMap;
use std::time::Instant;

use recif_core::magasins::Presence;
use recif_core::magasins::releve::{Jaquette, JeuTrouve, Releve};

use super::super::{chercher, declares};

/// `cargo test -p recif-sys -j 1 --release --lib -- --ignored --nocapture mesure_des_vrais_magasins`
#[test]
#[ignore = "lit les vrais magasins de ce PC : à lancer à la main"]
fn mesure_des_vrais_magasins() {
    let debut = Instant::now();
    declares::lire(&super::super::registre::RegistreDeWindows);
    println!("registre seul : {} ms", debut.elapsed().as_millis());
    for passage in 1..=5 {
        let debut = Instant::now();
        let premier = &mut |_| println!("  un disque a tardé");
        let resultat = chercher(&Releve::default(), premier);
        let duree = debut.elapsed().as_millis();
        let trouvaille = &resultat.trouvaille;
        let mut par_magasin = BTreeMap::new();
        for trouve in &trouvaille.jeux {
            *par_magasin.entry(trouve.jeu.source).or_insert(0) += 1;
        }
        let compte = |f: &dyn Fn(&JeuTrouve) -> bool| {
            trouvaille.jeux.iter().filter(|trouve| f(trouve)).count()
        };
        println!(
            "passage {passage} : {duree} ms, {} jeux {par_magasin:?}, présents {}, pas sus {}, absents {}, \
             avec jaquette {}, à mettre à jour {}, avec un programme {}, écarts {}, inconnus {}",
            trouvaille.jeux.len(),
            compte(&|t| t.presence == Presence::Presente),
            compte(&|t| t.presence == Presence::PasSue),
            trouvaille.absents.len(),
            compte(&|t| matches!(t.jaquette, Jaquette::Connue(Some(_)))),
            compte(&|t| t.jeu.a_mettre_a_jour),
            compte(&|t| t.jeu.programme.is_some()),
            resultat.ecarts.len(),
            trouvaille.inconnus.len(),
        );
        let releve = Releve::default().suivi_de(trouvaille.clone());
        println!("  un par dossier : {}", releve.jeux.len());
        if passage == 1 {
            resultat
                .ecarts
                .iter()
                .for_each(|ecart| println!("  écart, {ecart}"));
        }
    }
}
