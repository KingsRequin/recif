//! Le glisser depuis Récif : son seuil, le réglage de Windows (en pixels physiques, au DPI d'un
//! écran) ramené aux pixels logiques de Slint (R225), et le bouton de départ, qui doit être
//! tenu pour qu'il parte (R228). Logique pure.

/// L'état des boutons physiques de la souris, tel que `GetAsyncKeyState` le lit : `VK_LBUTTON`
/// est toujours le bouton physique de gauche, `VK_RBUTTON` celui de droite, quel que soit leur
/// rôle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoutonsPhysiques {
    pub gauche: bool,
    pub droit: bool,
}

/// Vrai si le bouton qui fait partir le glisser est tenu : le bouton principal, ou le
/// secondaire si `droit` (les rôles que Slint et l'appli voient). `inverses` : les boutons de la
/// souris sont inversés (`SM_SWAPBUTTON`), le bouton physique de droite est alors le principal.
pub fn bouton_de_depart_tenu(droit: bool, physiques: BoutonsPhysiques, inverses: bool) -> bool {
    if droit != inverses {
        physiques.droit
    } else {
        physiques.gauche
    }
}

/// Les points par pouce d'un écran d'échelle `echelle` (1,0 : 96 ppp) ; une échelle nulle,
/// négative ou indéfinie compte pour 1,0.
pub fn dpi_de_l_echelle(echelle: f32) -> u32 {
    (echelle_valide(echelle) * 96.0).round() as u32
}

/// Le seuil du glisser en pixels logiques à l'échelle `echelle`, depuis le réglage de Windows
/// (`SM_CXDRAG`, `SM_CYDRAG`) en pixels physiques à ce DPI : le plus grand des deux, d'un pixel
/// au moins.
pub fn seuil_logique((x, y): (i32, i32), echelle: f32) -> f32 {
    x.max(y).max(1) as f32 / echelle_valide(echelle)
}

fn echelle_valide(echelle: f32) -> f32 {
    if echelle.is_finite() && echelle > 0.0 {
        echelle
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuil_ramene_aux_pixels_logiques() {
        // Le réglage d'origine de Windows : 4 px à 96 ppp, mis à l'échelle de l'écran.
        for (echelle, dpi, physique) in
            [(1.0, 96, 4), (1.25, 120, 5), (1.5, 144, 6), (1.75, 168, 7)]
        {
            assert_eq!(dpi_de_l_echelle(echelle), dpi, "{echelle}");
            assert_eq!(
                seuil_logique((physique, physique), echelle),
                4.0,
                "{echelle}"
            );
        }
        // Le plus grand des deux axes, arrondi par Windows au DPI : 9 px à 1,75.
        assert_eq!(seuil_logique((9, 7), 1.75), 9.0 / 1.75);
        // Une échelle fractionnaire arrondit son DPI.
        assert_eq!(dpi_de_l_echelle(1.3333), 128);
    }

    #[test]
    fn le_glisser_ne_part_que_son_bouton_tenu() {
        let tenus = |gauche, droit| BoutonsPhysiques { gauche, droit };
        // Boutons dans l'ordre : le principal est le physique de gauche.
        assert!(bouton_de_depart_tenu(false, tenus(true, false), false));
        assert!(bouton_de_depart_tenu(true, tenus(false, true), false));
        // Le relâché perdu : plus rien de tenu, ou seulement l'autre bouton.
        for droit in [false, true] {
            for inverses in [false, true] {
                assert!(
                    !bouton_de_depart_tenu(droit, tenus(false, false), inverses),
                    "rien de tenu ({droit}, {inverses})"
                );
            }
        }
        assert!(!bouton_de_depart_tenu(false, tenus(false, true), false));
        assert!(!bouton_de_depart_tenu(true, tenus(true, false), false));
        // Boutons inversés : le principal est le physique de droite, le secondaire celui de
        // gauche.
        assert!(bouton_de_depart_tenu(false, tenus(false, true), true));
        assert!(!bouton_de_depart_tenu(false, tenus(true, false), true));
        assert!(bouton_de_depart_tenu(true, tenus(true, false), true));
        assert!(!bouton_de_depart_tenu(true, tenus(false, true), true));
        // Les deux tenus : le bouton de départ l'est, dans tous les cas.
        for droit in [false, true] {
            for inverses in [false, true] {
                assert!(bouton_de_depart_tenu(droit, tenus(true, true), inverses));
            }
        }
    }

    #[test]
    fn seuil_jamais_nul_ni_d_une_echelle_fausse() {
        assert_eq!(seuil_logique((0, 0), 1.5), 1.0 / 1.5, "un pixel au moins");
        for faux in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(dpi_de_l_echelle(faux), 96, "{faux}");
            assert_eq!(seuil_logique((4, 4), faux), 4.0, "{faux}");
        }
    }
}
