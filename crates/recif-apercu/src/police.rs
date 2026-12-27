//! L'échantillon d'une police (R282) : une phrase à quatre tailles, l'alphabet et les chiffres,
//! dessinés dans un masque que l'interface teinte. La police se lit dans son fichier : elle n'est
//! jamais installée, ni enregistrée auprès de Windows.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use ab_glyph::{Font, FontRef, Glyph, GlyphId, Outline, OutlinedGlyph, PxScaleFactor, point};
use owned_ttf_parser::{Face, Language, name_id};
use recif_core::apercu::Jeton;
use recif_core::image::ImageRgba;

use crate::Echec;
use crate::programme::propre;

const PHRASE: &str = "Portez ce vieux whisky au juge blond qui fume";
const ALPHABET: &str = "AaBbCcDdEeFf 0123456789 & ! ? €";
/// Les tailles de la phrase, puis celle de l'alphabet, en points logiques par cadratin.
const TAILLES: [f32; 5] = [40.0, 28.0, 18.0, 13.0, 18.0];
/// L'espace entre deux lignes, en points logiques.
const ENTRE_LIGNES: f32 = 8.0;
/// La phrase à 40 px tient dans cette largeur : au-delà (la vue en grand), l'échantillon
/// grandit avec la place, deux fois au plus.
const LARGEUR_PLEINE: f32 = 960.0;
const AGRANDI_MAX: f32 = 2.0;
/// Les polices chinoises, japonaises et coréennes les plus lourdes en font la moitié.
const OCTETS_MAX: u64 = 128 << 20;
/// Ce qui se lit entre deux regards au jeton.
const MORCEAU: u64 = 1 << 20;
/// Les glyphes d'une police sans lettres : 36 sur les quatre premières lignes, puis 28 autres ;
/// cherchés parmi les premiers de la police.
const SYMBOLES: (usize, usize) = (36, 28);
const SYMBOLES_CHERCHES: u16 = 4_096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echantillon {
    /// Blanc, son opacité est la couverture : l'interface le teinte de la couleur du texte.
    pub masque: ImageRgba,
    pub famille: String,
    pub style: String,
    pub version: Option<String>,
    pub glyphes: u16,
}

/// Dessine l'échantillon de `chemin`, large de `largeur_px` pixels à l'échelle `echelle` ; chaque
/// ligne s'arrête au dernier mot qui tient (R413), et sa hauteur suit ses lignes. D'une collection (`.ttc`), la première police.
pub fn dessiner_police(
    chemin: &Path,
    largeur_px: u32,
    echelle: f32,
    jeton: &Jeton,
) -> Result<Echantillon, Echec> {
    let octets = lire(chemin, jeton)?;
    // Les polices du Web sont compressées : la fiche (R282).
    if octets.starts_with(b"wOFF") || octets.starts_with(b"wOF2") {
        return Err(Echec::SansLecteur);
    }
    let face = Face::parse(&octets, 0).map_err(|_| Echec::Illisible)?;
    let police = FontRef::try_from_slice_and_index(&octets, 0).map_err(|_| Echec::Illisible)?;

    let [phrase, alphabet] = textes(&police).ok_or(Echec::SansLecteur)?;
    let agrandi = (largeur_px as f32 / echelle / LARGEUR_PLEINE).clamp(1.0, AGRANDI_MAX);
    let masque = dessiner(&police, &phrase, &alphabet, largeur_px, echelle * agrandi)?;
    let (famille, style) = famille_et_style(&face);
    Ok(Echantillon {
        masque,
        famille: famille
            .or_else(|| propre(&chemin.file_stem()?.to_string_lossy()))
            .unwrap_or_default(),
        style: style.unwrap_or_default(),
        version: nom(&face, name_id::VERSION).and_then(|v| version_courte(&v)),
        glyphes: face.number_of_glyphs(),
    })
}

/// Le fichier, lu par morceaux : un jeton périmé arrête une lecture lente.
fn lire(chemin: &Path, jeton: &Jeton) -> Result<Vec<u8>, Echec> {
    let fichier = File::open(chemin).map_err(|_| Echec::Illisible)?;
    let taille = fichier.metadata().map_err(|_| Echec::Illisible)?.len();
    match taille {
        0 => return Err(Echec::Vide),
        OCTETS_MAX.. => return Err(Echec::TropGros),
        _ => {}
    }
    let mut octets = Vec::with_capacity(taille as usize);
    // Un fichier qui grandit pendant sa lecture ne dépasse pas la borne.
    let mut suite = fichier.take(OCTETS_MAX);
    loop {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let lus = suite.by_ref().take(MORCEAU).read_to_end(&mut octets);
        if lus.map_err(|_| Echec::Illisible)? == 0 {
            return Ok(octets);
        }
    }
}

