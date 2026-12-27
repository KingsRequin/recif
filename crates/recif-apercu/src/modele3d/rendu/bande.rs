//! Les points d'une bande de l'image : la face la plus proche de chacun, puis la couleur des pixels.

use std::ops::Range;

use recif_core::apercu::Jeton;

use super::{BANDE, Face, Lot, Maillage, PAS, Place, Teintes, Vue, bord, scalaire};

/// Les faces entre deux regards au jeton.
const FACES_PAR_REGARD: usize = 64;

/// Les lumières, vues de l'œil : la première vient d'en haut à gauche, la seconde de l'œil.
const LUMIERE: [f64; 3] = [-0.45, 0.70, 0.55];
/// La clarté d'une face que rien n'éclaire ; en dessous, elle se confondrait avec un écran sombre.
const AMBIANTE: f64 = 0.52;
const DIRECTE: f64 = 0.38;
const DE_FACE: f64 = 0.10;

/// Ce que les fils partagent.
pub(super) struct Scene<'a> {
    pub maillage: &'a Maillage,
    pub places: &'a [Place],
    pub lots: &'a [Lot],
    pub vue: &'a Vue,
    pub jeton: &'a Jeton,
}

impl Scene<'_> {
    /// La clarté d'une face, de 1 à 255. Son envers s'éclaire comme son endroit : beaucoup de fichiers
    /// tournent mal leurs faces.
    fn clarte(&self, triangle: [u32; 3]) -> u8 {
        let [a, b, c] = triangle.map(|i| self.maillage.sommets[i as usize].map(f64::from));
        let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
        let normale = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let n = self.vue.axes.map(|axe| scalaire(axe, normale));
        let longueur = scalaire(n, n).sqrt() * n[2].signum();
        let lumiere = scalaire(n, LUMIERE) / longueur / scalaire(LUMIERE, LUMIERE).sqrt();
        let clarte = AMBIANTE + DIRECTE * lumiere.max(0.0) + DE_FACE * n[2] / longueur;
        // Un `NAN` (une face sans aire) donne 0, qui serait le fond.
        ((clarte * 255.0).round() as u8).max(1)
    }
}

/// Les points d'une bande.
#[derive(Default)]
pub(super) struct Tampon {
    pres: Vec<f32>,
    /// La clarté de la face la plus proche ; 0, le fond.
    clartes: Vec<u8>,
}

impl Tampon {
    /// Dessine la bande `rang`, haute de `hauteur` pixels.
    pub fn dessiner(&mut self, scene: &Scene, rang: usize, hauteur: usize) {
        let vue = scene.vue;
        let par_rangee = vue.largeur * vue.points;
        let rangees = hauteur * vue.points;
        let debut = rang * BANDE * vue.points;
        self.pres.clear();
        self.pres.resize(par_rangee * rangees, f32::NEG_INFINITY);
        self.clartes.clear();
        self.clartes.resize(par_rangee * rangees, 0);
        for lot in scene.lots {
            let mut dessiner = |faces: &mut dyn Iterator<Item = u32>| {
                for (i, face) in faces.enumerate() {
                    if i % FACES_PAR_REGARD == 0 && scene.jeton.perime() {
                        return;
                    }
                    self.face(scene, face, debut..debut + rangees);
                }
            };
            match &lot.par_bande {
                Some(par_bande) => dessiner(&mut par_bande[rang].iter().copied()),
                None => dessiner(&mut lot.faces.clone()),
            }
        }
    }

