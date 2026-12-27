//! La place des éléments d'une liste (R800) : du rang au rectangle, du point au rang, ce qui se voit,
//! et la hauteur du tout. Le Rust est seul à la calculer ; Slint pose ce qu'on lui donne, et le
//! dépôt, les menus au clavier et le renommage la lisent ici.
//!
//! Tout est en pixels logiques, dans le repère du contenu : 0 en haut du premier élément, ou de
//! l'en-tête du premier groupe.

use std::ops::Range;

use crate::chrome::RectLogique;
use crate::groupes::Groupe;

mod forme;
mod zone;

pub use forme::{Forme, cote_de_l_image};

/// Un en-tête de groupe, et ce qui le sépare du groupe d'avant.
const ENTETE: f32 = 32.0;
const AVANT_UN_ENTETE: f32 = 8.0;
/// Ce que des additions de pixels peuvent perdre.
const TOLERANCE: f32 = 0.05;

/// Un pas du clavier d'un élément à l'autre (les flèches).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sens {
    Gauche,
    Droite,
    Haut,
    Bas,
}

/// Les places de `nombre` éléments. Une forme sans largeur ni hauteur, ou qui n'est pas faite de
/// nombres, ne place rien : elle vaut une liste vide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grille {
    nombre: usize,
    colonnes: usize,
    /// Une cellule, et ce qui sépare le début de deux voisines.
    largeur: f32,
    hauteur: f32,
    pas_x: f32,
    pas_y: f32,
    /// Un par groupe ; un seul, sans en-tête, quand rien n'est regroupé.
    blocs: Vec<Bloc>,
}

/// Des rangées d'éléments qui se suivent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bloc {
    debut: usize,
    nombre: usize,
    /// Le haut de sa première rangée, sous son en-tête s'il en a un.
    y: f32,
    entete: bool,
}

impl Bloc {
    fn fin(&self) -> usize {
        self.debut + self.nombre
    }

    fn rangees(&self, colonnes: usize) -> usize {
        self.nombre.div_ceil(colonnes.max(1))
    }
}

impl Grille {
    /// `groupes` : ceux des éléments, dans l'ordre, sous leur en-tête s'ils en ont un ; vide s'ils ne
    /// sont pas regroupés.
    pub fn nouvelle(forme: Forme, nombre: usize, groupes: &[Groupe]) -> Self {
        let positive = |v: f32| v.is_finite() && v > 0.0;
        let ecart = |v: f32| v.is_finite() && v >= 0.0;
        if nombre == 0
            || !positive(forme.largeur)
            || !positive(forme.hauteur)
            || !ecart(forme.ecart_x)
            || !ecart(forme.ecart_y)
        {
            return Self::default();
        }
        let colonnes = if forme.une_colonne || !positive(forme.cellule_min) {
            1
        } else {
            let tiennent = (forme.largeur + forme.ecart_x) / (forme.cellule_min + forme.ecart_x);
            (tiennent.floor() as usize).max(1)
        };
        let ecarts = (colonnes - 1) as f32 * forme.ecart_x;
        let largeur = (forme.largeur - ecarts) / colonnes as f32;
        let mut grille = Self {
            nombre,
            colonnes,
            largeur,
            hauteur: forme.hauteur,
            pas_x: largeur + forme.ecart_x,
            pas_y: forme.hauteur + forme.ecart_y,
            blocs: Vec::with_capacity(groupes.len().max(1)),
        };
        if groupes.is_empty() {
            grille.blocs.push(Bloc {
                debut: 0,
                nombre,
                y: 0.0,
                entete: false,
            });
        }
        debug_assert!(
            groupes.is_empty() || groupes.iter().map(|g| g.nombre).sum::<usize>() == nombre
        );
        for groupe in groupes {
            let avant = if grille.blocs.is_empty() {
                0.0
            } else {
                grille.hauteur() + AVANT_UN_ENTETE
            };
            grille.blocs.push(Bloc {
                debut: groupe.debut,
                nombre: groupe.nombre,
                y: avant + if groupe.entete { ENTETE } else { 0.0 },
                entete: groupe.entete,
            });
        }
        grille
    }

    pub fn nombre(&self) -> usize {
        self.nombre
    }

    /// Le nombre d'éléments par rangée ; zéro quand rien n'est placé.
    pub fn colonnes(&self) -> usize {
        self.colonnes
    }

    /// La hauteur du contenu, sans écart après la dernière rangée.
    pub fn hauteur(&self) -> f32 {
        self.blocs.last().map_or(0.0, |bloc| {
            let rangees = bloc.rangees(self.colonnes);
            bloc.y + rangees.saturating_sub(1) as f32 * self.pas_y + self.hauteur
        })
    }

