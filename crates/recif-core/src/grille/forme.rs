//! Ce que chaque vue demande à la grille : la taille de ses cellules, et ce qui les sépare.

/// Hauteur d'une ligne des Détails (maquette : `--h-lig`).
const LIGNE_DES_DETAILS: f32 = 30.0;
/// Une cellule de la liste compacte, et ce qui sépare deux colonnes (maquette : `.ep-liste-f`).
const COLONNE_COMPACTE: f32 = 230.0;
const LIGNE_COMPACTE: f32 = 26.0;
const ECART_COMPACT: f32 = 8.0;
/// Entre deux miniatures (maquette : `.ep-grille-f`).
const ECART_DES_MINIATURES: f32 = 6.0;
/// Autour de l'image d'une miniature, sa hauteur et sa largeur en comptent deux : son cadre (1 px) et sa
/// marge (5 px).
const BORD_D_UNE_MINIATURE: f32 = 6.0;
/// Sous l'image : 6 px, puis deux lignes de 16 px pour le nom.
const NOM_D_UNE_MINIATURE: f32 = 38.0;
/// Une fiche (`fiche.slint`), et ce qui en sépare deux.
const LARGEUR_D_UNE_FICHE: f32 = 280.0;
const HAUTEUR_D_UNE_FICHE: f32 = 96.0;
const ECART_DES_FICHES: f32 = 8.0;
/// Un jeu (`carte-jeu.slint`) : sa jaquette de 168 × 252 px et 8 px de chaque côté, deux lignes de nom, son magasin et
/// ce qui se dit de lui. Les jaquettes de deux voisins sont à 20 px au moins.
const LARGEUR_D_UN_JEU: f32 = 184.0;
const HAUTEUR_D_UN_JEU: f32 = 344.0;
const ENTRE_DEUX_JEUX: f32 = 4.0;

/// Ce que demande une vue : la largeur offerte, la cellule et ses écarts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Forme {
    pub largeur: f32,
    /// La largeur sous laquelle une cellule ne descend pas : il en tient autant que possible par
    /// rangée, et elles se partagent la largeur.
    pub cellule_min: f32,
    pub hauteur: f32,
    pub ecart_x: f32,
    pub ecart_y: f32,
    /// Une cellule par rangée, de toute la largeur.
    pub une_colonne: bool,
}

impl Forme {
    /// Les Détails : des lignes de 30 px, l'une sous l'autre.
    pub fn details(largeur: f32) -> Self {
        Self {
            largeur,
            cellule_min: largeur,
            hauteur: LIGNE_DES_DETAILS,
            ecart_x: 0.0,
            ecart_y: 0.0,
            une_colonne: true,
        }
    }

    /// La liste compacte (R811) : des colonnes de 230 px au moins, remplies ligne par ligne.
    pub fn compacte(largeur: f32) -> Self {
        Self {
            largeur,
            cellule_min: COLONNE_COMPACTE,
            hauteur: LIGNE_COMPACTE,
            ecart_x: ECART_COMPACT,
            ecart_y: 0.0,
            une_colonne: false,
        }
    }

    /// Les fiches d'une page : 280 px de large au moins, moins dans une vue plus étroite.
    pub fn fiches(largeur: f32) -> Self {
        Self {
            largeur,
            cellule_min: LARGEUR_D_UNE_FICHE.min(largeur),
            hauteur: HAUTEUR_D_UNE_FICHE,
            ecart_x: ECART_DES_FICHES,
            ecart_y: ECART_DES_FICHES,
            une_colonne: false,
        }
    }

    /// Les jeux : une jaquette, et ses textes dessous. Une cellule s'élargit, sa jaquette non.
    pub fn jeux(largeur: f32) -> Self {
        Self {
            largeur,
            cellule_min: LARGEUR_D_UN_JEU.min(largeur),
            hauteur: HAUTEUR_D_UN_JEU,
            ecart_x: ENTRE_DEUX_JEUX,
            ecart_y: ECART_DES_FICHES,
            une_colonne: false,
        }
    }

    /// Les miniatures : des tuiles d'au moins `mini` pixels de large, moins dans une vue plus étroite.
    /// Leur hauteur ne suit pas la place qu'elles se partagent.
    pub fn miniatures(largeur: f32, mini: u16) -> Self {
        let cellule_min = f32::from(mini).min(largeur);
        Self {
            largeur,
            cellule_min,
            hauteur: cellule_min + NOM_D_UNE_MINIATURE,
            ecart_x: ECART_DES_MINIATURES,
            ecart_y: ECART_DES_MINIATURES,
            une_colonne: false,
        }
    }
}

/// Le côté du carré où tient l'image d'une miniature, dans une vue de cette largeur : il ne change
/// qu'avec `mini`, pas avec la largeur, sinon chaque pixel d'une fenêtre qu'on étire referait toutes les
/// vignettes.
pub fn cote_de_l_image(largeur: f32, mini: u16) -> f32 {
    (f32::from(mini).min(largeur) - 2.0 * BORD_D_UNE_MINIATURE).max(0.0)
}
