//! Les pages d'un document, l'une sous l'autre dans le média (dessin G, R280) : leur place, en
//! pixels physiques, connue pour toutes dès l'ouverture ; celles qui se voient ; celles à demander
//! et à lâcher ; et l'endroit où l'on en est, qui tient à une page et pas à des pixels : un média
//! plus large, la vue en grand ou une relecture le gardent.

/// L'écart entre deux pages, en pixels logiques.
const ECART: f32 = 12.0;
/// La place de la poignée de défilement, au bord droit du média (comme un texte).
const POIGNEE: f32 = 8.0;
/// Au-delà, une page ne s'élargit plus : on n'en verrait plus assez à la fois (R418).
const LARGEUR_AU_PLUS: f32 = 1200.0;
/// Les pixels et la hauteur d'une page, au plus : un rouleau sans fin se montre plus étroit.
const PIXELS_AU_PLUS: f64 = 12_000_000.0;
const HAUTEUR_AU_PLUS: f64 = 16_384.0;
/// Les pages demandées à la fois (R280).
const EN_COURS_AU_PLUS: usize = 3;
/// Une A4, pour une page qui ne dit pas ses dimensions.
const A4: (f32, f32) = (595.0, 842.0);

/// Où l'on en est : le haut de la vue est dans la page `page`, à `part` de sa hauteur (plus d'un
/// dans l'écart qui la suit).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ancre {
    page: usize,
    part: f64,
}

/// La place d'une page, en pixels physiques depuis le haut du document et la gauche du média.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagePosee {
    pub x: u32,
    pub haut: u64,
    pub taille: (u32, u32),
}

/// Toutes les pages d'un document à leur place, pour un média d'une largeur.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pile {
    pages: Vec<PagePosee>,
    hauteur: u64,
}

impl Pile {
    /// Des pages de `tailles` (dans toute unité : seule leur proportion compte) pour un média large
    /// de `media` pixels logiques à l'échelle `echelle`.
    pub fn poser(tailles: &[(f32, f32)], media: f32, echelle: f32) -> Self {
        let px = |l: f32| (l * echelle).round().max(0.0) as u32;
        let place = px(media - POIGNEE).max(1);
        let colonne = place.min(px(LARGEUR_AU_PLUS));
        let mut haut = 0;
        let mut pages: Vec<PagePosee> = Vec::with_capacity(tailles.len());
        for &taille in tailles {
            if !pages.is_empty() {
                haut += u64::from(px(ECART));
            }
            let taille = taille_posee(taille, colonne);
            pages.push(PagePosee {
                x: (place - taille.0) / 2,
                haut,
                taille,
            });
            haut += u64::from(taille.1);
        }
        Self {
            pages,
            hauteur: haut,
        }
    }

    pub fn hauteur(&self) -> u64 {
        self.hauteur
    }

    pub fn page(&self, numero: u32) -> Option<PagePosee> {
        self.pages.get(numero as usize).copied()
    }

    /// Le haut de la vue, haute de `vue` pixels, quand on en est à `ancre` : jamais plus bas que ce
    /// qui montre la fin.
    pub fn defilement(&self, ancre: Ancre, vue: u32) -> f64 {
        let voulu = match self.pages.get(ancre.page) {
            Some(page) => page.haut as f64 + ancre.part * f64::from(page.taille.1),
            // Le document s'est raccourci : sa fin.
            None => f64::INFINITY,
        };
        voulu.clamp(0.0, self.hauteur.saturating_sub(u64::from(vue)) as f64)
    }

    /// L'ancre `pas` pixels plus bas (plus haut, négatif), dans une vue haute de `vue`.
    pub fn defiler(&self, ancre: Ancre, pas: f64, vue: u32) -> Ancre {
        let fin = self.hauteur.saturating_sub(u64::from(vue)) as f64;
        let haut = (self.defilement(ancre, vue) + pas).clamp(0.0, fin);
        let page = self
            .pages
            .partition_point(|p| p.haut as f64 <= haut)
            .saturating_sub(1);
        self.pages
            .get(page)
            .map_or_else(Ancre::default, |posee| Ancre {
                page,
                part: (haut - posee.haut as f64) / f64::from(posee.taille.1),
            })
    }

    /// La première et la dernière page qui se voient dans une vue haute de `vue` pixels dont le
    /// haut est à `defilement` ; aucune sans page.
    pub fn visibles(&self, defilement: f64, vue: u32) -> Option<(u32, u32)> {
        let derniere = self.pages.len().checked_sub(1)?;
        let bas = defilement + f64::from(vue);
        let premiere = self
            .pages
            .partition_point(|p| (p.haut + u64::from(p.taille.1)) as f64 <= defilement)
            .min(derniere);
        let apres = self.pages.partition_point(|p| (p.haut as f64) < bas);
        Some((
            premiere as u32,
            apres.saturating_sub(1).max(premiere) as u32,
        ))
    }
}

/// Les pixels d'une page de `taille` dans une colonne large de `colonne` pixels.
fn taille_posee(taille: (f32, f32), colonne: u32) -> (u32, u32) {
    let valable = |l: f32| l.is_finite() && l > 0.0;
    let (l, h) = if valable(taille.0) && valable(taille.1) {
        taille
    } else {
        A4
    };
    let rapport = f64::from(h) / f64::from(l);
    let largeur = f64::from(colonne)
        .min((PIXELS_AU_PLUS / rapport).sqrt())
        .min(HAUTEUR_AU_PLUS / rapport)
        .floor()
        .max(1.0);
    let hauteur = (largeur * rapport).round().clamp(1.0, HAUTEUR_AU_PLUS);
    (largeur as u32, hauteur as u32)
}

/// Les pages à demander quand celles de `premiere` à `derniere` se voient : celles que `rendue` ne
/// dit ni là ni en route, pour trois à la fois au plus avec les `en_cours` ; la première en
/// dernier, l'ordre où les travaux servent d'abord le haut de la vue (R280).
pub fn pages_a_demander(
    premiere: u32,
    derniere: u32,
    rendue: impl Fn(u32) -> bool,
    en_cours: usize,
) -> Vec<u32> {
    let mut pages: Vec<u32> = (premiere..=derniere)
        .filter(|&page| !rendue(page))
        .take(EN_COURS_AU_PLUS.saturating_sub(en_cours))
        .collect();
    pages.reverse();
    pages
}

/// Les pages à lâcher pour que `rendues` (chacune, et ses octets) tienne dans `budget` : la plus
/// loin de celles qui se voient, `premiere` à `derniere`, d'abord ; jamais une de celles-ci.
pub fn pages_a_lacher(
    rendues: &[(u32, usize)],
    (premiere, derniere): (u32, u32),
    budget: usize,
) -> Vec<u32> {
    let mut total: usize = rendues.iter().map(|(_, octets)| octets).sum();
    let mut loin: Vec<(u32, u32, usize)> = rendues
        .iter()
        .map(|&(page, octets)| {
            let distance = premiere.saturating_sub(page) + page.saturating_sub(derniere);
            (distance, page, octets)
        })
        .filter(|&(distance, ..)| distance > 0)
        .collect();
    loin.sort_unstable_by(|a, b| b.cmp(a));
    let mut lachees = Vec::new();
    for (_, page, octets) in loin {
        if total <= budget {
            break;
        }
        total -= octets;
        lachees.push(page);
    }
    lachees
}

#[cfg(test)]
mod tests;
