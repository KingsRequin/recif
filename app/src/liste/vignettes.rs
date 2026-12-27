//! Les images d'une liste : celle que la vue demande pour chaque élément (son genre, sa taille en
//! pixels de l'écran), la clé qui la retrouve en mémoire, et celle qui se montre en l'attendant.

use std::ffi::OsStr;
use std::ops::RangeInclusive;

use recif_core::chrome::RectLogique;
use recif_core::grille::cote_de_l_image;
use recif_core::pages::ImageDeJeu;
use recif_core::vues::{GenreVue, Vue};
use recif_sys::images::GenreImage;
use slint::Image;

use super::calcul::genre_image;
use super::memoire::Memoire;

/// Côté de la boîte de l'icône d'une ligne (maquette : `.ep-ico`).
const COTE_ICONE: f32 = 22.0;
/// L'icône d'un programme en miniatures (R819) : la taille où Windows la dessine.
const COTE_D_UN_PROGRAMME: f32 = 48.0;
/// La boîte d'une image dans une fiche (`MesuresFiches.boite`), et l'icône d'un programme dedans.
const BOITE_D_UNE_FICHE: f32 = 40.0;
const PROGRAMME_D_UNE_FICHE: f32 = 32.0;
/// Une jaquette (`MesuresJeux.l-jaquette`, `h-jaquette`), et l'icône d'un programme à sa place.
const JAQUETTE: (f32, f32) = (168.0, 252.0);
const ICONE_D_UN_JEU: f32 = 96.0;
/// Les bits d'une clé qui disent la taille de l'image ; les autres, son fichier.
const BITS_DE_L_IMAGE: u64 = 0xFFFF;

/// Ce que la vue demande de ses images.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Format {
    /// Les pictogrammes se montrent en grand, au trait fin.
    pub miniatures: bool,
    /// Une image se pose à ses pixels dans sa case, sans être rééchantillonnée ; sinon, elle la remplit.
    pub a_ses_pixels: bool,
    /// L'échelle de l'écran : pixels physiques par pixel logique.
    pub echelle: f32,
    /// Le côté du carré où tient une vignette, puis l'icône d'un programme, en pixels physiques.
    vignette_px: u32,
    programme_px: u32,
    /// La boîte où se pose une image, en pixels physiques.
    boite_px: (u32, u32),
}

impl Format {
    /// Celui d'une `vue` de cette largeur.
    pub fn de(vue: Vue, largeur: f32, echelle: f32) -> Self {
        let px = |cote: f32| (cote * echelle).round() as u32;
        let miniatures = vue.genre == GenreVue::Miniatures;
        let (vignette, programme) = if miniatures {
            // À l'intérieur du trait de sa case, que le moteur logiciel dessine en pixels entiers.
            let trait_px = echelle.floor().max(1.0);
            let cote = cote_de_l_image(largeur, vue.mini) - 2.0 * trait_px / echelle.max(1.0);
            (cote.max(0.0), COTE_D_UN_PROGRAMME.min(cote.max(0.0)))
        } else if vue.genre == GenreVue::Fiches {
            (BOITE_D_UNE_FICHE, PROGRAMME_D_UNE_FICHE)
        } else {
            // Deux fois plus grande que sa boîte : elle la remplit (`cover`) sans être agrandie, même
            // plus large que haute.
            (2.0 * COTE_ICONE, 2.0 * COTE_ICONE)
        };
        let boite_px = if vue.genre == GenreVue::Jeux {
            (px(JAQUETTE.0), px(JAQUETTE.1))
        } else {
            (px(vignette), px(vignette))
        };
        Self {
            miniatures,
            a_ses_pixels: miniatures || matches!(vue.genre, GenreVue::Fiches | GenreVue::Jeux),
            echelle,
            vignette_px: px(vignette),
            programme_px: px(programme),
            boite_px,
        }
    }

    /// Comment demander cette image d'un jeu, et sa taille : une jaquette, dans la sienne ; l'icône d'un
    /// programme, en grand.
    pub fn image_d_un_jeu(&self, image: &ImageDeJeu) -> (GenreImage, u32) {
        let (largeur, hauteur) = self.boite_px;
        match image {
            ImageDeJeu::Jaquette(_) => (GenreImage::Jaquette { largeur, hauteur }, hauteur),
            ImageDeJeu::Icone(_) => {
                let cote = (ICONE_D_UN_JEU * self.echelle).round() as u32;
                (GenreImage::GrandeIcone, cote)
            }
        }
    }

