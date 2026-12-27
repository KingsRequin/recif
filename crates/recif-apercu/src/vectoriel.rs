//! Le lecteur des dessins vectoriels (SVG et SVGZ) par resvg (R268). Un dessin remplit son cadre,
//! redessiné net à sa taille (R349) ; zoomé, la région vue se redessine aux pixels de l'écran,
//! jamais par WIC (R300). Sa taille réelle est sa taille nominale (`width` × `height`, sinon le
//! `viewBox`), en unités du dessin.
//!
//! La mémoire reste bornée (R352) : le fichier, décompressé, a une taille au plus et se lit dans
//! un tampon de sa taille (R370) ; ce que prendra l'analyse de son XML se chiffre avant elle,
//! sur ses entités et son balisage (`chiffrage`, R355, R360 à R365, R368, R369, R371) ; ce que
//! ses arbres prendront, avec le tampon et le texte que l'arbre XML a recopié, est pesé sur son
//! XML avant que usvg ne le convertisse (`poids`, R366, R372), les images liées comprises ; ce
//! que le dessin tiendra (calques, filtres, masques, motifs, images) est compté sur l'arbre avant
//! de dessiner ; une image liée ne se lit que dans le dossier du SVG.

mod balisage;
mod chiffrage;
mod devis;
mod entites;
mod liens;
mod poids;
mod polices;

use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use recif_core::apercu::Jeton;
use recif_core::apercu::cadrage::{CadreDeLecture, Region, taille_dessinee};
use recif_core::entree::attr;
use recif_core::image::ImageRgba;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::roxmltree::{self, Document, ParsingOptions};
use resvg::usvg::{Options, Tree};

pub use polices::KINGSREQUIN;
pub(crate) use polices::{
    lacher as lacher_les_polices, lacher_si_libres as lacher_les_polices_libres,
};

use crate::Echec;
use crate::image::entete::MEMOIRE_AU_PLUS;
use crate::image::{ImageLue, ouvrir_en_partage};

/// Un SVG plus gros, décompressé, ne se lit pas : son arbre tient plusieurs fois sa taille.
pub const SVG_AU_PLUS: u64 = 16 << 20;

/// La police d'un texte sans police connue (R268).
const POLICE_PAR_DEFAUT: &str = "Segoe UI";

/// Les nœuds XML (éléments, textes, commentaires) qu'un SVG a au plus : au-delà, son XML n'est
/// pas lu jusqu'au bout (son XML seul prendrait plus que la garde : 149 Mo pour 289 000 carrés).
/// La pesée refuse bien avant : 100 000 carrés pèsent déjà la garde.
const NOEUDS_AU_PLUS: u32 = 200_000;

/// Les octets qu'a au plus un nom que l'analyse compare à d'autres, octet par octet : préfixe
/// ou nom local d'un attribut, nom d'entité, adresse d'espace de noms. Au-delà, le SVG est
/// « trop gros » : 50 millions de comparaisons de noms de 256 octets prennent déjà 0,6 s.
const NOM_AU_PLUS: usize = 256;

/// Dessine le SVG `chemin` entier pour un cadre de `cadre_px` pixels physiques : il le remplit,
/// entier dedans, agrandi au besoin. Un dessin dont les calques passeraient la garde à cette taille
/// se dessine plus petit, jusqu'au cadre `au_moins` (R379).
pub fn dessiner_svg(
    chemin: &Path,
    cadre_px: impl Into<CadreDeLecture>,
    jeton: &Jeton,
) -> Result<ImageLue, Echec> {
    let cadre_px = cadre_px.into();
    let arbre = lire_l_arbre(chemin, jeton)?;
    let taille_reelle = taille_reelle(&arbre);
    let nominale = arbre.size();
    let transformation = |taille: (u32, u32)| {
        Transform::from_scale(
            taille.0 as f32 / nominale.width(),
            taille.1 as f32 / nominale.height(),
        )
    };
    let plancher = taille_dessinee(taille_reelle, cadre_px.au_moins);
    let mut taille = taille_dessinee(taille_reelle, cadre_px.voulu);
    // Les calques suivent la surface du dessin : les trois quarts de ses côtés en demandent à peu
    // près la moitié.
    while taille.0 > plancher.0 && !tient(&arbre, transformation(taille), taille) {
        let cote = |c: u32, plancher: u32| (c * 3 / 4).max(plancher);
        taille = (cote(taille.0, plancher.0), cote(taille.1, plancher.1));
    }
    let transformation = transformation(taille);
    let image = dessiner(&arbre, transformation, taille, jeton)?;
    Ok(ImageLue {
        image,
        taille_reelle,
        prise_le: None,
    })
}

