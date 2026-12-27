use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::rc::Rc;

use recif_core::magasins::ProgrammeChoisi;
use recif_core::pages::{JeuMontre, ReglagesDeJeu};
use recif_core::vues::{GenreVue, Vue};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::*;
use crate::contenu::{EtatDeFiche, Fiche};
use crate::liste::vignettes::Format;

const DOSSIER: &str = r"D:\Jeux\Phare";
const IMAGE: &str = r"E:\Visuels\phare.png";
const PROGRAMME: &str = r"D:\Jeux\Phare\phare.exe";

/// Une page Jeux d'un seul jeu, qui a une image choisie et un programme.
fn un_jeu(etat: EtatDeFiche) -> Donnees {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    let vue = Vue {
        genre: GenreVue::Jeux,
        ..Vue::default()
    };
    d.format = Format::de(vue, 944.0, 1.5);
    let entree = Entree {
        nom: DOSSIER.into(),
        est_dossier: true,
        ..Entree::default()
    };
    d.source.borrow_mut().remplacer(vec![entree]);
    poser(&d, etat);
    d
}

/// Son disque en dit cela.
fn poser(d: &Donnees, etat: EtatDeFiche) {
    let jeu = JeuMontre {
        chemin: DOSSIER.into(),
        est_dossier: true,
        nom: "Phare".into(),
        releve: None,
        reglages: ReglagesDeJeu {
            image: Some(IMAGE.into()),
            programme: ProgrammeChoisi::lire(Path::new(PROGRAMME)),
            ..ReglagesDeJeu::default()
        },
    };
    let fiche = Fiche {
        nom: "Phare".into(),
        etat,
        projet: None,
        jeu: Some(Rc::new(jeu)),
    };
    let fiches = HashMap::from([(OsString::from(DOSSIER), fiche)]);
    d.source
        .borrow_mut()
        .poser_les_fiches(Some(Rc::new(fiches)));
}

fn image(largeur: u32, hauteur: u32) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::new(largeur, hauteur))
}

fn demandee(d: &mut Donnees) -> Option<ImagePossible> {
    let source = d.source.clone();
    let source = source.borrow();
    d.image_a_demander(&source, &source.entrees()[0])
}

/// La largeur de celle qui se montre.
fn montree(d: &Donnees) -> Option<u32> {
    let source = d.source.borrow();
    let image = d.image_de(&source, &source.entrees()[0]);
    image.map(|image| image.size().width)
}

/// Sa jaquette se demande à la taille montrée ; illisible, elle laisse sa place à l'icône, qui laisse la sienne
/// au pictogramme. Rien ne se demande deux fois.
#[test]
fn un_jeu_se_replie_sur_l_image_suivante() {
    let mut d = un_jeu(EtatDeFiche::Presente);
    let jaquette = demandee(&mut d).expect("la jaquette");
    assert_eq!(jaquette.fichier.as_deref(), Some(Path::new(IMAGE)));
    let cadre = GenreImage::Jaquette {
        largeur: 252,
        hauteur: 378,
    };
    assert_eq!(jaquette.genre, cadre);

    d.images.ranger(jaquette.cle, None, 10, |_| true);
    let icone = demandee(&mut d).expect("l'icône");
    assert_eq!(icone.fichier.as_deref(), Some(Path::new(PROGRAMME)));
    assert_eq!(
        (icone.genre, icone.taille_px),
        (GenreImage::GrandeIcone, 144)
    );
    assert_eq!(montree(&d), None);
    d.images
        .ranger(icone.cle, Some(image(144, 144)), 10, |_| true);
    assert_eq!(montree(&d), Some(144));
    assert_eq!(demandee(&mut d), None);
    // La mémoire garde aussi que la jaquette ne se lit pas : elle ne se redemande pas à chaque défilement.
    let gardees = HashSet::from([jaquette.cle, icone.cle]);
    assert_eq!(d.images_a_garder(0..1), gardees);

    d.images.ranger(icone.cle, None, 10, |_| true);
    assert_eq!((montree(&d), demandee(&mut d)), (None, None));
}

/// F5, puis défiler avant qu'un ouvrier s'y mette : la demande s'oublie avec sa plage, et se refait à la suivante.
#[test]
fn une_relecture_se_redemande_jusqu_a_sa_reponse() {
    let mut d = un_jeu(EtatDeFiche::Presente);
    let jaquette = demandee(&mut d).unwrap();
    let ranger = |d: &mut Donnees, largeur| {
        d.ranger_l_image(jaquette.cle, Some(image(largeur, 378)), 10, &HashSet::new());
    };
    ranger(&mut d, 252);
    assert_eq!(demandee(&mut d), None);
    d.revoir_les_images_de(&HashSet::from([volume_de(Path::new(IMAGE))]));
    for _ in 0..2 {
        assert_eq!(demandee(&mut d).as_ref(), Some(&jaquette));
        assert_eq!(montree(&d), Some(252), "d'ici là, celle d'avant reste");
    }
    ranger(&mut d, 200);
    assert_eq!((montree(&d), demandee(&mut d)), (Some(200), None));
}

