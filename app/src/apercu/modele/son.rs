//! Le son montré (dessin D) : sa pochette, son titre et sa forme d'onde, posés à part du reste du
//! panneau : l'onde arrive après eux, et suit la largeur du média.

use std::fmt;
use std::sync::Arc;

use recif_apercu::Echec;
use recif_core::apercu::cadrage::Placement;
use recif_ui::{ApercuUi, FenetrePrincipale, SonVue};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use super::cadrage::a_l_ajuste;
use super::rect;
use crate::apercu::EtatApercu;
use crate::apercu::son::Pics;
use crate::pixels::Pixels;

/// Un son que sa taille prive d'onde (R273), et un autre que rien ici ne décode.
const ONDE_TROP_LOURDE: &str = "Trop lourd pour la forme d'onde.";
const SANS_ONDE: &str = "Pas de forme d'onde pour ce son.";

/// Le son montré ; vide sans son.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Son {
    pub titre: String,
    pub sous_titre: String,
    pub tete: Placement,
    /// La pochette et sa place ; sans elle, le pictogramme de la famille.
    pub pochette: Option<(Pixels, Placement)>,
    pub onde: Option<Trace>,
    /// La place de l'onde, ou de `message`, qui dit pourquoi elle manque.
    pub place_onde: Placement,
    pub message: &'static str,
}

/// Une onde à dessiner, en pixels de l'écran : plate tant qu'elle n'est pas réduite.
#[derive(Clone)]
pub struct Trace {
    pub pics: Option<Pics>,
    pub taille: (u32, u32),
}

impl PartialEq for Trace {
    fn eq(&self, autre: &Self) -> bool {
        let memes = match (&self.pics, &autre.pics) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        memes && self.taille == autre.taille
    }
}

impl fmt::Debug for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let quoi = if self.pics.is_some() { "onde" } else { "plate" };
        write!(f, "Trace({quoi}, {} × {})", self.taille.0, self.taille.1)
    }
}

/// Le son que montre `etat`.
pub fn son(etat: &EtatApercu) -> Son {
    let (Some(lu), Some(place)) = (etat.son_lu(), etat.place_du_son()) else {
        return Son::default();
    };
    let nom = || match &etat.sujet {
        recif_core::apercu::Sujet::Fichier { element, .. } => {
            element.nom.to_string_lossy().into_owned()
        }
        _ => String::new(),
    };
    let cote = place.tete.hauteur;
    let pochette = lu.pochette.clone().map(|pochette| {
        let pixels = pochette.taille();
        let carre = Placement {
            largeur: cote,
            ..place.tete
        };
        let place = a_l_ajuste(centree(carre, pixels), pixels, etat.echelle);
        (pochette, place)
    });
    let px = |l: f32| (l * etat.echelle).round() as u32;
    let (onde, message) = match (&etat.onde, place.onde) {
        (_, None) => (None, ""),
        (Some(Err(Echec::TropGros)), _) => (None, ONDE_TROP_LOURDE),
        (Some(Err(_)), _) => (None, SANS_ONDE),
        (reduite, Some(place)) => {
            let trace = Trace {
                pics: reduite.as_ref().and_then(|o| o.as_ref().ok()).cloned(),
                taille: (px(place.largeur), px(place.hauteur)),
            };
            (Some(trace), "")
        }
    };
    Son {
        titre: lu.titre.clone().unwrap_or_else(nom),
        sous_titre: lu.sous_titre.clone(),
        tete: place.tete,
        pochette,
        onde,
        place_onde: place.onde.unwrap_or_default(),
        message,
    }
}

/// `carre`, réduit aux proportions de `pixels`, dont il garde le grand côté.
fn centree(carre: Placement, pixels: (u32, u32)) -> Placement {
    let grand = pixels.0.max(pixels.1).max(1) as f32;
    let cote = |p: u32| carre.largeur * p as f32 / grand;
    let (largeur, hauteur) = (cote(pixels.0), cote(pixels.1));
    Placement {
        x: carre.x + (carre.largeur - largeur) / 2.0,
        y: carre.y + (carre.hauteur - hauteur) / 2.0,
        largeur,
        hauteur,
    }
}

