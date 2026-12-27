//! Où en est une opération, et quand le dire. Logique pure.

use std::mem;
use std::time::{Duration, Instant};

/// La cadence de la progression : la première part au premier élément fait, ou 100 ms après la
/// première nouvelle de Windows (un gros fichier seul), les suivantes au plus toutes les 100 ms. Les
/// instants sont donnés par l'appelant.
#[derive(Debug, Default)]
pub(crate) struct Cadence {
    /// La dernière progression partie, ou la première nouvelle de Windows.
    derniere: Option<Instant>,
    un_element_fait: bool,
}

impl Cadence {
    pub(crate) const INTERVALLE: Duration = Duration::from_millis(100);

    /// Un élément vient d'être fait : vrai si la progression part maintenant.
    pub(crate) fn apres_un_element(&mut self, maintenant: Instant) -> bool {
        self.laisser_passer(true, maintenant)
    }

    /// Windows fait savoir son avancée.
    pub(crate) fn apres_une_avancee(&mut self, maintenant: Instant) -> bool {
        self.derniere.get_or_insert(maintenant);
        self.laisser_passer(false, maintenant)
    }

    fn laisser_passer(&mut self, element: bool, maintenant: Instant) -> bool {
        let premiere = element && !mem::replace(&mut self.un_element_fait, true);
        let passe = premiere
            || self.derniere.is_none_or(|derniere| {
                maintenant.saturating_duration_since(derniere) >= Self::INTERVALLE
            });
        if passe {
            self.derniere = Some(maintenant);
        }
        passe
    }
}

/// Où en est une opération : les unités de travail de Windows dès qu'il en donne, sinon le
/// nombre d'éléments demandés déjà faits.
#[derive(Debug, Default)]
pub(crate) struct Avancement {
    cadence: Cadence,
    faits: u32,
    total: u32,
    travail: Option<(u32, u32)>,
    /// Le rang de l'opération de Windows en cours, et combien se suivent ; `None` pour une seule.
    etage: Option<(u32, u32)>,
}

impl Avancement {
    /// Le nombre d'éléments demandés à l'opération de Windows qui commence.
    pub(crate) fn debuter(&mut self, total: u32) {
        (self.faits, self.total, self.travail) = (0, total, None);
    }

    /// Chaque étage compte pour une part égale : Windows ne dit le travail que de celui en cours.
    pub(crate) fn a_l_etage(&mut self, rang: usize, nombre: usize) {
        let etage = u32::try_from(rang).ok().zip(u32::try_from(nombre).ok());
        self.etage = etage.filter(|&(_, nombre)| nombre > 1);
    }

    /// Un élément vient d'être fait (`sommet` : un élément demandé, et non un élément qu'il
    /// contient). Rend la progression à envoyer, s'il en part une.
    pub(crate) fn element(&mut self, sommet: bool, maintenant: Instant) -> Option<(u32, u32)> {
        if sommet {
            self.faits = self.faits.saturating_add(1);
        }
        self.cadence
            .apres_un_element(maintenant)
            .then(|| self.progression())
    }

    /// Windows a fait `fait` sur `total` unités de travail.
    pub(crate) fn travail(
        &mut self,
        fait: u32,
        total: u32,
        maintenant: Instant,
    ) -> Option<(u32, u32)> {
        if total > 0 {
            self.travail = Some((fait.min(total), total));
        }
        self.cadence
            .apres_une_avancee(maintenant)
            .then(|| self.progression())
    }

    fn progression(&self) -> (u32, u32) {
        let (fait, total) = self
            .travail
            .unwrap_or((self.faits.min(self.total), self.total));
        let Some((rang, nombre)) = self.etage else {
            return (fait, total);
        };
        const PART: u32 = 1000;
        let part = u64::from(fait) * u64::from(PART) / u64::from(total.max(1));
        (rang * PART + part as u32, nombre * PART)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadence_de_la_progression() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut cadence = Cadence::default();
        // Rien ne part tout de suite, sauf le premier élément fait.
        assert!(!cadence.apres_une_avancee(t0));
        assert!(cadence.apres_un_element(ms(1)));
        // Puis au plus 10 fois par seconde, quelle que soit la source.
        assert!(!cadence.apres_un_element(ms(50)));
        assert!(!cadence.apres_une_avancee(ms(100)));
        assert!(cadence.apres_une_avancee(ms(101)));
        assert!(!cadence.apres_un_element(ms(150)));
        assert!(cadence.apres_un_element(ms(201)));

        // Un gros fichier seul : son avancée se dit avant sa fin.
        let mut cadence = Cadence::default();
        assert!(!cadence.apres_une_avancee(t0));
        assert!(!cadence.apres_une_avancee(ms(99)));
        assert!(cadence.apres_une_avancee(ms(100)));
        assert!(!cadence.apres_une_avancee(ms(199)));
        assert!(cadence.apres_un_element(ms(200)));
    }

    #[test]
    fn avancement_en_unites_de_windows_ou_en_elements() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut avancement = Avancement::default();
        avancement.debuter(20);
        // Un élément contenu ne compte pas, mais la première progression part.
        assert_eq!(avancement.element(false, t0), Some((0, 20)));
        assert_eq!(avancement.element(true, ms(10)), None);
        assert_eq!(avancement.element(true, ms(200)), Some((2, 20)));
        // Dès que Windows donne ses unités, elles l'emportent.
        assert_eq!(avancement.travail(30, 40, ms(400)), Some((30, 40)));
        assert_eq!(avancement.element(true, ms(600)), Some((30, 40)));
        // Un total nul n'en dit rien.
        assert_eq!(avancement.travail(0, 0, ms(800)), Some((30, 40)));
    }

    #[test]
    fn avancement_d_etages_ne_recule_jamais() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut avancement = Avancement::default();
        avancement.a_l_etage(0, 2);
        avancement.debuter(1);
        assert_eq!(avancement.travail(10, 40, t0), None);
        assert_eq!(avancement.element(true, ms(200)), Some((250, 2000)));
        avancement.a_l_etage(1, 2);
        avancement.debuter(4);
        assert_eq!(avancement.element(true, ms(400)), Some((1250, 2000)));
        assert_eq!(avancement.travail(40, 40, ms(600)), Some((2000, 2000)));
    }
}
