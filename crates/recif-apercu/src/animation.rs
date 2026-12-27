//! Le lecteur des GIF animés (R267), par `gif` : chaque image est composée sur la toile du GIF
//! selon sa disposition, puis la toile est réduite à la taille du cadre par le bicubique de WIC
//! (R335 : jamais agrandie par Slint). Les images réduites restent en mémoire tant que leur total
//! tient dans le budget ; au-delà, un ouvrier les compose au fil de l'eau (`fil`).
//!
//! La mémoire reste bornée : la toile tient dans la garde des images (128 Mio, R342), sinon le
//! GIF passe par le lecteur des images (sa première image par WIC, ou la vignette de Windows) ;
//! une image du GIF se décode ligne à ligne, jamais entière (R351).

mod composition;
mod fil;
mod flux;
mod lecture;

use std::io::Seek;
use std::path::Path;

use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod};
use recif_core::apercu::Jeton;
use recif_core::apercu::cadrage::{Region, taille_decodee};
use recif_core::image::ImageRgba;

use self::composition::dans_la_toile;
use self::flux::{Flux, sauf_annule};
use self::lecture::{Composee, Lecture};
use crate::Echec;
use crate::image::entete::MEMOIRE_AU_PLUS;
use crate::image::ouvrir_en_partage;

pub use self::fil::{Deroulement, Fil, Source};

/// Le total des images réduites qu'une animation garde en mémoire : 128 Mio, la garde des images
/// (R342). À l'échelle 1,5, un GIF de 480 × 270 garde ainsi jusqu'à 115 images de 720 × 405
/// (R354).
pub const BUDGET_ANIMATION: usize = 128 * 1024 * 1024;

/// Au-delà, une animation se compose au fil de l'eau, quelle que soit la taille de ses images :
/// chacune se compose et se réduit, le temps d'une lecture entière suit leur nombre (R351).
pub const IMAGES_AU_PLUS: usize = 2048;

/// Les pixels de toile qu'une lecture entière réduit au plus, toutes images comptées : chaque image
/// réduit toute la toile (88 ms pour 5 792 × 5 792, 200 ms avec son décodage, mesurés en
/// release). Au-delà, au fil de l'eau : 3 s de lecture au pire (R351).
pub const TRAVAIL_AU_PLUS: u64 = 1 << 29;

/// Les images composées d'avance au fil de l'eau, au plus.
pub const FILE_AU_PLUS: usize = 8;

/// Les octets de ces images, au plus : deux images de 3 840 × 2 160.
pub const OCTETS_DE_LA_FILE: usize = 64 * 1024 * 1024;

/// Ce que coûte une image gardée, en plus de ses pixels : sa structure et son délai.
const PAR_IMAGE: usize = size_of::<ImageRgba>() + size_of::<u32>();

/// Jusqu'où une animation se garde entière, et ce que l'on en compose d'avance au-delà.
#[derive(Debug, Clone, Copy)]
pub struct Bornes {
    /// Voir [`BUDGET_ANIMATION`], [`IMAGES_AU_PLUS`] et [`TRAVAIL_AU_PLUS`].
    pub budget: usize,
    pub images: usize,
    pub travail: u64,
    /// Voir [`FILE_AU_PLUS`] et [`OCTETS_DE_LA_FILE`].
    pub file: usize,
    pub octets_de_la_file: usize,
}

impl Default for Bornes {
    fn default() -> Self {
        Self {
            budget: BUDGET_ANIMATION,
            images: IMAGES_AU_PLUS,
            travail: TRAVAIL_AU_PLUS,
            file: FILE_AU_PLUS,
            octets_de_la_file: OCTETS_DE_LA_FILE,
        }
    }
}

impl Bornes {
    /// Vrai si `nombre` images d'une toile de `toile` pixels, lues à `decodee`, se gardent toutes.
    fn gardent(&self, nombre: usize, toile: (u32, u32), decodee: (u32, u32)) -> bool {
        let par_image = octets(decodee) + PAR_IMAGE as u64;
        nombre <= self.images
            && (nombre as u64).saturating_mul(octets(toile) / 4) <= self.travail
            && (nombre as u64).saturating_mul(par_image) <= self.budget as u64
    }

