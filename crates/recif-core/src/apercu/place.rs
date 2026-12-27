//! La place du panneau d'aperçu dans la fenêtre (R263), calculée en Rust à chaque changement de
//! taille (conception 6.6), en pixels logiques : à droite de la liste, en bas quand la fenêtre
//! est nettement plus haute que large, ou cachée quand la liste n'aurait plus assez de place,
//! ou le média moins de 160 px de haut (R329) ou, en bas, de large (R330) ; et la taille du
//! média dans la carte, pour un nombre de lignes d'infos donné (R332), ou en grand (dessin B).

use super::infos::IMMEDIATES_D_UN_FICHIER;

/// L'écart entre les cartes et autour d'elles (`Balise.gap`).
pub(crate) const ECART: f32 = 8.0;
/// La hauteur de la barre de titre (`Balise.h-titre`).
pub(crate) const BARRE_DE_TITRE: f32 = 40.0;
/// La place que garde au moins la liste, en largeur à droite, en hauteur en bas.
const LISTE_AU_MOINS: f32 = 360.0;
/// En bas dès que la fenêtre est au moins 1,25 fois plus haute que large : la maquette validée
/// garde l'aperçu à droite en 960 × 1030 (rapport 1,07).
const RAPPORT_EN_BAS: f32 = 1.25;
/// À droite : la part de la largeur (moins un écart), et ses bornes.
const PART_A_DROITE: f32 = 0.28;
const LARGEUR_MIN: f32 = 300.0;
const LARGEUR_MAX: f32 = 720.0;
/// En double, les panneaux gardent davantage (R605).
const PART_EN_DOUBLE: f32 = 0.24;
const LARGEUR_MAX_EN_DOUBLE: f32 = 560.0;
/// En bas : la part de la hauteur sous la barre de titre, et ses bornes ; au moins ce qui
/// donne au média sa hauteur minimale.
const PART_EN_BAS: f32 = 0.40;
const HAUTEUR_MIN: f32 = MEDIA_AU_MOINS + AUTOUR_DU_MEDIA;
const HAUTEUR_MAX: f32 = 560.0;

/// Le média garde au moins 160 px de haut (dessin A, R329) et, en bas, de large (R330).
const MEDIA_AU_MOINS: f32 = 160.0;
/// La marge du média dans la carte (`app/ui/apercu.slint`) : sous la tête et au-dessus du pied,
/// et, en largeur, depuis le bord de la carte, son trait compris.
const MARGE_DU_MEDIA: f32 = 14.0;
/// Dans la carte, le haut et le bas autour du média : les traits de la carte (1 + 1), la tête
/// (`Balise.h-adr`), le pied (`Balise.h-pied`) et les marges du média. À droite, les infos sont
/// dessous, après leur trait : voir [`hauteur_des_infos`].
const AUTOUR_DU_MEDIA: f32 = 1.0 + 46.0 + 2.0 * MARGE_DU_MEDIA + 40.0 + 1.0;
/// La ligne d'origine, au-dessus du média, en double.
const LIGNE_D_ORIGINE: f32 = 32.0;
/// En bas, la part du média dans le dedans de la carte (sans ses deux traits), à côté des infos.
const PART_DU_MEDIA_EN_BAS: f32 = 0.60;
/// En bas, la largeur que gardent au moins les infos : ce qu'il faut pour qu'une date y tienne
/// entière (R330). Leurs marges (16 + 16), la colonne des libellés à la largeur du plus long
/// (« Emplacement », 76,7 px en KingsRequin 13 px), l'écart (16) et une date
/// (« 01/12/2026 à 11:00 », 103,0 px : les chiffres ont tous la même chasse), au pixel entier
/// supérieur : 228 px (227 couperait la date de 0,7 px).
const INFOS_EN_BAS_AU_MOINS: f32 = 228.0;
/// Les infos que la place compte : les quatre immédiates d'un fichier (Type, Taille, Modifié,
/// Emplacement), quel que soit le genre (R329). Rien de choisi, un dossier ou plusieurs
/// éléments en ont moins : la place ne change pas d'un choix à l'autre. Un genre qui en lit
/// davantage (une image) les fait défiler sous un média de 160 px plutôt que de cacher
/// l'aperçu (R332).
const LIGNES_DE_LA_PLACE: usize = IMMEDIATES_D_UN_FICHIER;
/// Une ligne des infos (`Balise.h-info`, R328), l'écart entre deux, et leur marge en haut et
/// en bas.
const LIGNE_D_INFO: f32 = 19.0;
const ECART_DES_INFOS: f32 = 7.0;
const MARGE_DES_INFOS: f32 = 14.0;

