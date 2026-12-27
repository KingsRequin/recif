//! Ce que les essais de largeur mesurent sur la barre du bas : ses textes en blocs de pixels,
//! ses rangées, et les textes que l'état coupe.

use super::*;

/// Un texte de la barre du bas tel qu'il se dessine : un bloc de pixels.
struct Bloc {
    largeur: u32,
    hauteur: u32,
    pixels: Vec<u8>,
}

impl Bloc {
    /// Les colonnes `gauche..=droite` de `image`, sur celles de ses lignes `haut..bas` qui y
    /// sont encrées (autre chose que le fond, en thème sombre).
    fn de(image: &Image, haut: u32, bas: u32, gauche: u32, droite: u32) -> Self {
        let encrees: Vec<u32> = (haut..bas)
            .filter(|&y| (gauche..=droite).any(|x| image.pixel(x, y) != BOITIER_SOMBRE))
            .collect();
        let (haut, bas) = (encrees[0], encrees[encrees.len() - 1] + 1);
        Self {
            largeur: droite + 1 - gauche,
            hauteur: bas - haut,
            pixels: image.zone(haut, bas, gauche, droite + 1),
        }
    }

    /// Son début, le premier cinquième de ses colonnes (« 10 » de « 10 éléments ») : ce qu'un
    /// texte coupé à sa fin montre encore, sauf réduit à sa première lettre.
    fn debut(&self) -> Self {
        let largeur = self.largeur.div_ceil(5);
        let (ligne, debut) = (self.largeur as usize * 3, largeur as usize * 3);
        Self {
            largeur,
            hauteur: self.hauteur,
            pixels: self
                .pixels
                .chunks(ligne)
                .flat_map(|l| l[..debut].iter().copied())
                .collect(),
        }
    }

    /// Vrai si `image` le montre, tel quel, quelque part dans ses `bande` dernières lignes.
    fn dans(&self, image: &Image, bande: u32) -> bool {
        let ligne = self.largeur as usize * 3;
        let haut = image.hauteur.saturating_sub(bande);
        (haut..=image.hauteur - self.hauteur).any(|y| {
            (0..=image.largeur - self.largeur).any(|x| {
                (0..self.hauteur).all(|dy| {
                    let debut = (((y + dy) * image.largeur + x) * 3) as usize;
                    let dy = dy as usize;
                    image.pixels[debut..debut + ligne] == self.pixels[dy * ligne..(dy + 1) * ligne]
                })
            })
        })
    }
}

/// Les groupes de colonnes encrées de `gauche..droite` dans les lignes `haut..bas` de `image`,
/// séparés par au moins `vide` colonnes sans encre : leurs première et dernière colonnes.
fn groupes(
    image: &Image,
    haut: u32,
    bas: u32,
    gauche: u32,
    droite: u32,
    vide: u32,
) -> Vec<(u32, u32)> {
    let mut groupes: Vec<(u32, u32)> = Vec::new();
    for x in gauche..droite {
        if (haut..bas).any(|y| image.pixel(x, y) != BOITIER_SOMBRE) {
            match groupes.last_mut() {
                Some(groupe) if x - groupe.1 <= vide => groupe.1 = x,
                _ => groupes.push((x, x)),
            }
        }
    }
    groupes
}

/// La première ligne de pixels du bord du bas de la carte (thème sombre) : en remontant, la
/// première ligne encrée sur plus d'un tiers de la largeur, puis celles qui la suivent.
fn bord_du_bas(image: &Image) -> u32 {
    let bord = |y: u32| {
        (0..image.largeur)
            .filter(|&x| image.pixel(x, y) != BOITIER_SOMBRE)
            .count()
            > image.largeur as usize / 3
    };
    let mut bas = (0..image.hauteur)
        .rev()
        .find(|&y| bord(y))
        .expect("le bord de la carte");
    while bord(bas - 1) {
        bas -= 1;
    }
    bas
}

/// Les lignes de pixels des textes d'une barre du bas sur une seule rangée, à l'échelle
/// `echelle` : sous le trait du haut de la barre, au-dessus du bord du bas de la carte.
fn bande_des_textes(image: &Image, echelle: f32) -> (u32, u32) {
    let bas = bord_du_bas(image);
    (bas - (38.0 * echelle).round() as u32, bas)
}

/// `Balise.trait` (app/ui/theme.slint) en sombre : le trait du haut de la barre du bas.
const TRAIT_SOMBRE: u32 = 0x26292E;

/// Le nombre de rangées de la barre du bas (thème sombre, échelle 1) : son trait du haut, la
/// première ligne de cette couleur sur plus d'un tiers de la largeur en remontant du bord du
/// bas de la carte, en est à la hauteur de la barre (app/ui/barre-bas.slint) : 40 px pour une
/// rangée, 77 px pour deux.
pub(super) fn rangees(image: &Image) -> u32 {
    let bas = bord_du_bas(image);
    let trait_du_haut = (0..bas)
        .rev()
        .find(|&y| {
            (0..image.largeur)
                .filter(|&x| image.pixel(x, y) == TRAIT_SOMBRE)
                .count()
                > image.largeur as usize / 3
        })
        .expect("le trait du haut de la barre");
    match bas - trait_du_haut {
        40 => 1,
        77 => 2,
        ecart => panic!("le trait du haut de la barre est à {ecart} px du bas de la carte"),
    }
}

