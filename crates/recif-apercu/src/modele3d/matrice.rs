//! La place d'un morceau dans le modèle : une transformation affine.

/// Trois lignes : chaque coordonnée d'arrivée, en x, y, z et 1 de départ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Matrice(pub [[f64; 4]; 3]);

impl Matrice {
    pub const IDENTITE: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    /// `dedans`, puis `self`.
    pub fn apres(&self, dedans: &Self) -> Self {
        let mut sortie = [[0.0; 4]; 3];
        for (ligne, sortie) in self.0.iter().zip(&mut sortie) {
            for (c, case) in sortie.iter_mut().enumerate() {
                *case = (0..3).map(|k| ligne[k] * dedans.0[k][c]).sum();
            }
            sortie[3] += ligne[3];
        }
        Self(sortie)
    }

    pub fn placer(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        self.0.map(|l| l[0] * x + l[1] * y + l[2] * z + l[3])
    }

    /// Les quatre colonnes d'un glTF, l'une après l'autre ; la dernière ligne ne sert pas.
    pub fn en_colonnes(m: &[f64; 16]) -> Self {
        Self([0, 1, 2].map(|l| [m[l], m[4 + l], m[8 + l], m[12 + l]]))
    }

    /// L'échelle, puis la rotation (un quaternion x, y, z, w), puis la translation.
    pub fn composee(t: [f64; 3], [x, y, z, w]: [f64; 4], e: [f64; 3]) -> Self {
        let r = [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - z * w),
                2.0 * (x * z + y * w),
            ],
            [
                2.0 * (x * y + z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - x * w),
            ],
            [
                2.0 * (x * z - y * w),
                2.0 * (y * z + x * w),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ];
        Self([0, 1, 2].map(|l| [r[l][0] * e[0], r[l][1] * e[1], r[l][2] * e[2], t[l]]))
    }
}
