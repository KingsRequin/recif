//! Les deux côtés d'une fenêtre, le premier panneau, toujours là, et le second ; et la place de
//! chacun, de leurs onglets, du pont entre eux et de l'aperçu, calculée en pixels logiques à chaque
//! changement de taille (R603 à R605) ; et la largeur de la barre latérale, repliée en rail quand
//! la fenêtre est étroite (R804, R805).

use serde::{Deserialize, Serialize};

use crate::apercu::place::{
    BARRE_DE_TITRE, ECART, PlaceApercu, place_de_l_apercu, place_en_double,
};
use crate::chrome::RectLogique;

/// Un des deux panneaux d'une fenêtre : le premier (à gauche, ou en haut) ou le second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Cote {
    #[default]
    Premier,
    Second,
}

impl Cote {
    /// Les deux côtés, dans l'ordre de leur rang.
    pub const TOUS: [Cote; 2] = [Cote::Premier, Cote::Second];

    /// Le côté d'en face.
    pub fn autre(self) -> Self {
        match self {
            Cote::Premier => Cote::Second,
            Cote::Second => Cote::Premier,
        }
    }

    /// Son rang dans un tableau d'un élément par côté.
    pub fn rang(self) -> usize {
        match self {
            Cote::Premier => 0,
            Cote::Second => 1,
        }
    }
}

/// Comment les deux panneaux se partagent la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Arrangement {
    CoteACote,
    Empiles,
}

impl Arrangement {
    /// L'autre arrangement.
    pub fn autre(self) -> Self {
        match self {
            Arrangement::CoteACote => Arrangement::Empiles,
            Arrangement::Empiles => Arrangement::CoteACote,
        }
    }
}

/// Ce que la fenêtre montre de ses panneaux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// Elle n'en a qu'un.
    Simple,
    Double(Arrangement),
    /// Elle en a deux, mais la place d'un seul : l'actif (R604).
    UnSeul,
}

/// La largeur de la barre latérale, entière ou repliée en rail.
pub const BARRE: f32 = 212.0;
pub const RAIL: f32 = 56.0;
/// Sous cette largeur de fenêtre, la barre se replie ; plus tôt à deux panneaux (R804).
const DEPLIEE_DES: f32 = 1400.0;
const DEPLIEE_DES_EN_DOUBLE: f32 = 1800.0;

/// La largeur que la barre latérale prend d'elle-même dans une fenêtre de `largeur`, à un panneau ou
/// à deux (R804).
pub fn barre_automatique(largeur: f32, double: bool) -> f32 {
    let depliee_des = if double {
        DEPLIEE_DES_EN_DOUBLE
    } else {
        DEPLIEE_DES
    };
    if largeur < depliee_des { RAIL } else { BARRE }
}

/// La barre dépliée ou repliée à la main (Ctrl+B, R805) : vrai si elle est dépliée ; rien, elle suit
/// la largeur de la fenêtre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChoixDeBarre(Option<bool>);

impl ChoixDeBarre {
    /// La largeur de la barre dans une fenêtre de `largeur`, à un panneau ou à deux.
    pub fn largeur(self, largeur: f32, double: bool) -> f32 {
        match self.0 {
            Some(true) => BARRE,
            Some(false) => RAIL,
            None => barre_automatique(largeur, double),
        }
    }

    /// Replie la barre qui se voit dépliée, et l'inverse. Revenue à ce que la fenêtre donne
    /// d'elle-même, elle la suit de nouveau.
    pub fn inverser(&mut self, largeur: f32, double: bool) {
        let depliee = self.largeur(largeur, double) == RAIL;
        let d_elle_meme = barre_automatique(largeur, double) == BARRE;
        self.0 = (depliee != d_elle_meme).then_some(depliee);
    }
}

/// Ce dont dépend la mise en page, en pixels logiques.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Demande {
    pub largeur: f32,
    pub hauteur: f32,
    /// La largeur de la barre latérale.
    pub barre: f32,
    /// La fenêtre a deux panneaux.
    pub double: bool,
    /// L'arrangement demandé par Ctrl+F10 (R606).
    pub force: Option<Arrangement>,
    pub apercu_ouvert: bool,
    /// Sous les deux panneaux, une bande dit le bilan de leur comparaison.
    pub bandeau: bool,
}

/// La place d'un panneau, en pixels logiques de la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacePanneau {
    /// La bande offerte à ses onglets ; en haut à droite, elle va jusqu'au bord de la fenêtre, et
    /// Slint, qui seul connaît la largeur du coin (bascules, boutons), l'en retire.
    pub onglets: RectLogique,
    pub carte: RectLogique,
}

