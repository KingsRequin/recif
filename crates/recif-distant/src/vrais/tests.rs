//! Un vrai serveur et un vrai téléphone, à la main et en lecture seule (sauf dans `ecrire`). Rien de ce qu'il contient ne s'affiche : des nombres et des durées.

mod docker;
mod ecrire;
mod mesurer;

use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Instant;

use recif_core::distant::{CheminDistant, Genre};

use super::*;

/// `RECIF_ESSAI_SERVEUR` : un alias de `~/.ssh/config`. `RECIF_ESSAI_DOSSIER` : le dossier à lister (sans lui, `/`).
/// `RECIF_ESSAI_FICHIER` : un gros fichier à lire vers rien, trois fois.
#[test]
#[ignore = "joint un vrai serveur : à lancer à la main, avec RECIF_ESSAI_SERVEUR"]
fn un_vrai_serveur_se_lit() {
    let variable = |nom: &str| std::env::var(nom).ok();
    let nom = variable("RECIF_ESSAI_SERVEUR").expect("RECIF_ESSAI_SERVEUR");
    let alias = Alias::new(&nom).expect("un alias");
    let connus = Vrais.serveurs();
    let nomme = |s: &Serveur| s.alias == alias || s.autres.contains(&alias);
    println!("{} serveurs nommés", connus.len());
    assert!(connus.iter().any(nomme), "l'alias n'est pas nommé");

    let jeton = Jeton::new(Arc::default(), 0);
    let debut = Instant::now();
    let ici = tempfile::tempdir().unwrap();
    let essai = HoteDEssai::serveur(&nom, ici.path()).unwrap();
    let mut s = essai.ouvrir(essai.hote(), &jeton).unwrap();
    println!("session : {:?}", debut.elapsed());
    let depart = s.depart(&jeton).unwrap();
    assert_eq!(s.etat(&depart, &jeton).unwrap().genre, Genre::Dossier);
    assert_eq!(s.chemin_reel(&depart, &jeton), Ok(depart));

    let dossier = variable("RECIF_ESSAI_DOSSIER").unwrap_or_else(|| "/".into());
    let dossier = CheminDistant::new(dossier).expect("un chemin entier");
    let debut = Instant::now();
    let (mut elements, mut liens, mut casses) = (0, 0, 0);
    s.lister(&dossier, &jeton, &mut |lot| {
        elements += lot.len();
        for lien in lot.iter().filter(|e| e.etat.genre == Genre::Lien) {
            liens += 1;
            casses += usize::from(lien.cible.is_none());
        }
        ControlFlow::Continue(())
    })
    .unwrap();
    println!(
        "liste : {elements} éléments, {liens} liens dont {casses} cassés, en {:?}",
        debut.elapsed()
    );
    assert!(s.place(&dossier, &jeton).unwrap().is_some());

    let Some(fichier) = variable("RECIF_ESSAI_FICHIER") else {
        return;
    };
    let fichier = CheminDistant::new(fichier).expect("un chemin entier");
    let taille = s.etat_suivi(&fichier, &jeton).unwrap().taille;
    for _ in 0..3 {
        let debut = Instant::now();
        let lus = s.lire(&fichier, None, &jeton, &mut |_| ControlFlow::Continue(()));
        let duree = debut.elapsed().as_secs_f64();
        assert_eq!(lus, Ok(taille));
        println!(
            "lecture : {taille} octets en {duree:.2} s, {:.0} Mo/s",
            taille as f64 / duree / 1e6
        );
    }
    let debut = Instant::now();
    let arret = s.lire(&fichier, None, &jeton, &mut |_| ControlFlow::Break(()));
    assert_eq!(arret, Err(Panne::Arretee));
    println!("arrêt : {:?}", debut.elapsed());
    s.depart(&jeton).unwrap();
    println!("puis une réponse : {:?}", debut.elapsed());
}