    /// L'image à demander pour l'élément `nom`, et sa taille ; aucune s'il garde son pictogramme.
    pub fn image(&self, nom: &OsStr, est_dossier: bool) -> Option<(GenreImage, u32)> {
        match genre_image(nom, est_dossier)? {
            GenreImage::Vignette => Some((GenreImage::Vignette, self.vignette_px)),
            genre => Some((genre, self.programme_px)),
        }
    }

    /// La taille où se pose une image dans la case d'une miniature, en pixels logiques : à ses pixels,
    /// réduite si elle en dépasse.
    pub fn taille_posee(&self, image: &Image) -> (f32, f32) {
        let taille = image.size();
        let (l, h) = (taille.width as f32, taille.height as f32);
        if !self.a_ses_pixels || l * h <= 0.0 || self.echelle <= 0.0 {
            return (0.0, 0.0);
        }
        let (boite_l, boite_h) = self.boite_px;
        let reduction = (boite_l as f32 / l).min(boite_h as f32 / h).min(1.0);
        let pose = |cote: f32| (cote * reduction).round().max(1.0) / self.echelle;
        (pose(l), pose(h))
    }

    /// Une cellule à la place `place` : les bords d'une miniature tombent sur des pixels entiers de
    /// l'écran, pour que son image, à ses pixels, ne soit pas rééchantillonnée.
    pub fn poser(&self, place: RectLogique) -> RectLogique {
        if !self.a_ses_pixels || self.echelle <= 0.0 {
            return place;
        }
        let bord = |v: f32| (v * self.echelle).round() / self.echelle;
        let (x, y) = (bord(place.x), bord(place.y));
        RectLogique {
            x,
            y,
            largeur: bord(place.x + place.largeur) - x,
            hauteur: bord(place.y + place.hauteur) - y,
        }
    }
}

/// La clé de l'image de cette taille du fichier de clé `fichier` : toutes celles d'un fichier se suivent,
/// de la plus petite à la plus grande.
pub fn cle_d_image(fichier: u64, taille_px: u32) -> u64 {
    (fichier & !BITS_DE_L_IMAGE) | u64::from(taille_px).min(BITS_DE_L_IMAGE)
}

/// Les clés que peuvent avoir les images du fichier de `cle`.
fn du_meme_fichier(cle: u64) -> RangeInclusive<u64> {
    (cle & !BITS_DE_L_IMAGE)..=(cle | BITS_DE_L_IMAGE)
}

/// Vrai si `cle` est celle d'une image du fichier de clé `fichier`.
pub fn est_du_fichier(cle: u64, fichier: u64) -> bool {
    du_meme_fichier(cle).contains(&fichier)
}

/// L'image qui se montre pour `cle` : la sienne ; tant qu'elle n'est pas arrivée, celle du même fichier
/// dans une autre taille, la plus proche au-dessus, sinon la plus proche. Avec sa clé.
pub fn image_montree(images: &Memoire<Option<Image>>, cle: u64) -> Option<(u64, &Image)> {
    if let Some(image) = images.get(cle) {
        return image.as_ref().map(|image| (cle, image));
    }
    let mut dessous = None;
    for (autre, image) in images.entre(du_meme_fichier(cle)) {
        let Some(image) = image else {
            continue;
        };
        if autre > cle {
            return Some((autre, image));
        }
        dessous = Some((autre, image));
    }
    dessous
}

#[cfg(test)]
mod tests {
    use slint::{Rgba8Pixel, SharedPixelBuffer};

    use super::*;

    const FICHIER: u64 = 0xABCD_EF01_2345_6789;