/// La place de tout ce que la fenêtre montre à droite de la barre latérale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MiseEnPage {
    pub disposition: Disposition,
    /// Un par côté ; en `Simple` et `UnSeul`, seule la première place est remplie, et le panneau
    /// actif la prend.
    pub panneaux: [Option<PlacePanneau>; 2],
    /// Entre les deux panneaux : les boutons qui vont de l'un à l'autre.
    pub pont: Option<RectLogique>,
    /// Sous les deux panneaux, jusqu'à ce qui les suit.
    pub bandeau: Option<RectLogique>,
    /// La place de l'aperçu ; fermé, celle qu'il prendrait en s'ouvrant.
    pub apercu: PlaceApercu,
}

impl MiseEnPage {
    /// Le côté du panneau, onglets compris, sous le `point` du client en pixels physiques ; `None`
    /// ailleurs, et quand deux panneaux ne se montrent pas.
    pub fn cote_au_point(&self, echelle: f32, (x, y): (i32, i32)) -> Option<Cote> {
        if !matches!(self.disposition, Disposition::Double(_)) {
            return None;
        }
        Cote::TOUS.into_iter().find(|cote| {
            self.panneaux[cote.rang()].is_some_and(|p| {
                p.onglets.contient(echelle, x, y) || p.carte.contient(echelle, x, y)
            })
        })
    }
}

/// Le pont : sa largeur entre deux panneaux côte à côte, sa hauteur entre deux empilés. Il prend
/// aussi le pixel que deux parts entières laissent.
const PONT_COTE_A_COTE: f32 = 64.0;
const PONT_EMPILE: f32 = 44.0;
/// Ce que le bandeau prend aux panneaux ; l'écart sous eux est à lui aussi.
const BANDEAU: f32 = 28.0;
/// Le retrait des onglets depuis le bord gauche de leur carte.
const RETRAIT_DES_ONGLETS: f32 = 8.0;
/// Côte à côte d'office dès cette largeur de fenêtre, si chaque panneau garde de quoi montrer
/// toutes ses colonnes (R603).
const FENETRE_LARGE: f32 = 1600.0;
const PANNEAU_A_L_AISE: f32 = 500.0;
/// Ce que garde au moins un panneau, onglets compris.
const LARGEUR_AU_MOINS: f32 = 360.0;
const HAUTEUR_AU_MOINS: f32 = 260.0;

/// La place de chaque chose dans la fenêtre. En double (R603, R604, R647) : l'arrangement forcé,
/// à côté de l'aperçu, sinon sans lui ; puis l'automatique, de même ; si rien ne tient, un seul
/// panneau, comme en simple.
pub fn mettre_en_page(d: &Demande) -> MiseEnPage {
    if !d.double {
        return un_panneau(d, Disposition::Simple);
    }
    let apercu = place_en_double(d.largeur, d.hauteur, d.barre);
    let sans = PlaceApercu::Cachee;
    let essais = if d.apercu_ouvert {
        [apercu, sans]
    } else {
        [sans, sans]
    };
    let force = |a: Arrangement| essais.into_iter().find_map(|p| deux_panneaux(d, p, a));
    let automatique = |p: PlaceApercu| {
        let a = arrangement_automatique(d, p);
        deux_panneaux(d, p, a).or_else(|| deux_panneaux(d, p, a.autre()))
    };
    let Some(mut page) =
        (d.force.and_then(force)).or_else(|| essais.into_iter().find_map(automatique))
    else {
        return un_panneau(d, Disposition::UnSeul);
    };
    if !d.apercu_ouvert {
        let ouvert = Demande {
            apercu_ouvert: true,
            ..*d
        };
        page.apercu = mettre_en_page(&ouvert).apercu;
    }
    page
}

/// Un seul panneau, dans toute la place que l'aperçu lui laisse.
fn un_panneau(d: &Demande, disposition: Disposition) -> MiseEnPage {
    let apercu = place_de_l_apercu(d.largeur, d.hauteur, d.barre);
    let pris = if d.apercu_ouvert {
        apercu
    } else {
        PlaceApercu::Cachee
    };
    MiseEnPage {
        disposition,
        panneaux: [Some(panneau(d, place_libre(d, pris), true)), None],
        pont: None,
        bandeau: None,
        apercu,
    }
}

