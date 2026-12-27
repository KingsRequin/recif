//! L'image qui suit la souris pendant un glisser : une carte au style de Balise, avec l'icône de l'élément tenu,
//! et combien partent s'il n'est pas seul. Dessinée au départ, sur le fil de l'interface, de ce qui est déjà en
//! mémoire ; hors de Slint, qui ne dessine que dans une fenêtre.

use owned_ttf_parser::OutlineBuilder;
use recif_core::image::ImageRgba;
use recif_sys::glisser::ImageDuGlisser;
use recif_ui::Balise;
use resvg::tiny_skia::{
    Color, FillRule, FilterQuality, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Transform,
};
use resvg::usvg;
use slint::Image;

use super::largeurs::POLICE;

/// Les mesures, en pixels logiques. Le côté de la carte, son rayon (`Balise.rayon`) et son trait.
const CARTE: f32 = 64.0;
const RAYON: f32 = 6.0;
/// Le côté d'un pictogramme, et la boîte d'une vignette ou de l'icône d'un programme.
const PICTO: f32 = 36.0;
const BOITE: f32 = 48.0;
/// De combien la carte du dessous dépasse, à droite et en bas.
const DESSOUS: f32 = 5.0;
/// La pastille du nombre : sa hauteur, sa marge de chaque côté des chiffres, ce qui en dépasse de la carte, et
/// la taille du texte (`Balise.t`).
const PASTILLE: f32 = 22.0;
const MARGE: f32 = 7.0;
const DEPASSE: f32 = 9.0;
const TEXTE: f32 = 13.0;
/// Le pointeur tient la carte au milieu de son bas : ce que Windows écrit sous lui ne la couvre pas.
const PRISE: f32 = 6.0;
/// Au-delà, la pastille dit « 999+ ».
const NOMBRE_AU_PLUS: usize = 999;

