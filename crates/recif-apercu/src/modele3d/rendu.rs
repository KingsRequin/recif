//! Le dessin d'un maillage, sur le processeur : une vue sans perspective, chaque face d'une seule teinte
//! selon son inclinaison, les plus proches cachant les autres. L'image se dessine par bandes, que
//! plusieurs fils se partagent : seule la bande en cours de chacun a un tampon de profondeur.

mod bande;

use std::ops::Range;
use std::sync::Mutex;
use std::thread;

use recif_core::apercu::Jeton;
use recif_core::image::ImageRgba;

use self::bande::{Scene, Tampon, nuancier};
use super::Maillage;
use super::maillage::Haut;
use crate::Echec;

/// Les couleurs du dessin ; une face à l'ombre assombrit la matière.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Teintes {
    pub matiere: [u8; 3],
}

/// D'où on regarde. Le lacet tourne le modèle vers la droite, le tangage penche son dessus vers nous.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub lacet_deg: f32,
    pub tangage_deg: f32,
    /// À 1, le modèle tient dans le cadre sous tous les angles.
    pub zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Finesse {
    /// Des bords lisses.
    Nette,
    /// Un seul point par pixel, pendant qu'on tourne un modèle lourd.
    Rapide,
}

impl Finesse {
    /// Les points de chaque pixel, en largeur et en hauteur.
    fn points(self) -> usize {
        match self {
            Self::Nette => 3,
            Self::Rapide => 1,
        }
    }
}

/// La part du cadre que prend la sphère du modèle, à zoom 1.
const REMPLI: f64 = 0.96;
/// Une position se compte en seizièmes de point : deux faces voisines s'accordent sur leur bord.
const PAS: f64 = 16.0;
/// Les pixels d'une bande, en hauteur.
const BANDE: usize = 32;
/// Les fils du dessin, au plus.
const FILS_MAX: usize = 6;
/// Les renvois d'une bande à ses faces que garde chaque fil : au-delà, chaque bande les parcourt toutes.
const RENVOIS_MAX: usize = 2 << 20;

/// Le modèle seul, sur rien : ce qui est dessous paraît autour de lui.
pub fn dessiner(
    maillage: &Maillage,
    pose: Pose,
    (largeur, hauteur): (u32, u32),
    finesse: Finesse,
    teintes: Teintes,
    jeton: &Jeton,
) -> Result<ImageRgba, Echec> {
    let mut pixels = vec![0; largeur as usize * hauteur as usize * 4];
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    if !pixels.is_empty() {
        let vue = Vue::de(maillage, pose, (largeur, hauteur), finesse);
        let fils = thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, FILS_MAX));
        let places = placer(maillage, &vue, fils, jeton);
        let lots = repartir(maillage, &places, &vue, fils, jeton);
        let scene = Scene {
            maillage,
            places: &places,
            lots: &lots,
            vue: &vue,
            jeton,
        };
        let couleurs = nuancier(teintes);
        let bandes = pixels.chunks_mut(vue.largeur * BANDE * 4).enumerate();
        let bandes = Mutex::new(bandes);
        thread::scope(|s| {
            for _ in 0..fils {
                s.spawn(|| {
                    let mut tampon = Tampon::default();
                    loop {
                        let suivante = bandes.lock().unwrap_or_else(|p| p.into_inner()).next();
                        let Some((rang, bande)) = suivante.filter(|_| !jeton.perime()) else {
                            break;
                        };
                        tampon.dessiner(&scene, rang, bande.len() / 4 / vue.largeur);
                        tampon.fondre(vue.points, vue.largeur, &couleurs, bande);
                    }
                });
            }
        });
    }
    // Un dessin arrêté en route a des trous.
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    Ok(ImageRgba {
        largeur,
        hauteur,
        pixels,
    })
}

/// Le repère de l'œil : vers la droite, vers le haut, vers lui, chacun dans les axes du fichier.
struct Vue {
    axes: [[f64; 3]; 3],
    centre: [f64; 3],
    rayon: f64,
    /// Les seizièmes de point que fait une unité du fichier.
    echelle: f64,
    /// Le centre de l'image, en seizièmes de point.
    milieu: [f64; 2],
    /// En pixels.
    largeur: usize,
    hauteur: usize,
    /// Les points de chaque pixel, dans un sens.
    points: usize,
}

impl Vue {
    fn de(maillage: &Maillage, pose: Pose, (l, h): (u32, u32), finesse: Finesse) -> Self {
        let (sl, cl) = f64::from(pose.lacet_deg).to_radians().sin_cos();
        let (st, ct) = f64::from(pose.tangage_deg).to_radians().sin_cos();
        // Le modèle avant qu'il tourne : sa droite, son haut, son devant.
        let depuis = |[x, u, f]: [f64; 3]| match maillage.haut {
            Haut::Y => [x, u, f],
            Haut::Z => [x, -f, u],
        };
        let points = finesse.points();
        let par_pixel = points as f64 * PAS;
        let [l_px, h_px] = [f64::from(l), f64::from(h)];
        let cote = l_px.min(h_px) / 2.0 * REMPLI * f64::from(pose.zoom);
        Self {
            axes: [
                depuis([cl, 0.0, sl]),
                depuis([sl * st, ct, -cl * st]),
                depuis([-sl * ct, st, cl * ct]),
            ],
            centre: maillage.centre,
            rayon: maillage.rayon,
            echelle: cote * par_pixel / maillage.rayon,
            milieu: [l_px, h_px].map(|c| c * par_pixel / 2.0),
            largeur: l as usize,
            hauteur: h as usize,
            points,
        }
    }

