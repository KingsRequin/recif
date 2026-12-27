//! L'image d'un jeu choisi, par un service d'essai.

use recif_core::pages::ImageDeJeu;
use recif_sys::images::GenreImage;
use recif_ui::GenreVue;

use super::*;
use crate::apercu::jeu::{ImagesDuJeu, PICTO};
use crate::apercu::modele::vue;
use crate::apercu::mosaique::mosaique;

fn images(possibles: Vec<ImageDeJeu>, relecture: u64) -> ImagesDuJeu {
    ImagesDuJeu {
        possibles,
        relecture,
    }
}

fn jaquette(nom: &str) -> ImageDeJeu {
    ImageDeJeu::Jaquette(nom.into())
}

impl Banc {
    fn montrer_le_jeu(&mut self, nom: &str, images: ImagesDuJeu) {
        let sujet = Sujet::Dossier(element(nom, true));
        self.apercu.montrer(sujet, Some(images), TYPE_JPEG);
    }

    /// Ce que Windows a dû dessiner depuis la dernière fois.
    fn dessines(&self) -> Vec<(String, GenreImage)> {
        let demandes = std::mem::take(&mut *self.images_demandees.lock().unwrap());
        let nom = |d: DemandeImage| (d.chemin.display().to_string(), d.genre);
        demandes.into_iter().map(nom).collect()
    }

    /// Le genre de la vue, et combien d'images elle pose.
    fn vu(&self) -> (GenreVue, usize) {
        let etat = self.apercu.etat();
        (vue(etat).genre, mosaique(etat).cases.len())
    }
}

/// Une image illisible laisse sa place à la suivante, et ne se redemande qu'à F5 ; la dernière, au pictogramme.
#[test]
fn une_image_illisible_laisse_sa_place_a_la_suivante() {
    let mut b = Banc::new(|_| Conduite::Dossier(&["a.jpg", "b.jpg"]));
    let trois = vec![
        jaquette("sans.png"),
        ImageDeJeu::Icone("sans.exe".into()),
        jaquette("jeu.png"),
    ];
    b.montrer_le_jeu("Phare", images(trois.clone(), 0));
    b.recevoir_les_images();
    let noms = |b: &Banc| -> Vec<String> { b.dessines().into_iter().map(|d| d.0).collect() };
    assert_eq!(noms(&b), ["sans.png", "sans.exe", "jeu.png"]);
    assert_eq!(
        b.vu(),
        (GenreVue::Programme, 1),
        "sans attendre son dossier"
    );
    b.montrer_le_jeu("Phare", images(trois.clone(), 0));
    assert!(noms(&b).is_empty());
    b.montrer_le_jeu("Phare", images(trois, 1));
    assert_eq!(b.vu(), (GenreVue::Programme, 1), "l'ancienne en attendant");
    b.recevoir_les_images();
    assert_eq!(noms(&b).len(), 3);

    b.montrer_le_jeu("Phare", images(vec![jaquette("sans.png")], 1));
    b.recevoir_les_images();
    b.finir_une_lecture();
    // Lu, son dossier montre sa fiche, sans les vignettes de ses images.
    assert_eq!(noms(&b), ["sans.png"]);
    assert_eq!(b.vu(), (GenreVue::Dossier, 0));
    assert_eq!(vue(b.apercu.etat()).grand_picto, Some(PICTO));
    assert!(
        b.apercu
            .etat()
            .infos
            .iter()
            .any(|info| info.libelle == "Contenu")
    );
}

#[test]
fn l_image_tardive_d_un_autre_jeu_est_jetee() {
    let mut b = Banc::retenu();
    b.montrer_le_jeu("Phare", images(vec![jaquette("a.png")], 0));
    let tardive = b.images.recv_timeout(GARDE_FOU).unwrap();
    b.montrer_le_jeu("Cimes", images(vec![jaquette("b.png")], 0));
    assert!(!b.apercu.recevoir_image(tardive));
    assert_eq!(b.vu(), (GenreVue::Programme, 0), "sa place reste vide");
    b.recevoir_les_images();
    assert_eq!(b.vu(), (GenreVue::Programme, 1));
    // Et rien d'un jeu ne reste au dossier qui le suit.
    b.montrer(&Sujet::Dossier(element("Photos", true)));
    assert_eq!(b.vu().1, 0);
}

/// Une jaquette se demande au cadre du média, une icône à sa taille ; un média plus petit la redemande, et la
/// réduit en attendant.
#[test]
fn l_image_d_un_jeu_suit_la_taille_du_media() {
    let mut b = Banc::retenu();
    b.montrer_le_jeu("Phare", images(vec![jaquette("a.png")], 0));
    b.recevoir_les_images();
    let (largeur, hauteur) = b.apercu.etat().cadre_px();
    let genre = GenreImage::Entiere { largeur, hauteur };
    assert_eq!(b.dessines(), [("a.png".to_owned(), genre)]);
    b.apercu.carte(Some(carte((272, 300))), EN_GRAND, 1.0);
    let place = mosaique(b.apercu.etat()).cases[0].place;
    let zone = b.apercu.etat().cadre().zone;
    assert!(place.x >= 0.0 && place.largeur <= zone.0 && place.hauteur <= zone.1);
    b.recevoir_les_images();
    assert_eq!(b.dessines().len(), 1);

    b.montrer_le_jeu("Cimes", images(vec![ImageDeJeu::Icone("c.exe".into())], 0));
    b.recevoir_les_images();
    assert_eq!(
        b.dessines(),
        [("c.exe".to_owned(), GenreImage::GrandeIcone)]
    );
    let m = mosaique(b.apercu.etat());
    assert_eq!((m.cases[0].place.largeur, m.cadree), (96.0, false));
}
