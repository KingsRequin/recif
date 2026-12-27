//! La rafale de la fenêtre d'essai (`--rafale`) : la sélection descend toutes les 30 ms, comme avec
//! une flèche tenue, sans clavier, ou à la cadence de `--cadence`, pour laisser chaque fichier se
//! montrer (`outils/mesurer-apercu.ps1`) ; puis le journal dit ce qu'elle a coûté au fil de l'interface.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_sys::systeme::temps_du_fil;
use slint::{Timer, TimerMode};

use super::texte_ms;
use crate::{journal, liaison};

/// La cadence d'une flèche tenue, au plus vite que Windows la répète.
pub const CADENCE: Duration = Duration::from_millis(30);
/// Laissé à la fenêtre pour montrer son dossier et le premier élément choisi.
const REPIT: Duration = Duration::from_secs(2);

/// Combien d'éléments descendre, et à quelle cadence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rafale {
    pub nombre: u32,
    pub cadence: Duration,
}

/// Fait descendre la sélection de la fenêtre `numero`.
pub fn lancer(numero: u64, rafale: Rafale) {
    Timer::single_shot(REPIT, move || descendre(numero, rafale));
}

fn descendre(numero: u64, Rafale { nombre, cadence }: Rafale) {
    let debut = Instant::now();
    let fil = temps_du_fil();
    let appels = RefCell::new(Vec::new());
    let (dernier, ecart) = (Cell::new(debut), Cell::new(Duration::ZERO));
    let minuteur = Rc::new(Timer::default());
    let arret = Rc::clone(&minuteur);
    minuteur.start(TimerMode::Repeated, cadence, move || {
        let t = Instant::now();
        ecart.set(ecart.get().max(t - dernier.replace(t)));
        let mut appels = appels.borrow_mut();
        if appels.len() < nombre as usize {
            liaison::descendre(numero);
            appels.push(t.elapsed());
            return;
        }
        arret.stop();
        let fil = temps_du_fil().zip(fil).map(|(apres, avant)| apres - avant);
        journal::info(format_args!(
            "ESSAI rafale : {nombre} changements en {} ; par changement, {} dans l'appel ({} au \
             plus), {} de processeur pour tout le fil de l'interface ; {} au plus entre deux",
            texte_ms(debut.elapsed()),
            texte_ms(appels.iter().sum::<Duration>() / nombre),
            texte_ms(appels.iter().max().copied().unwrap_or_default()),
            fil.map_or_else(|| "?".to_owned(), |fil| texte_ms(fil / nombre)),
            texte_ms(ecart.get()),
        ));
    });
}