/// Les deux panneaux rangés selon `arrangement` à côté de l'aperçu, s'ils y tiennent.
fn deux_panneaux(d: &Demande, apercu: PlaceApercu, arrangement: Arrangement) -> Option<MiseEnPage> {
    let libre = place_libre(d, apercu);
    let (mut un, pont, mut deux) = partager(&libre, arrangement);
    if un.largeur < LARGEUR_AU_MOINS || un.hauteur < HAUTEUR_AU_MOINS {
        return None;
    }
    // Rien d'autre ne bouge quand il vient : ni le pont, sous le pointeur qui l'a demandé, ni l'arrangement.
    let bandeau = d.bandeau.then(|| {
        deux.hauteur -= BANDEAU;
        if arrangement == Arrangement::CoteACote {
            un.hauteur -= BANDEAU;
        }
        RectLogique {
            y: deux.y + deux.hauteur,
            hauteur: BANDEAU + ECART,
            ..libre
        }
    });
    Some(MiseEnPage {
        disposition: Disposition::Double(arrangement),
        panneaux: [
            Some(panneau(d, un, arrangement == Arrangement::Empiles)),
            Some(panneau(d, deux, arrangement == Arrangement::CoteACote)),
        ],
        pont: Some(pont),
        bandeau,
        apercu,
    })
}

/// L'arrangement préféré de deux panneaux à côté de l'aperçu : côte à côte dans une fenêtre large
/// où chacun est à l'aise, empilés sinon (R603).
fn arrangement_automatique(d: &Demande, apercu: PlaceApercu) -> Arrangement {
    let (un, ..) = partager(&place_libre(d, apercu), Arrangement::CoteACote);
    if d.largeur >= FENETRE_LARGE && un.largeur >= PANNEAU_A_L_AISE {
        Arrangement::CoteACote
    } else {
        Arrangement::Empiles
    }
}

/// Ce que l'aperçu laisse aux panneaux, onglets compris : de la barre latérale au bord droit et du
/// haut de la fenêtre à son bas, à un écart de chacun.
fn place_libre(d: &Demande, apercu: PlaceApercu) -> RectLogique {
    let (a_droite, en_bas) = match apercu {
        PlaceApercu::Droite(taille) => (taille + ECART, 0.0),
        PlaceApercu::Bas(taille) => (0.0, taille + ECART),
        PlaceApercu::Cachee => (0.0, 0.0),
    };
    let x = d.barre + ECART;
    RectLogique {
        x,
        y: 0.0,
        largeur: d.largeur - x - ECART - a_droite,
        hauteur: d.hauteur - ECART - en_bas,
    }
}

/// Deux parts égales de `libre`, en pixels entiers, et le pont entre elles. Côte à côte, il
/// commence sous la bande de titre.
fn partager(
    libre: &RectLogique,
    arrangement: Arrangement,
) -> (RectLogique, RectLogique, RectLogique) {
    match arrangement {
        Arrangement::CoteACote => {
            let largeur = ((libre.largeur - PONT_COTE_A_COTE) / 2.0).floor();
            let un = RectLogique { largeur, ..*libre };
            let pont = RectLogique {
                x: libre.x + largeur,
                y: libre.y + BARRE_DE_TITRE,
                largeur: libre.largeur - 2.0 * largeur,
                hauteur: libre.hauteur - BARRE_DE_TITRE,
            };
            let x = pont.x + pont.largeur;
            (un, pont, RectLogique { x, ..un })
        }
        Arrangement::Empiles => {
            let hauteur = ((libre.hauteur - PONT_EMPILE) / 2.0).floor();
            let un = RectLogique { hauteur, ..*libre };
            let pont = RectLogique {
                y: libre.y + hauteur,
                hauteur: libre.hauteur - 2.0 * hauteur,
                ..*libre
            };
            let y = pont.y + pont.hauteur;
            (un, pont, RectLogique { y, ..un })
        }
    }
}

/// Le panneau qui prend `part` : ses onglets, puis sa carte dessous. S'il est en haut à droite
/// (`jusqu_au_bord`), ses onglets ont jusqu'au bord de la fenêtre, au-dessus de l'aperçu : seul le
/// coin les y suit.
fn panneau(d: &Demande, part: RectLogique, jusqu_au_bord: bool) -> PlacePanneau {
    let x = part.x + RETRAIT_DES_ONGLETS;
    let fin = if jusqu_au_bord {
        d.largeur
    } else {
        part.x + part.largeur
    };
    PlacePanneau {
        onglets: RectLogique {
            x,
            y: part.y,
            largeur: fin - x,
            hauteur: BARRE_DE_TITRE,
        },
        carte: RectLogique {
            y: part.y + BARRE_DE_TITRE,
            hauteur: part.hauteur - BARRE_DE_TITRE,
            ..part
        },
    }
}

#[cfg(test)]
mod tests;
