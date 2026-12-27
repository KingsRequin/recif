//! La place des fenêtres, retenue écran par écran (conception, 6.6) : position, taille et
//! agrandissement, pour chaque écran repéré par son nom de périphérique et sa résolution, à
//! l'échelle qu'il a.
//!
//! Une fenêtre s'ouvre sur l'écran courant (celui de la souris) : à la place retenue pour cet
//! écran, sinon agrandie. Les places des écrans absents sont ignorées, et une place qui ne
//! tomberait plus sur son écran aussi : une fenêtre ne s'ouvre jamais hors de tout écran.

use serde::{Deserialize, Serialize};

/// Un rectangle en pixels physiques, en coordonnées d'écran (droite et bas exclus).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub gauche: i32,
    pub haut: i32,
    pub droite: i32,
    pub bas: i32,
}

impl Rect {
    pub fn largeur(&self) -> i32 {
        self.droite - self.gauche
    }

    pub fn hauteur(&self) -> i32 {
        self.bas - self.haut
    }

    /// Le même rectangle, déplacé de `(dx, dy)`.
    pub fn decale(&self, dx: i32, dy: i32) -> Rect {
        Rect {
            gauche: self.gauche + dx,
            haut: self.haut + dy,
            droite: self.droite + dx,
            bas: self.bas + dy,
        }
    }
}

/// Un écran présent : son nom de périphérique (`\\.\DISPLAY1`), son rectangle et sa zone de
/// travail (sans les barres des tâches affichées), et ses points par pouce (96 à 100 %).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ecran {
    pub nom: String,
    pub rect: Rect,
    pub travail: Rect,
    pub dpi: u32,
}

impl Ecran {
    /// Le coin de sa zone de travail, compté depuis le coin de l'écran : non nul sous une barre
    /// des tâches ou une barre d'appli en haut ou à gauche. Les coordonnées de
    /// `WINDOWPLACEMENT` partent de ce coin (`recif_sys::place`).
    pub fn decalage_travail(&self) -> (i32, i32) {
        (
            self.travail.gauche - self.rect.gauche,
            self.travail.haut - self.rect.haut,
        )
    }
}

/// La place d'une fenêtre : son rectangle rétabli (hors agrandissement) et son agrandissement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub rect: Rect,
    pub agrandie: bool,
}

/// Une place retenue pour un écran : le rectangle rétabli est compté depuis le coin de
/// l'écran, pour qu'un écran déplacé dans le bureau garde sa place, et en pixels physiques, à
/// `dpi` points par pouce : elle suit l'échelle de l'écran si elle change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceRetenue {
    pub ecran: String,
    pub largeur_ecran: i32,
    pub hauteur_ecran: i32,
    pub x: i32,
    pub y: i32,
    pub largeur: i32,
    pub hauteur: i32,
    pub agrandie: bool,
    /// 0 : inconnu (écrite avant que l'échelle ne se retienne), la place vaut telle quelle.
    #[serde(default)]
    pub dpi: u32,
}

impl PlaceRetenue {
    pub fn de(ecran: &Ecran, place: &Place) -> Self {
        Self {
            ecran: ecran.nom.clone(),
            largeur_ecran: ecran.rect.largeur(),
            hauteur_ecran: ecran.rect.hauteur(),
            x: place.rect.gauche - ecran.rect.gauche,
            y: place.rect.haut - ecran.rect.haut,
            largeur: place.rect.largeur(),
            hauteur: place.rect.hauteur(),
            agrandie: place.agrandie,
            dpi: ecran.dpi,
        }
    }

    /// Cette place sur `ecran` ; `None` si elle n'y tombe plus. Si l'échelle a changé, elle la suit,
    /// tout entière dans la zone de travail ; sinon elle est rendue telle quelle : son cadre
    /// invisible déborde, l'ancrage aussi.
    fn sur(&self, ecran: &Ecran) -> Option<Place> {
        let ici = |longueur| a_l_echelle(longueur, self.dpi, ecran.dpi);
        let coin = (
            ecran.rect.gauche + ici(self.x),
            ecran.rect.haut + ici(self.y),
        );
        let taille = (ici(self.largeur), ici(self.hauteur));
        let change = ![0, ecran.dpi].contains(&self.dpi);
        let rect = if change {
            dedans(&ecran.travail, coin, taille)
        } else {
            au_coin(coin, taille)
        };
        tombe_sur(&rect, &ecran.travail).then_some(Place {
            rect,
            agrandie: self.agrandie,
        })
    }

