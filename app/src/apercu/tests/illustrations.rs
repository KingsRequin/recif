//! Les vignettes et les icônes que Windows dessine pour l'aperçu (R397), par un service d'essai.

use recif_core::apercu::Plusieurs;
use recif_core::distant::{EntreeDistante, Etat as EtatDistant, NomDistant};
use recif_sys::images::GenreImage;
use recif_ui::GenreVue;

use super::*;
use crate::apercu::horloge;
use crate::apercu::modele::vue;
use crate::apercu::mosaique::{Mosaique, mosaique};

fn plusieurs(noms: &[&str]) -> Sujet {
    let premiers = noms.iter().map(|&nom| element(nom, !nom.contains('.')));
    Sujet::Plusieurs(Plusieurs {
        nombre: noms.len(),
        taille: None,
        dossiers_mesures: 0,
        familles: Vec::new(),
        premiers: premiers.collect(),
    })
}

fn programme(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Programme,
    }
}

/// Ce que Windows a dû dessiner depuis le dernier appel, dans l'ordre des noms.
fn demandees(b: &Banc) -> Vec<(String, GenreImage, u32)> {
    let mut demandes: Vec<_> = std::mem::take(&mut *b.images_demandees.lock().unwrap())
        .into_iter()
        .map(|d| {
            let nom = d.chemin.file_name().unwrap().to_string_lossy().into_owned();
            (nom, d.genre, d.taille_px)
        })
        .collect();
    demandes.sort_by(|a, b| a.0.cmp(&b.0));
    demandes
}

fn montree(b: &Banc) -> Mosaique {
    mosaique(b.apercu.etat())
}

/// La largeur des images montrées, dans l'ordre des cases ; 0 sans image.
fn largeurs(b: &Banc) -> Vec<u32> {
    let cases = montree(b).cases.into_iter();
    cases
        .map(|c| c.image.map_or(0, |(pixels, _)| pixels.taille().0))
        .collect()
}

/// Un partage éteint tiendrait un fil : ni lecture ni image pour ce qui n'est pas là, seul ou parmi d'autres.
#[test]
fn rien_ne_se_demande_pour_un_absent() {
    let mut b = Banc::retenu();
    for (nom, est_dossier) in [("a.exe", false), ("Vacances", true)] {
        let element = Element {
            present: false,
            ..element(nom, est_dossier)
        };
        let etat = "En attente";
        b.montrer(&Sujet::Absent { element, etat });
        assert!(b.apercu.attentes().is_empty() && !b.apercu.attend_des_illustrations());
    }
    let Sujet::Plusieurs(mut deux) = plusieurs(&["a.jpg", "b.jpg"]) else {
        unreachable!()
    };
    deux.premiers[0].present = false;
    b.montrer(&Sujet::Plusieurs(deux));
    b.recevoir_les_images();
    let demandees: Vec<_> = demandees(&b).into_iter().map(|d| d.0).collect();
    assert_eq!(demandees, ["b.jpg"]);

    // D'un lieu distant, rien n'a de chemin sur ce PC, même quand rien n'y manque.
    let Sujet::Plusieurs(mut distants) = plusieurs(&["a.jpg", "b.jpg"]) else {
        unreachable!()
    };
    for element in &mut distants.premiers {
        let entree = EntreeDistante {
            nom: NomDistant::new("a.jpg").unwrap(),
            etat: EtatDistant::default(),
            cible: None,
        };
        (element.chemin, element.ailleurs) = (PathBuf::new(), Some(Box::new(entree)));
    }
    b.montrer(&Sujet::Plusieurs(distants).sans_lire_les_absents(|_| None));
    b.recevoir_les_images();
    assert!(b.images_demandees.lock().unwrap().is_empty());

    // Il est là : il se lit, encore choisi.
    b.montrer(&programme("a.exe"));
    assert_eq!(b.debut().demande.chemin, chemin(&programme("a.exe")));
    assert_eq!(b.releve().len(), 1);
}

