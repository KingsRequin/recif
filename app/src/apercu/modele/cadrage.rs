//! Le cadrage de l'image montrée : d'[`EtatApercu`] à la place de l'image, de sa région et de la
//! pastille du zoom, puis à la fenêtre.

use recif_core::apercu::cadrage::{Placement, place_de_la_region, placement, pourcentage};
use recif_ui::{ApercuUi, FenetrePrincipale, Rect};
use slint::ComponentHandle;

use crate::apercu::{EtatApercu, Lu};
use crate::pixels::Pixels;

/// Où se pose l'image dans le média, en pixels logiques : la région décodée au zoom par-dessus,
/// la pastille du zoom (« 250 % », vide à l'ajusté, dessin B), et l'image posée d'une animation
/// (R267) ou d'un modèle 3D, qui change à chaque tir ou à chaque angle sans que la vue se repose.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cadrage {
    pub place_image: Placement,
    pub region: Option<(Pixels, Placement)>,
    pub zoom: String,
    pub trame: Option<Pixels>,
}

/// Le cadrage de l'image de `etat` ; la vignette d'une image trop lourde (R342) et une animation
/// s'ajustent dans le média comme une image à l'ajusté, sans zoom ; l'échantillon d'une police
/// part du coin du média, à ses pixels ; la place d'une vidéo porte son affiche en région, à ses
/// pixels, comme celle d'un document Office, au milieu du média ; le cadrage vide sans image.
pub fn cadrage(etat: &EtatApercu) -> Cadrage {
    if let Some(Ok(Lu::Police { masque, .. })) = &etat.lu {
        return Cadrage {
            place_image: Placement {
                x: 0.0,
                y: 0.0,
                largeur: masque.width() as f32 / etat.echelle,
                hauteur: masque.height() as f32 / etat.echelle,
            },
            ..Cadrage::default()
        };
    }
    if let Some(taille) = etat.vignette() {
        let place = placement(&Default::default(), taille, etat.cadre());
        return Cadrage {
            place_image: a_l_ajuste(place, taille, etat.echelle),
            ..Cadrage::default()
        };
    }
    if let Some((taille, trame)) = etat.animation() {
        let place = placement(&Default::default(), taille, etat.cadre());
        let lue = (trame.width(), trame.height());
        return Cadrage {
            place_image: a_l_ajuste(place, lue, etat.echelle),
            trame: Some(Pixels::from(trame.clone())),
            ..Cadrage::default()
        };
    }
    if let Some(image) = etat.maillage().and(etat.modele.image()) {
        let taille = image.taille();
        let place = placement(&Default::default(), taille, etat.cadre());
        let zoom = etat.modele.zoom();
        return Cadrage {
            place_image: a_l_ajuste(place, taille, etat.echelle),
            trame: Some(image.clone()),
            zoom: if zoom > 1.0 {
                format!("{:.0} %", zoom * 100.0)
            } else {
                String::new()
            },
            ..Cadrage::default()
        };
    }
    if let Some(place) = etat.place_de_la_video() {
        let affiche = etat.illustrations.first().and_then(|i| i.image.clone());
        let region = affiche.map(|affiche| {
            let pixels = affiche.taille();
            let place = a_l_ajuste(place.video, pixels, etat.echelle);
            (affiche, place)
        });
        return Cadrage {
            place_image: place.video,
            region,
            ..Cadrage::default()
        };
    }
    if etat.est_un_document() {
        // Au milieu du média, comme la fiche ; le document la couvrira.
        let affiche = etat.illustrations.first().and_then(|i| i.image.clone());
        let region = affiche.map(|affiche| {
            let pixels = affiche.taille();
            let (largeur, hauteur) = etat.cadre().zone;
            let media = Placement {
                x: 0.0,
                y: 0.0,
                largeur,
                hauteur,
            };
            (affiche, a_l_ajuste(media, pixels, etat.echelle))
        });
        return Cadrage {
            region,
            ..Cadrage::default()
        };
    }
    let Some((taille, decodee)) = etat.image() else {
        return Cadrage::default();
    };
    let (vue, cadre, echelle) = (&etat.vue_image, etat.cadre(), etat.echelle);
    let ajustee = vue.zoom <= 1.0;
    let place = placement(vue, taille, cadre);
    let place_image = if ajustee {
        a_l_ajuste(place, decodee, echelle)
    } else {
        place
    };
    let region = etat.region.as_ref().map(|r| {
        let place = place_de_la_region(r.region, vue, taille, cadre);
        (
            Pixels::from(r.image.clone()),
            au_pixel(place, r.sortie, echelle),
        )
    });
    let zoom = if ajustee {
        String::new()
    } else {
        format!("{} %", pourcentage(vue, taille, cadre, echelle))
    };
    Cadrage {
        place_image,
        region,
        zoom,
        trame: None,
    }
}

