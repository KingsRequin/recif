//! Un son : sa forme d'onde (R273), réduite pendant que symphonia le décode, et ses étiquettes avec
//! sa pochette, lues par lofty. Les deux sont deux lectures : les étiquettes viennent tout de suite,
//! l'onde d'un long fichier prend des secondes. Rien ne s'alloue d'après la durée annoncée.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::{FileType, TaggedFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, Tag, TagType};
use recif_core::apercu::Jeton;
use recif_core::apercu::onde::Onde;
use recif_core::image::ImageRgba;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;

use crate::Echec;
use crate::image::decoder_octets;
use crate::programme::propre;
use crate::source::Source;

/// Les colonnes de la forme d'onde.
pub const COLONNES_ONDE: usize = 400;
/// Au-delà, un son n'a pas d'onde.
pub const TAILLE_MAX_ONDE: u64 = 200 * 1024 * 1024;
/// Ce que la recherche des étiquettes lit au plus. Lofty garde toutes les images d'un fichier, et
/// cherche le premier son jusqu'au bout de celui qui n'en a pas (un téléchargement en cours).
const LUS_MAX: u64 = 64 << 20;
/// La même borne sans les images, que lofty lit sans les garder : des étiquettes ID3v2 entières.
const LUS_MAX_SANS_IMAGES: u64 = 256 << 20;
/// Ce qui se lit encore une fois la part permise finie : les étiquettes de la fin du fichier.
const FIN_MAX: u64 = 1 << 20;
/// Les erreurs de suite avant de tenir le reste d'un fichier pour perdu.
const TROUS_MAX: u32 = 1000;
/// Les images essayées avant de renoncer à une pochette.
const ESSAIS_MAX: usize = 4;

/// Ce que les étiquettes d'un son disent, chacune sur une ligne ; vide pour un fichier qui n'en a
/// pas ou ne se lit pas.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Etiquettes {
    pub titre: Option<String>,
    pub artiste: Option<String>,
    pub album: Option<String>,
    pub annee: Option<u32>,
    /// Entière dans un carré du côté demandé, qu'elle touche.
    pub pochette: Option<ImageRgba>,
}

/// Le pic de chacune des [`COLONNES_ONDE`] parts du son `chemin`, le plus grand à 255.
pub fn onde(chemin: &Path, jeton: &Jeton) -> Result<Vec<u8>, Echec> {
    let onde = decoder(chemin, jeton);
    // Une lecture coupée par le jeton passe pour la fin du fichier.
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    onde
}

fn decoder(chemin: &Path, jeton: &Jeton) -> Result<Vec<u8>, Echec> {
    let source = Source::ouvrir(chemin, jeton).map_err(|_| Echec::Illisible)?;
    if source.longueur() > TAILLE_MAX_ONDE {
        return Err(Echec::TropGros);
    }
    let mut indice = Hint::new();
    if let Some(extension) = chemin.extension().and_then(|e| e.to_str()) {
        indice.with_extension(extension);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &indice,
            MediaSourceStream::new(Box::new(source), Default::default()),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| Echec::Illisible)?;
    let (mut piste, mut decodeur) = piste_a_decoder(format.as_ref())?;
    let mut onde = Onde::nouvelle(COLONNES_ONDE);
    let mut bloc: Vec<f32> = Vec::new();
    let mut vide = true;
    let mut trous = 0;
    // Un fichier tronqué finit comme un fichier entier : l'onde de ce qu'il a.
    while trous <= TROUS_MAX {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        match format.next_packet() {
            Ok(Some(paquet)) if paquet.track_id == piste => {
                trous = 0;
                // Un paquet abîmé se saute, comme à la lecture.
                if let Ok(son) = decodeur.decode(&paquet) {
                    son.copy_to_vec_interleaved(&mut bloc);
                    vide &= bloc.is_empty();
                    onde.ajouter(&bloc);
                }
            }
            Ok(Some(_)) => {}
            // Un OGG de plusieurs morceaux mis bout à bout.
            Err(Error::ResetRequired) => {
                let Ok(suite) = piste_a_decoder(format.as_ref()) else {
                    break;
                };
                (piste, decodeur) = suite;
            }
            // Un trou : la lecture reprend après lui, comme celle de mpv.
            Err(Error::DecodeError(_) | Error::Unsupported(_)) => trous += 1,
            Ok(None) | Err(_) => break,
        }
    }
    if vide {
        return Err(Echec::Illisible);
    }
    Ok(onde.finir())
}