    fn est_pour(&self, ecran: &Ecran) -> bool {
        self.ecran == ecran.nom
            && (self.largeur_ecran, self.hauteur_ecran)
                == (ecran.rect.largeur(), ecran.rect.hauteur())
    }
}

/// Au-delà, la plus ancienne place est oubliée : des écrans qui changent de nom ne font pas
/// grossir l'état sans fin.
const PLACES_MAX: usize = 16;

/// La hauteur de la bande de titre (pixels physiques) qui doit rester sur l'écran, et la
/// largeur qui doit en être visible, pour qu'une place soit reprise.
const BANDE: i32 = 32;
const BANDE_VISIBLE: i32 = 120;

/// Retient `place` pour `ecran`, à la place de celle qu'il avait.
pub fn retenir(places: &mut Vec<PlaceRetenue>, ecran: &Ecran, place: &Place) {
    places.retain(|p| !p.est_pour(ecran));
    if places.len() >= PLACES_MAX {
        places.remove(0);
    }
    places.push(PlaceRetenue::de(ecran, place));
}

/// La place d'une fenêtre qui s'ouvre sur `ecran` : celle retenue pour lui si elle tombe sur
/// lui, sinon agrandie (voir [`place_par_defaut`]).
pub fn place_a_l_ouverture(places: &[PlaceRetenue], ecran: &Ecran) -> Place {
    places
        .iter()
        .rev()
        .find(|p| p.est_pour(ecran))
        .and_then(|p| p.sur(ecran))
        .unwrap_or_else(|| place_par_defaut(ecran))
}

/// Où se rouvre une fenêtre de la session, et sur quel écran : à la place `retenue` avec elle, si
/// son écran est là. Sinon, sur `courant`, l'écran de la souris, comme toute fenêtre ; `places` garde
/// ce qu'elle retient de l'absent, qui reviendra (R633).
pub fn place_de_session(
    retenue: Option<&PlaceRetenue>,
    places: &[PlaceRetenue],
    ecrans: &[Ecran],
    courant: &Ecran,
) -> (Ecran, Place) {
    let la_sienne = retenue.and_then(|retenue| {
        let ecran = ecrans.iter().find(|ecran| retenue.est_pour(ecran))?;
        Some((ecran, retenue.sur(ecran)))
    });
    let (ecran, place) = la_sienne.unwrap_or((courant, None));
    let place = place.unwrap_or_else(|| place_a_l_ouverture(places, ecran));
    (ecran.clone(), place)
}

/// Agrandie sur `ecran` ; rétablie, elle prend les trois quarts de sa zone de travail, au
/// milieu.
pub fn place_par_defaut(ecran: &Ecran) -> Place {
    let t = ecran.travail;
    let (largeur, hauteur) = (t.largeur() * 3 / 4, t.hauteur() * 3 / 4);
    let gauche = t.gauche + (t.largeur() - largeur) / 2;
    let haut = t.haut + (t.hauteur() - hauteur) / 2;
    Place {
        rect: au_coin((gauche, haut), (largeur, hauteur)),
        agrandie: true,
    }
}

/// Une `longueur` prise à `de` points par pouce, telle qu'elle se voit pareille à `vers`.
fn a_l_echelle(longueur: i32, de: u32, vers: u32) -> i32 {
    if de == 0 || vers == 0 {
        return longueur;
    }
    (f64::from(longueur) * f64::from(vers) / f64::from(de)).round() as i32
}

fn au_coin((gauche, haut): (i32, i32), (largeur, hauteur): (i32, i32)) -> Rect {
    Rect {
        gauche,
        haut,
        droite: gauche + largeur,
        bas: haut + hauteur,
    }
}

/// Le rectangle de ce `coin` et de cette `taille`, ramené tout entier dans la zone de `travail`.
fn dedans(travail: &Rect, coin: (i32, i32), taille: (i32, i32)) -> Rect {
    let (largeur, hauteur) = (
        taille.0.min(travail.largeur()),
        taille.1.min(travail.hauteur()),
    );
    let gauche = coin.0.min(travail.droite - largeur).max(travail.gauche);
    let haut = coin.1.min(travail.bas - hauteur).max(travail.haut);
    au_coin((gauche, haut), (largeur, hauteur))
}