/// La place d'un contenu à l'ajusté, lu à `pixels` : un pixel lu sur un pixel de l'écran, il est
/// net. Jamais agrandi, Slint le ferait au plus proche (R380) : lu pour un cadre plus petit (en
/// attendant sa relecture) ou réduit par son budget (R379), il se centre à ses pixels.
pub(super) fn a_l_ajuste(place: Placement, pixels: (u32, u32), echelle: f32) -> Placement {
    // Chaque côté se compare au sien : l'arrondi d'un côté étroit ne dit rien de l'autre.
    let (largeur, hauteur) = (pixels.0 as f32 / echelle, pixels.1 as f32 / echelle);
    let tient = |pixels: f32, place: f32| (pixels - place) * echelle < 1.0;
    let place = if tient(largeur, place.largeur) && tient(hauteur, place.hauteur) {
        Placement {
            x: place.x + (place.largeur - largeur) / 2.0,
            y: place.y + (place.hauteur - hauteur) / 2.0,
            largeur,
            hauteur,
        }
    } else {
        place
    };
    au_pixel(place, pixels, echelle)
}

/// `place` posée sur un pixel entier de l'écran ; à la taille de `pixels` (physiques) quand
/// elle en est à moins d'un pixel, pour qu'ils y tombent un à un.
fn au_pixel(place: Placement, pixels: (u32, u32), echelle: f32) -> Placement {
    let net = |c: f32| (c * echelle).round() / echelle;
    let cote = |logique: f32, physique: u32| {
        let physique = physique as f32;
        if (logique * echelle - physique).abs() < 1.0 {
            physique / echelle
        } else {
            logique
        }
    };
    let (largeur, hauteur) = (cote(place.largeur, pixels.0), cote(place.hauteur, pixels.1));
    // Le centre reste où il était.
    Placement {
        x: net(place.x + (place.largeur - largeur) / 2.0),
        y: net(place.y + (place.hauteur - hauteur) / 2.0),
        largeur,
        hauteur,
    }
}

pub(in crate::apercu) fn rect(place: Placement) -> Rect {
    Rect {
        x: place.x,
        y: place.y,
        largeur: place.largeur,
        hauteur: place.hauteur,
    }
}

/// Pose `cadrage` dans le panneau de `ui`.
pub fn poser_le_cadrage(ui: &FenetrePrincipale, cadrage: &Cadrage) {
    let apercu = ui.global::<ApercuUi>();
    apercu.set_place_image(rect(cadrage.place_image));
    match &cadrage.region {
        Some((pixels, place)) => {
            apercu.set_region(pixels.image());
            apercu.set_place_region(rect(*place));
        }
        None => {
            apercu.set_region(slint::Image::default());
            apercu.set_place_region(Rect::default());
        }
    }
    apercu.set_zoom(cadrage.zoom.as_str().into());
    apercu.set_trame(
        cadrage
            .trame
            .as_ref()
            .map_or_else(slint::Image::default, Pixels::image),
    );
}