    fn bandes(&self) -> usize {
        self.hauteur.div_ceil(BANDE)
    }

    fn place(&self, sommet: [f32; 3]) -> Place {
        let ecart = [0, 1, 2].map(|i| f64::from(sommet[i]) - self.centre[i]);
        let [droite, haut, devant] = self.axes.map(|axe| scalaire(axe, ecart));
        Place {
            x: (self.milieu[0] + droite * self.echelle).round() as i32,
            y: (self.milieu[1] - haut * self.echelle).round() as i32,
            pres: (devant / self.rayon) as f32,
        }
    }
}

fn scalaire(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Un sommet dans l'image, en seizièmes de point ; `pres` croît vers l'œil.
#[derive(Clone, Copy, Default)]
struct Place {
    x: i32,
    y: i32,
    pres: f32,
}

/// Place chaque sommet ; un jeton périmé laisse le reste à zéro.
fn placer(maillage: &Maillage, vue: &Vue, fils: usize, jeton: &Jeton) -> Vec<Place> {
    let sommets = &maillage.sommets;
    let mut places = vec![Place::default(); sommets.len()];
    let part = sommets.len().div_ceil(fils).max(1);
    thread::scope(|s| {
        for (places, sommets) in places.chunks_mut(part).zip(sommets.chunks(part)) {
            s.spawn(move || {
                let lots = places.chunks_mut(TRANCHE).zip(sommets.chunks(TRANCHE));
                for (places, sommets) in lots.take_while(|_| !jeton.perime()) {
                    for (place, &sommet) in places.iter_mut().zip(sommets) {
                        *place = vue.place(sommet);
                    }
                }
            });
        }
    });
    places
}

/// Les sommets, ou les faces à répartir, entre deux regards au jeton.
const TRANCHE: usize = 16 << 10;

/// Des faces qui se suivent, et celles que touche chaque bande ; `None` si les renvois seraient trop.
struct Lot {
    faces: Range<u32>,
    par_bande: Option<Vec<Vec<u32>>>,
}

/// Range les faces selon les bandes qu'elles touchent, dans leur ordre.
fn repartir(
    maillage: &Maillage,
    places: &[Place],
    vue: &Vue,
    fils: usize,
    jeton: &Jeton,
) -> Vec<Lot> {
    let triangles = &maillage.triangles;
    let part = triangles.len().div_ceil(fils).max(1);
    let ranger = |debut: usize| {
        let fin = (debut + part).min(triangles.len());
        let mut par_bande = vec![Vec::new(); vue.bandes()];
        let mut renvois = 0;
        for (rang, triangle) in (debut..fin).zip(&triangles[debut..fin]) {
            if rang % TRANCHE == 0 && jeton.perime() {
                break;
            }
            let Some(face) = Face::de(triangle.map(|i| places[i as usize]), vue) else {
                continue;
            };
            let rangees = vue.points * BANDE;
            let touchees = face.y.start / rangees..(face.y.end - 1) / rangees + 1;
            renvois += touchees.len();
            if renvois > RENVOIS_MAX {
                let faces = debut as u32..fin as u32;
                return Lot {
                    faces,
                    par_bande: None,
                };
            }
            for bande in &mut par_bande[touchees] {
                bande.push(rang as u32);
            }
        }
        Lot {
            faces: debut as u32..fin as u32,
            par_bande: Some(par_bande),
        }
    };
    thread::scope(|s| {
        let ranger = &ranger;
        let lots: Vec<_> = (0..triangles.len())
            .step_by(part)
            .map(|debut| s.spawn(move || ranger(debut)))
            .collect();
        lots.into_iter()
            .map(|lot| lot.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// Une face dans l'image : ses sommets, dans le sens où son aire est positive, et les points de sa
/// boîte.
struct Face {
    sommets: [Place; 3],
    aire: i64,
    x: Range<usize>,
    y: Range<usize>,
}

impl Face {
    /// `None` si aucun point n'est dedans : hors de l'image, ou vue par la tranche.
    fn de([a, mut b, mut c]: [Place; 3], vue: &Vue) -> Option<Self> {
        let etendue = |u: [i32; 3], taille: usize| {
            // Le point `i` est au milieu de sa case.
            let demi = PAS as i32 / 2;
            let pas = PAS as i32;
            let bas = u[0].min(u[1]).min(u[2]);
            let haut = u[0].max(u[1]).max(u[2]);
            let debut = (bas - demi + pas - 1).div_euclid(pas).max(0) as usize;
            let fin = (haut - demi).div_euclid(pas) + 1;
            let fin = (fin.max(0) as usize).min(taille);
            (debut < fin).then_some(debut..fin)
        };
        let y = etendue([a.y, b.y, c.y], vue.hauteur * vue.points)?;
        let x = etendue([a.x, b.x, c.x], vue.largeur * vue.points)?;
        let mut aire = bord(a, b, c.x, c.y);
        if aire < 0 {
            (b, c) = (c, b);
            aire = -aire;
        }
        (aire > 0).then_some(Self {
            sommets: [a, b, c],
            aire,
            x,
            y,
        })
    }
}

/// De quel côté de `a` → `b` est le point : positif dedans, nul dessus.
fn bord(a: Place, b: Place, x: i32, y: i32) -> i64 {
    let [ax, ay, bx, by] = [a.x, a.y, b.x, b.y].map(i64::from);
    (bx - ax) * (i64::from(y) - ay) - (by - ay) * (i64::from(x) - ax)
}