/// La piste que la lecture fait entendre, et de quoi la décoder.
fn piste_a_decoder(format: &dyn FormatReader) -> Result<(u32, Box<dyn AudioDecoder>), Echec> {
    let piste = format
        .default_track(TrackType::Audio)
        .ok_or(Echec::Illisible)?;
    let codage = piste.codec_params.as_ref().and_then(|p| p.audio());
    let decodeur = symphonia::default::get_codecs()
        .make_audio_decoder(
            codage.ok_or(Echec::SansLecteur)?,
            &AudioDecoderOptions::default(),
        )
        .map_err(|_| Echec::SansLecteur)?;
    Ok((piste.id, decodeur))
}

impl MediaSource for Source {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.longueur())
    }
}

/// Les étiquettes du son `chemin`, sa pochette entière dans `cote_px` pixels physiques de côté
/// (COM entré sur le fil).
pub fn etiquettes(chemin: &Path, cote_px: u32, jeton: &Jeton) -> Etiquettes {
    let lire = |images, lus_max| {
        let source = Source::ouvrir(chemin, jeton).ok()?;
        etiquete(chemin, &mut Bornee::nouvelle(source, lus_max), images)
    };
    let Some(lu) = lire(true, LUS_MAX).or_else(|| lire(false, LUS_MAX_SANS_IMAGES)) else {
        return Etiquettes::default();
    };
    // ID3v1 coupe à trente signes : il passe en dernier.
    let mut toutes: Vec<&Tag> = lu.primary_tag().into_iter().chain(lu.tags()).collect();
    toutes.sort_by_key(|tag| tag.tag_type() == TagType::Id3v1);
    let texte = |lire: fn(&Tag) -> Option<std::borrow::Cow<'_, str>>| {
        toutes
            .iter()
            .find_map(|tag| lire(tag).and_then(|texte| propre(&texte)))
    };
    Etiquettes {
        titre: texte(|tag| tag.title()),
        artiste: texte(|tag| tag.artist()),
        album: texte(|tag| tag.album()),
        annee: toutes
            .iter()
            .find_map(|tag| tag.date().map(|d| d.year.into()).filter(|&annee| annee > 0)),
        pochette: pochette(&toutes, cote_px, jeton),
    }
}

/// Le devant de la pochette, sinon la première image qui se lit.
fn pochette(toutes: &[&Tag], cote_px: u32, jeton: &Jeton) -> Option<ImageRgba> {
    let mut images: Vec<_> = toutes.iter().flat_map(|tag| tag.pictures()).collect();
    images.sort_by_key(|image| image.pic_type() != PictureType::CoverFront);
    images.into_iter().take(ESSAIS_MAX).find_map(|image| {
        // À cette échelle, une petite image s'agrandit jusqu'à toucher le carré.
        decoder_octets(image.data(), (cote_px, cote_px), cote_px as f32, jeton)
            .ok()
            .map(|lue| lue.image)
    })
}

/// Le fichier `chemin`, lu dans `source` par lofty, avec ou sans ses images.
fn etiquete(chemin: &Path, source: &mut Bornee, images: bool) -> Option<TaggedFile> {
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(images);
    let sonde = match FileType::from_path(chemin) {
        Some(genre) => Probe::with_file_type(source, genre),
        None => Probe::new(source),
    };
    sonde.options(options).guess_file_type().ok()?.read().ok()
}

/// Une source qui ne rend que `reste` octets, où qu'ils soient, puis échoue : lofty arrête sa
/// recherche, et a encore [`FIN_MAX`] octets pour ce qui suit.
struct Bornee {
    source: Source,
    reste: u64,
    fin: u64,
}

impl Bornee {
    fn nouvelle(source: Source, reste: u64) -> Self {
        Self {
            source,
            reste,
            fin: FIN_MAX,
        }
    }
}

impl Read for Bornee {
    fn read(&mut self, sortie: &mut [u8]) -> io::Result<usize> {
        let lus = self.source.read(sortie)?;
        let Some(reste) = self.reste.checked_sub(lus as u64) else {
            self.reste = std::mem::take(&mut self.fin);
            return Err(io::Error::other("trop d'octets lus"));
        };
        self.reste = reste;
        Ok(lus)
    }
}

impl Seek for Bornee {
    fn seek(&mut self, vers: SeekFrom) -> io::Result<u64> {
        self.source.seek(vers)
    }
}

#[cfg(test)]
mod tests;