    /// Dessine la face `rang` dans les `rangees` de la bande.
    fn face(&mut self, scene: &Scene, rang: u32, rangees: Range<usize>) {
        let triangle = scene.maillage.triangles[rang as usize];
        let places = triangle.map(|i| scene.places[i as usize]);
        let Some(face) = Face::de(places, scene.vue) else {
            return;
        };
        let [a, b, c] = face.sommets;
        let clarte = scene.clarte(triangle);
        // La profondeur, un plan ; elle ne sort jamais de celle des sommets.
        let bas = a.pres.min(b.pres).min(c.pres);
        let haut = a.pres.max(b.pres).max(c.pres);
        let aire = face.aire as f64;
        let [vers_b, vers_c] = [b.pres - a.pres, c.pres - a.pres].map(f64::from);
        let ecart = |u: i32, v: i32| f64::from(u) - f64::from(v);
        let en_x = (vers_c * ecart(a.y, b.y) - vers_b * ecart(a.y, c.y)) / aire;
        let en_y = (vers_c * ecart(b.x, a.x) - vers_b * ecart(c.x, a.x)) / aire;
        let par_rangee = scene.vue.largeur * scene.vue.points;
        let milieu = |i: usize| i as i32 * PAS as i32 + PAS as i32 / 2;
        for y in face.y.start.max(rangees.start)..face.y.end.min(rangees.end) {
            let py = milieu(y);
            // Où la rangée entre dans la face, et où elle en sort.
            let (mut entree, mut sortie) = (face.x.start as i64, face.x.end as i64);
            let origine = milieu(face.x.start);
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let ici = bord(p, q, origine, py);
                // Ce que ce bord gagne à chaque point.
                let gain = (i64::from(p.y) - i64::from(q.y)) * PAS as i64;
                let depart = face.x.start as i64;
                if gain > 0 {
                    entree = entree.max(depart - ici.div_euclid(gain));
                } else if gain < 0 {
                    sortie = sortie.min(depart + ici.div_euclid(-gain) + 1);
                } else if ici < 0 {
                    sortie = entree;
                }
            }
            if entree >= sortie {
                continue;
            }
            let (entree, sortie) = (entree as usize, sortie as usize);
            let ligne = (y - rangees.start) * par_rangee;
            let points = ligne + entree..ligne + sortie;
            let ici = f64::from(a.pres) + en_x * ecart(milieu(entree), a.x) + en_y * ecart(py, a.y);
            let (ici, pas) = (ici as f32, (en_x * PAS) as f32);
            let pres = self.pres[points.clone()].iter_mut();
            for (i, (pres, vue)) in pres.zip(&mut self.clartes[points]).enumerate() {
                let point = (ici + pas * i as f32).clamp(bas, haut);
                if point > *pres {
                    *pres = point;
                    *vue = clarte;
                }
            }
        }
    }

    /// Fond les points de chaque pixel dans `bande`.
    pub fn fondre(
        &self,
        points: usize,
        largeur: usize,
        couleurs: &[[u8; 4]; 256],
        bande: &mut [u8],
    ) {
        let par_rangee = largeur * points;
        let nombre = (points * points) as u32;
        let rangees = bande.chunks_exact_mut(largeur * 4);
        for (pixels, clartes) in rangees.zip(self.clartes.chunks_exact(par_rangee * points)) {
            for (x, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let ses_points = || {
                    let rangees = clartes.chunks_exact(par_rangee);
                    rangees.flat_map(|rangee| &rangee[x * points..][..points])
                };
                let premiere = clartes[x * points];
                // Un pixel du fond ou du milieu d'une face : presque tous.
                *pixel = if ses_points().all(|&c| c == premiere) {
                    couleurs[usize::from(premiere)]
                } else {
                    let mut somme = [nombre / 2; 4];
                    for &clarte in ses_points() {
                        for (somme, c) in somme.iter_mut().zip(couleurs[usize::from(clarte)]) {
                            *somme += u32::from(c);
                        }
                    }
                    somme.map(|s| (s / nombre) as u8)
                };
            }
        }
    }
}

/// La couleur de chaque clarté, prémultipliée ; la première, le fond, est transparente.
pub(super) fn nuancier(teintes: Teintes) -> [[u8; 4]; 256] {
    std::array::from_fn(|clarte| {
        if clarte == 0 {
            return [0; 4];
        }
        let [r, v, b] = teintes
            .matiere
            .map(|c| ((u32::from(c) * clarte as u32 + 127) / 255) as u8);
        [r, v, b, 255]
    })
}