#[test]
fn un_dossier_montre_ses_premieres_images() {
    let mut b = Banc::new(|_| Conduite::Dossier(&["a.jpg", "b.jpg", "c.jpg", "d.jpg"]));
    b.montrer(&Sujet::Dossier(element("Photos", true)));
    assert!(montree(&b).cases.is_empty(), "rien avant la lecture");
    b.finir_une_lecture();
    // Leurs cadres tout de suite, vides ; puis les images.
    let m = montree(&b);
    assert!(m.cadree && m.cases.len() == 4);
    assert!(
        m.cases
            .iter()
            .all(|c| c.image.is_none() && c.picto.is_none())
    );
    b.recevoir_les_images();
    assert_eq!(largeurs(&b), [96; 4]);
    let attendue = |nom: &str| (nom.to_owned(), GenreImage::VignetteCarree, 96);
    let attendues = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].map(attendue);
    assert_eq!(demandees(&b), attendues);
    // Trois par rangée, 8 px entre elles, centrées dans les 600 px du média.
    let places: Vec<_> = montree(&b).cases.iter().map(|c| c.place).collect();
    assert_eq!(
        (places[0].x, places[1].x, places[2].x),
        (148.0, 252.0, 356.0)
    );
    assert_eq!((places[3].x, places[3].y - places[0].y), (148.0, 104.0));
    // La taille de l'arbre n'y change rien.
    b.finir_une_lecture();
    assert!(demandees(&b).is_empty());
}

#[test]
fn chaque_element_choisi_a_l_image_de_son_genre() {
    let mut b = Banc::retenu();
    b.montrer(&plusieurs(&["a.jpg", "b.exe", "c.txt", "d"]));
    b.recevoir_les_images();
    let attendues = [
        ("a.jpg".to_owned(), GenreImage::VignetteCarree, 72),
        ("b.exe".to_owned(), GenreImage::GrandeIcone, 48),
    ];
    assert_eq!(demandees(&b), attendues);
    let m = montree(&b);
    let pictos: Vec<_> = m.cases.iter().map(|c| c.picto).collect();
    assert_eq!(pictos, [None, None, Some("file-text"), Some("folder")]);
    // L'icône se centre dans sa case, à ses pixels.
    let (_, place) = m.cases[1].image.as_ref().unwrap();
    assert_eq!((place.x, place.y, place.largeur), (12.0, 12.0, 48.0));
    assert!(b.releve().is_empty(), "aucune lecture (R284)");
}

#[test]
fn etendre_le_choix_ne_redemande_que_les_nouveaux() {
    let mut b = Banc::retenu();
    b.montrer(&plusieurs(&["a.jpg", "b.jpg"]));
    b.recevoir_les_images();
    demandees(&b);
    b.montrer(&plusieurs(&["a.jpg", "aa.jpg", "b.jpg"]));
    assert_eq!(largeurs(&b), [72, 0, 72], "les autres gardent la leur");
    b.recevoir_les_images();
    assert_eq!(largeurs(&b), [72; 3]);
    assert_eq!(demandees(&b).len(), 1);
}

#[test]
fn une_autre_echelle_garde_l_image_en_attendant_la_sienne() {
    let mut b = Banc::retenu();
    b.montrer(&plusieurs(&["a.jpg", "b.jpg"]));
    b.recevoir_les_images();
    b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.5);
    assert_eq!(largeurs(&b), [72, 72]);
    b.recevoir_les_images();
    assert_eq!(largeurs(&b), [108, 108], "72 px à 1,5");
    // Une fenêtre redimensionnée où elles tiennent encore ne redemande rien.
    demandees(&b);
    b.apercu.carte(Some(carte((500, 380))), EN_GRAND, 1.5);
    assert!(!b.apercu.attend_des_illustrations() && demandees(&b).is_empty());
}

#[test]
fn dans_un_media_etroit_les_cases_se_serrent() {
    let mut b = Banc::new(|_| Conduite::Dossier(&["a.jpg"]));
    b.apercu.carte(Some(carte((272, 400))), EN_GRAND, 1.0);
    b.montrer(&Sujet::Dossier(element("Photos", true)));
    b.finir_une_lecture();
    b.recevoir_les_images();
    assert_eq!(largeurs(&b), [85], "trois et deux écarts de 8 px dans 272");
}

#[test]
fn cache_l_apercu_ne_demande_ni_ne_garde_d_image() {
    let mut b = Banc::retenu();
    b.apercu.voir(Visibilite::Ferme);
    b.montrer(&plusieurs(&["a.jpg", "b.jpg"]));
    assert!(b.apercu.attentes().is_empty() && montree(&b).cases.is_empty());
    b.apercu.voir(Visibilite::Vu);
    b.recevoir_les_images();
    assert_eq!(largeurs(&b), [72, 72]);
    b.apercu.voir(Visibilite::Ferme);
    assert!(montree(&b).cases.is_empty());
    assert_eq!(demandees(&b).len(), 2);
}