/// La hauteur de `lignes` lignes d'infos sous le média, à droite, leur trait du haut compris ;
/// rien sans ligne.
fn hauteur_des_infos(lignes: usize) -> f32 {
    if lignes == 0 {
        return 0.0;
    }
    let n = lignes as f32;
    1.0 + 2.0 * MARGE_DES_INFOS + n * LIGNE_D_INFO + (n - 1.0) * ECART_DES_INFOS
}

/// La carte de l'aperçu à sa place, en pixels logiques : sa taille et, en bas, la part du
/// média ([`part_du_media_en_bas`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarteApercu {
    pub largeur: f32,
    pub hauteur: f32,
    pub part_en_bas: Option<f32>,
    /// En double, une ligne au-dessus du média dit de quel panneau vient l'élément.
    pub origine: bool,
}

impl CarteApercu {
    /// La carte d'un aperçu à `place`, dans une fenêtre de `largeur` × `hauteur` dont la barre
    /// latérale fait `cote` : à droite, de la barre de titre à un écart du bas ; en bas, d'un
    /// écart après la barre latérale à un écart du bord droit. Aucune caché.
    pub fn a_sa_place(
        place: PlaceApercu,
        largeur: f32,
        hauteur: f32,
        cote: f32,
        origine: bool,
    ) -> Option<Self> {
        match place {
            PlaceApercu::Droite(taille) => Some(Self {
                largeur: taille,
                hauteur: hauteur - BARRE_DE_TITRE - ECART,
                part_en_bas: None,
                origine,
            }),
            PlaceApercu::Bas(taille) => Some(Self {
                largeur: largeur - cote - 2.0 * ECART,
                hauteur: taille,
                part_en_bas: Some(part_du_media_en_bas(largeur, cote)),
                origine,
            }),
            PlaceApercu::Cachee => None,
        }
    }

    /// Le média d'un élément seul (avec sa tête et son pied) qui a `lignes` lignes d'infos, comme
    /// `app/ui/apercu.slint` le pose : à droite, entre les deux traits de la carte, au-dessus des
    /// infos, au moins 160 px de haut (les infos défilent alors) ; en bas, à côté d'elles, dans
    /// sa part (qui compte déjà le trait de gauche et celui des infos). La ligne d'origine se
    /// prend sur sa hauteur.
    pub fn media(&self, lignes: usize) -> (f32, f32) {
        let (largeur, hauteur) = self.reste_au_media(lignes);
        match self.part_en_bas {
            Some(_) => (largeur, hauteur),
            None => (largeur, hauteur.max(MEDIA_AU_MOINS)),
        }
    }

    /// Ce que la carte laisse au média, sans son minimum.
    fn reste_au_media(&self, lignes: usize) -> (f32, f32) {
        let marges = 2.0 * (MARGE_DU_MEDIA - 1.0);
        let origine = if self.origine { LIGNE_D_ORIGINE } else { 0.0 };
        let hauteur = self.hauteur - AUTOUR_DU_MEDIA - origine;
        match self.part_en_bas {
            Some(part) => (part - marges, hauteur),
            None => (
                self.largeur - 2.0 - marges,
                hauteur - hauteur_des_infos(lignes),
            ),
        }
    }

    /// Le média y a au moins 160 px, avec les infos que la place compte (R329, R330).
    fn assez_pour_le_media(&self) -> bool {
        let (largeur, hauteur) = self.reste_au_media(LIGNES_DE_LA_PLACE);
        largeur >= MEDIA_AU_MOINS && hauteur >= MEDIA_AU_MOINS
    }
}

/// En grand (dessin B) : les marges du média, à gauche et à droite (la grille `56 | 1fr | 56` des
/// flèches et sa marge de 8 px), et sous lui.
const COTE_EN_GRAND: f32 = 8.0 + 56.0;
const BAS_EN_GRAND: f32 = 16.0;

/// Le média de la vue en grand dans une fenêtre de `largeur` × `hauteur`, comme
/// `app/ui/vue-en-grand.slint` le pose : sous sa tête, haute comme la barre de titre.
pub fn media_en_grand(largeur: f32, hauteur: f32) -> (f32, f32) {
    (
        (largeur - 2.0 * COTE_EN_GRAND).max(0.0),
        (hauteur - BARRE_DE_TITRE - BAS_EN_GRAND).max(0.0),
    )
}