    /// Le bloc de l'élément de ce rang, et son rang parmi eux ; le dernier, au-delà.
    fn bloc_du_rang(&self, rang: usize) -> Option<(usize, &Bloc)> {
        let i = self.blocs.partition_point(|bloc| bloc.debut <= rang);
        let i = i.checked_sub(1)?;
        Some((i, &self.blocs[i]))
    }

    /// La place de l'élément de ce rang (celle qu'il aurait, au-delà du dernier) ; vide quand rien
    /// n'est placé.
    pub fn place(&self, rang: usize) -> RectLogique {
        let Some((_, bloc)) = self.bloc_du_rang(rang) else {
            return RectLogique::default();
        };
        let dedans = rang - bloc.debut;
        RectLogique {
            x: (dedans % self.colonnes) as f32 * self.pas_x,
            y: bloc.y + (dedans / self.colonnes) as f32 * self.pas_y,
            largeur: self.largeur,
            hauteur: self.hauteur,
        }
    }

    /// Les en-têtes : le rang de leur groupe, et leur place.
    pub fn entetes(&self) -> impl Iterator<Item = (usize, RectLogique)> {
        let largeur = self.colonnes.saturating_sub(1) as f32 * self.pas_x + self.largeur;
        (self.blocs.iter().enumerate())
            .filter(|(_, bloc)| bloc.entete)
            .map(move |(i, bloc)| {
                let place = RectLogique {
                    x: 0.0,
                    y: bloc.y - ENTETE,
                    largeur,
                    hauteur: ENTETE,
                };
                (i, place)
            })
    }

    /// L'élément qui est à ce point ; `None` dans un écart, sur un en-tête ou hors des éléments.
    pub fn rang_au_point(&self, x: f32, y: f32) -> Option<usize> {
        let colonne = case(x, self.pas_x, self.largeur).filter(|&c| c < self.colonnes)?;
        let i = self.blocs.partition_point(|bloc| bloc.y <= y);
        let bloc = &self.blocs[i.checked_sub(1)?];
        let rangee = case(y - bloc.y, self.pas_y, self.hauteur)
            .filter(|&r| r < bloc.rangees(self.colonnes))?;
        Some(bloc.debut + rangee * self.colonnes + colonne).filter(|&rang| rang < bloc.fin())
    }

    /// Les éléments qui se voient, défilés de `haut` dans une vue haute de `hauteur` ; un élément
    /// coupé au bord compte.
    pub fn visibles(&self, haut: f32, hauteur: f32) -> Range<usize> {
        if self.nombre == 0 || !haut.is_finite() || !hauteur.is_finite() {
            return 0..0;
        }
        let haut = haut.max(0.0);
        let debut = match self.blocs.partition_point(|bloc| bloc.y <= haut) {
            0 => 0,
            i => {
                let bloc = &self.blocs[i - 1];
                let dedans = haut - bloc.y;
                let mut rangee = (dedans / self.pas_y).floor() as usize;
                // Dans l'écart sous une rangée, elle ne se voit plus.
                if dedans - rangee as f32 * self.pas_y >= self.hauteur {
                    rangee += 1;
                }
                self.debut_de_rangee(bloc, rangee)
            }
        };
        let bas = haut + hauteur;
        let fin = match self.blocs.partition_point(|bloc| bloc.y < bas) {
            0 => 0,
            i if hauteur > 0.0 => {
                let bloc = &self.blocs[i - 1];
                self.debut_de_rangee(bloc, ((bas - bloc.y) / self.pas_y).ceil() as usize)
            }
            _ => 0,
        };
        debut..fin.max(debut)
    }

    /// Le premier élément de cette rangée du bloc ; celui du bloc d'après, au-delà de la dernière.
    fn debut_de_rangee(&self, bloc: &Bloc, rangee: usize) -> usize {
        let dedans = rangee.saturating_mul(self.colonnes).min(bloc.nombre);
        bloc.debut + dedans
    }

    /// Le défilement le plus proche de `haut` où l'élément de ce rang se voit tout entier ; son
    /// haut, dans une vue plus basse que lui. Vers le haut, le premier d'un groupe vient avec son
    /// en-tête s'il a la place. Une vue sans hauteur reste où elle est.
    pub fn ramener(&self, rang: usize, haut: f32, hauteur: f32) -> f32 {
        let haut = if haut.is_finite() { haut.max(0.0) } else { 0.0 };
        if !hauteur.is_finite() || hauteur <= 0.0 {
            return haut;
        }
        let place = self.place(rang);
        if hauteur < place.hauteur {
            return place.y;
        }
        let au_plus_haut = place.y + place.hauteur - hauteur;
        // Le bas d'abord, puis le haut : les deux tiennent.
        let vers_le_bas = haut.max(au_plus_haut);
        if vers_le_bas <= place.y {
            return vers_le_bas;
        }
        let sous_l_entete = (self.bloc_du_rang(rang))
            .is_some_and(|(_, bloc)| bloc.entete && rang - bloc.debut < self.colonnes);
        if sous_l_entete {
            (place.y - ENTETE).max(au_plus_haut)
        } else {
            place.y
        }
    }

