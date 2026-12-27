//! Le cadrage d'une image dans le média de l'aperçu (R266) : sa taille ajustée, le zoom à la
//! molette autour du pointeur, le déplacement au glisser, le pourcentage des pixels réels et la
//! région à redécoder au-delà de la résolution lue.
//!
//! Le cadre et les placements sont en pixels logiques ; les images en pixels réels, dans le
//! repère orienté (ce que l'on voit, l'orientation EXIF appliquée) ; l'échelle de l'écran relie
//! les pixels logiques aux pixels physiques. Toute image se décode aux pixels qu'elle a à
//! l'écran, agrandie au besoin par WIC : le rendu logiciel de Slint la pose pixel pour pixel
//! (R335).

/// Un cran de molette multiplie le zoom par 1,25.
pub const PAS_DE_ZOOM: f32 = 1.25;
/// Le zoom s'arrête à 8 pixels de l'écran par pixel réel : 800 %.
pub const ZOOM_MAX: f32 = 8.0;

/// Comment l'image est vue : `zoom` 1 est l'ajusté ; `centre` est le point de l'image posé au
/// centre du cadre, en fraction de sa largeur et de sa hauteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vue {
    pub zoom: f32,
    pub centre: (f32, f32),
}

impl Default for Vue {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            centre: (0.5, 0.5),
        }
    }
}

/// Le média où se pose l'image, en pixels logiques : `zone`, ce qu'il montre, et `ajuste`, le
/// cadre où l'image s'ajuste (et pour lequel elle se décode), au plus `zone`. Le panneau donne
/// à `ajuste` le média que laisseraient les lignes d'infos que le genre peut avoir, connu avant
/// la lecture ; la zone, plus haute quand il en a moins, centre l'image (R332). `agrandit` est
/// vrai pour un dessin vectoriel : il se redessine net à toute taille, et son ajusté remplit le
/// cadre, agrandi au-delà de sa taille (R349).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cadre {
    pub zone: (f32, f32),
    pub ajuste: (f32, f32),
    pub agrandit: bool,
}

impl Cadre {
    /// Une zone où une image s'ajuste entière, sans être agrandie.
    pub const fn plein(zone: (f32, f32)) -> Self {
        Self {
            zone,
            ajuste: zone,
            agrandit: false,
        }
    }

    /// La taille de l'image ajustée.
    fn ajustee(&self, image: (u32, u32)) -> (f32, f32) {
        if self.agrandit {
            taille_remplie(image, self.ajuste)
        } else {
            taille_ajustee(image, self.ajuste)
        }
    }
}

/// Le cadre d'une lecture, en pixels physiques : `voulu`, le média où le contenu s'ajuste, et
/// `au_moins`, celui sous lequel il ne se réduit pas. Un SVG dont les calques ne tiennent pas
/// dans leur budget au cadre voulu se lit plus petit, jusqu'à `au_moins` : en grand, celui du
/// panneau (R379).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CadreDeLecture {
    pub voulu: (u32, u32),
    pub au_moins: (u32, u32),
}

impl CadreDeLecture {
    /// Un seul cadre : le contenu s'y lit à sa taille, ou pas.
    pub const fn seul(voulu: (u32, u32)) -> Self {
        Self {
            voulu,
            au_moins: voulu,
        }
    }
}

impl From<(u32, u32)> for CadreDeLecture {
    fn from(voulu: (u32, u32)) -> Self {
        Self::seul(voulu)
    }
}

/// Un rectangle de l'image, en pixels réels du repère orienté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub largeur: u32,
    pub hauteur: u32,
}

/// Où se dessine l'image dans le cadre, en pixels logiques depuis son coin haut gauche.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub largeur: f32,
    pub hauteur: f32,
}

/// La taille de l'image ajustée au cadre : entière dedans, sans déformation, jamais agrandie (un
/// pixel réel vaut au plus un pixel logique).
pub fn taille_ajustee(image: (u32, u32), cadre: (f32, f32)) -> (f32, f32) {
    let (l, h) = (image.0 as f32, image.1 as f32);
    let rapport = rapport_dans(image, cadre).min(1.0);
    (l * rapport, h * rapport)
}

