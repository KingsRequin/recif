//! Le lecteur des images, par WIC (R266) : décodée aux pixels de l'écran (jamais entière en
//! mémoire, agrandie par WIC quand elle est petite), redressée selon son orientation EXIF,
//! puis, au zoom, la seule région visible aux pixels qu'elle a à l'écran (R335).
//!
//! Toujours la mise à l'échelle d'abord, la rotation ensuite : WIC tourne une image en la
//! lisant entière, ce qui ne coûte rien sur l'image réduite et tout sur l'originale.

pub(crate) mod entete;
pub(crate) mod etapes;

use std::fs::File;
use std::io::{Cursor, Read, Seek};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use recif_core::apercu::cadrage::{Region, cotes_echanges, region_stockee, taille_decodee};
use recif_core::apercu::{Jeton, date_exif};
use recif_core::entree::DateLocale;
use recif_core::image::ImageRgba;
use windows::Win32::Foundation::{S_OK, WINCODEC_ERR_COMPONENTNOTFOUND};
use windows::Win32::Graphics::Imaging::{
    IWICBitmapCodecInfo, IWICBitmapDecoder, IWICBitmapFrameDecode, IWICBitmapSource,
    IWICImagingFactory, IWICPixelFormatInfo2, WICComponentEnumerateDefault,
    WICDecodeMetadataCacheOnDemand, WICDecoder, WICPixelFormatNumericRepresentationIndexed,
};
use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE};
use windows::core::{HRESULT, Interface, PCWSTR, w};

use self::entete::{MEMOIRE_AU_PLUS, memoire_du_decodage, se_lit_par_bandes};
use self::etapes::{convertir, couper, en_memoire, orienter, pixels, redimensionner};
use crate::Echec;
use crate::com::fabrique_wic;
use crate::proprietes::Valeur;

/// Une image lue : décodée à la taille du cadre, orientée ; sa taille réelle (orientée) et la
/// date de prise de vue que dit son EXIF.
#[derive(Debug)]
pub struct ImageLue {
    pub image: ImageRgba,
    pub taille_reelle: (u32, u32),
    pub prise_le: Option<DateLocale>,
}

/// Décode l'image `chemin` pour un cadre de `cadre_px` pixels physiques à l'échelle `echelle` :
/// entière dedans, une petite image à `echelle` pixels par pixel réel. S'arrête entre deux
/// bandes quand `jeton` est périmé.
pub fn decoder(
    chemin: &Path,
    cadre_px: (u32, u32),
    echelle: f32,
    jeton: &Jeton,
) -> Result<ImageLue, Echec> {
    decoder_sous(chemin, cadre_px, echelle, u64::MAX, jeton)
}

/// Comme [`decoder`] ; une image que WIC décoderait d'un bloc est refusée si elle prend plus de `memoire` octets.
pub fn decoder_sous(
    chemin: &Path,
    cadre_px: (u32, u32),
    echelle: f32,
    memoire: u64,
    jeton: &Jeton,
) -> Result<ImageLue, Echec> {
    let wic = fabrique()?;
    let image = ouvrir(&wic, chemin)?;
    image.tenir_sous(memoire)?;
    decoder_entiere(&wic, &image, cadre_px, echelle, jeton)
}

/// Décode l'image `octets`, gardée en mémoire (la page d'un PDF, une image d'archive), comme
/// [`decoder`].
pub fn decoder_octets(
    octets: &[u8],
    cadre_px: (u32, u32),
    echelle: f32,
    jeton: &Jeton,
) -> Result<ImageLue, Echec> {
    decoder_octets_sous(octets, cadre_px, echelle, u64::MAX, jeton)
}