#[test]
fn une_image_de_windows_se_montre_sans_copie() {
    // L'ouvrier a rempli le tampon : l'interface montre le même.
    let mut b = Banc::retenu();
    b.montrer(&plusieurs(&["a.jpg"]));
    let prete = b.images.recv_timeout(GARDE_FOU).unwrap();
    let pixels = prete.pixels.clone();
    assert!(pixels.is_some());
    assert!(b.apercu.recevoir_image(prete));
    let montree = montree(&b).cases.remove(0).image.map(|(pixels, _)| pixels);
    assert!(montree == pixels, "un autre tampon");
}

#[test]
fn l_image_d_un_sujet_quitte_est_jetee() {
    let mut b = Banc::retenu();
    b.montrer(&plusieurs(&["a.jpg", "b.jpg"]));
    let tardive = b.images.recv_timeout(GARDE_FOU).unwrap();
    b.montrer(&plusieurs(&["c.jpg", "d.jpg"]));
    assert!(!b.apercu.recevoir_image(tardive));
    assert_eq!(largeurs(&b), [0, 0]);
}

#[test]
fn un_programme_a_sa_grande_icone_ou_sa_fiche() {
    let genre = |nom: &str| {
        let mut b = Banc::new(|_| Conduite::Programme);
        b.montrer(&programme(nom));
        b.finir_une_lecture();
        let en_attendant = vue(b.apercu.etat()).genre;
        b.recevoir_les_images();
        assert!(!montree(&b).cadree);
        (en_attendant, vue(b.apercu.etat()).genre, largeurs(&b))
    };
    let programme = GenreVue::Programme;
    assert_eq!(genre("a.exe"), (programme, programme, vec![96]));
    assert_eq!(genre("sans.exe"), (programme, GenreVue::Fiche, vec![0]));
}

/// Montre un programme dont l'image retient son fil.
fn bloquer(b: &mut Banc, nom: &str) {
    b.montrer(&programme(nom));
    b.bloquees.recv_timeout(GARDE_FOU).expect("un fil la prend");
}

#[test]
fn un_fil_bloque_laisse_venir_l_image_du_sujet_suivant() {
    let mut b = Banc::retenu();
    bloquer(&mut b, "bloque.exe");
    b.montrer(&programme("a.exe"));
    b.recevoir_les_images();
    assert_eq!(largeurs(&b), [96]);
}

#[test]
fn une_image_en_retard_laisse_voir_le_pictogramme() {
    let mut b = Banc::new(|_| Conduite::Programme);
    bloquer(&mut b, "bloque-1.exe");
    bloquer(&mut b, "bloque-2.exe");
    b.montrer(&plusieurs(&["a.jpg", "b.txt"]));
    let pictos = |b: &Banc| -> Vec<_> { montree(b).cases.iter().map(|c| c.picto).collect() };
    let debut = horloge::maintenant();
    // D'abord rien, pour qu'une image qui vient vite ne clignote pas ; puis son pictogramme, et
    // plus aucun tir.
    let delai = b.apercu.avancer_les_illustrations(debut).expect("un tir");
    assert_eq!(pictos(&b), [None, Some("file-text")]);
    assert_eq!(b.apercu.avancer_les_illustrations(debut + delai), None);
    assert_eq!(pictos(&b), [Some("image"), Some("file-text")]);
    assert!(b.apercu.attend_des_illustrations());
}

#[test]
fn l_icone_d_un_programme_en_retard_laisse_sa_fiche_puis_la_remplace() {
    let mut b = Banc::new(|_| Conduite::Programme);
    b.montrer(&programme("a.exe"));
    while b.releve().is_empty() || b.apercu.etat().lu.is_none() {
        b.finir_une_lecture();
    }
    assert_eq!(vue(b.apercu.etat()).genre, GenreVue::Programme);
    let plus_tard = horloge::maintenant() + GARDE_FOU;
    b.apercu.avancer_les_illustrations(plus_tard);
    assert_eq!(vue(b.apercu.etat()).genre, GenreVue::Fiche);
    b.recevoir_les_images();
    assert_eq!(vue(b.apercu.etat()).genre, GenreVue::Programme);
    assert_eq!(b.apercu.avancer_les_illustrations(plus_tard), None);
}
