//! Un maillage, et de quoi le bâtir sommet par sommet, sous les bornes.

use std::hash::{BuildHasher, RandomState};

use super::{SOMMETS_MAX, TRIANGLES_MAX};
use crate::Echec;

/// L'axe qui monte : Z pour l'impression 3D (STL, 3MF), Y pour l'image de synthèse (GLB, OBJ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haut {
    Y,
    Z,
}

/// Une surface en triangles, dont tous les indices sont bons et tous les sommets finis.
pub struct Maillage {
    /// Comptés depuis le premier sommet du fichier : un repère géographique (1e7) garde sa
    /// précision.
    pub sommets: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub format: &'static str,
    /// L'unité des coordonnées, si le fichier la dit.
    pub unite: Option<&'static str>,
    pub haut: Haut,
    cotes: [f32; 3],
    /// La sphère qui contient les triangles ; son rayon n'est jamais nul.
    pub(super) centre: [f64; 3],
    pub(super) rayon: f64,
}

impl std::fmt::Debug for Maillage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (triangles, sommets) = (self.triangles.len(), self.sommets.len());
        write!(
            f,
            "Maillage({}, {triangles} triangles, {sommets} sommets)",
            self.format
        )
    }
}

/// Les côtés de la boîte qui contient les triangles, selon les axes du fichier.
pub fn dimensions(maillage: &Maillage) -> [f32; 3] {
    maillage.cotes
}

/// Un sommet que rien ne peut dessiner : ses triangles s'en vont à la fin.
const PERDU: [f32; 3] = [f32::NAN; 3];
/// L'indice d'un sommet qui n'existe pas.
pub(super) const NULLE_PART: u32 = u32::MAX;

/// Un maillage en cours de lecture.
#[derive(Default)]
pub(super) struct Chantier {
    origine: Option<[f64; 3]>,
    sommets: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    uniques: Uniques,
}

impl Chantier {
    /// Le chantier d'un fichier dont la longueur prouve qu'il a `triangles` triangles.
    pub fn de(triangles: usize) -> Self {
        Self {
            triangles: Vec::with_capacity(triangles.min(TRIANGLES_MAX)),
            ..Self::default()
        }
    }

    /// Le nombre de sommets, qui est l'indice du suivant.
    pub fn sommets(&self) -> u32 {
        self.sommets.len() as u32
    }

    /// `point` compté depuis le premier ; [`PERDU`] s'il n'est pas fini.
    fn place(&mut self, point: [f64; 3]) -> [f32; 3] {
        if !point.iter().all(|c| c.is_finite()) {
            return PERDU;
        }
        let origine = *self.origine.get_or_insert(point);
        // Le zéro ajouté ôte son signe à -0.
        let place = [0, 1, 2].map(|i| (point[i] - origine[i]) as f32 + 0.0);
        if place.iter().all(|c| c.is_finite()) {
            place
        } else {
            PERDU
        }
    }

    pub fn sommet(&mut self, point: [f64; 3]) -> Result<(), Echec> {
        let place = self.place(point);
        if self.sommets.len() == SOMMETS_MAX {
            return Err(Echec::TropGros);
        }
        self.sommets.push(place);
        Ok(())
    }

    /// L'indice du sommet `point`, le même pour deux points égaux (un STL les répète tous).
    pub fn sommet_unique(&mut self, point: [f64; 3]) -> Result<u32, Echec> {
        let place = self.place(point);
        self.uniques.indice(&mut self.sommets, place)
    }

    pub fn triangle(&mut self, triangle: [u32; 3]) -> Result<(), Echec> {
        if self.triangles.len() == TRIANGLES_MAX {
            return Err(Echec::TropGros);
        }
        self.triangles.push(triangle);
        Ok(())
    }

    /// Un polygone, en éventail depuis son premier sommet.
    pub fn polygone(&mut self, sommets: &[u32]) -> Result<(), Echec> {
        for i in 2..sommets.len() {
            self.triangle([sommets[0], sommets[i - 1], sommets[i]])?;
        }
        Ok(())
    }