/// Un texte en glyphes ; `None` est une espace que la police n'a pas.
type Texte = Vec<Option<GlyphId>>;

/// La phrase et l'alphabet ; d'une police qui n'a pas la moitié des lettres de la phrase (symboles,
/// autre écriture), des glyphes qu'elle a. `None` si elle ne dessine rien (images seules).
fn textes(police: &FontRef) -> Option<[Texte; 2]> {
    let dessine = |id: &GlyphId| {
        let contour = police.outline(*id);
        contour.is_some_and(|c| !c.curves.is_empty())
    };
    let phrase = glyphes_du_texte(police, PHRASE);
    let lettres = PHRASE.chars().filter(|c| *c != ' ').count();
    let dessinees = phrase.iter().flatten().filter(|id| dessine(id)).count();
    if dessinees * 2 >= lettres {
        return Some([phrase, glyphes_du_texte(police, ALPHABET)]);
    }
    let (un, deux) = SYMBOLES;
    let mut symboles: Texte = (1..SYMBOLES_CHERCHES)
        .take_while(|&id| usize::from(id) < police.glyph_count())
        .map(GlyphId)
        .filter(dessine)
        .take(un + deux)
        .map(Some)
        .collect();
    let suite = symboles.split_off(un.min(symboles.len()));
    (!symboles.is_empty()).then_some([symboles, suite])
}

/// Les glyphes de `texte`, sans les signes que la police n'a pas : pas de carré vide.
fn glyphes_du_texte(police: &FontRef, texte: &str) -> Texte {
    let glyphe = |c| match police.glyph_id(c) {
        GlyphId(0) if c == ' ' => Some(None),
        GlyphId(0) => None,
        id => Some(Some(id)),
    };
    texte.chars().filter_map(glyphe).collect()
}

fn dessiner(
    police: &FontRef,
    phrase: &Texte,
    alphabet: &Texte,
    largeur: u32,
    echelle: f32,
) -> Result<ImageRgba, Echec> {
    let unites = police.units_per_em().ok_or(Echec::Illisible)?;
    // Des métriques absurdes ne font pas une image absurde.
    let monte = (police.ascent_unscaled() / unites).clamp(0.7, 1.3);
    let descend = (-police.descent_unscaled() / unites).clamp(0.2, 0.6);
    let interligne = |em: f32| (em * (monte + descend) + ENTRE_LIGNES) * echelle;

    let largeur = largeur.max(1);
    let hauteur = TAILLES.iter().map(|&em| interligne(em)).sum::<f32>();
    let hauteur = (hauteur - ENTRE_LIGNES * echelle).ceil().max(1.0) as u32;
    let mut masque = ImageRgba {
        largeur,
        hauteur,
        pixels: vec![0; largeur as usize * hauteur as usize * 4],
    };
    let mut haut = 0.0;
    for (i, em) in TAILLES.into_iter().enumerate() {
        let texte = if i < 4 { phrase } else { alphabet };
        let base = (haut + em * monte * echelle).round();
        tracer(police, texte, em * echelle, unites, base, &mut masque);
        haut += interligne(em);
    }
    Ok(masque)
}

/// Un glyphe à sa place sur la ligne.
struct Pose {
    id: GlyphId,
    x: f32,
    /// Où finit son encre.
    droite: f32,
    contour: Option<Outline>,
    /// Le rang de son mot.
    mot: usize,
}

/// Les glyphes de `texte`, à `em` pixels par cadratin. Un contour démesuré, qui demanderait des
/// gigaoctets, se saute.
fn poser(police: &FontRef, texte: &Texte, em: f32, facteur: f32) -> Vec<Pose> {
    let espace = police.glyph_id(' ');
    let raisonnable = |cote: f32| cote > 0.0 && cote * facteur <= em * 8.0;
    let mut poses = Vec::new();
    let (mut x, mut mot, mut avant) = (0.0, 0, None);
    for &glyphe in texte {
        let Some(id) = glyphe else {
            x += em / 4.0;
            mot += 1;
            avant = None;
            continue;
        };
        if let Some(avant) = avant.replace(id) {
            x += police.kern_unscaled(avant, id) * facteur;
        }
        if id == espace {
            mot += 1;
        }
        let contour = police
            .outline(id)
            .filter(|c| raisonnable(c.bounds.width()) && raisonnable(c.bounds.height().abs()));
        let droite = contour
            .as_ref()
            .map_or(x, |c| (x + c.bounds.max.x * facteur).ceil());
        poses.push(Pose {
            id,
            x,
            droite,
            contour,
            mot,
        });
        x += police.h_advance_unscaled(id).max(0.0) * facteur;
    }
    poses
}