/// La bascule de l'aperçu (R264) porte son libellé « Aperçu » dans une fenêtre d'au moins
/// 1800 px de large, son pictogramme seul en deçà (maquette : `.ep-bascule-lib`).
pub const BASCULE_AVEC_LIBELLE: f32 = 1800.0;

/// Où se tient l'aperçu, et sa taille : sa largeur à droite, sa hauteur en bas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaceApercu {
    Droite(f32),
    Bas(f32),
    Cachee,
}

/// En bas, dans une fenêtre de `largeur` dont la barre latérale fait `cote`, la part du média,
/// entre le trait gauche de la carte et celui des infos : [`PART_DU_MEDIA_EN_BAS`] du dedans
/// de la carte, en pixels entiers, mais les infos gardent au moins [`INFOS_EN_BAS_AU_MOINS`].
/// Slint la reçoit telle quelle (`ApercuUi.part-media-en-bas`).
pub fn part_du_media_en_bas(largeur: f32, cote: f32) -> f32 {
    // La carte va d'un écart après la barre latérale à un écart du bord droit ; elle a trois
    // traits : les siens, à gauche et à droite, et celui des infos.
    let carte = largeur - cote - 2.0 * ECART;
    (PART_DU_MEDIA_EN_BAS * (carte - 2.0))
        .floor()
        .min(carte - 3.0 - INFOS_EN_BAS_AU_MOINS)
}

/// La place de l'aperçu dans une fenêtre de `largeur` × `hauteur`, dont la barre latérale fait
/// `cote` de large. Les tailles sont des pixels entiers, pour que les bords tombent sur des
/// pixels à l'échelle 1.
pub fn place_de_l_apercu(largeur: f32, hauteur: f32, cote: f32) -> PlaceApercu {
    let place = place_demandee(largeur, hauteur, PART_A_DROITE, LARGEUR_MAX);
    let liste = match place {
        PlaceApercu::Droite(taille) => largeur - cote - 3.0 * ECART - taille,
        // La liste au-dessus perd sa taille et deux écarts (sous elle, sous l'aperçu) : dans
        // une fenêtre d'au moins 640 px de large (`fenetre.slint`), en bas veut 800 px de haut,
        // où elle en garde plus de 360.
        PlaceApercu::Bas(taille) => hauteur - BARRE_DE_TITRE - taille - 2.0 * ECART,
        PlaceApercu::Cachee => return place,
    };
    if liste < LISTE_AU_MOINS {
        return PlaceApercu::Cachee;
    }
    si_le_media_tient(place, largeur, hauteur, cote, false)
}

/// La même, dans une fenêtre à deux panneaux (R605) : moins large à droite, et la ligne d'origine
/// au-dessus du média. Elle ne juge que le média : `disposition::mettre_en_page` voit si les
/// panneaux tiennent à côté.
pub fn place_en_double(largeur: f32, hauteur: f32, barre: f32) -> PlaceApercu {
    let place = place_demandee(largeur, hauteur, PART_EN_DOUBLE, LARGEUR_MAX_EN_DOUBLE);
    si_le_media_tient(place, largeur, hauteur, barre, true)
}

/// La place que la forme de la fenêtre demande, sans juger ce qu'elle laisse : en bas, ou à droite
/// avec `part` de la largeur, au plus `max`.
fn place_demandee(largeur: f32, hauteur: f32, part: f32, max: f32) -> PlaceApercu {
    if hauteur >= RAPPORT_EN_BAS * largeur {
        let taille = (PART_EN_BAS * (hauteur - BARRE_DE_TITRE)).floor();
        PlaceApercu::Bas(taille.clamp(HAUTEUR_MIN, HAUTEUR_MAX))
    } else {
        let taille = (part * (largeur - ECART)).floor();
        PlaceApercu::Droite(taille.clamp(LARGEUR_MIN, max))
    }
}

/// `place`, ou caché si le média n'y a pas ses 160 px.
fn si_le_media_tient(
    place: PlaceApercu,
    largeur: f32,
    hauteur: f32,
    cote: f32,
    origine: bool,
) -> PlaceApercu {
    match CarteApercu::a_sa_place(place, largeur, hauteur, cote, origine) {
        Some(carte) if carte.assez_pour_le_media() => place,
        _ => PlaceApercu::Cachee,
    }
}

#[cfg(test)]
mod tests;