/// La place d'une fenêtre de cette `taille`, prise à `dpi` points par pouce, ouverte au
/// `pointeur`, qui vient d'y lâcher un onglet : il est dans sa bande de titre, au quart de sa
/// largeur, sauf si elle devait pour cela sortir de la zone de travail d'`ecran`.
pub fn place_sous_le_pointeur(
    ecran: &Ecran,
    taille: (i32, i32),
    dpi: u32,
    pointeur: (i32, i32),
) -> Place {
    let largeur = a_l_echelle(taille.0, dpi, ecran.dpi).min(ecran.travail.largeur());
    let hauteur = a_l_echelle(taille.1, dpi, ecran.dpi);
    let coin = (pointeur.0 - largeur / 4, pointeur.1 - BANDE / 2);
    Place {
        rect: dedans(&ecran.travail, coin, (largeur, hauteur)),
        agrandie: false,
    }
}

/// Vrai si la fenêtre `rect` a une taille et si sa bande de titre est sur la zone de travail :
/// assez large pour être attrapée, le haut dedans.
fn tombe_sur(rect: &Rect, travail: &Rect) -> bool {
    if rect.largeur() <= 0 || rect.hauteur() <= 0 {
        return false;
    }
    let visible = rect.droite.min(travail.droite) - rect.gauche.max(travail.gauche);
    let haut_dedans = rect.haut >= travail.haut && rect.haut + BANDE <= travail.bas;
    haut_dedans && visible >= BANDE_VISIBLE.min(rect.largeur())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(gauche: i32, haut: i32, droite: i32, bas: i32) -> Rect {
        Rect {
            gauche,
            haut,
            droite,
            bas,
        }
    }

    /// L'écran principal, une barre des tâches en bas.
    fn principal() -> Ecran {
        Ecran {
            nom: r"\\.\DISPLAY1".into(),
            rect: r(0, 0, 1920, 1080),
            travail: r(0, 0, 1920, 1032),
            dpi: 96,
        }
    }

    /// Un écran 4K à 150 %, à gauche de l'origine.
    fn grand() -> Ecran {
        Ecran {
            nom: r"\\.\DISPLAY2".into(),
            rect: r(-3840, 0, 0, 2160),
            travail: r(-3840, 0, 0, 2160),
            dpi: 144,
        }
    }

    fn place(gauche: i32, haut: i32, largeur: i32, hauteur: i32, agrandie: bool) -> Place {
        Place {
            rect: r(gauche, haut, gauche + largeur, haut + hauteur),
            agrandie,
        }
    }

    #[test]
    fn decalage_de_la_zone_de_travail() {
        // Une barre en haut, une autre à gauche.
        let ecran = Ecran {
            travail: r(-3792, 60, 0, 2160),
            ..grand()
        };
        assert_eq!(ecran.decalage_travail(), (48, 60));
        assert_eq!(principal().decalage_travail(), (0, 0));
        assert_eq!(r(10, 20, 110, 220).decale(48, -60), r(58, -40, 158, 160));
    }

    #[test]
    fn sans_place_retenue_agrandie_sur_l_ecran_courant() {
        let ouverte = place_a_l_ouverture(&[], &grand());
        assert!(ouverte.agrandie);
        // Rétablie : les trois quarts de la zone de travail, au milieu de l'écran courant.
        assert_eq!(ouverte.rect, r(-3360, 270, -480, 1890));
    }

    #[test]
    fn chaque_ecran_retrouve_sa_place() {
        let mut places = Vec::new();
        let a = place(100, 80, 1280, 800, false);
        let b = place(-3404, 160, 2000, 1500, true);
        retenir(&mut places, &principal(), &a);
        retenir(&mut places, &grand(), &b);
        assert_eq!(place_a_l_ouverture(&places, &principal()), a);
        assert_eq!(place_a_l_ouverture(&places, &grand()), b);
    }

    #[test]
    fn retenir_remplace_la_place_du_meme_ecran() {
        let mut places = Vec::new();
        retenir(&mut places, &principal(), &place(100, 80, 1280, 800, false));
        retenir(&mut places, &grand(), &place(-3404, 160, 2000, 1500, true));
        let nouvelle = place(300, 200, 900, 600, true);
        retenir(&mut places, &principal(), &nouvelle);
        assert_eq!(places.len(), 2);
        assert_eq!(place_a_l_ouverture(&places, &principal()), nouvelle);
    }

    #[test]
    fn un_ecran_deplace_dans_le_bureau_garde_sa_place() {
        let mut places = Vec::new();
        retenir(&mut places, &grand(), &place(-3404, 160, 2000, 1500, false));
        // Le même écran, posé maintenant à droite du principal.
        let deplace = Ecran {
            rect: r(1920, 0, 5760, 2160),
            travail: r(1920, 0, 5760, 2160),
            ..grand()
        };
        assert_eq!(
            place_a_l_ouverture(&places, &deplace),
            place(2356, 160, 2000, 1500, false)
        );
    }

    #[test]
    fn la_place_d_un_ecran_absent_ou_change_est_ignoree() {
        let mut places = Vec::new();
        retenir(&mut places, &grand(), &place(-3404, 160, 2000, 1500, false));
        // Un autre écran, puis le même nom à une autre résolution : agrandie par défaut.
        assert_eq!(
            place_a_l_ouverture(&places, &principal()),
            place_par_defaut(&principal())
        );
        let autre_resolution = Ecran {
            rect: r(-1920, -1080, 0, 0),
            travail: r(-1920, -1080, 0, 0),
            ..grand()
        };
        assert_eq!(
            place_a_l_ouverture(&places, &autre_resolution),
            place_par_defaut(&autre_resolution)
        );
    }

    #[test]
    fn une_place_hors_de_son_ecran_est_ignoree() {
        let ecran = principal();
        let defaut = place_par_defaut(&ecran);
        for hors in [
            // La bande de titre sous la barre des tâches, au-dessus de l'écran, ou à peine
            // visible sur le côté.
            place(100, 1020, 800, 600, false),
            place(100, -20, 800, 600, false),
            place(1850, 100, 800, 600, false),
            place(-750, 100, 800, 600, false),
            // Sans taille.
            place(100, 100, 0, 600, false),
        ] {
            let mut places = Vec::new();
            retenir(&mut places, &ecran, &hors);
            assert_eq!(place_a_l_ouverture(&places, &ecran), defaut, "{hors:?}");
        }
        // Un débord qui laisse la bande de titre attrapable est gardé.
        let mut places = Vec::new();
        let debord = place(1700, 100, 800, 600, false);
        retenir(&mut places, &ecran, &debord);
        assert_eq!(place_a_l_ouverture(&places, &ecran), debord);
    }

    #[test]
    fn les_places_les_plus_anciennes_sont_oubliees() {
        let mut places = Vec::new();
        for i in 0..PLACES_MAX + 3 {
            let ecran = Ecran {
                nom: format!(r"\\.\DISPLAY{i}"),
                ..principal()
            };
            retenir(&mut places, &ecran, &place(100, 80, 1280, 800, false));
        }
        assert_eq!(places.len(), PLACES_MAX);
        assert_eq!(places[0].ecran, r"\\.\DISPLAY3");
    }

    /// Le même écran, réglé à une autre échelle.
    fn a_l_echelle_de(ecran: Ecran, dpi: u32) -> Ecran {
        Ecran { dpi, ..ecran }
    }

    /// `place` compté depuis le coin de cet écran.
    fn sur_le_grand(x: i32, y: i32, largeur: i32, hauteur: i32, agrandie: bool) -> Place {
        place(-3840 + x, y, largeur, hauteur, agrandie)
    }

    #[test]
    fn la_place_suit_l_echelle_de_l_ecran() {
        let (a_100, a_150) = (a_l_echelle_de(grand(), 96), grand());
        let a_96 = sur_le_grand(100, 60, 1200, 800, false);
        let a_144 = sur_le_grand(150, 90, 1800, 1200, false);
        let mut places = Vec::new();
        retenir(&mut places, &a_100, &a_96);
        assert_eq!(place_a_l_ouverture(&places, &a_150), a_144);
        assert_eq!(place_a_l_ouverture(&places, &a_100), a_96);
        // Et retour.
        retenir(&mut places, &a_150, &a_144);
        assert_eq!(places.len(), 1, "c'est le même écran");
        assert_eq!(place_a_l_ouverture(&places, &a_100), a_96);
    }

    #[test]
    fn une_place_sans_dpi_reste_telle_quelle() {
        // Telle que le plan 3 l'écrit.
        let retenue: PlaceRetenue = serde_json::from_str(
            r#"{ "ecran": "\\\\.\\DISPLAY2", "largeur_ecran": 3840, "hauteur_ecran": 2160,
                 "x": 100, "y": 60, "largeur": 1200, "hauteur": 800, "agrandie": false }"#,
        )
        .unwrap();
        assert_eq!(retenue.dpi, 0);
        let places = [retenue];
        for dpi in [96, 144] {
            assert_eq!(
                place_a_l_ouverture(&places, &a_l_echelle_de(grand(), dpi)),
                sur_le_grand(100, 60, 1200, 800, false)
            );
        }
    }

    #[test]
    fn agrandie_a_une_autre_echelle_elle_le_reste() {
        let mut places = Vec::new();
        let agrandie = sur_le_grand(100, 60, 1200, 800, true);
        retenir(&mut places, &a_l_echelle_de(grand(), 96), &agrandie);
        // Rétablie, elle aura sa taille apparente.
        assert_eq!(
            place_a_l_ouverture(&places, &grand()),
            sur_le_grand(150, 90, 1800, 1200, true)
        );
    }

    /// La place retenue sur `ecran`, à l'ouverture suivante, l'écran réglé à `dpi`.
    fn rouverte_a(ecran: Ecran, retenue: &Place, dpi: u32) -> Place {
        let mut places = Vec::new();
        retenir(&mut places, &ecran, retenue);
        assert_eq!(place_a_l_ouverture(&places, &ecran), *retenue);
        place_a_l_ouverture(&places, &a_l_echelle_de(ecran, dpi))
    }

    #[test]
    fn mise_a_l_echelle_elle_tient_dans_l_ecran() {
        // L'écran 4K, à 100 % : la place par défaut y prendrait 4320 × 2430 à 150 %.
        let a_100 = a_l_echelle_de(grand(), 96);
        let defaut = place_par_defaut(&a_100);
        assert_eq!(defaut, sur_le_grand(480, 270, 2880, 1620, true));
        let entier = sur_le_grand(0, 0, 3840, 2160, true);
        assert_eq!(rouverte_a(a_100.clone(), &defaut, 144), entier);
        // Ancrée à droite, son cadre invisible débordant : elle garde le bord droit.
        let a_droite = sur_le_grand(2553, 0, 1294, 2167, false);
        assert_eq!(
            rouverte_a(a_100.clone(), &a_droite, 144),
            sur_le_grand(3840 - 1941, 0, 1941, 2160, false)
        );
        // Une fenêtre près du coin, sur l'écran principal : ramenée au-dessus de la barre des tâches.
        assert_eq!(
            rouverte_a(principal(), &place(1300, 700, 600, 300, false), 192),
            place(720, 432, 1200, 600, false)
        );
        // De 150 à 100 %, tout rapetisse : l'ancrée quitte le bord, mais tient.
        assert_eq!(
            rouverte_a(grand(), &sur_le_grand(1909, 0, 1942, 2171, false), 96),
            sur_le_grand(1273, 0, 1295, 1447, false)
        );
    }

    #[test]
    fn mise_a_l_echelle_au_dessus_de_la_zone_de_travail_elle_y_descend() {
        // Un écran à gauche du principal, sous une barre de 60 px qui ne suit pas l'échelle.
        let ecran = Ecran {
            nom: "gauche".into(),
            rect: r(-1920, -200, 0, 880),
            travail: r(-1920, -140, 0, 880),
            dpi: 144,
        };
        let retenue = place(-1900, -140, 900, 600, false);
        assert_eq!(
            rouverte_a(ecran, &retenue, 96),
            place(-1920 + 13, -140, 600, 400, false)
        );
    }

    #[test]
    fn une_fenetre_de_la_session_revient_sur_son_ecran() {
        let ecrans = [principal(), grand()];
        let sienne = sur_le_grand(100, 60, 1200, 800, false);
        let retenue = PlaceRetenue::de(&grand(), &sienne);
        // Ni l'écran de la souris, ni la dernière place retenue pour le sien.
        let mut places = Vec::new();
        let autre = sur_le_grand(700, 500, 900, 600, true);
        retenir(&mut places, &grand(), &autre);
        let ou = |retenue: Option<&PlaceRetenue>, places: &[PlaceRetenue]| {
            place_de_session(retenue, places, &ecrans, &principal())
        };
        assert_eq!(ou(Some(&retenue), &places), (grand(), sienne));
        // Sa place ne tombe plus sur son écran : celle qu'il a retenue.
        let hors = PlaceRetenue {
            x: 9000,
            ..retenue.clone()
        };
        assert_eq!(ou(Some(&hors), &places), (grand(), autre));
        // Sans place, comme toute fenêtre.
        assert_eq!(
            ou(None, &places),
            (principal(), place_par_defaut(&principal()))
        );
    }

    #[test]
    fn l_ecran_absent_laisse_la_place_a_celui_de_la_souris() {
        let retenue = PlaceRetenue::de(&grand(), &sur_le_grand(100, 60, 1200, 800, true));
        let la_sienne = place(100, 80, 1280, 800, false);
        let mut places = Vec::new();
        retenir(&mut places, &principal(), &la_sienne);
        assert_eq!(
            place_de_session(Some(&retenue), &places, &[principal()], &principal()),
            (principal(), la_sienne)
        );
    }

    #[test]
    fn la_place_de_l_absent_reste_retenue() {
        let sur_l_absent = sur_le_grand(100, 60, 1200, 800, false);
        let mut places = Vec::new();
        retenir(&mut places, &grand(), &sur_l_absent);
        let retenue = PlaceRetenue::de(&grand(), &sur_l_absent);
        let (ecran, ouverte) =
            place_de_session(Some(&retenue), &places, &[principal()], &principal());
        assert_eq!(ecran, principal());
        // La fenêtre retient sa place d'ici, puis l'écran revient.
        retenir(&mut places, &ecran, &ouverte);
        assert_eq!(place_a_l_ouverture(&places, &grand()), sur_l_absent);
    }

    #[test]
    fn la_fenetre_neuve_reste_sur_l_ecran() {
        // Un écran à gauche du principal, une barre de 40 px en haut.
        let ecran = Ecran {
            nom: "gauche".into(),
            rect: Rect {
                gauche: -1920,
                haut: -200,
                droite: 0,
                bas: 880,
            },
            travail: Rect {
                gauche: -1920,
                haut: -160,
                droite: 0,
                bas: 880,
            },
            dpi: 96,
        };
        let place = |taille, pointeur| {
            let place = place_sous_le_pointeur(&ecran, taille, 96, pointeur);
            assert!(!place.agrandie);
            place.rect
        };
        let taille = (1000, 700);
        // Au milieu, le pointeur est dans la bande de titre.
        let milieu = place(taille, (-1000, 0));
        assert_eq!((milieu.largeur(), milieu.hauteur()), taille);
        assert_eq!((milieu.gauche, milieu.haut), (-1250, -16));
        // Dans chaque coin, la fenêtre entière reste dans la zone de travail.
        for x in [-1920, -1] {
            for y in [-200, 879] {
                let rect = place(taille, (x, y));
                assert_eq!((rect.largeur(), rect.hauteur()), taille, "({x}, {y})");
                assert!(rect.gauche >= -1920 && rect.droite <= 0, "{rect:?}");
                assert!(rect.haut >= -160 && rect.bas <= 880, "{rect:?}");
            }
        }
        // Venue d'un écran plus grand, elle prend la zone de travail.
        assert_eq!(place((3840, 2160), (-900, 300)), ecran.travail);
    }

    #[test]
    fn sous_le_pointeur_la_taille_suit_l_echelle_de_l_ecran() {
        let taille = |ecran: &Ecran, taille, dpi| {
            let rect = place_sous_le_pointeur(ecran, taille, dpi, (100, -1000)).rect;
            (rect.largeur(), rect.hauteur())
        };
        // De l'écran à 100 % à celui à 150 %, et retour ; sur le même, rien ne change.
        assert_eq!(taille(&grand(), (1280, 801), 96), (1920, 1202));
        assert_eq!(taille(&principal(), (1920, 1202), 144), (1280, 801));
        assert_eq!(taille(&grand(), (1280, 800), 144), (1280, 800));
        // Une échelle que Windows ne dit pas ne change rien.
        assert_eq!(taille(&grand(), (1280, 800), 0), (1280, 800));
    }
}