/// Ce que montre la carte.
pub enum Signe {
    /// L'image que la liste a déjà en mémoire.
    Image(Image),
    /// Le pictogramme de la famille (`recif_core::famille::picto_de`), à sa couleur.
    Picto(&'static str, slint::Color),
}

/// Les couleurs du thème suivi.
pub struct Couleurs {
    fond: slint::Color,
    trait_: slint::Color,
    pastille: slint::Color,
    chiffres: slint::Color,
}

impl Couleurs {
    pub fn de(balise: &Balise<'_>) -> Self {
        Self {
            fond: balise.get_menu(),
            trait_: balise.get_cadre_actif(),
            pastille: balise.get_focus(),
            chiffres: balise.get_encre(),
        }
    }
}

/// L'image de `nombre` éléments glissés, celui de `signe` tenu, pour un écran d'échelle `echelle`. `None` si rien
/// ne peut se dessiner.
pub fn dessiner(
    signe: &Signe,
    nombre: usize,
    echelle: f32,
    couleurs: &Couleurs,
) -> Option<ImageDuGlisser> {
    let px = |v: f32| (v * echelle).round();
    let plusieurs = nombre > 1;
    let (autour, dessous) = match plusieurs {
        true => (px(DEPASSE), px(DESSOUS)),
        false => (0.0, 0.0),
    };
    let carte = px(CARTE);
    let hauteur = autour + carte + dessous;
    let mut toile = Pixmap::new((carte + autour.max(dessous)) as u32, hauteur as u32)?;
    if plusieurs {
        poser_une_carte(&mut toile, (dessous, autour + dessous), echelle, couleurs)?;
    }
    poser_une_carte(&mut toile, (0.0, autour), echelle, couleurs)?;
    let centre = (carte / 2.0, autour + carte / 2.0);
    match signe {
        Signe::Image(image) => poser_l_image(&mut toile, image, centre, px(BOITE))?,
        Signe::Picto(nom, couleur) => {
            poser_le_picto(&mut toile, nom, *couleur, centre, px(PICTO))?;
        }
    }
    if plusieurs {
        poser_la_pastille(&mut toile, nombre, carte + autour, echelle, couleurs)?;
    }
    Some(ImageDuGlisser {
        prise: (centre.0 as i32, (autour + carte - px(PRISE)) as i32),
        image: ImageRgba {
            largeur: toile.width(),
            hauteur: toile.height(),
            pixels: toile.take(),
        },
    })
}

/// Une carte, son coin en haut à gauche en `coin`.
fn poser_une_carte(
    toile: &mut Pixmap,
    (x, y): (f32, f32),
    echelle: f32,
    couleurs: &Couleurs,
) -> Option<()> {
    let (cote, rayon) = ((CARTE * echelle).round(), RAYON * echelle);
    // Des pixels entiers : un trait net.
    let bord = echelle.floor().max(1.0);
    let contour = arrondi(x, y, cote, cote, rayon)?;
    remplir(toile, &contour, couleurs.trait_, Transform::identity());
    let dedans = cote - 2.0 * bord;
    let dedans = arrondi(x + bord, y + bord, dedans, dedans, rayon - bord)?;
    remplir(toile, &dedans, couleurs.fond, Transform::identity());
    Some(())
}

/// `image` au `centre`, entière dans une boîte de `boite` pixels, jamais agrandie.
fn poser_l_image(toile: &mut Pixmap, image: &Image, (x, y): (f32, f32), boite: f32) -> Option<()> {
    let pixels = image.to_rgba8_premultiplied()?;
    let taille = resvg::tiny_skia::IntSize::from_wh(pixels.width(), pixels.height())?;
    let mut source = Pixmap::from_vec(pixels.as_bytes().to_vec(), taille)?;
    let grand = |source: &Pixmap| source.width().max(source.height()) as f32;
    let lisse = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    // Par moitiés : d'un coup, le bilinéaire sauterait des pixels.
    while grand(&source) >= 2.0 * boite {
        let (l, h) = (source.width().div_ceil(2), source.height().div_ceil(2));
        let mut moitie = Pixmap::new(l, h)?;
        let demi = Transform::from_scale(0.5, 0.5);
        moitie.draw_pixmap(0, 0, source.as_ref(), &lisse, demi, None);
        source = moitie;
    }
    let reduction = (boite / grand(&source)).min(1.0);
    let coin = |centre: f32, cote: u32| (centre - cote as f32 * reduction / 2.0).round();
    let place = Transform::from_row(
        reduction,
        0.0,
        0.0,
        reduction,
        coin(x, source.width()),
        coin(y, source.height()),
    );
    toile.draw_pixmap(0, 0, source.as_ref(), &lisse, place, None);
    Some(())
}

/// Le pictogramme `nom`, au trait fin des grandes tailles, au `centre`, de `cote` pixels.
fn poser_le_picto(
    toile: &mut Pixmap,
    nom: &str,
    couleur: slint::Color,
    (x, y): (f32, f32),
    cote: f32,
) -> Option<()> {
    let teinte = format!(
        "#{:02x}{:02x}{:02x}",
        couleur.red(),
        couleur.green(),
        couleur.blue()
    );
    let svg = svg_du_picto(nom).replace("currentColor", &teinte);
    let arbre = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    let place = Transform::from_translate((x - cote / 2.0).round(), (y - cote / 2.0).round())
        .pre_scale(cote / arbre.size().width(), cote / arbre.size().height());
    resvg::render(&arbre, place, &mut toile.as_mut());
    Some(())
}

/// Le nombre, dans une pastille dont le bord droit est en `droite`, en haut de l'image. Elle ne dépasse pas la
/// carte à gauche.
fn poser_la_pastille(
    toile: &mut Pixmap,
    nombre: usize,
    droite: f32,
    echelle: f32,
    couleurs: &Couleurs,
) -> Option<()> {
    let texte = match nombre {
        0..=NOMBRE_AU_PLUS => nombre.to_string(),
        _ => format!("{NOMBRE_AU_PLUS}+"),
    };
    let police = POLICE.as_ref()?;
    let taille = TEXTE * echelle / f32::from(police.units_per_em());
    let mut lettres = Vec::new();
    let mut avance = 0.0;
    for c in texte.chars() {
        let glyphe = police.glyph_index(c)?;
        let mut trace = Trace(PathBuilder::new());
        police.outline_glyph(glyphe, &mut trace)?;
        lettres.push((trace.0.finish()?, avance));
        avance += f32::from(police.glyph_hor_advance(glyphe)?) * taille;
    }
    let hauteur = (PASTILLE * echelle).round();
    let largeur = (avance + 2.0 * MARGE * echelle).round().max(hauteur);
    let fond = arrondi(droite - largeur, 0.0, largeur, hauteur, hauteur / 2.0)?;
    remplir(toile, &fond, couleurs.pastille, Transform::identity());
    // Les chiffres, de la ligne de base au haut d'une majuscule, au milieu.
    let haut = f32::from(police.capital_height().unwrap_or(police.ascender())) * taille;
    let base = ((hauteur + haut) / 2.0).round();
    let debut = droite - (largeur + avance) / 2.0;
    for (lettre, x) in lettres {
        let place = Transform::from_row(taille, 0.0, 0.0, -taille, debut + x, base);
        remplir(toile, &lettre, couleurs.chiffres, place);
    }
    Some(())
}

fn remplir(toile: &mut Pixmap, trace: &Path, couleur: slint::Color, place: Transform) {
    let mut encre = Paint::default();
    encre.set_color(Color::from_rgba8(
        couleur.red(),
        couleur.green(),
        couleur.blue(),
        couleur.alpha(),
    ));
    toile.fill_path(trace, &encre, FillRule::Winding, place, None);
}

/// Un rectangle aux coins arrondis.
fn arrondi(x: f32, y: f32, largeur: f32, hauteur: f32, rayon: f32) -> Option<Path> {
    let cadre = Rect::from_xywh(x, y, largeur, hauteur)?;
    let (g, h, d, b) = (cadre.left(), cadre.top(), cadre.right(), cadre.bottom());
    // Ce qui fait d'une cubique un quart de cercle.
    let k = rayon * (1.0 - 0.552_284_8);
    let mut trace = PathBuilder::new();
    trace.move_to(g + rayon, h);
    trace.line_to(d - rayon, h);
    trace.cubic_to(d - k, h, d, h + k, d, h + rayon);
    trace.line_to(d, b - rayon);
    trace.cubic_to(d, b - k, d - k, b, d - rayon, b);
    trace.line_to(g + rayon, b);
    trace.cubic_to(g + k, b, g, b - k, g, b - rayon);
    trace.line_to(g, h + rayon);
    trace.cubic_to(g, h + k, g + k, h, g + rayon, h);
    trace.close();
    trace.finish()
}

/// Le contour d'une lettre.
struct Trace(PathBuilder);

impl OutlineBuilder for Trace {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// Le dessin d'un pictogramme de famille ; celui des inconnus par défaut, comme `PictosFins.de`.
fn svg_du_picto(nom: &str) -> &'static str {
    macro_rules! pictos {
        ($($nom:literal),*) => {
            match nom {
                $($nom => include_str!(concat!("../../icones/lucide-fin/", $nom, ".svg")),)*
                _ => include_str!("../../icones/lucide-fin/file.svg"),
            }
        };
    }
    pictos!(
        "app-window",
        "audio-lines",
        "box",
        "file-archive",
        "file-code",
        "file-cog",
        "file-image",
        "file-json",
        "file-music",
        "file-spreadsheet",
        "file-terminal",
        "file-text",
        "file-type",
        "file-video",
        "film",
        "folder",
        "gamepad-2",
        "image",
        "package"
    )
}

#[cfg(test)]
mod tests;