/// Un disque qui se tait n'est pas lu ; une image rangée ailleurs se montre quand même.
#[test]
fn rien_ne_se_demande_a_un_disque_muet() {
    for etat in [EtatDeFiche::Demande, EtatDeFiche::EnAttente] {
        let mut d = un_jeu(etat);
        let jaquette = demandee(&mut d).expect("sur un autre disque");
        assert_eq!(jaquette.fichier.as_deref(), Some(Path::new(IMAGE)));
        d.images.ranger(jaquette.cle, None, 10, |_| true);
        assert_eq!(demandee(&mut d), None, "l'icône est sur le disque muet");
        poser(&d, EtatDeFiche::Presente);
        assert!(demandee(&mut d).is_some(), "il a répondu");
    }
    // Celle qu'il avait donnée avant de se taire reste montrée.
    let mut d = un_jeu(EtatDeFiche::Presente);
    let jaquette = demandee(&mut d).unwrap();
    d.images.ranger(jaquette.cle, None, 10, |_| true);
    let icone = demandee(&mut d).unwrap();
    d.images
        .ranger(icone.cle, Some(image(144, 144)), 10, |_| true);
    poser(&d, EtatDeFiche::EnAttente);
    assert_eq!(montree(&d), Some(144));
}

/// Une réponse refait la ligne du jeu, que l'image le montre ou le laisse à la suivante.
#[test]
fn chaque_image_d_un_jeu_le_concerne() {
    let mut d = un_jeu(EtatDeFiche::Presente);
    let jaquette = demandee(&mut d).unwrap();
    d.images.ranger(jaquette.cle, None, 10, |_| true);
    let icone = demandee(&mut d).unwrap();
    let source = d.source.borrow();
    let concerne = |cle| d.est_une_image_de(&source, &source.entrees()[0], cle);
    assert!(concerne(jaquette.cle) && concerne(icone.cle));
    assert!(!concerne(!jaquette.cle));
}

/// Un élément d'une autre page que son disque ne montre pas ne se lit pas.
#[test]
fn un_fichier_absent_d_une_page_ne_se_demande_pas() {
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    d.format = Format::de(Vue::default(), 944.0, 1.0);
    let photo = Entree {
        nom: r"E:\a.png".into(),
        ..Entree::default()
    };
    d.source.borrow_mut().remplacer(vec![photo]);
    let poser = |d: &Donnees, etat| {
        let fiche = Fiche {
            nom: "a".into(),
            etat,
            projet: None,
            jeu: None,
        };
        let fiches = HashMap::from([(OsString::from(r"E:\a.png"), fiche)]);
        d.source
            .borrow_mut()
            .poser_les_fiches(Some(Rc::new(fiches)));
    };
    poser(&d, EtatDeFiche::Introuvable);
    assert_eq!(demandee(&mut d), None);
    poser(&d, EtatDeFiche::Presente);
    let photo = demandee(&mut d).expect("la photo");
    assert_eq!(photo.fichier, None);
}

#[test]
fn les_images_attendues_disent_leur_fichier() {
    let entree = |nom: &str, taille| Entree {
        nom: nom.into(),
        taille,
        ..Entree::default()
    };
    let mut d = Donnees::new(HashMap::new(), HashMap::new());
    d.format = Format::de(Vue::default(), 944.0, 1.0);
    d.poser_dossier(Some(Path::new(r"D:\Photos")), None);
    let (a, b) = (entree("a.jpg", 1), entree("b.jpg", 1));
    d.source.borrow_mut().remplacer(vec![a.clone(), b.clone()]);
    let dire = |attendues: &[&Entree]| {
        let cles = attendues
            .iter()
            .map(|e| cle_d_image(cle(d.empreinte, e), 7));
        d.fichiers_attendus(&cles.collect())
    };
    assert!(dire(&[]).is_empty());
    assert_eq!(dire(&[&b]), [r"D:\Photos\b.jpg"]);
    // Demandée avant que le fichier change : aucune ligne ne l'attend plus.
    let avant = entree("b.jpg", 2);
    assert_eq!(
        dire(&[&a, &avant]),
        [r"D:\Photos\a.jpg", r"1 sans fichier dans D:\Photos"]
    );
}
