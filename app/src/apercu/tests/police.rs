//! L'échantillon d'une police (R282) dans le pilote : dessiné à la largeur du média, refait quand
//! elle change et seulement alors, posé à ses pixels, sans zoom.

use std::sync::atomic::AtomicU64;

use recif_ui::GenreVue;

use super::*;
use crate::apercu::{lecteurs, modele};

fn police() -> Sujet {
    Sujet::Fichier {
        element: element("a.ttf", false),
        genre: Genre::Police,
    }
}

/// La largeur demandée par une lecture.
fn largeur(demande: &DemandeApercu) -> u32 {
    match demande.quoi {
        Quoi::Contenu { cadre, .. } => cadre.voulu.0,
        ref autre => panic!("{autre:?}"),
    }
}

/// Le banc d'une police déjà montrée, à l'échelle 1, dans un média de 600 px de large.
fn montree() -> Banc {
    let mut b = Banc::new(|_| Conduite::Police);
    b.montrer(&police());
    assert_eq!(largeur(&b.finir_une_lecture()), 600);
    b
}

/// Donne au média `media` pixels logiques à l'échelle `echelle`.
fn poser(b: &mut Banc, media: (u32, u32), echelle: f32) {
    b.apercu.carte(Some(carte(media)), EN_GRAND, echelle);
}

fn lire(nom: &str, octets: &[u8]) -> (Result<Lu, Echec>, Vec<Info>) {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(nom);
    std::fs::write(&chemin, octets).unwrap();
    let demande = demande(chemin, Genre::Police, super::contenu(CADRE));
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    lecteurs::lire(&demande, &jeton)
}

#[test]
fn une_police_se_lit_par_son_lecteur() {
    let (lu, infos) = lire(
        "a.ttf",
        include_bytes!("../../../polices/KingsRequin-Bold.ttf"),
    );
    let Ok(Lu::Police { masque, echelle }) = lu else {
        panic!("{lu:?}");
    };
    assert_eq!((masque.width(), echelle), (CADRE.0, 1.0));
    let info = |libelle, valeur: &str| Info::new(libelle, valeur.to_owned());
    assert_eq!(
        infos,
        [
            info("Famille", "KingsRequin"),
            info("Style", "Bold"),
            info("Version", "0.103"),
            info("Glyphes", "668"),
        ]
    );
    assert_eq!(infos.len(), lignes_au_plus(Genre::Police, false) - 4);
    // Une police du Web garde sa fiche (R282).
    let (lu, infos) = lire("a.woff2", b"wOF2rien");
    assert!(matches!(lu, Ok(Lu::Rien)), "{lu:?}");
    assert!(infos.is_empty());
}

#[test]
fn une_police_se_redessine_quand_la_largeur_change() {
    let mut b = montree();
    // Plus haut, plus bas : le même échantillon.
    poser(&mut b, (600, 700), 1.0);
    poser(&mut b, (600, 200), 1.0);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
    // Plus large : une seule lecture de plus.
    poser(&mut b, (900, 200), 1.0);
    assert_eq!(largeur(&b.finir_une_lecture()), 900);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 2);
    // Un autre écran, où la même largeur en pixels n'a pas la même échelle.
    poser(&mut b, (600, 200), 1.5);
    assert_eq!(largeur(&b.finir_une_lecture()), 900);
    assert_eq!(b.releve().len(), 3);
    // En grand, à la largeur de la vue ; revenue au panneau, à la sienne.
    b.apercu.ouvrir_en_grand();
    assert_eq!(largeur(&b.finir_une_lecture()), 2700);
    b.apercu.fermer_en_grand();
    assert_eq!(largeur(&b.finir_une_lecture()), 900);
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn une_police_en_route_ne_se_relit_pas_pour_une_autre_hauteur() {
    let mut b = Banc::new(|_| Conduite::Police);
    b.montrer(&police());
    let lecture = b.debut();
    poser(&mut b, (600, 700), 1.0);
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse), "elle se montre");
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
}

#[test]
fn l_echantillon_se_pose_a_ses_pixels_sans_zoom() {
    let mut b = montree();
    let vue = modele::vue(b.apercu.etat());
    assert_eq!(vue.genre, GenreVue::Police);
    assert!(vue.image.is_some());
    let place = |b: &Banc| {
        let place = modele::cadrage(b.apercu.etat()).place_image;
        (place.x, place.y, place.largeur, place.hauteur)
    };
    assert_eq!(place(&b), (0.0, 0.0, 600.0, 200.0));
    // En attendant d'être refait, il garde sa taille.
    poser(&mut b, (900, 400), 1.0);
    assert_eq!(place(&b), (0.0, 0.0, 600.0, 200.0));
    b.finir_une_lecture();
    poser(&mut b, (900, 400), 1.5);
    b.finir_une_lecture();
    // 1 350 × 200 pixels à l'écran.
    assert_eq!(place(&b), (0.0, 0.0, 900.0, 200.0 / 1.5));
    b.apercu.molette(5.0, (300.0, 100.0));
    assert!(b.apercu.attentes().is_empty(), "aucune région à redessiner");
    assert_eq!(modele::cadrage(b.apercu.etat()).zoom, "");
}