    /// Le défilement `haut`, sans dépasser le contenu d'une vue haute de `hauteur`.
    pub fn borner(&self, haut: f32, hauteur: f32) -> f32 {
        let debord = (self.hauteur() - hauteur).max(0.0);
        // `max` d'abord : un défilement qui n'est pas un nombre revient en haut.
        haut.max(0.0).min(debord)
    }

    /// L'élément voisin (R812) : à gauche et à droite, celui d'avant et d'après, même d'une rangée
    /// à l'autre ; en haut et en bas, celui de la même colonne, d'un groupe à l'autre aussi, ou le
    /// dernier de la rangée si elle est plus courte. `None` au bord, et à gauche comme à droite dans une
    /// seule colonne.
    pub fn voisin(&self, rang: usize, sens: Sens) -> Option<usize> {
        if rang >= self.nombre {
            return None;
        }
        let (i, bloc) = self.bloc_du_rang(rang)?;
        let dedans = rang - bloc.debut;
        let (rangee, colonne) = (dedans / self.colonnes, dedans % self.colonnes);
        match sens {
            Sens::Gauche | Sens::Droite if self.colonnes == 1 => None,
            Sens::Gauche => rang.checked_sub(1),
            Sens::Droite => Some(rang + 1).filter(|&rang| rang < self.nombre),
            Sens::Haut if rangee > 0 => Some(rang - self.colonnes),
            Sens::Haut => {
                let avant = &self.blocs[i.checked_sub(1)?];
                let derniere = avant.rangees(self.colonnes) - 1;
                Some(self.dans_la_rangee(avant, derniere, colonne))
            }
            Sens::Bas if rangee + 1 < bloc.rangees(self.colonnes) => {
                Some(self.dans_la_rangee(bloc, rangee + 1, colonne))
            }
            Sens::Bas => Some(self.dans_la_rangee(self.blocs.get(i + 1)?, 0, colonne)),
        }
    }

    /// L'élément de cette rangée du bloc et de cette colonne ; le dernier, si elle est plus courte.
    fn dans_la_rangee(&self, bloc: &Bloc, rangee: usize, colonne: usize) -> usize {
        (bloc.debut + rangee * self.colonnes + colonne).min(bloc.fin() - 1)
    }

    /// Le rang où mène une page de plus, ou de moins : la même colonne de la rangée la plus loin que
    /// montre une vue de cette hauteur avec celle d'où l'on part, et une de plus au moins.
    pub fn page(&self, rang: usize, vers_le_bas: bool, hauteur: f32) -> usize {
        if self.nombre == 0 {
            return 0;
        }
        let rang = rang.min(self.nombre - 1);
        let Some((i, bloc)) = self.bloc_du_rang(rang) else {
            return rang;
        };
        let dedans = rang - bloc.debut;
        let (ici, colonne) = ((i, dedans / self.colonnes), dedans % self.colonnes);
        let place = self.place(rang).y;
        let loin = (hauteur - self.hauteur + TOLERANCE).max(0.0);
        let (la, sens) = if vers_le_bas {
            // La dernière rangée qui commence avant cette limite.
            let limite = place + loin;
            let i = self.blocs.partition_point(|bloc| bloc.y <= limite);
            let i = i.saturating_sub(1);
            let rangee = ((limite - self.blocs[i].y) / self.pas_y).floor() as usize;
            let derniere = self.blocs[i].rangees(self.colonnes) - 1;
            ((i, rangee.min(derniere)), Sens::Bas)
        } else {
            // La première qui commence après.
            let limite = place - loin;
            let i = self.blocs.partition_point(|bloc| bloc.y <= limite);
            let la = match i.checked_sub(1) {
                None => (0, 0),
                Some(i) => {
                    let rangee = ((limite - self.blocs[i].y) / self.pas_y).ceil() as usize;
                    if rangee < self.blocs[i].rangees(self.colonnes) {
                        (i, rangee)
                    } else {
                        (i + 1, 0)
                    }
                }
            };
            (la, Sens::Haut)
        };
        let avance = if vers_le_bas { la > ici } else { la < ici };
        if avance {
            self.dans_la_rangee(&self.blocs[la.0], la.1, colonne)
        } else {
            self.voisin(rang, sens).unwrap_or(rang)
        }
    }
}

/// La case de `v` parmi des cases de `taille`, qui commencent tous les `pas` ; `None` avant la
/// première ou dans l'écart entre deux.
fn case(v: f32, pas: f32, taille: f32) -> Option<usize> {
    if !v.is_finite() || v < 0.0 || pas <= 0.0 {
        return None;
    }
    let i = (v / pas).floor();
    (v - i * pas < taille).then_some(i as usize)
}

#[cfg(test)]
mod regles;
#[cfg(test)]
mod tests;
