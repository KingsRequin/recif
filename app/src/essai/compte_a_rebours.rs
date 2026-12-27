//! Ce que l'utilisateur voit d'un essai qui lui demande des gestes : le temps qui reste, sur une petite ligne qui ne
//! prend jamais le premier plan.

use std::cell::RefCell;
use std::io;
use std::time::{Duration, Instant};

use recif_sys::affichette::Affichette;
use recif_sys::place;
use slint::{Timer, TimerMode};

thread_local! {
    static COMPTE: RefCell<Option<(Affichette, Timer)>> = const { RefCell::new(None) };
}

/// Sur l'écran de la souris, jusqu'à [`retirer`].
pub fn montrer(duree: Duration) -> io::Result<()> {
    let ecran = place::ecran_courant().ok_or_else(|| io::Error::other("aucun écran"))?;
    let fin = Instant::now() + duree;
    let affichette = Affichette::montrer(&ecran, &texte(duree))?;
    let chaque_seconde = Timer::default();
    chaque_seconde.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let reste = fin.saturating_duration_since(Instant::now());
        COMPTE.with_borrow(|compte| {
            if let Some((affichette, _)) = compte {
                affichette.dire(&texte(reste));
            }
        });
    });
    COMPTE.set(Some((affichette, chaque_seconde)));
    Ok(())
}

pub fn retirer() {
    COMPTE.take();
}

fn texte(reste: Duration) -> String {
    let secondes = reste.as_millis().div_ceil(1000);
    format!("Essai de Win+E en cours : il reste {secondes} s")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_seconde_entamee_compte() {
        let dit = |ms| texte(Duration::from_millis(ms));
        assert_eq!(dit(60_000), "Essai de Win+E en cours : il reste 60 s");
        assert_eq!(dit(41_020), "Essai de Win+E en cours : il reste 42 s");
        assert_eq!(dit(0), "Essai de Win+E en cours : il reste 0 s");
    }
}
