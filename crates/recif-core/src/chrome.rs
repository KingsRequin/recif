//! La barre de titre maison : quelle zone se trouve sous un point du client.
//!
//! Slint annonce ses zones en pixels logiques ; la fenêtre les teste en pixels physiques, à
//! l'échelle du moment (`GetDpiForWindow / 96`). Gardées en logique, elles restent justes après
//! un passage sur un écran d'une autre échelle, même si Slint ne les annonce pas de nouveau.
//!
//! Seul le haut du client passe par ici : les bords gauche, droit et bas restent ceux de
//! Windows, hors du client.

/// Un rectangle en pixels logiques de la fenêtre.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectLogique {
    pub x: f32,
    pub y: f32,
    pub largeur: f32,
    pub hauteur: f32,
}

impl RectLogique {
    /// Le point `(x, y)`, en pixels physiques du client, est-il dans le rectangle mis à
    /// l'`echelle` ? Le bord droit et le bord bas sont exclus.
    pub fn contient(&self, echelle: f32, x: i32, y: i32) -> bool {
        let (x, y) = (x as f32, y as f32);
        x >= self.x * echelle
            && x < (self.x + self.largeur) * echelle
            && y >= self.y * echelle
            && y < (self.y + self.hauteur) * echelle
    }
}

/// Les zones de la barre de titre, en pixels logiques, telles que Slint les annonce.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZonesTitre {
    /// Hauteur de la bande de titre : tout ce qui n'y est pas actif déplace la fenêtre.
    pub hauteur: f32,
    /// Le bouton Agrandir, rendu à Windows pour le menu Snap Layouts.
    pub agrandir: RectLogique,
    /// Ce qui se clique dans la bande (Réduire, Fermer, la rangée d'onglets…) : Slint le reçoit.
    pub actives: Vec<RectLogique>,
}

/// Ce qui se trouve sous un point du client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// Slint reçoit la souris.
    Client,
    /// Le vide de la bande de titre : glisser déplace la fenêtre, double-cliquer l'agrandit.
    Deplacer,
    /// Le bouton Agrandir.
    Agrandir,
    /// Le bord haut, qui redimensionne la fenêtre.
    BordHaut,
}

/// La zone sous le point `(x, y)`, en pixels physiques du client. `bord` est l'épaisseur du
/// cadre de redimensionnement, en pixels physiques : une fenêtre `agrandie` n'en a pas.
pub fn zone_au_point(
    z: &ZonesTitre,
    echelle: f32,
    x: i32,
    y: i32,
    agrandie: bool,
    bord: i32,
) -> Zone {
    if !agrandie && y < bord {
        Zone::BordHaut
    } else if z.agrandir.contient(echelle, x, y) {
        Zone::Agrandir
    } else if z.actives.iter().any(|r| r.contient(echelle, x, y)) {
        Zone::Client
    } else if (y as f32) < z.hauteur * echelle {
        Zone::Deplacer
    } else {
        Zone::Client
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bande de 40 px logiques : Agrandir en (1800, 0, 46, 40), Réduire en (1754, 0, 46, 40) et
    /// la rangée d'onglets en (60, 0, 400, 40).
    fn zones() -> ZonesTitre {
        ZonesTitre {
            hauteur: 40.0,
            agrandir: RectLogique {
                x: 1800.0,
                y: 0.0,
                largeur: 46.0,
                hauteur: 40.0,
            },
            actives: vec![
                RectLogique {
                    x: 1754.0,
                    y: 0.0,
                    largeur: 46.0,
                    hauteur: 40.0,
                },
                RectLogique {
                    x: 60.0,
                    y: 0.0,
                    largeur: 400.0,
                    hauteur: 40.0,
                },
            ],
        }
    }

    #[test]
    fn zones_a_100_pourcent() {
        let z = zones();
        assert_eq!(zone_au_point(&z, 1.0, 900, 20, false, 8), Zone::Deplacer);
        assert_eq!(zone_au_point(&z, 1.0, 900, 4, false, 8), Zone::BordHaut);
        assert_eq!(zone_au_point(&z, 1.0, 900, 4, true, 8), Zone::Deplacer);
        assert_eq!(zone_au_point(&z, 1.0, 1823, 20, false, 8), Zone::Agrandir);
        assert_eq!(zone_au_point(&z, 1.0, 1770, 20, false, 8), Zone::Client);
        assert_eq!(zone_au_point(&z, 1.0, 200, 20, false, 8), Zone::Client);
        assert_eq!(zone_au_point(&z, 1.0, 900, 300, false, 8), Zone::Client);
    }

    #[test]
    fn zones_a_150_pourcent() {
        let z = zones();
        // Agrandir (1800, 0, 46, 40) devient 2700 à 2769 en x, 0 à 60 en y.
        assert_eq!(zone_au_point(&z, 1.5, 2734, 30, false, 8), Zone::Agrandir);
        assert_eq!(zone_au_point(&z, 1.5, 2700, 30, false, 8), Zone::Agrandir);
        assert_eq!(zone_au_point(&z, 1.5, 2769, 30, false, 8), Zone::Deplacer);
        // Réduire, juste avant.
        assert_eq!(zone_au_point(&z, 1.5, 2690, 30, false, 8), Zone::Client);
        // La bande de titre s'arrête à 60 px physiques.
        assert_eq!(zone_au_point(&z, 1.5, 900, 59, false, 8), Zone::Deplacer);
        assert_eq!(zone_au_point(&z, 1.5, 900, 61, false, 8), Zone::Client);
    }

    #[test]
    fn bord_haut_avant_le_bouton_agrandir() {
        // Le bord de redimensionnement passe avant le bouton, comme chez Windows ; agrandie, la
        // fenêtre n'a plus de bord et le bouton va jusqu'en haut.
        let z = zones();
        assert_eq!(zone_au_point(&z, 1.0, 1823, 3, false, 8), Zone::BordHaut);
        assert_eq!(zone_au_point(&z, 1.0, 1823, 3, true, 8), Zone::Agrandir);
    }

    #[test]
    fn sans_zones_annoncees_tout_est_client() {
        // Avant la première annonce de Slint : ni bande de titre ni bouton, seul le bord haut.
        let z = ZonesTitre::default();
        assert_eq!(zone_au_point(&z, 1.0, 900, 20, false, 8), Zone::Client);
        assert_eq!(zone_au_point(&z, 1.0, 0, 0, false, 8), Zone::BordHaut);
    }

    #[test]
    fn rectangle_vide_ne_contient_rien() {
        let r = RectLogique {
            x: 10.0,
            y: 0.0,
            largeur: 0.0,
            hauteur: 40.0,
        };
        assert!(!r.contient(1.0, 10, 20));
        assert!(!r.contient(1.5, 15, 20));
    }
}
