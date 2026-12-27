//! Où s'ouvre la fenêtre d'un onglet lâché hors de la sienne : la souris et l'écran, demandés à
//! Windows, ou dits par le scénario.

use recif_core::place::{Ecran, Rect, place_sous_le_pointeur};
use recif_sys::place;

use super::Exterieur;
use crate::navigation::decrit::PlaceVoulue;
use crate::vie;

/// La taille des fenêtres du fictif.
const TAILLE_FICTIVE: (i32, i32) = (1280, 800);

/// L'écran du fictif, sous une barre de 40 px. Les fenêtres du rendu sont dans son coin.
fn ecran_fictif() -> Ecran {
    let rect = Rect {
        gauche: 0,
        haut: 0,
        droite: 3840,
        bas: 2160,
    };
    Ecran {
        nom: "fictif".to_owned(),
        rect,
        travail: Rect { haut: 40, ..rect },
        dpi: 96,
    }
}

impl Exterieur {
    /// La place d'une fenêtre neuve sous la souris, à la taille que la fenêtre `numero` aurait
    /// sur l'écran de la souris (R632). `None` si Windows ne dit pas l'une ou l'autre.
    pub fn place_sous_le_pointeur(&self, numero: u64) -> Option<PlaceVoulue> {
        let (ecran, taille, dpi, pointeur) = match self {
            Exterieur::Reel => {
                let hwnd = vie::hwnd_de(numero)?;
                let rect = place::lire_place(hwnd)?.rect;
                let taille = (rect.largeur(), rect.hauteur());
                (
                    place::ecran_courant()?,
                    taille,
                    place::dpi_de(hwnd),
                    place::pointeur()?,
                )
            }
            Exterieur::Fictif(fictif) => {
                (ecran_fictif(), TAILLE_FICTIVE, 96, fictif.pointeur.get())
            }
        };
        Some(PlaceVoulue {
            place: place_sous_le_pointeur(&ecran, taille, dpi, pointeur),
            ecran,
        })
    }
}