/// Le premier téléphone prêt, par le serveur adb qui tourne déjà : sans lui, l'essai échoue et n'en démarre aucun.
/// `RECIF_ESSAI_DOSSIER` : le dossier à lister (sans lui, celui de départ). `RECIF_ESSAI_FICHIER` : un fichier à lire vers
/// rien, trois fois ; `plus-grand` prend le plus grand du dossier listé.
#[test]
#[ignore = "lit un vrai téléphone : à lancer à la main, un serveur adb tournant déjà"]
fn un_vrai_telephone_se_lit() {
    let variable = |nom: &str| std::env::var(nom).ok();
    let jeton = Jeton::new(Arc::default(), 0);
    let debut = Instant::now();
    let appareils = Vrais.telephones(false, &jeton).expect("un serveur adb");
    println!("{} appareils : {:?}", appareils.len(), debut.elapsed());
    let pret = appareils.into_iter().find(|a| a.panne.is_none());
    let hote = Hote::Telephone(pret.expect("un téléphone prêt").serie);
    let debut = Instant::now();
    let mut s = Vrais.ouvrir(&hote, &jeton).unwrap();
    println!("session : {:?}", debut.elapsed());

    let dossier = match variable("RECIF_ESSAI_DOSSIER") {
        Some(dossier) => CheminDistant::new(dossier).expect("un chemin entier"),
        None => s.depart(&jeton).unwrap(),
    };
    for _ in 0..3 {
        let debut = Instant::now();
        let (mut elements, mut premier) = (0, None);
        let fin = s.lister(&dossier, &jeton, &mut |lot| {
            premier.get_or_insert_with(|| debut.elapsed());
            elements += lot.len();
            ControlFlow::Continue(())
        });
        let duree = debut.elapsed();
        println!(
            "liste : {elements} éléments en {duree:?}, le premier lot en {premier:?} : {fin:?}"
        );
    }
    let mut vus = Vec::new();
    let _ = s.lister(&dossier, &jeton, &mut |lot| {
        vus.extend(lot);
        ControlFlow::Continue(())
    });
    let compte = |genre| vus.iter().filter(|e| e.etat.genre == genre).count();
    let genres = [
        Genre::Dossier,
        Genre::Fichier,
        Genre::Lien,
        Genre::Illisible,
    ];
    println!("{genres:?} : {:?}", genres.map(compte));

    // La casse, sans rien écrire : le même nom, ses lettres ASCII retournées.
    let (mut memes, mut absents, mut autres) = (0, 0, 0);
    for vu in vus.iter().take(20) {
        let retourne = vu
            .nom
            .octets()
            .iter()
            .map(|o| match o.is_ascii_uppercase() {
                true => o.to_ascii_lowercase(),
                false => o.to_ascii_uppercase(),
            });
        let retourne = recif_core::distant::NomDistant::new(retourne.collect::<Vec<_>>()).unwrap();
        if retourne == vu.nom || vus.iter().any(|autre| autre.nom == retourne) {
            continue;
        }
        match s.etat(&dossier.joindre(&retourne), &jeton) {
            Ok(etat) if etat == vu.etat => memes += 1,
            Err(Panne::Introuvable) => absents += 1,
            _ => autres += 1,
        }
    }
    println!("autre casse : {memes} trouvés, {absents} absents, {autres} autrement");

    let fichier = match variable("RECIF_ESSAI_FICHIER") {
        None => return,
        Some(voulu) if voulu == "plus-grand" => {
            let fichiers = vus.iter().filter(|e| e.etat.genre == Genre::Fichier);
            let grand = fichiers.max_by_key(|e| e.etat.taille).expect("un fichier");
            dossier.joindre(&grand.nom)
        }
        Some(voulu) => CheminDistant::new(voulu).expect("un chemin entier"),
    };
    let taille = s.etat_suivi(&fichier, &jeton).unwrap().taille;
    for _ in 0..3 {
        let debut = Instant::now();
        let lus = s.lire(&fichier, None, &jeton, &mut |_| ControlFlow::Continue(()));
        let duree = debut.elapsed().as_secs_f64();
        assert_eq!(lus, Ok(taille));
        let debit = taille as f64 / duree / 1e6;
        println!("lecture : {taille} octets en {duree:.2} s, {debit:.1} Mo/s");
    }
    let debut = Instant::now();
    let arret = s.lire(&fichier, None, &jeton, &mut |_| ControlFlow::Break(()));
    assert_eq!(arret, Err(Panne::Arretee));
    println!("arrêt : {:?}", debut.elapsed());
    s.etat(&dossier, &jeton).unwrap();
    println!("puis une réponse : {:?}", debut.elapsed());
}