/// Redessine la `region` du SVG `chemin` (en unités du dessin, celles de sa taille réelle) sur
/// `sortie_px` pixels (R300).
pub fn dessiner_region(
    chemin: &Path,
    region: Region,
    sortie_px: (u32, u32),
    jeton: &Jeton,
) -> Result<ImageRgba, Echec> {
    let arbre = lire_l_arbre(chemin, jeton)?;
    let sortie = (sortie_px.0.max(1), sortie_px.1.max(1));
    let sx = sortie.0 as f32 / region.largeur.max(1) as f32;
    let sy = sortie.1 as f32 / region.hauteur.max(1) as f32;
    let transformation = Transform::from_row(
        sx,
        0.0,
        0.0,
        sy,
        -(region.x as f32) * sx,
        -(region.y as f32) * sy,
    );
    dessiner(&arbre, transformation, sortie, jeton)
}

/// La taille nominale du dessin, arrondie au pixel, au moins 1 × 1.
fn taille_reelle(arbre: &Tree) -> (u32, u32) {
    let taille = arbre.size();
    let cote = |c: f32| (c.round() as u32).max(1);
    (cote(taille.width()), cote(taille.height()))
}

/// Vrai si ce que tiendra le dessin de `arbre` par `transformation` sur une image de `taille`
/// pixels reste dans la garde des images.
fn tient(arbre: &Tree, transformation: Transform, taille: (u32, u32)) -> bool {
    devis::octets_au_plus(arbre, transformation, taille) <= MEMOIRE_AU_PLUS
}

/// Dessine `arbre` par `transformation` sur une image de `taille` pixels, si ce qu'il tiendra
/// reste dans la garde des images.
fn dessiner(
    arbre: &Tree,
    transformation: Transform,
    taille: (u32, u32),
    jeton: &Jeton,
) -> Result<ImageRgba, Echec> {
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    if !tient(arbre, transformation, taille) {
        return Err(Echec::TropGros);
    }
    let mut image = Pixmap::new(taille.0, taille.1).ok_or(Echec::TropGros)?;
    resvg::render(arbre, transformation, &mut image.as_mut());
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    // Le pixmap de tiny-skia est en RGBA prémultiplié, comme ce que Slint montre.
    Ok(ImageRgba {
        largeur: taille.0,
        hauteur: taille.1,
        pixels: image.take(),
    })
}

/// L'arbre du SVG `chemin`, décompressé s'il est en SVGZ.
fn lire_l_arbre(chemin: &Path, jeton: &Jeton) -> Result<Tree, Echec> {
    let octets = decompresser(lire_les_octets(chemin, SVG_AU_PLUS)?, SVG_AU_PLUS)?;
    let texte = std::str::from_utf8(&octets).map_err(|_| Echec::Illisible)?;
    let (doc, poids) = analyser(texte, MEMOIRE_AU_PLUS)?;
    if poids > MEMOIRE_AU_PLUS {
        return Err(Echec::TropGros);
    }
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    // Les images liées prennent sur ce qui reste de la garde.
    let reste = Arc::new(AtomicU64::new(MEMOIRE_AU_PLUS - poids));
    let options = Options {
        resources_dir: chemin.parent().map(Path::to_path_buf),
        font_family: POLICE_PAR_DEFAUT.to_owned(),
        fontdb: polices::pour(&octets),
        image_href_resolver: liens::resolveur(reste),
        ..Options::default()
    };
    Tree::from_xmltree(&doc, &options).map_err(|erreur| match erreur {
        resvg::usvg::Error::ElementsLimitReached => Echec::TropGros,
        _ => Echec::Illisible,
    })
}

