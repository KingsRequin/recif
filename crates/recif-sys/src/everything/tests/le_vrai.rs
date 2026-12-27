//! Les essais face au vrai Everything, à lancer à la main.

use super::*;

/// `cargo test -p recif-sys -j 1 --lib -- --ignored --nocapture le_vrai_everything_apres_un_abandon` :
/// lecture seule. Une requête lente abandonnée, puis une autre, dont on lit le temps.
#[test]
#[ignore = "parle au vrai Everything : à lancer à la main"]
fn le_vrai_everything_apres_un_abandon() {
    use recif_core::requete::{Portee, Recherche, etages};

    let client = Client::new().unwrap();
    let requete = |texte: &str| {
        let recherche = Recherche {
            texte: texte.into(),
            portee: Portee::Partout,
            ..Recherche::default()
        };
        etages(&recherche, &PathBuf::new(), false)[0]
            .requete
            .clone()
    };
    let (lente, autre) = (requete("a"), requete("config"));
    let mesurer = |quoi: &str| {
        let depart = Instant::now();
        let reponse = client.chercher(&autre, TriIpc::DateDecroissante, 10_000, &|| true);
        let duree = depart.elapsed().as_secs_f64() * 1000.0;
        println!("{quoi} : total {}, {duree:.0} ms", reponse.unwrap().total);
    };
    mesurer("seule");
    for tour in 1..=5 {
        let depart = Instant::now();
        let continuer = || depart.elapsed() < Duration::from_millis(60);
        let reponse = client.chercher(&lente, TriIpc::DateDecroissante, 10_000, &continuer);
        assert_eq!(reponse, Err(Erreur::Annule));
        let rendue = depart.elapsed().as_secs_f64() * 1000.0;
        println!("tour {tour}, abandon rendu en {rendue:.0} ms");
        mesurer("  la suivante");
    }
}

/// `cargo test -p recif-sys -j 1 --lib -- --ignored --nocapture le_vrai_everything` : lecture seule, et
/// aucun nom de fichier n'est écrit.
#[test]
#[ignore = "parle au vrai Everything : à lancer à la main"]
fn le_vrai_everything() {
    use recif_core::famille::Famille;
    use recif_core::requete::{Endroit, Portee, Recherche, est_technique, etages};

    let client = Client::new().unwrap();
    assert_eq!(client.etat(), EtatEverything::Pret);
    assert_eq!(client.indexe('C'), Ok(true));
    let dossier = PathBuf::from(r"C:\");
    for (texte, portee, filtre) in [
        ("a", Portee::Partout, None),
        ("config", Portee::Partout, None),
        ("*.dll", Portee::Partout, None),
        ("coeur", Portee::Partout, None),
        (r"windows\*.exe", Portee::Partout, None),
        ("", Portee::Partout, Some(Famille::Image)),
        ("driver", Portee::Ici, None),
    ] {
        let mut recherche = Recherche {
            texte: texte.into(),
            portee,
            ..Recherche::default()
        };
        if let Some(famille) = filtre {
            recherche.filtres.basculer(famille);
        }
        for etage in etages(&recherche, &dossier, false) {
            if etage.requete.is_empty() {
                continue;
            }
            let depart = Instant::now();
            let tri = TriIpc::DateDecroissante;
            let reponse = client.chercher(&etage.requete, tri, 10_000, &|| true);
            let duree = depart.elapsed();
            let Reponse { total, trouves } = reponse.unwrap();
            println!(
                "{texte:?} {portee:?} {filtre:?} {:?} : total {total}, rendus {}, {:.0} ms",
                etage.endroit,
                trouves.len(),
                duree.as_secs_f64() * 1000.0
            );
            assert_eq!(trouves.len(), total.min(10_000) as usize);
            assert!(trouves.iter().all(|t| t.chemin.is_absolute()));
            // Son ordre peut être en retard d'une date sur ce qu'il rend (constaté pour un dossier parmi des milliers) :
            // le tri final est celui de Récif.
            let desordre = trouves
                .windows(2)
                .filter(|t| t[0].modifie_ms < t[1].modifie_ms);
            assert!(desordre.count() <= 1 + trouves.len() / 100, "{texte}");
            let technique = etage.endroit == Endroit::Technique;
            assert!(
                trouves
                    .iter()
                    .all(|t| est_technique(&t.chemin) == technique),
                "{texte}"
            );
            let motif = recif_core::texte::Motif::new(texte);
            // Ce qu'Everything trouve, Récif le reconnaît, sauf un « cour » qui a un « œ » ailleurs, que seul
            // « coeur » peut trouver.
            let ecartes = trouves.iter().filter(|t| {
                let nom = t.chemin.file_name().unwrap().to_string_lossy();
                !motif.trouve_dans(&nom, &t.chemin.to_string_lossy())
            });
            let toleres = match texte {
                "coeur" => 1 + trouves.len() / 100,
                _ => 0,
            };
            assert!(ecartes.count() <= toleres, "{texte}");
        }
    }
}
