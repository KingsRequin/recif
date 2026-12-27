//! La lecture d'un GIF image par image : chaque image se décode ligne à ligne sur la toile, une
//! image WIC verrouillée par parts, se compose selon sa disposition (`composition`), puis la
//! toile est réduite à la taille des images montrées. Celles qu'on garde et celles du fil de l'eau
//! passent par ici.

use gif::{Decoder, DisposalMethod};
use recif_core::apercu::Jeton;
use recif_core::apercu::cadrage::Region;
use recif_core::image::ImageRgba;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPRGBA, IWICBitmap, IWICBitmapLock, IWICBitmapSource,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapLockWrite, WICRect,
};
use windows::core::Interface;

use super::composition::{Calque, Zone, dans_la_toile, ligne_entrelacee, poser_la_ligne};
use super::flux::{Flux, sauf_annule};
use super::{delai_ms, octets, rect};
use crate::Echec;
use crate::com::fabrique_wic;
use crate::image::echec_de_wic;
use crate::image::entete::MEMOIRE_AU_PLUS;
use crate::image::etapes::{pixels, redimensionner};

/// Ce que la lecture d'une image du GIF retient de son en-tête.
struct Entete {
    rect: Region,
    entrelacee: bool,
    transparent: Option<u8>,
    disposition: DisposalMethod,
    delai_ms: u32,
    palette: Vec<u8>,
}

impl Entete {
    fn de(gif: &Decoder<Flux>) -> Option<Self> {
        let image = gif.current_frame_info()?;
        let palette = image
            .palette
            .clone()
            .or_else(|| gif.global_palette().map(<[u8]>::to_vec))?;
        Some(Self {
            rect: rect(image),
            entrelacee: image.interlaced,
            transparent: image.transparent,
            disposition: image.dispose,
            delai_ms: delai_ms(image.delay),
            palette,
        })
    }
}

/// Une image composée et réduite, et son délai.
pub(super) struct Composee {
    pub image: ImageRgba,
    pub delai_ms: u32,
}

/// Ce que la disposition de la dernière image posée demande avant la suivante.
enum Suite {
    /// Rien : elle reste, ou elle est la première à venir.
    Garder,
    Effacer(Region),
    Remettre(Region, Vec<u8>),
    /// Remettre ce qui n'a pas pu se sauvegarder sous la garde : la lecture s'arrête là.
    Perdue,
}

/// Une lecture en cours : la toile (une image WIC, que le réducteur lit sans copie) et la taille
/// des images réduites.
pub(super) struct Lecture<'a> {
    wic: IWICImagingFactory,
    toile: IWICBitmap,
    taille: (u32, u32),
    decodee: (u32, u32),
    jeton: &'a Jeton,
    suite: Suite,
}

impl<'a> Lecture<'a> {
    pub(super) fn nouvelle(
        taille: (u32, u32),
        decodee: (u32, u32),
        jeton: &'a Jeton,
    ) -> Result<Self, Echec> {
        let wic = fabrique_wic().map_err(|e| echec_de_wic(e.code()))?;
        // SAFETY: appel COM sur une fabrique valide ; le GUID est une constante.
        let toile = unsafe {
            wic.CreateBitmap(
                taille.0,
                taille.1,
                &GUID_WICPixelFormat32bppPRGBA,
                WICBitmapCacheOnLoad,
            )
        }
        .map_err(|e| echec_de_wic(e.code()))?;
        let mut lecture = Self {
            wic,
            toile,
            taille,
            decodee,
            jeton,
            suite: Suite::Garder,
        };
        // WIC ne dit pas que sa mémoire est mise à zéro.
        lecture.recommencer()?;
        Ok(lecture)
    }

    /// La toile transparente, comme avant la première image.
    pub(super) fn recommencer(&mut self) -> Result<(), Echec> {
        self.suite = Suite::Garder;
        self.verrouiller(Region {
            x: 0,
            y: 0,
            largeur: self.taille.0,
            hauteur: self.taille.1,
        })?
        .zone()
        .effacer();
        Ok(())
    }