/// La taille d'un dessin vectoriel qui remplit le cadre : entier dedans, sans déformation,
/// agrandi au besoin.
fn taille_remplie(image: (u32, u32), cadre: (f32, f32)) -> (f32, f32) {
    let (l, h) = (image.0 as f32, image.1 as f32);
    let rapport = rapport_dans(image, cadre);
    (l * rapport, h * rapport)
}

/// Ce qui met `image` entière dans `cadre` ; 0 pour une image ou un cadre vides.
fn rapport_dans(image: (u32, u32), cadre: (f32, f32)) -> f32 {
    let (l, h) = (image.0 as f32, image.1 as f32);
    if l <= 0.0 || h <= 0.0 || cadre.0 <= 0.0 || cadre.1 <= 0.0 {
        return 0.0;
    }
    (cadre.0 / l).min(cadre.1 / h)
}

/// La taille à laquelle décoder une image de `image` pixels réels pour un cadre de `cadre_px`
/// pixels physiques, à l'échelle `echelle` : celle de l'ajusté à l'écran, entière dans le
/// cadre ; une petite image, à `echelle` pixels physiques par pixel réel (agrandie par WIC
/// au-delà de 1, R335) ; au moins 1 × 1.
pub fn taille_decodee(image: (u32, u32), cadre_px: (u32, u32), echelle: f32) -> (u32, u32) {
    let (l, h) = (f64::from(image.0.max(1)), f64::from(image.1.max(1)));
    let rapport = (f64::from(cadre_px.0) / l)
        .min(f64::from(cadre_px.1) / h)
        .min(f64::from(echelle.max(0.0)));
    let cote = |c: f64| ((c * rapport).round() as u32).max(1);
    (cote(l), cote(h))
}

/// La taille à laquelle dessiner un dessin vectoriel de `dessin` unités pour un cadre de
/// `cadre_px` pixels physiques : il le remplit, entier dedans, agrandi au besoin (R349) ; au
/// moins 1 × 1.
pub fn taille_dessinee(dessin: (u32, u32), cadre_px: (u32, u32)) -> (u32, u32) {
    let (l, h) = (f64::from(dessin.0.max(1)), f64::from(dessin.1.max(1)));
    let rapport = (f64::from(cadre_px.0) / l).min(f64::from(cadre_px.1) / h);
    let cote = |c: f64| ((c * rapport).round() as u32).max(1);
    (cote(l), cote(h))
}

/// Le zoom le plus grand : 800 % des pixels réels à l'échelle `echelle`, jamais moins que
/// l'ajusté ; d'un dessin vectoriel, qui se redessine net à toute taille, 8 fois son ajusté
/// (R349).
fn zoom_max(image: (u32, u32), cadre: Cadre, echelle: f32) -> f32 {
    if cadre.agrandit {
        return ZOOM_MAX;
    }
    let ajustee = cadre.ajustee(image);
    (ZOOM_MAX * image.0 as f32 / (ajustee.0 * echelle)).max(1.0)
}

/// `vue`, son centre ramené là où aucun bord de l'image n'entre dans la zone tant qu'elle la
/// déborde ; centrée sur un axe où elle tient entière.
fn borner(vue: Vue, image: (u32, u32), cadre: Cadre) -> Vue {
    let ajustee = cadre.ajustee(image);
    let axe = |centre: f32, taille: f32, cadre: f32| {
        if taille <= cadre || taille <= 0.0 {
            0.5
        } else {
            let marge = cadre / (2.0 * taille);
            centre.clamp(marge, 1.0 - marge)
        }
    };
    Vue {
        zoom: vue.zoom,
        centre: (
            axe(vue.centre.0, ajustee.0 * vue.zoom, cadre.zone.0),
            axe(vue.centre.1, ajustee.1 * vue.zoom, cadre.zone.1),
        ),
    }
}

