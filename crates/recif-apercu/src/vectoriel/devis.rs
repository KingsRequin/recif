//! Ce que le dessin d'un arbre SVG tiendra en mémoire au plus haut, compté avant de dessiner
//! (R352) : resvg alloue sans borne un calque par groupe isolé (opacité, filtre, découpe,
//! masque), un par découpe et par masque, les résultats de chaque filtre, la tuile d'un motif à
//! sa taille à l'écran et chaque image décodée. Seuls ceux d'un même chemin de l'arbre vivent
//! ensemble : le compte prend, à chaque groupe, le plus lourd de ses enfants.
//!
//! Le compte suit le code de resvg 0.49 (`render.rs`, `clip.rs`, `mask.rs`, `path.rs`,
//! `image.rs`, `filter`), en le majorant : un calque y est borné à 5 × 5 fois l'image (comme
//! resvg le borne), un filtre tient tous ses résultats et quatre images de travail, une image
//! décodée trois fois ses pixels (le décodeur, sa conversion et le pixmap).

use resvg::tiny_skia::Transform;
use resvg::usvg::{ClipPath, Group, Image, ImageKind, Mask, Node, Paint, Path, Tree};

/// Les octets au plus que tiennent ensemble les pixmaps du dessin de `arbre` par
/// `transformation` sur une image de `sortie` pixels, celle-ci comprise.
pub(super) fn octets_au_plus(arbre: &Tree, transformation: Transform, sortie: (u32, u32)) -> u64 {
    let image = f64::from(sortie.0) * f64::from(sortie.1);
    let devis = Devis {
        calque_au_plus: image * 25.0,
    };
    let pixels = image + devis.groupe(arbre.root(), transformation, image);
    // En pixels RGBA ; saturé au-delà de ce qu'un `u64` dit.
    (pixels * 4.0).min(u64::MAX as f64) as u64
}

struct Devis {
    /// Le plus grand calque que resvg alloue, en pixels.
    calque_au_plus: f64,
}

impl Devis {
    /// Le plus lourd des enfants de `groupe`, dessinés tour à tour sur une cible de `cible`
    /// pixels.
    fn enfants(&self, groupe: &Group, transformation: Transform, cible: f64) -> f64 {
        groupe
            .children()
            .iter()
            .map(|enfant| self.noeud(enfant, transformation, cible))
            .fold(0.0, f64::max)
    }

    fn noeud(&self, noeud: &Node, transformation: Transform, cible: f64) -> f64 {
        match noeud {
            Node::Group(groupe) => self.groupe(groupe, transformation, cible),
            Node::Path(chemin) => self.chemin(chemin, transformation),
            Node::Image(image) => self.image(image, transformation, cible),
            Node::Text(texte) => self.groupe(texte.flattened(), transformation, cible),
        }
    }

    /// Un groupe isolé se dessine sur son calque, puis le calque passe par ses filtres, sa
    /// découpe et son masque, l'un après l'autre.
    fn groupe(&self, groupe: &Group, transformation: Transform, cible: f64) -> f64 {
        let transformation = transformation.pre_concat(groupe.transform());
        if !groupe.should_isolate() {
            return self.enfants(groupe, transformation, cible);
        }
        let calque = groupe
            .layer_bounding_box()
            .transform(transformation)
            .map_or(self.calque_au_plus, |r| {
                (f64::from(r.width()) + 4.0) * (f64::from(r.height()) + 4.0)
            })
            .min(self.calque_au_plus);
        let enfants = self.enfants(groupe, transformation, calque);
        let filtres = groupe
            .filters()
            .iter()
            .map(|filtre| (filtre.primitives().len() as f64 + 4.0) * calque)
            .fold(0.0, f64::max);
        let decoupe = groupe
            .clip_path()
            .map_or(0.0, |d| self.decoupe(d, transformation, calque));
        let masque = groupe
            .mask()
            .map_or(0.0, |m| self.masque(m, transformation, calque));
        calque + enfants.max(filtres).max(decoupe).max(masque)
    }

    fn decoupe(&self, decoupe: &ClipPath, transformation: Transform, calque: f64) -> f64 {
        let interieure = decoupe
            .clip_path()
            .map_or(0.0, |d| self.decoupe(d, transformation, calque));
        let dessin = self.enfants(
            decoupe.root(),
            transformation.pre_concat(decoupe.transform()),
            calque,
        );
        calque + dessin.max(interieure)
    }

    fn masque(&self, masque: &Mask, transformation: Transform, calque: f64) -> f64 {
        let interieur = masque
            .mask()
            .map_or(0.0, |m| self.masque(m, transformation, calque));
        calque
            + self
                .enfants(masque.root(), transformation, calque)
                .max(interieur)
    }

    /// Un chemin peint par un motif dessine sa tuile à sa taille à l'écran, sans borne.
    fn chemin(&self, chemin: &Path, transformation: Transform) -> f64 {
        let fond = chemin.fill().map(|f| f.paint());
        let trait_ = chemin.stroke().map(|s| s.paint());
        [fond, trait_]
            .into_iter()
            .flatten()
            .map(|peinture| self.peinture(peinture, transformation))
            .fold(0.0, f64::max)
    }

    fn peinture(&self, peinture: &Paint, transformation: Transform) -> f64 {
        let Paint::Pattern(motif) = peinture else {
            return 0.0;
        };
        let (sx, sy) = transformation.pre_concat(motif.transform()).get_scale();
        let rect = motif.rect();
        let tuile =
            f64::from((rect.width() * sx).round()) * f64::from((rect.height() * sy).round());
        tuile + self.enfants(motif.root(), Transform::from_scale(sx, sy), tuile)
    }

    /// Un SVG lié se dessine sur une copie de la cible ; une image se décode à sa taille.
    fn image(&self, image: &Image, transformation: Transform, cible: f64) -> f64 {
        match image.kind() {
            ImageKind::SVG(arbre) => {
                let image = Devis {
                    calque_au_plus: cible * 25.0,
                };
                cible + image.groupe(arbre.root(), transformation, cible)
            }
            ImageKind::JPEG(octets)
            | ImageKind::PNG(octets)
            | ImageKind::GIF(octets)
            | ImageKind::WEBP(octets) => match imagesize::blob_size(octets) {
                Ok(taille) => 3.0 * taille.width as f64 * taille.height as f64,
                // Une taille illisible : tout ce que la garde permet, et plus.
                Err(_) => f64::INFINITY,
            },
        }
    }
}
