//! Après une rupture du verrou : le délai avant de rouvrir la poignée, qui recule à chaque tour
//! d'une même suite de ruptures (R256), et la retenue du lot jusqu'à la suite de la reprise
//! (R252). Rien ici ne lit l'horloge : chaque méthode reçoit l'instant, et les tests suivent
//! une suite de tours sans fil ni attente.

use std::time::{Duration, Instant};

use super::{FENETRE, Reglages};

/// Le délai avant de rouvrir la poignée après la première rupture d'une suite : le temps que
/// l'opération qui attendait sa fermeture finisse (un renommage finit 282,5 µs après la
/// fermeture, M1). Rouverte avant, la poignée reprend le verrou et l'opération le rompt
/// encore : un tour de plus, jamais un échec (M15, M20), car une poignée qui avait son verrou
/// ne se rouvre jamais sans lui (R246).
pub(super) const APRES_UNE_RUPTURE: Duration = Duration::from_millis(1);

/// Le plus long délai avant de rouvrir la poignée dans une suite de ruptures : chaque tour
/// double le délai du précédent jusqu'à lui (R256). Sous la fenêtre de regroupement : le
/// nouveau chemin que la reprise trouve n'arrive jamais plus tard qu'un changement ordinaire
/// du dossier, et le lot retenu attend la reprise comme avant (R252).
const PLAFOND: Duration = Duration::from_millis(64);
const _: () = assert!(PLAFOND.as_nanos() < FENETRE.as_nanos());

/// Après une rupture du verrou, le lot attend la suite de la reprise (R252) : l'opération qui a
/// rompu le verrou (un renommage du dossier ou d'un parent) a pu ne pas finir avant la
/// réouverture, et elle rompra encore le verrou de la poignée rouverte (R244). Un `ARelire` parti
/// seul entre deux tours ferait relire à l'appli l'ancien chemin, où le dossier ne sera plus.
///
/// Elle compte aussi les tours de la suite : une opération lente (un renommeur sous charge, ou
/// deux surveillances du même dossier qui se relaient, M6, M23) trouve la poignée fermée de plus
/// en plus longtemps, et finit (R256).
#[derive(Debug, Default)]
pub(super) struct Retenue {
    /// La fin de la retenue (la première rupture de la suite, plus [`Reglages::retenue`]) ;
    /// `None` hors d'une suite de ruptures.
    fin: Option<Instant>,
    /// Les ruptures de la suite, depuis la première ou depuis le dernier nouveau chemin.
    tours: u32,
}

impl Retenue {
    /// Une rupture du verrou à `maintenant` : ouvre la suite si elle ne l'est pas encore, et rend
    /// le délai avant de rouvrir la poignée : [`APRES_UNE_RUPTURE`] au premier tour, puis le
    /// double à chaque tour, jusqu'à [`PLAFOND`].
    pub(super) fn rompre(&mut self, maintenant: Instant, reglages: Reglages) -> Duration {
        self.noter(true, maintenant, reglages);
        let delai = APRES_UNE_RUPTURE
            .saturating_mul(1 << self.tours.min(16))
            .min(PLAFOND);
        self.tours = self.tours.saturating_add(1);
        delai
    }

    /// Ouvre la suite si la poignée attend sa reprise après une rupture (`en_reprise`) et qu'aucune
    /// suite n'est ouverte : après un lot parti au bout de la retenue, une reprise qui continue
    /// en ouvre une autre.
    pub(super) fn noter(&mut self, en_reprise: bool, maintenant: Instant, reglages: Reglages) {
        if self.fin.is_none() && en_reprise {
            self.fin = Some(maintenant + reglages.retenue);
        }
    }

    /// Le nouveau chemin est dans le lot à `maintenant` : il part sans attendre la fin de la
    /// reprise (la poignée peut ne pas se rouvrir tout de suite là où il mène), et le délai avant
    /// de rouvrir repart de [`APRES_UNE_RUPTURE`].
    pub(super) fn lever(&mut self, maintenant: Instant) {
        self.fin = Some(maintenant);
        self.tours = 0;
    }

    /// Le lot est parti : la suite est close, et la prochaine rupture en ouvre une neuve.
    pub(super) fn lot_parti(&mut self) {
        *self = Self::default();
    }

    /// Vrai si le lot attend, à `maintenant`, la reprise en cours (`en_reprise` : la poignée
    /// attend de se rouvrir après une rupture). Au-delà de la retenue, il part quand même.
    pub(super) fn retient(&self, en_reprise: bool, maintenant: Instant) -> bool {
        en_reprise && self.fin.is_some_and(|fin| maintenant < fin)
    }

    /// La fin de la retenue : l'échéance du lot tant qu'il est retenu.
    pub(super) fn fin(&self) -> Option<Instant> {
        self.fin
    }

