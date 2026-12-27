//! Les dessins vectoriels dans le pilote (R349, R300) : ils remplissent leur cadre, agrandis au
//! besoin, se relisent quand il change, et zoomés, leur région se redessine aux pixels de
//! l'écran.

use recif_core::apercu::cadrage::taille_dessinee;

use super::*;
use crate::apercu::modele;

/// `nom`, un SVG de `D:\Photos`, choisi seul.
fn svg(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Vectoriel,
    }
}

/// Laisse finir `lecture` et remet sa réponse à l'aperçu.
fn finir(b: &mut Banc, lecture: &Debut) {
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
}

#[test]
fn petit_dessin_remplit_son_cadre_et_s_y_relit() {
    // 100 × 50 unités : dessiné à la largeur du média, bien au-delà de sa taille.
    let dessin = (100, 50);
    let mut b = Banc::new(move |_| Conduite::Image(dessin));
    b.montrer(&svg("logo.svg"));
    let lecture = b.debut();
    // Slint pose le média d'après les infos montrées : les quatre immédiates juste après
    // `montrer` (une ligne de 26 px de plus que le cadre), puis la lue à la réponse. Le dessin
    // n'est lu qu'une fois, pour le cadre que la carte laisse aux cinq lignes de son genre.
    let cadre = b.apercu.etat().cadre_px();
    let (largeur, hauteur) = (cadre.0 as f32, cadre.1 as f32);
    b.apercu.zone(largeur, hauteur + 26.0);
    finir(&mut b, &lecture);
    b.apercu.zone(largeur, hauteur);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1, "une seule lecture");
    assert_eq!(b.apercu.etat().cadre_px(), cadre);
    let dessinee = taille_dessinee(dessin, cadre);
    assert!(dessinee.0 > 100 * 4, "{dessinee:?}");
    assert_eq!(b.apercu.etat().image(), Some((dessin, dessinee)));
    let place = modele::cadrage(b.apercu.etat()).place_image;
    assert_eq!(
        (place.largeur, place.hauteur),
        (dessinee.0 as f32, dessinee.1 as f32)
    );
    // Un média plus grand : il se redessine à sa nouvelle taille (une image de 100 × 50 ne se
    // relirait pas : elle n'est jamais agrandie).
    b.apercu.carte(Some(carte((900, 600))), EN_GRAND, 1.0);
    let relue = b.debut();
    assert_eq!(relue.demande.genre, Genre::Vectoriel);
    finir(&mut b, &relue);
    let cadre = b.apercu.etat().cadre_px();
    assert_eq!(
        b.apercu.etat().image(),
        Some((dessin, taille_dessinee(dessin, cadre)))
    );
    // Zoomé : la région vue se redessine, à sa taille à l'écran.
    b.apercu.molette(1.0, (450.0, 300.0));
    let region = b.debut();
    let Quoi::Region { region: r, sortie } = region.demande.quoi else {
        panic!("une région était attendue : {:?}", region.demande);
    };
    assert_eq!(region.demande.genre, Genre::Vectoriel);
    assert!(
        r.largeur <= 100 && sortie.0 > r.largeur,
        "{r:?} en {sortie:?}"
    );
}