/// Le XML du SVG `texte`, ses entités développées (`allow_dtd`, comme usvg), au plus
/// [`NOEUDS_AU_PLUS`] nœuds, et le poids de sa conversion : ses arbres (`poids`), et ce qu'elle
/// garde hors d'eux (`gardes` du chiffrage : le tampon de `texte`, les liaisons recopiées).
/// L'analyse se chiffre d'abord (`chiffrage`) : si elle se refuse d'office, prend plus de
/// `memoire_au_plus` octets (la garde, ou ce qu'il en reste pour un SVG lié, R375) ou fait trop
/// de comparaisons, « trop gros ».
fn analyser(texte: &str, memoire_au_plus: u64) -> Result<(Document<'_>, u64), Echec> {
    let chiffrage = chiffrage::chiffrer(texte)
        .filter(|chiffrage| chiffrage.tient(memoire_au_plus))
        .ok_or(Echec::TropGros)?;
    let options = ParsingOptions {
        allow_dtd: true,
        nodes_limit: NOEUDS_AU_PLUS,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(texte, options).map_err(|erreur| match erreur {
        roxmltree::Error::NodesLimitReached => Echec::TropGros,
        _ => Echec::Illisible,
    })?;
    let poids = poids::octets(&doc).saturating_add(chiffrage.gardes);
    Ok((doc, poids))
}

/// Les octets du fichier `chemin`, au plus `plafond` ([`SVG_AU_PLUS`], ou ce qui reste de la
/// garde pour une image liée, R375 ; au-delà, « trop gros », sans rien lire), dans un tampon de
/// leur taille (R370), réservé d'après celle du fichier. Rien ne s'ouvre qui soit resté dans le nuage :
/// une image liée aussi se téléchargerait (R396).
fn lire_les_octets(chemin: &Path, plafond: u64) -> Result<Vec<u8>, Echec> {
    let attributs = std::fs::metadata(chemin).map_err(|_| Echec::Illisible)?;
    if attr::dans_le_nuage(attributs.file_attributes()) {
        return Err(Echec::DansLeNuage);
    }
    let fichier = ouvrir_en_partage(chemin)?;
    let taille = fichier.metadata().map_err(|_| Echec::Illisible)?.len();
    if taille > plafond {
        return Err(Echec::TropGros);
    }
    let mut octets = Vec::with_capacity(taille as usize);
    fichier
        .take(plafond + 1)
        .read_to_end(&mut octets)
        .map_err(|_| Echec::Illisible)?;
    au_plus(octets, plafond)
}

/// `octets` décompressés s'ils sont en gzip (un SVGZ), sans dépasser `plafond` (resvg les
/// décompresserait sans borne), dans un tampon de leur taille.
fn decompresser(octets: Vec<u8>, plafond: u64) -> Result<Vec<u8>, Echec> {
    if !octets.starts_with(&[0x1F, 0x8B]) {
        return Ok(octets);
    }
    let mut svg = Vec::new();
    flate2::read::GzDecoder::new(octets.as_slice())
        .take(plafond + 1)
        .read_to_end(&mut svg)
        .map_err(|_| Echec::Illisible)?;
    drop(octets);
    au_plus(svg, plafond)
}

/// `octets`, s'ils ne dépassent pas `plafond` (au-delà, « trop gros »), dans un tampon de leur
/// taille : un tampon qui a doublé en se remplissant (un fichier qui a changé de taille, un
/// SVGZ) en tiendrait jusqu'au double, que rien ne compte.
fn au_plus(octets: Vec<u8>, plafond: u64) -> Result<Vec<u8>, Echec> {
    if octets.len() as u64 > plafond {
        Err(Echec::TropGros)
    } else if octets.capacity() == octets.len() {
        Ok(octets)
    } else {
        Ok(octets.as_slice().to_vec())
    }
}

#[cfg(test)]
mod tests;
