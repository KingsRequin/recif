//! Les illustrations de l'aperçu posées dans le média (dessin F) : une grille centrée, des cases
//! et des images sur des pixels entiers de l'écran. Comme le cadrage d'une image, elle change
//! (une vignette arrive) sans que le reste du panneau se repose.

use recif_core::apercu::cadrage::Placement;
use recif_core::famille::Famille;
use recif_ui::{ApercuUi, CaseVue, FenetrePrincipale, Pictos};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::illustrations::grille;
use super::modele::rect;
use super::{EtatApercu, jeu};
use crate::pixels::Pixels;

/// Une case, en pixels logiques du média.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub place: Placement,
    /// L'image et sa place dans la case, à ses pixels.
    pub image: Option<(Pixels, Placement)>,
    /// Ce qu'elle montre sans image, sauf le court moment où celle-ci peut encore arriver.
    pub picto: Option<&'static str>,
    pub famille: Famille,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mosaique {
    pub cases: Vec<Case>,
    /// Chaque case a son cadre.
    pub cadree: bool,
}

/// La mosaïque de `etat` ; vide sans illustration.
pub fn mosaique(etat: &EtatApercu) -> Mosaique {
    if etat.jeu.is_some() {
        return jeu::mosaique(etat);
    }
    let illustrations = &etat.illustrations;
    let Some(grille) = grille(etat).filter(|_| !illustrations.is_empty()) else {
        return Mosaique::default();
    };
    let (echelle, zone) = (etat.echelle, etat.cadre().zone);
    let nombre = illustrations.len() as u32;
    let etendue = |n: u32| n * grille.cote + (n - 1) * grille.ecart;
    let debut = |place: f32, n: u32| ((place * echelle - etendue(n) as f32) / 2.0).floor();
    let x0 = debut(zone.0, nombre.min(grille.colonnes));
    let y0 = debut(zone.1, nombre.div_ceil(grille.colonnes));
    let pas = grille.cote + grille.ecart;
    let cases = illustrations.iter().zip(0..).map(|(illustration, rang)| {
        let (colonne, rangee) = (rang % grille.colonnes, rang / grille.colonnes);
        let (x, y) = (x0 + (colonne * pas) as f32, y0 + (rangee * pas) as f32);
        let image = illustration.image.as_ref().map(|pixels| {
            let (l, h) = pixels.taille();
            let centre = |cote: u32| ((grille.cote as f32 - cote as f32) / 2.0).floor();
            (pixels.clone(), logique(echelle, centre(l), centre(h), l, h))
        });
        let sans_image = image.is_none() && !illustration.arrive();
        Case {
            place: logique(echelle, x, y, grille.cote, grille.cote),
            image,
            picto: sans_image.then_some(illustration.picto),
            famille: illustration.famille,
        }
    });
    Mosaique {
        cases: cases.collect(),
        cadree: grille.cadree,
    }
}

/// Une place en pixels de l'écran, en pixels logiques.
pub(super) fn logique(echelle: f32, x: f32, y: f32, largeur: u32, hauteur: u32) -> Placement {
    Placement {
        x: x / echelle,
        y: y / echelle,
        largeur: largeur as f32 / echelle,
        hauteur: hauteur as f32 / echelle,
    }
}

/// Pose `mosaique` dans le panneau de `ui`.
pub fn poser(ui: &FenetrePrincipale, mosaique: &Mosaique) {
    let pictos = ui.global::<Pictos>();
    let cases = mosaique.cases.iter().map(|case| {
        let (image, place_image) = case.image.as_ref().map_or_else(
            || (slint::Image::default(), Placement::default()),
            |(pixels, place)| (pixels.image(), *place),
        );
        CaseVue {
            place: rect(case.place),
            image,
            place_image: rect(place_image),
            a_picto: case.picto.is_some(),
            picto: pictos.invoke_de(case.picto.unwrap_or("file").into()),
            famille: crate::liste::famille_ui(case.famille),
        }
    });
    let cases: Vec<CaseVue> = cases.collect();
    let apercu = ui.global::<ApercuUi>();
    apercu.set_cases(ModelRc::new(VecModel::from(cases)));
    apercu.set_cases_cadrees(mosaique.cadree);
}
