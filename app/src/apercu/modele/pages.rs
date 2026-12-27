//! Les pages d'un PDF qui se voient, d'[`EtatApercu`] à la fenêtre (dessin G) : elles changent à
//! chaque cran de molette, sans que le reste du panneau se repose.

use recif_core::apercu::cadrage::Placement;
use recif_ui::{ApercuUi, FenetrePrincipale, PageVue};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::cadrage::{a_l_ajuste, rect};
use crate::apercu::EtatApercu;
use crate::pixels::Pixels;

/// Les pages qui se voient, en pixels logiques du média, et où en est leur défilement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Feuilles {
    pub pages: Vec<Feuille>,
    pub defilement: f32,
    pub hauteur: f32,
}

/// Une page : sa place, son image dedans, à ses pixels, ou l'aveu qu'elle n'a pas pu se rendre.
#[derive(Debug, Clone, PartialEq)]
pub struct Feuille {
    pub place: Placement,
    pub image: Option<(Pixels, Placement)>,
    pub illisible: bool,
}

/// Les pages de `etat` ; aucune sans PDF.
pub fn feuilles(etat: &EtatApercu) -> Feuilles {
    let vue = etat.vue_des_pages();
    let logique = |px: f64| (px / f64::from(etat.echelle)) as f32;
    let defilement = etat.pages.defilement(vue);
    let pages = etat.pages.visibles(vue).map(|page| {
        let (l, h) = page.posee.taille;
        let place = Placement {
            x: logique(page.posee.x.into()),
            y: logique(page.posee.haut as f64 - defilement as f64),
            largeur: logique(l.into()),
            hauteur: logique(h.into()),
        };
        // Pas encore refaite à cette taille, elle se centre à ses pixels, comme une image (R380).
        let dedans = Placement {
            x: 0.0,
            y: 0.0,
            ..place
        };
        Feuille {
            place,
            image: page.image.map(|image| {
                let taille = (image.width(), image.height());
                (
                    Pixels::from(image.clone()),
                    a_l_ajuste(dedans, taille, etat.echelle),
                )
            }),
            illisible: page.illisible,
        }
    });
    Feuilles {
        pages: pages.collect(),
        defilement: logique(defilement as f64),
        hauteur: logique(etat.pages.hauteur() as f64),
    }
}

/// Pose `feuilles` dans le panneau de `ui`.
pub fn poser_les_feuilles(ui: &FenetrePrincipale, feuilles: &Feuilles) {
    let pages: Vec<PageVue> = feuilles
        .pages
        .iter()
        .map(|page| {
            let image = page.image.as_ref();
            PageVue {
                place: rect(page.place),
                image: image.map(|(pixels, _)| pixels.image()).unwrap_or_default(),
                place_image: image.map(|&(_, place)| rect(place)).unwrap_or_default(),
                illisible: page.illisible,
            }
        })
        .collect();
    let apercu = ui.global::<ApercuUi>();
    apercu.set_pages(ModelRc::new(VecModel::from(pages)));
    apercu.set_defilement_pages(feuilles.defilement);
    apercu.set_hauteur_pages(feuilles.hauteur);
}