    /// La taille des images composées au fil de l'eau : `voulue` si deux tiennent dans la file, l'une
    /// prête pendant que l'autre se compose ; sinon la plus grande de mêmes proportions.
    fn taille_au_fil(&self, voulue: (u32, u32)) -> (u32, u32) {
        let par_image = (self.octets_de_la_file / 2).saturating_sub(PAR_IMAGE) as f64;
        let rapport = (par_image / octets(voulue) as f64).sqrt();
        if rapport >= 1.0 {
            return voulue;
        }
        let cote = |c: u32| ((f64::from(c) * rapport) as u32).max(1);
        (cote(voulue.0), cote(voulue.1))
    }

    /// Les places de la file, pour des images de `taille` pixels.
    fn places(&self, taille: (u32, u32)) -> usize {
        let par_image = octets(taille) as usize + PAR_IMAGE;
        (self.octets_de_la_file / par_image).min(self.file).max(1)
    }
}

/// Ce que donne la lecture d'un GIF : une animation, ou une image fixe, que lit le lecteur des
/// images (elle s'y zoome).
#[derive(Debug)]
pub enum Gif {
    /// Ses images se gardent toutes ; ou la première seule (voir [`Animation::complete`]).
    Anime(Animation),
    /// Trop pour se garder : ses images se composent d'avance, quelques-unes à la fois.
    AuFil(Fil),
    /// Une seule image dans le fichier, ou une seule qui se compose (la suivante tronquée ou
    /// abîmée).
    Fixe,
}

/// Un GIF animé lu : ses images composées et réduites au cadre, le délai de chacune (en ms), la
/// taille de sa toile, et s'il les garde toutes (faux : la première seule, la sauvegarde d'une
/// image à disposition « précédente » passerait la garde).
#[derive(Debug)]
pub struct Animation {
    pub images: Vec<ImageRgba>,
    pub delais_ms: Vec<u32>,
    pub taille_reelle: (u32, u32),
    pub complete: bool,
}

/// Lit le GIF `chemin` pour un cadre de `cadre_px` pixels physiques à l'échelle `echelle` (la
/// taille de ses images est celle d'une image, `taille_decodee`). Dans les `bornes`, toutes ses
/// images ; au-delà, la première et de quoi composer les suivantes au fil de l'eau. Un GIF tronqué ou
/// abîmé en route garde les images lues avant ; sans aucune, il est illisible, avec une seule, fixe.
/// Une toile au-delà de la garde des images rend `TropGros`. S'arrête entre deux lignes, ou deux lectures
/// du fichier, quand `jeton` est périmé.
pub fn lire_gif(
    chemin: &Path,
    cadre_px: (u32, u32),
    echelle: f32,
    bornes: &Bornes,
    jeton: &Jeton,
) -> Result<Gif, Echec> {
    let fichier = ouvrir_en_partage(chemin)?;
    let decodee = |toile| taille_decodee(toile, cadre_px, echelle);
    // Compté une fois, sans décoder : une image fixe repart aussitôt vers le lecteur des images.
    let Survol {
        nombre,
        toile,
        sauvegarde,
    } = survoler(Flux::nouveau(&fichier, jeton), jeton, |nombre, toile| {
        bornes.gardent(nombre, toile, decodee(toile))
    })?;
    if nombre < 2 {
        return Ok(Gif::Fixe);
    }
    if toile.0 == 0 || toile.1 == 0 {
        return Err(Echec::Illisible);
    }
    if octets(toile) > MEMOIRE_AU_PLUS {
        return Err(Echec::TropGros);
    }
    let complete = octets(toile) + sauvegarde <= MEMOIRE_AU_PLUS;
    let decodee = decodee(toile);
    let au_fil = complete && !bornes.gardent(nombre, toile, decodee);
    let (taille, a_lire) = match (complete, au_fil) {
        (false, _) => (decodee, 1),
        (true, false) => (decodee, nombre),
        // Deux : une seule qui se compose ne bouge pas.
        (true, true) => (bornes.taille_au_fil(decodee), 2),
    };
    (&fichier).rewind().map_err(|_| Echec::Illisible)?;
    let mut gif = decodeur(Flux::nouveau(&fichier, jeton))
        .or_else(|_| sauf_annule(jeton, Err(Echec::Illisible)))?;
    let mut lecture = Lecture::nouvelle(toile, taille, jeton)?;
    let mut images = Vec::new();
    let mut delais_ms = Vec::new();
    while images.len() < a_lire
        && let Some(Composee { image, delai_ms }) = lecture.suivante(&mut gif)?
    {
        images.push(image);
        delais_ms.push(delai_ms);
    }
    match images.len() {
        0 => Err(Echec::Illisible),
        1 if complete => Ok(Gif::Fixe),
        _ if au_fil => Ok(Gif::AuFil(Fil {
            premiere: images.swap_remove(0),
            delai_ms: delais_ms[0],
            taille_reelle: toile,
            source: Source {
                chemin: chemin.to_path_buf(),
                toile,
                taille,
                places: bornes.places(taille),
            },
        })),
        _ => Ok(Gif::Anime(Animation {
            images,
            delais_ms,
            taille_reelle: toile,
            complete,
        })),
    }
}

