//! Les messages de Windows que le fil a traités entre deux battements.

use std::time::{Duration, Instant};

use recif_sys::veille::{Message, Moment};

use super::{COURT, texte_ms};

/// Un message reçu, et combien d'autres le contenaient. Celui pris dans la file n'a pas de fin connue : au
/// plus tard, celle du suivant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recu {
    message: Message,
    pris: bool,
    dans: usize,
    debut: Instant,
    fin: Option<Instant>,
}

#[derive(Default)]
pub struct Messages {
    recus: Vec<Recu>,
    /// Le rang, parmi `recus`, de ceux qui se traitent.
    ouverts: Vec<usize>,
}

impl Messages {
    pub fn noter(&mut self, moment: Moment, maintenant: Instant) {
        let recu = |message, pris, dans| Recu {
            message,
            pris,
            dans,
            debut: maintenant,
            fin: None,
        };
        match moment {
            Moment::Debut(message) => {
                self.recus.push(recu(message, false, self.ouverts.len()));
                self.ouverts.push(self.recus.len() - 1);
            }
            // Le battement est tombé pendant lui : son début n'est plus connu.
            Moment::Fin(message) => {
                let rang = (self.ouverts.iter()).rposition(|&r| self.recus[r].message == message);
                if let Some(rang) = rang {
                    self.recus[self.ouverts[rang]].fin = Some(maintenant);
                    self.ouverts.truncate(rang);
                }
            }
            Moment::Pris(message) => {
                if let Some(avant) = self.recus.iter_mut().rfind(|r| r.pris) {
                    avant.fin.get_or_insert(maintenant);
                }
                self.recus.push(recu(message, true, self.ouverts.len()));
            }
        }
    }

    /// Ceux du battement qui finit.
    pub fn prendre(&mut self) -> Vec<Recu> {
        self.ouverts.clear();
        std::mem::take(&mut self.recus)
    }
}

/// Ceux qui comptent de `debut` à `fin`, à la suite des travaux ; combien d'autres, et leur durée.
pub fn decrire(recus: &[Recu], debut: Instant, fin: Instant) -> String {
    let duree = |r: &Recu| r.fin.unwrap_or(fin).min(fin) - r.debut.max(debut);
    let mut dit = String::from(" ; messages : ");
    let (longs, courts): (Vec<&Recu>, Vec<&Recu>) = recus.iter().partition(|r| duree(r) >= COURT);
    for r in longs {
        dit += &"> ".repeat(r.dans);
        dit += &format!(
            "{} à « {} » (0x{:X}) {}{}, ",
            r.message.nom(),
            r.message.classe(),
            r.message.fenetre,
            if r.pris { "pris, au plus " } else { "" },
            texte_ms(duree(r))
        );
    }
    let total: Duration = (courts.iter())
        .filter(|r| r.dans == 0 && !r.pris)
        .map(|r| duree(r))
        .sum();
    dit + &format!("{} courts {}", courts.len(), texte_ms(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_messages_longs_se_disent_avec_ceux_qu_ils_contiennent() {
        let zero = Instant::now();
        let ms = |n| zero + Duration::from_millis(n);
        let message = |numero| Message { numero, fenetre: 0 };
        let mut messages = Messages::default();
        let suite = [
            (0, Moment::Pris(message(0x0113))),
            (20, Moment::Debut(message(0x001A))),
            (30, Moment::Debut(message(0x0046))),
            (90, Moment::Fin(message(0x0046))),
            (100, Moment::Fin(message(0x001A))),
            (101, Moment::Debut(message(0))),
            (103, Moment::Fin(message(0))),
            (103, Moment::Pris(message(0x000F))),
            // Sans début connu.
            (104, Moment::Fin(message(0x0005))),
        ];
        for (quand, moment) in suite {
            messages.noter(moment, ms(quand));
        }
        assert_eq!(
            decrire(&messages.prendre(), zero, ms(203)),
            " ; messages : WM_TIMER à « le fil » (0x0) pris, au plus 103,0 ms, WM_SETTINGCHANGE à « le fil » \
             (0x0) 80,0 ms, > WM_WINDOWPOSCHANGING à « le fil » (0x0) 60,0 ms, WM_PAINT à « le fil » (0x0) \
             pris, au plus 100,0 ms, 1 courts 2,0 ms"
        );
        assert!(messages.prendre().is_empty());
    }
}