/// Comme [`decoder_octets`], sous la borne de [`decoder_sous`].
pub fn decoder_octets_sous(
    octets: &[u8],
    cadre_px: (u32, u32),
    echelle: f32,
    memoire: u64,
    jeton: &Jeton,
) -> Result<ImageLue, Echec> {
    let par_bandes = garder(&mut Cursor::new(octets))?;
    let wic = fabrique()?;
    // SAFETY: le flux lit `octets` sans copie ; lui et tout ce qui le lit meurent avant la fin
    // de cette fonction, l'image rendue est une copie.
    let decodeur = unsafe {
        let flux = wic.CreateStream().map_err(echec)?;
        flux.InitializeFromMemory(octets).map_err(echec)?;
        wic.CreateDecoderFromStream(&flux, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(echec)?
    };
    let image = Ouverte::depuis(decodeur, None, par_bandes)?;
    image.tenir_sous(memoire)?;
    decoder_entiere(&wic, &image, cadre_px, echelle, jeton)
}

/// Décode `region` (en pixels réels du repère orienté) de l'image `chemin` à `sortie_px`
/// pixels physiques : WIC ne lit que ce qu'il faut de l'image et ne tourne que le petit
/// résultat. Réduite, la région est tirée de l'image entière mise à l'échelle de la sortie (un
/// JPEG se réduit en se décodant) ; agrandie, elle est coupée d'abord, puis agrandie en
/// bicubique (R335).
pub fn decoder_region(
    chemin: &Path,
    region: Region,
    sortie_px: (u32, u32),
    jeton: &Jeton,
) -> Result<ImageRgba, Echec> {
    let wic = fabrique()?;
    let image = ouvrir(&wic, chemin)?;
    let region = dans_l_image(region, image.vue());
    let sortie = (sortie_px.0.max(1), sortie_px.1.max(1));
    // Dans le repère stocké : la région et sa sortie.
    let stockee = region_stockee(region, image.orientation, image.taille);
    let sortie_stockee = image.vers_le_stocke(sortie);
    let source = image.source(&wic)?;
    let morceau = if sortie_stockee.0 >= stockee.largeur || sortie_stockee.1 >= stockee.hauteur {
        let coupee = couper(&wic, &source, stockee)?;
        redimensionner(
            &wic,
            &coupee,
            (stockee.largeur, stockee.hauteur),
            sortie_stockee,
        )?
    } else {
        let echelle = (
            f64::from(sortie_stockee.0) / f64::from(stockee.largeur),
            f64::from(sortie_stockee.1) / f64::from(stockee.hauteur),
        );
        let entiere = (
            ((f64::from(image.taille.0) * echelle.0).round() as u32).max(sortie_stockee.0),
            ((f64::from(image.taille.1) * echelle.1).round() as u32).max(sortie_stockee.1),
        );
        let reduite = redimensionner(&wic, &source, image.taille, entiere)?;
        let x =
            ((f64::from(stockee.x) * echelle.0).round() as u32).min(entiere.0 - sortie_stockee.0);
        let y =
            ((f64::from(stockee.y) * echelle.1).round() as u32).min(entiere.1 - sortie_stockee.1);
        couper(
            &wic,
            &reduite,
            Region {
                x,
                y,
                largeur: sortie_stockee.0,
                hauteur: sortie_stockee.1,
            },
        )?
    };
    let stocke = pixels(&wic, &morceau, sortie_stockee, Some(jeton))?;
    tourner(&wic, stocke, image.orientation, sortie)
}

/// L'échec que dit un code de WIC : un format sans codec installé (HEIC sans son extension)
/// n'a pas de lecteur, il garde sa fiche (R269) ; tout le reste est illisible.
pub fn echec_de_wic(code: HRESULT) -> Echec {
    if code == WINCODEC_ERR_COMPONENTNOTFOUND {
        Echec::SansLecteur
    } else {
        Echec::Illisible
    }
}

fn echec(erreur: windows::core::Error) -> Echec {
    echec_de_wic(erreur.code())
}

fn fabrique() -> Result<IWICImagingFactory, Echec> {
    fabrique_wic().map_err(echec)
}

/// Refuse, d'après son en-tête, une image dont le décodage prendrait plus de
/// [`MEMOIRE_AU_PLUS`] quelle que soit la sortie (R342). Rend vrai si elle se lit par bandes.
fn garder(lecteur: &mut (impl Read + Seek)) -> Result<bool, Echec> {
    match memoire_du_decodage(lecteur) {
        Ok(Some(memoire)) if memoire > MEMOIRE_AU_PLUS => Err(Echec::TropGros),
        _ => Ok(se_lit_par_bandes(lecteur).unwrap_or(false)),
    }
}

/// L'image `chemin`, ouverte par Récif sans rien interdire aux autres : elle se renomme, se
/// déplace ou s'efface pendant qu'elle se lit (WIC, seul, l'ouvrirait sans partage
/// d'effacement). WIC choisit son codec d'après le contenu : un contenu qu'aucun ne reconnaît
/// rend « composant introuvable », que l'extension soit d'un format sans codec installé (sans
/// lecteur) ou d'un format connu dont le contenu ment ou est abîmé (illisible).
fn ouvrir(wic: &IWICImagingFactory, chemin: &Path) -> Result<Ouverte, Echec> {
    let mut fichier = ouvrir_en_partage(chemin)?;
    let par_bandes = garder(&mut fichier)?;
    fichier.rewind().map_err(|_| Echec::Illisible)?;
    // SAFETY: la poignée est ouverte en lecture ; `Ouverte` la garde jusqu'après le décodeur
    // et tout ce qui en est tiré (WIC ne la ferme pas et la veut vivante tant qu'il vit).
    let decodeur = unsafe {
        wic.CreateDecoderFromFileHandle(
            fichier.as_raw_handle() as usize,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )
    }
    .map_err(|erreur| match echec(erreur) {
        Echec::SansLecteur if codec_de_l_extension(wic, chemin) => Echec::Illisible,
        autre => autre,
    })?;
    Ouverte::depuis(decodeur, Some(fichier), par_bandes)
}

/// `chemin` ouvert en lecture sans rien interdire aux autres : il se renomme, se déplace ou
/// s'efface pendant qu'il se lit (R346).
pub(crate) fn ouvrir_en_partage(chemin: &Path) -> Result<File, Echec> {
    File::options()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .open(chemin)
        .map_err(|_| Echec::Illisible)
}

/// Vrai si un codec installé dit lire l'extension de `chemin` (« .jpg » dans
/// « .jpeg,.jpe,.jpg,.jfif,.exif »).
fn codec_de_l_extension(wic: &IWICImagingFactory, chemin: &Path) -> bool {
    let Some(extension) = chemin.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let extension = format!(".{}", extension.to_lowercase());
    // SAFETY: appels COM sur des objets valides ; le tampon local vit pendant chaque appel.
    let Ok(codecs) = (unsafe {
        wic.CreateComponentEnumerator(WICDecoder.0 as u32, WICComponentEnumerateDefault.0 as u32)
    }) else {
        return false;
    };
    let mut tampon = [0u16; 512];
    loop {
        let mut suivant = [None];
        // SAFETY: un élément demandé, un élément de place.
        if unsafe { codecs.Next(&mut suivant, None) } != S_OK {
            return false;
        }
        let Some(info) = suivant[0]
            .take()
            .and_then(|c| c.cast::<IWICBitmapCodecInfo>().ok())
        else {
            continue;
        };
        let mut long = 0;
        // SAFETY: le tampon et sa longueur vont ensemble ; `long` est local.
        if unsafe { info.GetFileExtensions(&mut tampon, &mut long) }.is_err() {
            continue;
        }
        let extensions = String::from_utf16_lossy(&tampon[..(long as usize).min(tampon.len())]);
        if extensions
            .trim_end_matches('\0')
            .split(',')
            .any(|e| e.trim().eq_ignore_ascii_case(&extension))
        {
            return true;
        }
    }
}

/// L'image entière, à la taille de son ajusté à l'écran.
fn decoder_entiere(
    wic: &IWICImagingFactory,
    image: &Ouverte,
    cadre_px: (u32, u32),
    echelle: f32,
    jeton: &Jeton,
) -> Result<ImageLue, Echec> {
    let vue = image.vue();
    let decodee = taille_decodee(vue, cadre_px, echelle);
    let stockee = image.vers_le_stocke(decodee);
    let a_l_echelle = redimensionner(wic, &image.source(wic)?, image.taille, stockee)?;
    let stocke = pixels(wic, &a_l_echelle, stockee, Some(jeton))?;
    Ok(ImageLue {
        image: tourner(wic, stocke, image.orientation, decodee)?,
        taille_reelle: vue,
        prise_le: prise_le(&image.image),
    })
}

/// `stocke`, des pixels du repère stocké, redressée selon `orientation` : `taille` pixels vus.
fn tourner(
    wic: &IWICImagingFactory,
    stocke: ImageRgba,
    orientation: u16,
    taille: (u32, u32),
) -> Result<ImageRgba, Echec> {
    if !(2..=8).contains(&orientation) {
        return Ok(stocke);
    }
    let source = en_memoire(wic, &stocke)?;
    // Une image décodée, en mémoire : rien à interrompre.
    pixels(wic, &orienter(wic, &source, orientation)?, taille, None)
}

/// La première image d'un fichier, sa taille stockée et son orientation EXIF (1 à 8) ; son
/// décodeur, et le fichier ouvert par Récif, qui lui survit.
struct Ouverte {
    image: IWICBitmapFrameDecode,
    taille: (u32, u32),
    orientation: u16,
    par_bandes: bool,
    _decodeur: IWICBitmapDecoder,
    /// Fermé le dernier : WIC le lit tant que le décodeur vit.
    _fichier: Option<File>,
}

impl Ouverte {
    fn depuis(
        decodeur: IWICBitmapDecoder,
        fichier: Option<File>,
        par_bandes: bool,
    ) -> Result<Self, Echec> {
        // SAFETY: décodeur valide ; les tailles sont écrites dans des variables locales.
        let (image, taille) = unsafe {
            let image = decodeur.GetFrame(0).map_err(echec)?;
            let (mut l, mut h) = (0, 0);
            image.GetSize(&mut l, &mut h).map_err(echec)?;
            (image, (l, h))
        };
        if taille.0 == 0 || taille.1 == 0 {
            return Err(Echec::Illisible);
        }
        let orientation = orientation(&image);
        Ok(Self {
            image,
            taille,
            orientation,
            par_bandes,
            _decodeur: decodeur,
            _fichier: fichier,
        })
    }

    /// Refuse celle dont tous les pixels, gardés ensemble, prendraient plus de `memoire` octets.
    fn tenir_sous(&self, memoire: u64) -> Result<(), Echec> {
        let entiere = u64::from(self.taille.0) * u64::from(self.taille.1) * 4;
        match self.par_bandes || entiere <= memoire {
            true => Ok(()),
            false => Err(Echec::TropGros),
        }
    }

    /// La taille telle qu'on voit l'image.
    fn vue(&self) -> (u32, u32) {
        self.vers_le_stocke(self.taille)
    }

    /// Une taille du repère orienté dans le repère stocké, et inversement : un quart de tour
    /// échange les côtés.
    fn vers_le_stocke(&self, (l, h): (u32, u32)) -> (u32, u32) {
        if cotes_echanges(self.orientation) {
            (h, l)
        } else {
            (l, h)
        }
    }

    /// L'image à mettre à l'échelle : telle quelle quand elle est opaque, sans palette et d'au
    /// plus 32 bits par pixel (un JPEG se réduit alors en se décodant) ; sinon convertie
    /// d'abord en RGBA prémultiplié, pour que le bicubique mêle justement les pixels
    /// transparents.
    fn source(&self, wic: &IWICImagingFactory) -> Result<IWICBitmapSource, Echec> {
        let source: IWICBitmapSource = self.image.cast().map_err(echec)?;
        if opaque_et_simple(wic, &self.image) {
            Ok(source)
        } else {
            convertir(wic, &source)
        }
    }
}

/// La métadonnée `requete` de l'image, vide si elle n'en a pas.
fn metadonnee(image: &IWICBitmapFrameDecode, requete: PCWSTR) -> Valeur {
    let mut valeur = Valeur::default();
    // SAFETY: requête constante terminée ; la valeur est à nous, rendue par `Valeur`.
    let _ = unsafe {
        image
            .GetMetadataQueryReader()
            .and_then(|lecteur| lecteur.GetMetadataByName(requete, &mut valeur.0))
    };
    valeur
}

/// L'orientation EXIF de l'image (`System.Photo.Orientation`), 1 quand elle n'en dit rien.
fn orientation(image: &IWICBitmapFrameDecode) -> u16 {
    match metadonnee(image, w!("System.Photo.Orientation")).entier() {
        Some(o @ 1..=8) => o as u16,
        _ => 1,
    }
}

/// La date de prise de vue de l'EXIF (`DateTimeOriginal`, balise 36867), telle que l'appareil
/// l'a écrite : dans un JPEG (APP1) ou un TIFF (R338).
fn prise_le(image: &IWICBitmapFrameDecode) -> Option<DateLocale> {
    [
        w!("/app1/ifd/exif/{ushort=36867}"),
        w!("/ifd/exif/{ushort=36867}"),
    ]
    .into_iter()
    .find_map(|requete| date_exif(&metadonnee(image, requete).texte()?))
}

/// Vrai si l'image est opaque, sans palette et d'au plus 32 bits par pixel ; faux dans le doute.
fn opaque_et_simple(wic: &IWICImagingFactory, image: &IWICBitmapFrameDecode) -> bool {
    let simple = || -> windows::core::Result<bool> {
        // SAFETY: appels COM sur des objets valides ; le GUID vit pendant l'appel.
        unsafe {
            let format = image.GetPixelFormat()?;
            let info: IWICPixelFormatInfo2 = wic.CreateComponentInfo(&format)?.cast()?;
            Ok(!info.SupportsTransparency()?.as_bool()
                && info.GetBitsPerPixel()? <= 32
                && info.GetNumericRepresentation()? != WICPixelFormatNumericRepresentationIndexed)
        }
    };
    simple().unwrap_or(false)
}

/// `region` ramenée dans une image de `vue` pixels, au moins 1 × 1.
fn dans_l_image(region: Region, vue: (u32, u32)) -> Region {
    let x = region.x.min(vue.0 - 1);
    let y = region.y.min(vue.1 - 1);
    Region {
        x,
        y,
        largeur: region.largeur.clamp(1, vue.0 - x),
        hauteur: region.hauteur.clamp(1, vue.1 - y),
    }
}

#[cfg(test)]
pub(crate) mod tests;
