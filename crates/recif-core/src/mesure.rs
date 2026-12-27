//! Les mesures de fluidité : ce que l'essai de défilement (`--essai-defilement`) tire des
//! `WM_PAINT` d'une fenêtre, comparé aux objectifs de la conception (partie 3).

use std::fmt;
use std::time::Duration;

/// Le budget d'une image à 60 Hz.
pub const BUDGET_IMAGE_MS: f64 = 1000.0 / 60.0;
/// Au-delà, l'écran a manqué une image à 60 Hz : l'écart entre deux fins d'image.
pub const ECART_MANQUE_MS: f64 = 25.0;

/// Une peinture : son début et sa fin, depuis un même point de départ.
pub type Peinture = (Duration, Duration);

/// La fluidité d'une série de peintures.
#[derive(Debug, Clone, PartialEq)]
pub struct Fluidite {
    pub images: usize,
    /// Le temps de chaque image : médiane, 95e centile et pire (ms).
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
    /// Les images plus longues que [`BUDGET_IMAGE_MS`].
    pub au_dela_du_budget: usize,
    /// L'écart entre les **fins** de deux images consécutives, ce que l'écran montre : le pire
    /// (ms), et le nombre d'écarts de plus de [`ECART_MANQUE_MS`].
    pub ecart_fins_max: f64,
    pub ecarts_fins_au_dela: usize,
}

/// Le centile `p` (0 à 1) de valeurs triées, au rang le plus proche : une valeur observée.
fn centile(triees: &[f64], p: f64) -> f64 {
    let rang = ((p * triees.len() as f64).ceil() as usize).clamp(1, triees.len());
    triees[rang - 1]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// La fluidité des `peintures` (dans l'ordre) ; `None` sans aucune peinture.
pub fn fluidite(peintures: &[Peinture]) -> Option<Fluidite> {
    if peintures.is_empty() {
        return None;
    }
    let mut durees: Vec<f64> = peintures
        .iter()
        .map(|&(debut, fin)| ms(fin.saturating_sub(debut)))
        .collect();
    let ecarts: Vec<f64> = peintures
        .windows(2)
        .map(|w| ms(w[1].1.saturating_sub(w[0].1)))
        .collect();
    let au_dela_du_budget = durees.iter().filter(|&&d| d > BUDGET_IMAGE_MS).count();
    durees.sort_by(f64::total_cmp);
    Some(Fluidite {
        images: durees.len(),
        p50: centile(&durees, 0.50),
        p95: centile(&durees, 0.95),
        max: durees[durees.len() - 1],
        au_dela_du_budget,
        ecart_fins_max: ecarts.iter().copied().fold(0.0, f64::max),
        ecarts_fins_au_dela: ecarts.iter().filter(|&&e| e > ECART_MANQUE_MS).count(),
    })
}

impl fmt::Display for Fluidite {
    /// Une ligne pour le journal, aux décimales de la maison (virgule).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let texte = format!(
            "{} images, durée p50 {:.2} / p95 {:.2} / max {:.2} ms, {} au-delà de 16,7 ms, \
             écart max entre fins {:.2} ms, {} écart(s) au-delà de 25 ms",
            self.images,
            self.p50,
            self.p95,
            self.max,
            self.au_dela_du_budget,
            self.ecart_fins_max,
            self.ecarts_fins_au_dela
        );
        f.write_str(&texte.replace('.', ","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms_(x: f64) -> Duration {
        Duration::from_secs_f64(x / 1000.0)
    }

    /// Des peintures de `duree` ms, une toutes les `periode` ms.
    fn serie(n: usize, periode: f64, duree: f64) -> Vec<Peinture> {
        (0..n)
            .map(|i| {
                let debut = i as f64 * periode;
                (ms_(debut), ms_(debut + duree))
            })
            .collect()
    }

    #[test]
    fn sans_peinture_rien_a_dire() {
        assert_eq!(fluidite(&[]), None);
    }

    #[test]
    fn serie_reguliere_sans_image_manquee() {
        let f = fluidite(&serie(100, 16.0, 10.0)).unwrap();
        assert_eq!(f.images, 100);
        assert!((f.p50 - 10.0).abs() < 1e-6 && (f.max - 10.0).abs() < 1e-6);
        assert_eq!(f.au_dela_du_budget, 0);
        assert!((f.ecart_fins_max - 16.0).abs() < 1e-6);
        assert_eq!(f.ecarts_fins_au_dela, 0);
    }

    #[test]
    fn une_image_lente_allonge_l_ecart_entre_fins() {
        // L'image 50 démarre à l'heure mais dure 30 ms : elle finit 36 ms après la précédente,
        // et la suivante 4 ms après elle (rattrapage). Un seul écart dépasse 25 ms.
        let mut s = serie(100, 16.0, 10.0);
        s[50].1 = s[50].0 + ms_(30.0);
        let f = fluidite(&s).unwrap();
        assert_eq!(f.au_dela_du_budget, 1);
        assert!((f.max - 30.0).abs() < 1e-6);
        assert_eq!(f.ecarts_fins_au_dela, 1);
        assert!((f.ecart_fins_max - 36.0).abs() < 1e-6, "{f:?}");
    }

    #[test]
    fn centiles_au_rang_le_plus_proche() {
        // Durées 1 à 100 ms : la médiane est la 50e valeur, le p95 la 95e.
        let s: Vec<Peinture> = (0..100)
            .map(|i| {
                (
                    ms_(i as f64 * 200.0),
                    ms_(i as f64 * 200.0 + (i + 1) as f64),
                )
            })
            .collect();
        let f = fluidite(&s).unwrap();
        assert!((f.p50 - 50.0).abs() < 1e-6 && (f.p95 - 95.0).abs() < 1e-6);
        assert_eq!(f.au_dela_du_budget, 100 - 16);
    }

    #[test]
    fn une_seule_peinture_n_a_pas_d_ecart() {
        let f = fluidite(&serie(1, 16.0, 5.0)).unwrap();
        assert_eq!((f.ecart_fins_max, f.ecarts_fins_au_dela), (0.0, 0));
    }

    #[test]
    fn ligne_du_journal_a_la_francaise() {
        let f = fluidite(&serie(3, 16.0, 10.5)).unwrap();
        let texte = f.to_string();
        assert!(texte.contains("p50 10,50"), "{texte}");
        assert!(!texte.contains('.'), "{texte}");
    }
}
