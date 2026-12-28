use super::*;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use windows::Win32::UI::Shell::SHCreateMemStream;

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(0)), 0)
}

#[test]
fn lecture_bornee_et_dernier_bloc_incomplet() {
    let _com = ComSta::initialiser();
    let contenu: Vec<u8> = (0..=u8::MAX).cycle().take(100_000).collect();
    // SAFETY: COM est prêt et le tampon vit pendant toute la lecture.
    let flux = unsafe { SHCreateMemStream(Some(&contenu)) }.unwrap();
    let mut vus = Vec::new();
    let mut recueillir = |octets: &[u8]| {
        vus.extend_from_slice(octets);
        ControlFlow::Continue(())
    };
    assert_eq!(lire_flux(&flux, Some(0), &jeton(), &mut recueillir), Ok(0));
    assert_eq!(
        lire_flux(&flux, Some(1024), &jeton(), &mut recueillir),
        Ok(1024)
    );
    assert_eq!(
        lire_flux(&flux, None, &jeton(), &mut recueillir),
        Ok(98_976)
    );
    assert!(vus == contenu);
}

#[test]
fn le_destinataire_peut_arreter_la_lecture() {
    let _com = ComSta::initialiser();
    // SAFETY: le flux reçoit un contenu constant.
    let flux = unsafe { SHCreateMemStream(Some(b"fichier")) }.unwrap();
    assert_eq!(
        lire_flux(&flux, None, &jeton(), &mut |_| ControlFlow::Break(())),
        Err(Panne::Arretee)
    );
}

#[test]
fn deja_annule_sans_interroger_windows() {
    let annule = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    let chemin = CheminDistant::racine();
    assert_eq!(etat_de("Boîte", &chemin, &annule), Err(Panne::Arretee));
    assert_eq!(lister("Boîte", &chemin, &annule), Err(Panne::Arretee));
    assert_eq!(
        lire("Boîte", &chemin, None, &annule, &mut |_| panic!()),
        Err(Panne::Arretee)
    );
}

#[test]
#[ignore = "lit un dossier du serveur multimédia choisi et le début d'un fichier"]
fn dossier_reel() {
    let serveur = std::env::var("RECIF_ESSAI_MULTIMEDIA").expect("choisir le serveur");
    let dossier = std::env::var("RECIF_ESSAI_DOSSIER").expect("choisir le dossier");
    let dossier = CheminDistant::new(dossier).unwrap();
    assert!(serveurs().unwrap().contains(&serveur));
    let elements = lister(&serveur, &dossier, &jeton()).unwrap();
    eprintln!(
        "Éléments : {}, illisibles : {}, fichiers au-delà de 4 Gio : {}",
        elements.len(),
        elements
            .iter()
            .filter(|e| e.etat.genre == Genre::Illisible)
            .count(),
        elements
            .iter()
            .filter(|e| e.etat.taille > u64::from(u32::MAX))
            .count()
    );
    let choisi = elements
        .iter()
        .filter(|e| e.etat.genre == Genre::Fichier)
        .max_by_key(|e| e.etat.taille)
        .expect("aucun fichier");
    let mut total = 0;
    let chemin = dossier.joindre(&choisi.nom);
    assert_eq!(etat_de(&serveur, &chemin, &jeton()).unwrap(), choisi.etat);
    let lus = lire(&serveur, &chemin, Some(1024), &jeton(), &mut |octets| {
        total += octets.len() as u64;
        ControlFlow::Continue(())
    })
    .unwrap();
    eprintln!("Octets lus : {lus}");
    assert!(lus > 0 && lus == total && lus == choisi.etat.taille.min(1024));
}
