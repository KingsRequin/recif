//! Les images liées d'un SVG (`<image href>`, R352). Celles écrites dans le SVG (`data:`) se
//! lisent comme resvg le fait, un SVGZ décompressé sous la borne. Un fichier lié ne se lit que
//! dans le dossier du SVG ou en dessous, sous la taille d'un SVG : jamais un chemin absolu, un
//! `..`, un lecteur ou une adresse (`C:`, `file:`, `http:`), ni un partage réseau (`\\serveur`,
//! que Windows ouvrirait en lui donnant l'identité de la session).
//!
//! Toutes prennent sur ce qui reste de la garde après le SVG : leurs octets, que l'arbre garde, et
//! pour un SVG lié le poids de ses arbres. Au-delà, l'image est laissée de côté. Rien ne se lit,
//! ne se décompresse ni ne s'analyse qui ne tienne dans ce reste (R375) : un fichier plus gros,
//! un SVGZ qui décompresserait plus, un SVG dont l'analyse se chiffre plus.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use resvg::usvg::{ImageHrefResolver, ImageKind, Options};

use super::{SVG_AU_PLUS, analyser, decompresser, lire_les_octets};
use crate::Echec;

/// Ce que lit resvg d'une image écrite dans le SVG : selon son type, ou ses premiers octets.
type Lecteur = dyn Fn(&str, Arc<Vec<u8>>, &Options) -> Option<ImageKind> + Send + Sync;

/// Ce qui lit les images d'un SVG, chacune prise sur `reste` octets (partagés avec les SVG liés,
/// dont les images passent aussi par ici).
pub(super) fn resolveur(reste: Arc<AtomicU64>) -> ImageHrefResolver<'static> {
    let resvg: Arc<Lecteur> = Arc::from(ImageHrefResolver::default_data_resolver());
    let ecrites: Arc<Lecteur> = {
        let reste = Arc::clone(&reste);
        Arc::new(move |type_mime, octets, options| {
            let octets = decompressee(octets, restant(&reste))?;
            prendre(&reste, cout(type_mime, &octets, restant(&reste))?)?;
            resvg(type_mime, octets, options)
        })
    };
    let liees = Arc::clone(&ecrites);
    ImageHrefResolver {
        resolve_data: Box::new(move |type_mime, octets, options| {
            ecrites(type_mime, octets, options)
        }),
        resolve_string: Box::new(move |lien, options| {
            // Un fichier plus gros que ce qui reste ne se lit pas : son tampon y prendrait (R375).
            let plafond = SVG_AU_PLUS.min(restant(&reste));
            let octets = lire_les_octets(&dans_le_dossier(lien, options)?, plafond).ok()?;
            // Comme une image écrite sans type : une image si ses octets le disent, sinon un SVG.
            liees("text/plain", Arc::new(octets), options)
        }),
    }
}

/// Ce qui reste de la garde.
fn restant(reste: &AtomicU64) -> u64 {
    reste.load(Ordering::Relaxed)
}

/// Ce que coûte une image, si elle tient dans `reste` : ses octets ; d'un SVG (son type, ou des
/// octets qui ne sont ni PNG, ni JPEG, ni GIF, ni WebP, comme resvg en juge), le poids de sa
/// conversion, qui les compte (son tampon, R370), s'il s'analyse dans `reste` (R375) ; `None`
/// sinon, avant toute analyse.
fn cout(type_mime: &str, octets: &[u8], reste: u64) -> Option<u64> {
    let matricielle = matches!(
        imagesize::image_type(octets),
        Ok(imagesize::ImageType::Png
            | imagesize::ImageType::Jpeg
            | imagesize::ImageType::Gif
            | imagesize::ImageType::Webp)
    );
    let svg = type_mime == "image/svg+xml" || (type_mime == "text/plain" && !matricielle);
    if !svg {
        return Some(octets.len() as u64);
    }
    match std::str::from_utf8(octets).map(|texte| analyser(texte, reste)) {
        Ok(Ok((_, poids))) => Some(poids),
        Ok(Err(Echec::TropGros)) => None,
        // Illisible : resvg n'en fera rien.
        _ => Some(octets.len() as u64),
    }
}

/// Prend `cout` octets sur `reste`, s'il y en a assez.
fn prendre(reste: &AtomicU64, cout: u64) -> Option<()> {
    reste
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |r| {
            r.checked_sub(cout)
        })
        .ok()
        .map(drop)
}

/// Le fichier que désigne `lien`, s'il est dans le dossier du SVG ou en dessous.
pub(super) fn dans_le_dossier(lien: &str, options: &Options) -> Option<PathBuf> {
    let relatif = Path::new(lien);
    let sur = !lien.contains(':')
        && relatif
            .components()
            .all(|partie| matches!(partie, Component::Normal(_) | Component::CurDir));
    if !sur {
        return None;
    }
    Some(options.resources_dir.as_ref()?.join(relatif))
}

/// `octets` décompressés s'ils sont en gzip (un SVGZ lié), si leur décompression tient dans
/// `reste` avec eux (R375) : le décompressé y prend jusqu'à trois fois sa taille, son tampon qui
/// double en se remplissant puis sa copie à sa taille. Au-delà, la décompression s'arrête.
pub(super) fn decompressee(octets: Arc<Vec<u8>>, reste: u64) -> Option<Arc<Vec<u8>>> {
    if !octets.starts_with(&[0x1F, 0x8B]) {
        return Some(octets);
    }
    let plafond = SVG_AU_PLUS.min(reste.saturating_sub(octets.len() as u64) / 3);
    decompresser(Arc::unwrap_or_clone(octets), plafond)
        .ok()
        .map(Arc::new)
}
