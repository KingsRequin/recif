//! L'image d'un jeu choisi : celle de sa carte, entière, aussi grande que le média le permet sans l'agrandir. Elle
//! remplace ce que l'aperçu montrerait de son dossier ou de son programme ; la fiche, elle, reste.

use recif_core::pages::ImageDeJeu;
use recif_sys::images::GenreImage;

use super::EtatApercu;
use super::mosaique::{Case, Mosaique, logique};

/// Le pictogramme d'un jeu sans image, celui de sa carte.
pub const PICTO: &str = "gamepad-2";
/// Le côté de l'icône de son programme, en pixels logiques : Windows agrandirait les petites au-delà.
const ICONE: f32 = 96.0;

/// Les images qui peuvent représenter le jeu choisi, la meilleure d'abord, celles d'un disque muet écartées.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagesDuJeu {
    pub possibles: Vec<ImageDeJeu>,
    /// Change quand elles sont à relire (F5).
    pub relecture: u64,
}

/// Le jeu que montre l'aperçu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JeuIllustre {
    images: ImagesDuJeu,
    /// Combien d'entre elles, les premières, ne se lisent pas.
    illisibles: usize,
}

impl JeuIllustre {
    /// Le jeu montré devient celui de ces images ; ce qui est su d'elles reste si ce sont les mêmes.
    pub(super) fn suivre(montre: &mut Option<Self>, images: Option<ImagesDuJeu>) {
        if montre.as_ref().map(|jeu| &jeu.images) != images.as_ref() {
            *montre = images.map(|images| Self {
                images,
                illisibles: 0,
            });
        }
    }

    /// L'image à montrer dans un média de `cadre` pixels : son fichier, comment la demander, sa taille au plus et sa
    /// version. Aucune s'il ne lui reste que son pictogramme.
    pub(super) fn image(
        &self,
        cadre: (u32, u32),
        echelle: f32,
    ) -> Option<(&ImageDeJeu, GenreImage, u32, u64)> {
        let (largeur, hauteur) = cadre;
        let image = self.images.possibles.get(self.illisibles)?;
        let (genre, cote) = match image {
            ImageDeJeu::Jaquette(_) => (
                GenreImage::Entiere { largeur, hauteur },
                largeur.max(hauteur),
            ),
            ImageDeJeu::Icone(_) => {
                let cote = ((ICONE * echelle).round() as u32).min(largeur).min(hauteur);
                (GenreImage::GrandeIcone, cote)
            }
        };
        (largeur > 0 && hauteur > 0).then_some((image, genre, cote, self.images.relecture))
    }

    /// Windows n'a rien de celle qui se montrait : à la suivante.
    pub(super) fn ecarter_l_image(&mut self) {
        self.illisibles += 1;
    }
}

/// Son image au milieu du média, à ses pixels ; réduite seulement en attendant celle d'un média devenu plus petit.
pub(super) fn mosaique(etat: &EtatApercu) -> Mosaique {
    let illustration = etat.illustrations.first();
    let Some((illustration, pixels)) = illustration.and_then(|i| Some((i, i.image.as_ref()?)))
    else {
        return Mosaique::default();
    };
    let (echelle, zone) = (etat.echelle, etat.cadre().zone);
    let (zone_l, zone_h) = (zone.0 * echelle, zone.1 * echelle);
    let (l, h) = pixels.taille();
    let reduction = (zone_l / l as f32).min(zone_h / h as f32).min(1.0);
    let cote = |n: u32| (n as f32 * reduction).round().max(1.0) as u32;
    let (l, h) = (cote(l), cote(h));
    let debut = |place: f32, cote: u32| ((place - cote as f32) / 2.0).floor();
    let place = logique(echelle, debut(zone_l, l), debut(zone_h, h), l, h);
    Mosaique {
        cases: vec![Case {
            place,
            image: Some((pixels.clone(), logique(echelle, 0.0, 0.0, l, h))),
            picto: None,
            famille: illustration.famille,
        }],
        cadree: illustration.est_entiere(),
    }
}
