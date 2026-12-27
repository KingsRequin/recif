//! Où se pose un son, et ce qu'il montre.

use recif_apercu::son::Etiquettes;

use super::*;
use crate::apercu::modele;
use crate::apercu::son::SonLu;

/// Un son lu, dans un média de `zone` à l'échelle `echelle`.
fn dans(nom: &str, zone: (f32, f32), echelle: f32) -> Salle {
    let mut s = Salle::nouvelle(None);
    s.b.apercu.carte(Some(carte(CADRE)), EN_GRAND, echelle);
    s.choisir_le_son(nom);
    s.b.apercu.zone(zone.0, zone.1);
    s
}

#[test]
fn le_son_se_pose_au_milieu_sur_des_pixels_entiers() {
    for echelle in [1.0, 1.5] {
        for zone in [(507.0, 601.0), (1792.0, 958.0), (350.0, 222.0)] {
            let s = dans("chanson.mp3", zone, echelle);
            let etat = s.b.apercu.etat();
            let place = etat.place_du_son().unwrap();
            let onde = place.onde.expect("assez haut");
            for p in [place.tete, onde, place.barre] {
                for c in [p.x, p.y, p.largeur, p.hauteur] {
                    let px = c * echelle;
                    assert!((px - px.round()).abs() < 1e-3, "{zone:?} : {p:?}");
                }
                assert!(p.largeur <= 800.0 && p.x + p.largeur <= zone.0);
            }
            let ecart = |bas: f32, haut: f32| ((bas - haut) * echelle).round() / echelle;
            assert_eq!(ecart(onde.y, place.tete.y), 110.0);
            assert_eq!(ecart(place.barre.y, onde.y), 72.0);
            let dessous = zone.1 - place.barre.y - place.barre.hauteur;
            assert!((dessous - place.tete.y).abs() <= 1.0, "centré");
            // L'onde a les pixels de sa place : Slint ne la redimensionne pas.
            let trace = modele::son(etat).onde.unwrap();
            assert_eq!(trace.taille.0 as f32, (onde.largeur * echelle).round());
            assert_eq!(trace.taille.1 as f32, 64.0 * echelle);
        }
    }
}

#[test]
fn un_media_bas_garde_la_pochette_et_la_piste() {
    let s = dans("chanson.mp3", (240.0, 160.0), 1.0);
    let etat = s.b.apercu.etat();
    let place = etat.place_du_son().unwrap();
    assert_eq!(place.onde, None);
    assert!(place.tete.y >= 0.0 && place.barre.y + place.barre.hauteur <= 160.0);
    let vu = modele::son(etat);
    assert_eq!((vu.onde, vu.message), (None, ""), "la barre a la piste");
}

#[test]
fn l_onde_est_plate_en_attendant_puis_dit_pourquoi_elle_manque() {
    let mut s = Salle::nouvelle(None);
    s.choisir(&son("muet.mp3"));
    let attendue = modele::son(s.b.apercu.etat());
    assert!(attendue.onde.is_some_and(|trace| trace.pics.is_none()));
    s.b.finir_une_lecture();
    let vu = modele::son(s.b.apercu.etat());
    assert_eq!(vu.onde, None);
    assert_eq!(vu.message, "Trop lourd pour la forme d'onde.");
    assert_eq!(vu.place_onde, attendue.place_onde, "rien ne bouge");
}

#[test]
fn sans_titre_le_nom_du_fichier() {
    let s = dans("chanson.mp3", (507.0, 601.0), 1.0);
    let vu = modele::son(s.b.apercu.etat());
    assert_eq!(
        (vu.titre.as_str(), vu.sous_titre.as_str()),
        ("chanson.mp3", "")
    );
    assert_eq!(vue(s.b.apercu.etat()).picto, Some("audio-lines"));
}

#[test]
fn le_sous_titre_ne_dit_que_ce_qui_est_connu() {
    let sous_titre = |artiste: Option<&str>, album: Option<&str>, annee| {
        let lues = Etiquettes {
            artiste: artiste.map(Into::into),
            album: album.map(Into::into),
            annee,
            ..Etiquettes::default()
        };
        SonLu::nouveau(lues, 0.0, Echelle::new(1.0)).sous_titre
    };
    assert_eq!(
        sous_titre(Some("Récif"), Some("Marées"), Some(2026)),
        "Récif · Marées · 2026"
    );
    assert_eq!(sous_titre(Some("Récif"), None, Some(2026)), "Récif · 2026");
    assert_eq!(sous_titre(None, None, None), "");
}

/// Un pixel de l'onde est le plus petit pas de la part lue : une heure de son ne redessine pas le
/// panneau dix fois par seconde.
#[test]
fn la_part_lue_avance_d_un_pixel_a_la_fois() {
    let mut s = Salle::ou_joue("chanson.mp3");
    let mut a = |secondes| {
        s.dit(EvenementLecteur::Position {
            secondes,
            duree: 3600.0,
        });
        barre(s.b.apercu.etat())
    };
    let depart = a(1800.1);
    assert_eq!(a(1800.9), depart);
    assert_ne!(a(1801.0).temps, depart.temps);
    assert!(a(1810.0).avance > depart.avance);
}

/// Les vraies étiquettes, et les infos de Windows (R278).
#[test]
fn chanson_et_video_sans_image_pour_de_vrai() {
    let medias = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias");
    let lire = |nom: &str| {
        let mut b = Banc::new(|_| Conduite::Vraie);
        let mut sujet = son(nom);
        if let Sujet::Fichier { element, .. } = &mut sujet {
            element.chemin = medias.join(nom);
        }
        b.montrer(&sujet);
        b.finir_une_lecture();
        b.finir_une_lecture();
        assert!(matches!(&b.apercu.etat().onde, Some(Ok(pics)) if pics.len() == 400));
        b
    };
    let b = lire("chanson.mp3");
    let vu = modele::son(b.apercu.etat());
    assert_eq!(
        (vu.titre.as_str(), vu.sous_titre.as_str()),
        ("Générique", "Récif")
    );
    let (pochette, place) = vu.pochette.unwrap();
    assert_eq!(pochette.taille(), (96, 96));
    assert_eq!((place.largeur, place.hauteur), (96.0, 96.0));
    let infos =
        |b: &Banc| -> Vec<&str> { b.apercu.etat().infos.iter().map(|i| i.libelle).collect() };
    assert_eq!(infos(&b)[..3], ["Durée", "Débit", "Type"]);
    // Une vidéo garde les siennes.
    let b = lire("pochette-seule.mp4");
    let infos = infos(&b);
    assert_eq!(infos.iter().filter(|l| **l == "Durée").count(), 1);
    assert!(infos.contains(&"Débit"), "{infos:?}");
}