/// La vue après `crans` de molette (positifs : on agrandit) au point `point` du cadre : le point
/// de l'image sous le pointeur y reste, le zoom ne descend pas sous l'ajusté et ne passe pas
/// 800 % des pixels réels à l'échelle `echelle` (8 fois l'ajusté d'un dessin vectoriel).
pub fn zoomer(
    vue: Vue,
    crans: f32,
    point: (f32, f32),
    image: (u32, u32),
    cadre: Cadre,
    echelle: f32,
) -> Vue {
    let ajustee = cadre.ajustee(image);
    if ajustee.0 <= 0.0 || ajustee.1 <= 0.0 {
        return vue;
    }
    let zoom = (vue.zoom * PAS_DE_ZOOM.powf(crans)).clamp(1.0, zoom_max(image, cadre, echelle));
    if zoom == 1.0 {
        return Vue::default();
    }
    // Le point de l'image sous le pointeur, en fraction, reste sous lui.
    let avant = placement(&vue, image, cadre);
    let sous = (
        (point.0 - avant.x) / avant.largeur,
        (point.1 - avant.y) / avant.hauteur,
    );
    let (largeur, hauteur) = (ajustee.0 * zoom, ajustee.1 * zoom);
    let (x, y) = (point.0 - sous.0 * largeur, point.1 - sous.1 * hauteur);
    borner(
        Vue {
            zoom,
            centre: (
                (cadre.zone.0 / 2.0 - x) / largeur,
                (cadre.zone.1 / 2.0 - y) / hauteur,
            ),
        },
        image,
        cadre,
    )
}

/// La vue après un glisser de `delta` pixels logiques : l'image suit le pointeur, sans qu'un
/// de ses bords n'entre dans la zone tant qu'elle la déborde.
pub fn deplacer(vue: Vue, delta: (f32, f32), image: (u32, u32), cadre: Cadre) -> Vue {
    let p = placement(&vue, image, cadre);
    if p.largeur <= 0.0 || p.hauteur <= 0.0 {
        return vue;
    }
    let (x, y) = (p.x + delta.0, p.y + delta.1);
    borner(
        Vue {
            zoom: vue.zoom,
            centre: (
                (cadre.zone.0 / 2.0 - x) / p.largeur,
                (cadre.zone.1 / 2.0 - y) / p.hauteur,
            ),
        },
        image,
        cadre,
    )
}

/// Où se dessine l'image vue ainsi dans la zone. Une vue faite pour un autre cadre (la
/// fenêtre a changé de taille) y est d'abord ramenée.
pub fn placement(vue: &Vue, image: (u32, u32), cadre: Cadre) -> Placement {
    let vue = borner(*vue, image, cadre);
    let ajustee = cadre.ajustee(image);
    let (largeur, hauteur) = (ajustee.0 * vue.zoom, ajustee.1 * vue.zoom);
    Placement {
        x: cadre.zone.0 / 2.0 - vue.centre.0 * largeur,
        y: cadre.zone.1 / 2.0 - vue.centre.1 * hauteur,
        largeur,
        hauteur,
    }
}

/// Le zoom en pour cent des pixels réels : 100 quand un pixel réel occupe un pixel de l'écran.
pub fn pourcentage(vue: &Vue, image: (u32, u32), cadre: Cadre, echelle: f32) -> u32 {
    if image.0 == 0 {
        return 0;
    }
    let largeur = cadre.ajustee(image).0 * vue.zoom;
    (largeur * echelle / image.0 as f32 * 100.0).round() as u32
}

/// La partie visible de l'image, en pixels réels, quand l'image décodée (`decodee` pixels) ne
/// suffit plus à la montrer pixel pour pixel : elle est montrée sur plus de pixels de l'écran
/// qu'elle n'en a, même lue en entier (une petite image zoomée s'agrandit par WIC, R335).
/// `None` tant qu'elle suffit.
pub fn region_a_decoder(
    vue: &Vue,
    image: (u32, u32),
    decodee: (u32, u32),
    cadre: Cadre,
    echelle: f32,
) -> Option<Region> {
    let p = placement(vue, image, cadre);
    // Un demi-pixel de marge : l'arrondi de la taille décodée ne demande rien.
    if p.largeur * echelle <= decodee.0 as f32 + 0.5
        && p.hauteur * echelle <= decodee.1 as f32 + 0.5
    {
        return None;
    }
    // Arrondie vers l'extérieur, à un centième de pixel près : les erreurs d'arrondi des
    // flottants n'ajoutent pas un pixel réel à la région.
    const PRES: f32 = 0.01;
    let axe = |debut: f32, taille: f32, cadre: f32, reel: u32| {
        let premier = (-debut).max(0.0) / taille;
        let dernier = (cadre - debut).min(taille) / taille;
        let reel = reel as f32;
        let a = (premier * reel + PRES).floor().clamp(0.0, reel) as u32;
        let b = (dernier * reel - PRES).ceil().clamp(0.0, reel) as u32;
        (a, b.saturating_sub(a).max(1))
    };
    let (x, largeur) = axe(p.x, p.largeur, cadre.zone.0, image.0);
    let (y, hauteur) = axe(p.y, p.hauteur, cadre.zone.1, image.1);
    Some(Region {
        x: x.min(image.0.saturating_sub(1)),
        y: y.min(image.1.saturating_sub(1)),
        largeur,
        hauteur,
    })
}