/// L'onde en masque blanc, que Slint teinte : chaque colonne de pixels a la hauteur du plus haut pic
/// qu'elle couvre, autour du milieu, un pixel de demi-hauteur au moins.
pub(super) fn dessiner(trace: &Trace) -> SharedPixelBuffer<Rgba8Pixel> {
    let (largeur, hauteur) = trace.taille;
    let mut masque = SharedPixelBuffer::<Rgba8Pixel>::new(largeur, hauteur);
    let pics: &[u8] = trace.pics.as_deref().unwrap_or(&[0]);
    let demie = hauteur / 2;
    let demies: Vec<u32> = (0..largeur as usize)
        .map(|x| {
            let debut = x * pics.len() / largeur as usize;
            let fin = ((x + 1) * pics.len()).div_ceil(largeur as usize);
            let pic = pics[debut..fin].iter().max().copied().unwrap_or(0);
            ((u32::from(pic) * demie + 127) / 255).max(1)
        })
        .collect();
    let blanc = Rgba8Pixel::new(255, 255, 255, 255);
    let lignes = masque
        .make_mut_slice()
        .chunks_exact_mut(largeur.max(1) as usize);
    for (y, ligne) in (0..hauteur).zip(lignes) {
        // Les deux lignes du milieu sont à la distance 0.
        let distance = if y < demie { demie - 1 - y } else { y - demie };
        for (pixel, &demie) in ligne.iter_mut().zip(&demies) {
            if distance < demie {
                *pixel = blanc;
            }
        }
    }
    masque
}

/// Pose `son` dans le panneau de `ui`.
pub fn poser_le_son(ui: &FenetrePrincipale, son: &Son) {
    let place_pochette = son.pochette.as_ref().map(|(_, place)| rect(*place));
    ui.global::<ApercuUi>().set_le_son(SonVue {
        titre: son.titre.as_str().into(),
        sous_titre: son.sous_titre.as_str().into(),
        tete: rect(son.tete),
        pochette: son
            .pochette
            .as_ref()
            .map_or_else(slint::Image::default, |(pixels, _)| pixels.image()),
        place_pochette: place_pochette.unwrap_or_default(),
        onde: son.onde.as_ref().map_or_else(slint::Image::default, |t| {
            slint::Image::from_rgba8_premultiplied(dessiner(t))
        }),
        place_onde: rect(son.place_onde),
        message: son.message.into(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les hauteurs dessinées de chaque colonne.
    fn hauteurs(pics: Option<&[u8]>, taille: (u32, u32)) -> Vec<usize> {
        let trace = Trace {
            pics: pics.map(Into::into),
            taille,
        };
        let masque = dessiner(&trace);
        let largeur = taille.0 as usize;
        let colonne = |x| masque.as_slice().iter().skip(x).step_by(largeur);
        (0..largeur)
            .map(|x| {
                let pleins: Vec<bool> = colonne(x).map(|p| p.a == 255).collect();
                assert!(pleins.iter().eq(pleins.iter().rev()), "symétrique");
                pleins.into_iter().filter(|p| *p).count()
            })
            .collect()
    }

    #[test]
    fn l_onde_a_la_hauteur_de_ses_pics() {
        assert_eq!(hauteurs(Some(&[0, 255, 128, 64]), (4, 64)), [2, 64, 32, 16]);
        // Moins de pixels que de pics : le plus haut se voit. Plus : ils s'élargissent.
        assert_eq!(hauteurs(Some(&[0, 255, 128, 64]), (2, 64)), [64, 32]);
        assert_eq!(hauteurs(Some(&[0, 255]), (4, 64)), [2, 2, 64, 64]);
    }

    /// `cargo test -j 1 -p recif --release --bin recif -- --ignored --nocapture mesure_du_masque`.
    #[test]
    #[ignore = "mesure : le masque se dessine sur le fil de l'interface"]
    fn mesure_du_masque() {
        // La largeur de la vue en grand à 1,5, puis à 3.
        for taille in [(1200, 96), (2400, 192)] {
            let trace = Trace {
                pics: Some((0..400).map(|i| (i * 7 % 256) as u8).collect()),
                taille,
            };
            let mut durees: Vec<_> = (0..200)
                .map(|_| {
                    let debut = std::time::Instant::now();
                    std::hint::black_box(dessiner(std::hint::black_box(&trace)));
                    debut.elapsed()
                })
                .collect();
            durees.sort();
            println!(
                "{taille:?} : médiane {:?}, au plus {:?}",
                durees[100], durees[199]
            );
        }
    }

    #[test]
    fn en_attendant_une_ligne_de_deux_pixels() {
        assert_eq!(hauteurs(None, (3, 96)), [2, 2, 2]);
        assert_eq!(
            dessiner(&Trace {
                pics: None,
                taille: (0, 0)
            })
            .width(),
            0
        );
    }
}