/// Garde de `poses` ce qui tient dans `largeur` pixels : les mots entiers, ou les glyphes entiers
/// du premier mot (R413).
fn tenir(poses: &mut Vec<Pose>, largeur: u32) {
    let Some(trop) = poses.iter().position(|p| p.droite > largeur as f32) else {
        return;
    };
    let mot = poses[trop].mot;
    let debut = poses.iter().position(|p| p.mot == mot).unwrap_or(trop);
    poses.truncate(if debut > 0 { debut } else { trop });
}

/// Trace `texte` sur la ligne de base `base`, à `em` pixels par cadratin, ce qui tient dans la
/// largeur du masque.
fn tracer(
    police: &FontRef,
    texte: &Texte,
    em: f32,
    unites: f32,
    base: f32,
    masque: &mut ImageRgba,
) {
    let facteur = em / unites;
    let mut poses = poser(police, texte, em, facteur);
    tenir(&mut poses, masque.largeur);
    for pose in poses {
        let Some(contour) = pose.contour else {
            continue;
        };
        let echelle = PxScaleFactor {
            horizontal: facteur,
            vertical: facteur,
        };
        let place = Glyph {
            id: pose.id,
            scale: em.into(),
            position: point(pose.x, base),
        };
        encrer(&OutlinedGlyph::new(place, contour, echelle), masque);
    }
}

/// Pose un glyphe sur le masque.
fn encrer(glyphe: &OutlinedGlyph, masque: &mut ImageRgba) {
    let bords = glyphe.px_bounds();
    let (gauche, haut) = (bords.min.x as i64, bords.min.y as i64);
    glyphe.draw(|x, y, couverture| {
        let (x, y) = (
            gauche.saturating_add(x.into()),
            haut.saturating_add(y.into()),
        );
        let (largeur, hauteur) = (i64::from(masque.largeur), i64::from(masque.hauteur));
        if (0..largeur).contains(&x) && (0..hauteur).contains(&y) {
            let i = (y * largeur + x) as usize * 4;
            let alpha = (couverture * 255.0).round() as u8;
            // Deux lettres qui se touchent : la plus couvrante l'emporte.
            let alpha = alpha.max(masque.pixels[i]);
            masque.pixels[i..i + 4].fill(alpha);
        }
    });
}

/// La famille et le style : la paire typographique (« Segoe UI », « Semibold ») quand la police
/// la donne, sinon l'ancienne (« Segoe UI Semibold », « Regular »).
fn famille_et_style(face: &Face) -> (Option<String>, Option<String>) {
    let style = nom(face, name_id::SUBFAMILY);
    match nom(face, name_id::TYPOGRAPHIC_FAMILY) {
        Some(famille) => {
            let typographique = nom(face, name_id::TYPOGRAPHIC_SUBFAMILY);
            (Some(famille), typographique.or(style))
        }
        None => (nom(face, name_id::FAMILY), style),
    }
}

/// Une version sans le mot « Version » en tête, que la fiche dit déjà.
fn version_courte(version: &str) -> Option<String> {
    // Après « ; », la signature du programme qui l'a faite.
    let version = version.split(';').next().unwrap_or_default().trim();
    let sans = match version.split_at_checked("version".len()) {
        Some((mot, suite))
            if mot.eq_ignore_ascii_case("version") && !suite.starts_with(char::is_alphabetic) =>
        {
            suite.trim_start_matches([' ', ':'])
        }
        _ => version,
    };
    propre(sans)
}

/// Le nom `id` de la police, en français, sinon en anglais, sinon dans la première langue.
fn nom(face: &Face, id: u16) -> Option<String> {
    let rang = |langue| match langue {
        Language::French_France => 0,
        Language::English_UnitedStates => 1,
        _ => 2,
    };
    let noms = face
        .names()
        .into_iter()
        .filter(|n| n.name_id == id)
        .take(64);
    noms.filter(|n| n.is_unicode())
        .min_by_key(|n| rang(n.language()))
        .and_then(|n| propre(&n.to_string()?))
}

#[cfg(test)]
mod tests;