/// Le délai d'une image, donné en centièmes de seconde : 10 ms ou moins valent 100 ms, comme dans
/// les navigateurs.
pub fn delai_ms(centiemes: u16) -> u32 {
    match u32::from(centiemes) * 10 {
        0..=10 => 100,
        ms => ms,
    }
}

/// Les octets RGBA d'une image de `taille` pixels.
fn octets(taille: (u32, u32)) -> u64 {
    u64::from(taille.0) * u64::from(taille.1) * 4
}

/// Le décodeur du GIF ouvert : des indices de palette, que la composition met en couleurs.
fn decodeur(fichier: Flux) -> Result<Decoder<Flux>, gif::DecodingError> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::Indexed);
    options.read_info(fichier)
}

/// Ce que le survol d'un GIF en apprend, sans rien décoder.
struct Survol {
    /// Ses images, comptées jusqu'à une erreur, à une image plus grande que la toile, ou à ce qu'il
    /// faut en savoir ; 0 s'il ne se lit pas.
    nombre: usize,
    /// L'écran logique, agrandi à la première image qui le déborde (un écran nul ou trop petit,
    /// comme le font les navigateurs).
    toile: (u32, u32),
    /// Les octets de la plus grande sauvegarde qu'il demande : la part de la toile que couvre une
    /// image à disposition « précédente ». Celle de la dernière ne sert à rien : elle ne compte pas.
    sauvegarde: u64,
}

/// Survole les images du GIF, leurs données sautées. S'arrête dès que `gardent` dit que tant d'images ne
/// se gardent pas toutes, si aucune sauvegarde ne peut passer la garde : un très long fichier ne se lit pas
/// en entier avant sa première image.
fn survoler(
    fichier: Flux,
    jeton: &Jeton,
    gardent: impl Fn(usize, (u32, u32)) -> bool,
) -> Result<Survol, Echec> {
    let mut survol = Survol {
        nombre: 0,
        toile: (0, 0),
        sauvegarde: 0,
    };
    let Ok(mut gif) = decodeur(fichier) else {
        return sauf_annule(jeton, Ok(survol));
    };
    let ecran = (u32::from(gif.width()), u32::from(gif.height()));
    let mut de_la_derniere = 0;
    while let Ok(Some(image)) = gif.next_frame_info() {
        let place = rect(image);
        if survol.nombre == 0 {
            survol.toile = (
                ecran.0.max(place.x + place.largeur),
                ecran.1.max(place.y + place.hauteur),
            );
        }
        let toile = survol.toile;
        if octets((place.largeur, place.hauteur)) > octets(toile) {
            break;
        }
        survol.nombre += 1;
        survol.sauvegarde = survol.sauvegarde.max(de_la_derniere);
        de_la_derniere = match (image.dispose, dans_la_toile(place, toile)) {
            (DisposalMethod::Previous, Some(zone)) => octets((zone.largeur, zone.hauteur)),
            _ => 0,
        };
        let trop_grosse = octets(toile) > MEMOIRE_AU_PLUS;
        let sauvegardes_sures = octets(toile) * 2 <= MEMOIRE_AU_PLUS;
        if survol.nombre >= 2
            && (trop_grosse || sauvegardes_sures && !gardent(survol.nombre, toile))
        {
            break;
        }
    }
    sauf_annule(jeton, Ok(survol))
}

/// La place d'une image du GIF sur la toile.
fn rect(image: &gif::Frame) -> Region {
    Region {
        x: u32::from(image.left),
        y: u32::from(image.top),
        largeur: u32::from(image.width),
        hauteur: u32::from(image.height),
    }
}

#[cfg(test)]
mod tests;
