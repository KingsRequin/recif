//! L'aperçu d'un jeu choisi : l'image de sa carte, entière.

use recif_core::magasins::releve::Jaquette;
use recif_ui::{ApercuUi, GenreVue};

use super::*;

/// 400 × 600, puis 460 × 215.
const DEBOUT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../outils/rendus/medias/jaquettes/phare.png"
));
const COUCHEE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../outils/rendus/medias/jaquettes/plaine.png"
));

impl Essai {
    /// La page Jeux, l'aperçu ouvert : deux jeux trouvés, dont le fichier `f\<numéro>.png` est la jaquette.
    fn a_l_apercu(jaquettes: &[(&str, &[u8])]) -> Self {
        let e = Self::neuf();
        e.ui.window().set_size(slint::PhysicalSize::new(2400, 1200));
        e.installer(&["1", "2"]);
        for (id, image) in jaquettes {
            fs::write(e.jaquette(id), image).unwrap();
        }
        for jeu in &mut e.fictif.jeux.resultat.borrow_mut().trouvaille.jeux {
            jeu.jaquette = Jaquette::Connue(Some(e.jaquette(&jeu.jeu.id)));
        }
        e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
        liaison::visibilite(e.numero, true);
        e.ui.global::<ApercuUi>().invoke_basculer();
        e.tourner();
        e
    }

    fn jaquette(&self, id: &str) -> PathBuf {
        self.banc.chemin(&format!(r"f\{id}.png"))
    }

    /// La taille de l'image que montre le média, la seule, posée à ses pixels ; `None` : son pictogramme.
    fn image_de_l_apercu(&self) -> Option<(u32, u32)> {
        let apercu = self.ui.global::<ApercuUi>();
        let genre = apercu.get_vue().genre;
        if genre == GenreVue::Dossier {
            assert_eq!(slint::Model::row_count(&apercu.get_cases()), 0);
            return None;
        }
        assert_eq!(genre, GenreVue::Programme, "une seule image");
        let cases: Vec<_> = slint::Model::iter(&apercu.get_cases()).collect();
        let [case] = &cases[..] else {
            panic!("{} cases", cases.len());
        };
        let taille = case.image.size();
        let place = (case.place_image.largeur, case.place_image.hauteur);
        assert_eq!(place, (taille.width as f32, taille.height as f32));
        Some((taille.width, taille.height))
    }
}

#[test]
fn l_apercu_d_un_jeu_montre_sa_jaquette_entiere() {
    let e = Essai::a_l_apercu(&[("1", DEBOUT), ("2", COUCHEE)]);
    e.choisir(&[0]);
    let (largeur, hauteur) = e.image_de_l_apercu().unwrap();
    assert!(
        hauteur > 300 && (largeur * 3).abs_diff(hauteur * 2) <= 3,
        "{largeur} × {hauteur}"
    );
    // Couchée, elle n'est ni rognée ni agrandie au-delà de ses pixels.
    e.choisir(&[1]);
    let (largeur, hauteur) = e.image_de_l_apercu().unwrap();
    assert!(
        (300..=460).contains(&largeur) && (largeur * 215).abs_diff(hauteur * 460) <= 460,
        "{largeur} × {hauteur}"
    );
}

/// Une image ou un PDF rangés sur la page Jeux gardent leur aperçu, et non l'image de leur carte ; un programme y
/// montre la sienne, comme un jeu.
#[test]
fn un_fichier_de_la_page_jeux_garde_son_apercu() {
    const PDF: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../outils/rendus/medias/bilan.pdf"
    ));
    let e = Essai::a_l_apercu(&[("1", DEBOUT), ("2", COUCHEE)]);
    let fichiers = [("photo.png", COUCHEE), ("bilan.pdf", PDF), ("jeu.exe", b"")];
    let elements = fichiers.map(|(nom, contenu)| {
        let chemin = e.banc.chemin(&format!(r"f\{nom}"));
        fs::write(&chemin, contenu).unwrap();
        Element::nouveau(chemin, false)
    });
    pages::changer(|p| p.ajouter(&IdPage::jeux(), elements)).unwrap();
    // Chacun a une jaquette choisie : sa carte la montre.
    for (nom, _) in fichiers {
        e.tourner();
        let rang = crate::liaison::essais::rang_de(e.numero, &e.banc.chemin(&format!(r"f\{nom}")));
        e.choisir(&[rang.unwrap()]);
        (e.fictif.boites.choix).replace([e.jaquette("1")].into());
        e.action(Action::ChoisirUneImage);
        let genre = e.ui.global::<ApercuUi>().get_vue().genre;
        let attendu = match nom {
            "photo.png" => GenreVue::Image,
            // Un essai n'a pas l'atelier des PDF : ce que dit l'aperçu d'un PDF qui ne s'ouvre pas.
            "bilan.pdf" => GenreVue::Fiche,
            _ => GenreVue::Programme,
        };
        assert_eq!(genre, attendu, "{nom}");
    }
}

/// Sans jaquette lisible, le pictogramme d'un jeu ; puis celle que F5 trouve, ou que l'utilisateur choisit, sans
/// que le choix ait changé.
#[test]
fn l_apercu_d_un_jeu_suit_son_image() {
    let e = Essai::a_l_apercu(&[]);
    e.choisir(&[0]);
    assert_eq!(e.image_de_l_apercu(), None);
    fs::write(e.jaquette("1"), DEBOUT).unwrap();
    e.touche(Key::F5);
    let (largeur, hauteur) = e.image_de_l_apercu().unwrap();
    assert!(largeur < hauteur);
    fs::write(e.jaquette("2"), COUCHEE).unwrap();
    (e.fictif.boites.choix).replace([e.jaquette("2")].into());
    e.action(Action::ChoisirUneImage);
    let (largeur, hauteur) = e.image_de_l_apercu().unwrap();
    assert!(largeur > hauteur);
    // Un autre choix n'est plus celui d'un jeu seul.
    e.choisir(&[0, 1]);
    assert_eq!(
        e.ui.global::<ApercuUi>().get_vue().genre,
        GenreVue::Plusieurs
    );
}