/// La taille à laquelle décoder `region` : celle qu'elle a à l'écran, en pixels physiques,
/// agrandie au-delà de 100 % (bicubique de WIC, R335), au moins 1 × 1. La région étant la part
/// visible de l'image, arrondie aux pixels réels, sa sortie ne dépasse la zone que de deux
/// pixels réels agrandis : la mémoire reste bornée par le média.
pub fn sortie_de_la_region(
    region: Region,
    vue: &Vue,
    image: (u32, u32),
    cadre: Cadre,
    echelle: f32,
) -> (u32, u32) {
    let par_pixel_reel = if image.0 == 0 {
        1.0
    } else {
        placement(vue, image, cadre).largeur * echelle / image.0 as f32
    };
    let cote = |c: u32| ((c as f32 * par_pixel_reel).round() as u32).max(1);
    (cote(region.largeur), cote(region.hauteur))
}

/// Où se dessine `region` dans le cadre, l'image étant vue ainsi.
pub fn place_de_la_region(region: Region, vue: &Vue, image: (u32, u32), cadre: Cadre) -> Placement {
    let p = placement(vue, image, cadre);
    let (sx, sy) = (
        p.largeur / image.0.max(1) as f32,
        p.hauteur / image.1.max(1) as f32,
    );
    Placement {
        x: p.x + region.x as f32 * sx,
        y: p.y + region.y as f32 * sy,
        largeur: region.largeur as f32 * sx,
        hauteur: region.hauteur as f32 * sy,
    }
}

/// Vrai si l'orientation EXIF échange la largeur et la hauteur (5 à 8 : un quart de tour).
pub fn cotes_echanges(orientation: u16) -> bool {
    (5..=8).contains(&orientation)
}

/// `region`, du repère orienté (ce que l'on voit), ramenée au repère stocké d'une image de
/// `stockee` pixels et d'orientation EXIF `orientation` (1 ou inconnue : telle quelle ; 2 :
/// miroir ; 3 : demi-tour ; 4 : renversée ; 5 : transposée ; 6 : un quart de tour à droite ;
/// 7 : transversée ; 8 : un quart de tour à gauche).
pub fn region_stockee(region: Region, orientation: u16, stockee: (u32, u32)) -> Region {
    let (l, h) = stockee;
    let Region {
        x,
        y,
        largeur,
        hauteur,
    } = region;
    // La place, dans `taille`, d'un intervalle `debut..debut + long` retourné.
    let retourne = |debut: u32, long: u32, taille: u32| taille.saturating_sub(debut + long);
    let (sx, sy, sl, sh) = match orientation {
        2 => (retourne(x, largeur, l), y, largeur, hauteur),
        3 => (
            retourne(x, largeur, l),
            retourne(y, hauteur, h),
            largeur,
            hauteur,
        ),
        4 => (x, retourne(y, hauteur, h), largeur, hauteur),
        5 => (y, x, hauteur, largeur),
        6 => (y, retourne(x, largeur, h), hauteur, largeur),
        7 => (
            retourne(y, hauteur, l),
            retourne(x, largeur, h),
            hauteur,
            largeur,
        ),
        8 => (retourne(y, hauteur, l), x, hauteur, largeur),
        _ => (x, y, largeur, hauteur),
    };
    Region {
        x: sx,
        y: sy,
        largeur: sl,
        hauteur: sh,
    }
}

#[cfg(test)]
mod tests;