    fn image(largeur: u32, hauteur: u32) -> Image {
        Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::new(largeur, hauteur))
    }

    fn miniatures(mini: u16, echelle: f32) -> Format {
        let vue = Vue {
            genre: GenreVue::Miniatures,
            mini,
        };
        Format::de(vue, 944.0, echelle)
    }

    #[test]
    fn chaque_vue_demande_sa_taille() {
        let details = Format::de(Vue::default(), 944.0, 1.5);
        let (photo, jeu) = (OsStr::new("a.jpg"), OsStr::new("jeu.exe"));
        assert_eq!(
            details.image(photo, false),
            Some((GenreImage::Vignette, 66))
        );
        assert_eq!(
            details.image(jeu, false),
            Some((GenreImage::IconeProgramme, 66))
        );
        let tuiles = miniatures(132, 1.5);
        // Une case de 180 pixels, moins son trait de chaque côté.
        assert_eq!(
            tuiles.image(photo, false),
            Some((GenreImage::Vignette, 178))
        );
        assert_eq!(
            tuiles.image(jeu, false),
            Some((GenreImage::IconeProgramme, 72))
        );
        assert_eq!(tuiles.image(OsStr::new("a.txt"), false), None);
        assert_eq!(tuiles.image(OsStr::new("a.jpg"), true), None);
    }

    /// Dans une fiche, une image tient dans sa boîte de 40 px, à ses pixels.
    #[test]
    fn une_fiche_demande_et_pose_ses_images() {
        let vue = Vue {
            genre: GenreVue::Fiches,
            ..Vue::default()
        };
        let fiches = Format::de(vue, 944.0, 1.5);
        let (photo, jeu) = (OsStr::new("a.jpg"), OsStr::new("jeu.exe"));
        assert_eq!(fiches.image(photo, false), Some((GenreImage::Vignette, 60)));
        assert_eq!(
            fiches.image(jeu, false),
            Some((GenreImage::IconeProgramme, 48))
        );
        assert_eq!(fiches.taille_posee(&image(60, 30)), (40.0, 20.0));
        assert!(!fiches.miniatures);
    }

    #[test]
    fn une_image_se_pose_a_ses_pixels_ou_se_reduit() {
        let tuiles = miniatures(132, 1.5);
        let en_pixels = |l, h| {
            let (l, h) = tuiles.taille_posee(&image(l, h));
            ((l * 1.5).round(), (h * 1.5).round())
        };
        assert_eq!(en_pixels(178, 135), (178.0, 135.0));
        assert_eq!(en_pixels(30, 15), (30.0, 15.0));
        // Celle d'une taille plus grande, en attendant.
        assert_eq!(en_pixels(356, 240), (178.0, 120.0));
    }

    #[test]
    fn une_miniature_se_pose_sur_des_pixels_entiers() {
        let place = RectLogique {
            x: 158.333,
            y: 171.0,
            largeur: 152.333,
            hauteur: 171.0,
        };
        let posee = miniatures(133, 1.5).poser(place);
        for bord in [
            posee.x,
            posee.y,
            posee.x + posee.largeur,
            posee.y + posee.hauteur,
        ] {
            let px = bord * 1.5;
            assert!((px - px.round()).abs() < 0.001, "{px}");
        }
        let details = Format::de(Vue::default(), 944.0, 1.5);
        assert_eq!(details.poser(place), place);
    }

    #[test]
    fn une_image_a_sa_cle_par_taille() {
        let cles = [
            cle_d_image(FICHIER, 44),
            cle_d_image(FICHIER, 66),
            cle_d_image(FICHIER, 180),
        ];
        assert!(cles.is_sorted() && cles[0] != cles[1]);
        assert!(cles.iter().all(|&cle| est_du_fichier(cle, FICHIER)));
        assert!(!est_du_fichier(cles[0], FICHIER + (1 << 16)));
    }

    #[test]
    fn l_ancienne_image_reste_en_attendant() {
        let mut images = Memoire::new(1 << 20);
        let cle = |taille| cle_d_image(FICHIER, taille);
        let montree = |images: &Memoire<Option<Image>>, taille| {
            image_montree(images, cle(taille)).map(|(_, image)| image.size().width)
        };
        assert_eq!(montree(&images, 180), None);
        for taille in [100, 140, 220, 300] {
            images.ranger(cle(taille), Some(image(taille, 10)), 10, |_| true);
        }
        // D'un autre fichier.
        let autre = cle_d_image(!FICHIER, 180);
        images.ranger(autre, Some(image(1, 1)), 10, |_| true);
        assert_eq!(montree(&images, 180), Some(220), "au-dessus");
        assert_eq!(montree(&images, 400), Some(300), "sinon la plus proche");
        assert_eq!(montree(&images, 140), Some(140), "la sienne");
        // Windows n'en a pas à cette taille : le pictogramme.
        images.ranger(cle(180), None, 10, |_| true);
        assert_eq!(montree(&images, 180), None);
    }
}