    /// Compose l'image suivante du GIF ; `None` à sa fin, ou là où il est tronqué, abîmé, ou demande
    /// plus que la garde. Une image à disposition « précédente » dont la sauvegarde ne tient pas se pose
    /// quand même : dernière, rien ne la remet.
    pub(super) fn suivante(&mut self, gif: &mut Decoder<Flux>) -> Result<Option<Composee>, Echec> {
        if !matches!(gif.next_frame_info(), Ok(Some(_))) {
            return sauf_annule(self.jeton, Ok(None));
        }
        match std::mem::replace(&mut self.suite, Suite::Garder) {
            Suite::Garder => {}
            Suite::Effacer(zone) => self.verrouiller(zone)?.zone().effacer(),
            Suite::Remettre(zone, avant) => self.verrouiller(zone)?.zone().remettre(&avant),
            Suite::Perdue => return Ok(None),
        }
        let Some(entete) = Entete::de(gif) else {
            return Ok(None);
        };
        // Une image plus grande que la toile n'est pas d'un GIF sain : la lecture s'arrête là,
        // sans décoder ses lignes.
        if octets((entete.rect.largeur, entete.rect.hauteur)) > octets(self.taille) {
            return Ok(None);
        }
        let zone = dans_la_toile(entete.rect, self.taille);
        self.suite = match (entete.disposition, zone) {
            (DisposalMethod::Background, Some(zone)) => Suite::Effacer(zone),
            (DisposalMethod::Previous, Some(zone)) => {
                let sauvegarde = octets((zone.largeur, zone.hauteur));
                if octets(self.taille) + sauvegarde <= MEMOIRE_AU_PLUS {
                    Suite::Remettre(zone, self.verrouiller(zone)?.zone().copie())
                } else {
                    Suite::Perdue
                }
            }
            _ => Suite::Garder,
        };
        if !self.poser(gif, &entete, zone)? {
            return Ok(None);
        }
        Ok(Some(Composee {
            image: self.reduire()?,
            delai_ms: entete.delai_ms,
        }))
    }

    /// Décode l'image annoncée ligne à ligne sur `zone`, la part de la toile qu'elle couvre.
    /// Faux si le GIF s'arrête au milieu (tronqué, abîmé) : cette image n'est pas gardée. Des
    /// données plus courtes que l'image laissent le reste de la toile tel quel.
    fn poser(
        &self,
        gif: &mut Decoder<Flux>,
        entete: &Entete,
        zone: Option<Region>,
    ) -> Result<bool, Echec> {
        let calque = Calque {
            rect: entete.rect,
            palette: &entete.palette,
            transparent: entete.transparent,
        };
        let mut verrou = zone.map(|zone| self.verrouiller(zone)).transpose()?;
        let mut ligne = vec![0u8; entete.rect.largeur as usize];
        for rang in 0..entete.rect.hauteur {
            if self.jeton.perime() {
                return Err(Echec::Annule);
            }
            match gif.fill_buffer(&mut ligne) {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => return sauf_annule(self.jeton, Ok(false)),
            }
            let y = if entete.entrelacee {
                ligne_entrelacee(rang, entete.rect.hauteur)
            } else {
                rang
            };
            if let Some(verrou) = verrou.as_mut() {
                poser_la_ligne(&mut verrou.zone(), &calque, y, &ligne);
            }
        }
        Ok(true)
    }

    /// La toile réduite (ou agrandie, à l'échelle de l'écran) à la taille des images montrées.
    fn reduire(&self) -> Result<ImageRgba, Echec> {
        let source: IWICBitmapSource = self.toile.cast().map_err(|e| echec_de_wic(e.code()))?;
        let a_la_taille = redimensionner(&self.wic, &source, self.taille, self.decodee)?;
        pixels(&self.wic, &a_la_taille, self.decodee, Some(self.jeton))
    }

    /// La part `rect` de la toile, verrouillée en écriture tant que le verrou vit.
    fn verrouiller(&self, rect: Region) -> Result<Verrou, Echec> {
        let wic_rect = WICRect {
            X: rect.x as i32,
            Y: rect.y as i32,
            Width: rect.largeur as i32,
            Height: rect.hauteur as i32,
        };
        let echec = |e: windows::core::Error| echec_de_wic(e.code());
        // SAFETY: le rectangle est dans la toile (au plus 128 Mio, donc des côtés de moins de
        // 2³¹) et vit pendant l'appel ; le pointeur et la taille rendus sont gardés avec le verrou
        // qui les tient valides.
        unsafe {
            let verrou = self
                .toile
                .Lock(&wic_rect, WICBitmapLockWrite.0 as u32)
                .map_err(echec)?;
            let pas = verrou.GetStride().map_err(echec)? as usize;
            let (mut taille, mut debut) = (0u32, std::ptr::null_mut());
            verrou
                .GetDataPointer(&mut taille, &mut debut)
                .map_err(echec)?;
            if debut.is_null()
                || (taille as usize) < (rect.hauteur as usize - 1) * pas + rect.largeur as usize * 4
            {
                return Err(Echec::Illisible);
            }
            Ok(Verrou {
                debut,
                taille: taille as usize,
                pas,
                rect,
                _verrou: verrou,
            })
        }
    }
}

/// Une part de la toile verrouillée : ses octets restent à nous tant qu'il vit.
struct Verrou {
    debut: *mut u8,
    taille: usize,
    pas: usize,
    rect: Region,
    _verrou: IWICBitmapLock,
}

impl Verrou {
    fn zone(&mut self) -> Zone<'_> {
        // SAFETY: WIC garantit `taille` octets à `debut` tant que le verrou vit, et il vit au
        // moins autant que l'emprunt rendu ; personne d'autre ne les lit pendant ce temps.
        let octets = unsafe { std::slice::from_raw_parts_mut(self.debut, self.taille) };
        Zone {
            octets,
            pas: self.pas,
            rect: self.rect,
        }
    }
}