/// `suite`, le nombre de rangées de la barre de `nom` par largeur croissante, passe une seule
/// fois de deux rangées à une : plus large, la barre ne repasse jamais sur deux rangées.
#[track_caller]
pub(super) fn assert_une_bascule(suite: &[(u32, u32)], nom: &str) {
    assert!(
        suite.windows(2).all(|p| p[0].1 >= p[1].1)
            && suite.first().is_some_and(|r| r.1 == 2)
            && suite.last().is_some_and(|r| r.1 == 1),
        "« {nom} » : les rangées par largeur {suite:?}"
    );
}

/// La sélection, les éléments et l'espace libre, entiers, tels que l'état les dessine sur une
/// ligne, ou sur deux en petit.
pub(super) struct Textes {
    selection: Bloc,
    elements: Bloc,
    libre: Bloc,
}

impl Textes {
    /// Ses trois textes, nommés, dans l'ordre de l'état.
    fn nommes(&self) -> [(&'static str, &Bloc); 3] {
        [
            ("la sélection", &self.selection),
            ("les éléments", &self.elements),
            ("l'espace libre", &self.libre),
        ]
    }

    /// L'état d'une barre sans opération, sur une ligne, à l'échelle `echelle` : ses trois
    /// derniers groupes avant le choix de la vue (16 px entre eux, bien moins entre deux mots).
    pub(super) fn sur_une_ligne(image: &Image, echelle: f32) -> Self {
        let px = |longueur: f32| (longueur * echelle).round() as u32;
        let (haut, bas) = bande_des_textes(image, echelle);
        let textes = groupes(
            image,
            haut,
            bas,
            0,
            image.largeur - px(APRES_L_ETAT as f32),
            px(10.0),
        );
        let [.., selection, elements, libre] = textes[..] else {
            panic!("l'état n'a pas trois textes : {textes:?}");
        };
        let bloc = |(gauche, droite)| Bloc::de(image, haut, bas, gauche, droite);
        Self {
            selection: bloc(selection),
            elements: bloc(elements),
            libre: bloc(libre),
        }
    }

    /// L'état d'une barre sans opération, sur deux lignes en petit, à l'échelle `echelle` : son
    /// dernier groupe avant le choix de la vue ; la sélection sur la première ligne, puis les
    /// éléments et l'espace libre (12 px entre eux).
    pub(super) fn sur_deux_lignes(image: &Image, echelle: f32) -> Self {
        let px = |longueur: f32| (longueur * echelle).round() as u32;
        let (haut, bas) = bande_des_textes(image, echelle);
        let etat = groupes(
            image,
            haut,
            bas,
            0,
            image.largeur - px(APRES_L_ETAT as f32),
            px(16.0),
        );

        let &(gauche, droite) = etat.last().expect("un état");
        // Les deux lignes se touchent (les parenthèses de l'une, les accents de l'autre) : la
        // seconde commence à la ligne de pixels la moins encrée du milieu de l'état.
        let encre = |y: u32| {
            (gauche..=droite)
                .filter(|&x| image.pixel(x, y) != BOITIER_SOMBRE)
                .count()
        };
        let encrees: Vec<u32> = (haut..bas).filter(|&y| encre(y) > 0).collect();
        let (debut, fin) = (encrees[0], encrees[encrees.len() - 1]);
        let quart = (fin - debut) / 4;
        let seconde = (debut + quart..=fin - quart)
            .min_by_key(|&y| encre(y))
            .expect("l'état n'est pas sur deux lignes");

        let premiere = groupes(image, haut, seconde, gauche, droite + 1, px(8.0));
        let suite = groupes(image, seconde, bas, gauche, droite + 1, px(8.0));
        let ([selection], [elements, libre]) = (&premiere[..], &suite[..]) else {
            panic!("l'état sur deux lignes : {premiere:?} puis {suite:?}");
        };
        Self {
            selection: Bloc::de(image, haut, seconde, selection.0, selection.1),
            elements: Bloc::de(image, seconde, bas, elements.0, elements.1),
            libre: Bloc::de(image, seconde, bas, libre.0, libre.1),
        }
    }
}

/// Les textes que l'état de `image` (à l'échelle `echelle`) coupe : les éléments, l'espace libre,
/// et sans avis la sélection (un avis prend sa place). Entier, un texte s'y retrouve tel que
/// l'état le dessine sur une ligne, ou sur deux en petit (`references`). À côté d'un avis qui
/// prend les deux lignes, les éléments et l'espace libre ne se montrent pas (R167) : ils peuvent
/// manquer, mais jamais montrer leur seul début.
pub(super) fn textes_coupes(
    image: &Image,
    references: &[Textes],
    avis: bool,
    echelle: f32,
) -> Vec<&'static str> {
    let bande = (90.0 * echelle).round() as u32;
    // La sélection d'abord : un avis prend sa place.
    (usize::from(avis)..3)
        .filter(|&i| {
            let blocs = || references.iter().map(|r| r.nommes()[i].1);
            let entier = blocs().any(|bloc| bloc.dans(image, bande));
            let commence = blocs().any(|bloc| bloc.debut().dans(image, bande));
            !entier && (!avis || commence)
        })
        .map(|i| references[0].nommes()[i].0)
        .collect()
}