    /// Le maillage de ce qui se dessine ; `SansSurface` s'il n'y a rien.
    pub fn finir(
        self,
        format: &'static str,
        haut: Haut,
        unite: Option<&'static str>,
    ) -> Result<Maillage, Echec> {
        let Self {
            mut sommets,
            mut triangles,
            uniques,
            ..
        } = self;
        drop(uniques);
        let la = |i: u32| sommets.get(i as usize).is_some_and(|s| !s[0].is_nan());
        triangles.retain(|t| t.iter().all(|&i| la(i)));
        let (mut bas, mut fin) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let points = || triangles.iter().flatten().map(|&i| sommets[i as usize]);
        for point in points() {
            for axe in 0..3 {
                bas[axe] = bas[axe].min(point[axe]);
                fin[axe] = fin[axe].max(point[axe]);
            }
        }
        let axes = [0, 1, 2];
        let centre = axes.map(|a| (f64::from(bas[a]) + f64::from(fin[a])) / 2.0);
        let carre = |p: [f32; 3]| -> f64 {
            let ecarts = axes.map(|a| f64::from(p[a]) - centre[a]);
            ecarts.iter().map(|e| e * e).sum()
        };
        let rayon = points().map(carre).fold(0.0, f64::max).sqrt();
        // Sans triangle, ou tous réduits au même point.
        if rayon <= 0.0 {
            return Err(Echec::SansSurface);
        }
        let cotes = axes.map(|a| (f64::from(fin[a]) - f64::from(bas[a])) as f32);
        sommets.shrink_to_fit();
        triangles.shrink_to_fit();
        Ok(Maillage {
            sommets,
            triangles,
            format,
            unite,
            haut,
            cotes,
            centre,
            rayon,
        })
    }
}

/// Une table des sommets par leur valeur : quatre octets par case, le sommet se relit dans la liste.
struct Uniques {
    /// L'indice d'un sommet, ou [`NULLE_PART`] ; une puissance de deux, aux trois quarts pleine au plus.
    cases: Vec<u32>,
    graine: u64,
}

impl Default for Uniques {
    fn default() -> Self {
        Self {
            cases: Vec::new(),
            // Un fichier ne peut pas être écrit pour que tous ses sommets tombent au même endroit.
            graine: RandomState::new().hash_one(0),
        }
    }
}

impl Uniques {
    /// La case de `sommet`, ou celle où le mettre.
    fn case(&self, sommets: &[[f32; 3]], sommet: [f32; 3]) -> usize {
        let bits = sommet.map(f32::to_bits);
        let mut h = self.graine;
        for b in bits {
            h = (h ^ u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            h ^= h >> 32;
        }
        let masque = self.cases.len() - 1;
        let mut case = h as usize & masque;
        loop {
            let la = self.cases[case];
            if la == NULLE_PART || sommets[la as usize].map(f32::to_bits) == bits {
                return case;
            }
            case = (case + 1) & masque;
        }
    }

    fn indice(&mut self, sommets: &mut Vec<[f32; 3]>, sommet: [f32; 3]) -> Result<u32, Echec> {
        if (sommets.len() + 1) * 4 > self.cases.len() * 3 {
            let taille = (self.cases.len() * 2).max(1024);
            self.cases = Vec::new();
            self.cases.resize(taille, NULLE_PART);
            for (i, &s) in sommets.iter().enumerate() {
                let case = self.case(sommets, s);
                self.cases[case] = i as u32;
            }
        }
        let case = self.case(sommets, sommet);
        if self.cases[case] == NULLE_PART {
            if sommets.len() == SOMMETS_MAX {
                return Err(Echec::TropGros);
            }
            self.cases[case] = sommets.len() as u32;
            sommets.push(sommet);
        }
        Ok(self.cases[case])
    }
}