    /// L'échéance du lot quand la poignée vient de se rouvrir au même endroit, à `maintenant`,
    /// après une rupture : une fenêtre entière, sans dépasser la retenue. Si l'opération n'a pas
    /// fini, elle rompt le verrou avant, et le lot attend encore ; sinon (elle a échoué), le lot
    /// part.
    pub(super) fn apres_une_reouverture(&self, maintenant: Instant, reglages: Reglages) -> Instant {
        let fin = maintenant + reglages.fenetre;
        self.fin.map_or(fin, |retenue| fin.min(retenue))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surveillance::REGLAGES;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    const REGLES: Reglages = Reglages {
        fenetre: Duration::from_millis(100),
        retenue: Duration::from_secs(2),
        ..REGLAGES
    };

    #[test]
    fn chaque_tour_d_une_suite_rouvre_deux_fois_plus_tard_jusqu_au_plafond() {
        let debut = Instant::now();
        let mut retenue = Retenue::default();
        let delais: Vec<Duration> = (0..10)
            .map(|k| retenue.rompre(debut + ms(k * 20), REGLES))
            .collect();
        let attendus = [1, 2, 4, 8, 16, 32, 64, 64, 64, 64].map(ms);
        assert_eq!(delais, attendus);
        assert!(PLAFOND < FENETRE);
    }

    #[test]
    fn le_recul_repart_d_une_milliseconde_au_nouveau_chemin_ou_quand_le_lot_part() {
        let debut = Instant::now();
        let mut retenue = Retenue::default();
        for _ in 0..5 {
            retenue.rompre(debut, REGLES);
        }
        retenue.lever(debut + ms(50));
        assert_eq!(
            retenue.rompre(debut + ms(60), REGLES),
            ms(1),
            "nouveau chemin"
        );
        assert_eq!(retenue.rompre(debut + ms(70), REGLES), ms(2));
        retenue.lot_parti();
        assert_eq!(retenue.fin(), None);
        assert_eq!(retenue.rompre(debut + ms(80), REGLES), ms(1), "lot parti");
    }

    #[test]
    fn le_lot_attend_la_reprise_jusqu_au_bout_de_la_retenue() {
        let debut = Instant::now();
        let mut retenue = Retenue::default();
        assert!(!retenue.retient(true, debut), "hors d'une suite");
        retenue.rompre(debut, REGLES);
        assert!(retenue.retient(true, debut + ms(1999)));
        assert!(!retenue.retient(false, debut + ms(10)), "poignée rouverte");
        // Les tours suivants ne reportent pas la fin : elle compte depuis la première rupture.
        retenue.rompre(debut + ms(1500), REGLES);
        assert_eq!(retenue.fin(), Some(debut + ms(2000)));
        assert!(
            !retenue.retient(true, debut + ms(2000)),
            "au bout de la retenue"
        );
    }

    #[test]
    fn rouverte_au_meme_endroit_le_lot_attend_une_fenetre_sans_depasser_la_retenue() {
        let debut = Instant::now();
        let mut retenue = Retenue::default();
        assert_eq!(
            retenue.apres_une_reouverture(debut, REGLES),
            debut + ms(100),
            "hors d'une suite : une fenêtre"
        );
        retenue.rompre(debut, REGLES);
        assert_eq!(
            retenue.apres_une_reouverture(debut + ms(16), REGLES),
            debut + ms(116)
        );
        assert_eq!(
            retenue.apres_une_reouverture(debut + ms(1950), REGLES),
            debut + ms(2000)
        );
    }

    #[test]
    fn une_reprise_qui_continue_apres_le_lot_parti_ouvre_une_autre_suite() {
        let debut = Instant::now();
        let mut retenue = Retenue::default();
        retenue.noter(false, debut, REGLES);
        assert_eq!(retenue.fin(), None, "pas de reprise");
        retenue.noter(true, debut + ms(2500), REGLES);
        assert_eq!(retenue.fin(), Some(debut + ms(4500)));
    }

    /// Le lot est-il dû à `maintenant`, comme le décide la boucle du fil ?
    fn du(retenue: &Retenue, en_reprise: bool, echeance: Instant, maintenant: Instant) -> bool {
        maintenant >= echeance && !retenue.retient(en_reprise, maintenant)
    }

    /// Les tours d'un renommage, plus longs qu'une fenêtre, comme les suit la boucle du fil :
    /// le lot n'est jamais dû entre deux tours, et part dès que la reprise trouve le nouveau
    /// chemin (ce qu'essayait le test du renommage réel avec deux fenêtres, en le chronométrant).
    #[test]
    fn le_lot_n_est_jamais_du_entre_les_tours_d_un_renommage() {
        // Chaque poignée rouverte au même endroit est rompue avant la fin de sa fenêtre (50 ms),
        // ou après une fenêtre de 1 ms, mais 200 µs après sa réouverture (mesuré) : l'échéance
        // tombe alors pendant la reprise suivante.
        let cas = [(ms(50), ms(10)), (ms(1), Duration::from_micros(200))];
        for (fenetre, rompue_apres) in cas {
            let regles = Reglages { fenetre, ..REGLES };
            let mut retenue = Retenue::default();
            let debut = Instant::now();
            let mut maintenant = debut;
            // Le lot a reçu un changement juste avant la première rupture.
            let mut echeance = maintenant + fenetre;
            while maintenant < debut + ms(300) {
                // La reprise attend au moins un tic d'horloge (15,6 ms).
                maintenant += retenue.rompre(maintenant, regles).max(ms(15));
                assert!(
                    !du(&retenue, true, echeance, maintenant),
                    "{fenetre:?} : le lot part pendant une reprise"
                );
                echeance = retenue.apres_une_reouverture(maintenant, regles);
                maintenant += rompue_apres;
                assert!(
                    !du(&retenue, false, echeance, maintenant),
                    "{fenetre:?} : le lot part avant la rupture de la poignée rouverte"
                );
            }
            // La reprise trouve le nouveau chemin, même sans s'y rouvrir encore : l'échéance
            // devient l'instant même.
            retenue.lever(maintenant);
            assert!(du(&retenue, true, maintenant, maintenant), "{fenetre:?}");
        }
    }
}
