//! Un autre fil, qui lit les appels en cours de celui de l'interface quand il ne bat plus.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use recif_sys::veille::Fil;

/// Sans battement depuis tout ce temps, ses appels se lisent, puis à cette cadence.
const CADENCE: Duration = Duration::from_millis(20);
/// Les appels dits d'une pile, les plus récents d'abord.
const APPELS: usize = 24;
/// Les piles dites d'un arrêt.
const PILES: usize = 6;

struct Etat {
    battement: Instant,
    /// Les piles lues depuis, et combien de fois de suite chacune.
    piles: Vec<(Vec<String>, usize)>,
    fini: bool,
}

pub struct Guetteur {
    partage: Arc<(Mutex<Etat>, Condvar)>,
}

fn prendre(etat: &Mutex<Etat>) -> MutexGuard<'_, Etat> {
    etat.lock().unwrap_or_else(|e| e.into_inner())
}

impl Guetteur {
    /// Commence à guetter le fil appelant, jusqu'à ce que le guetteur soit lâché.
    pub fn commencer() -> Result<Self, Box<dyn std::error::Error>> {
        let fil = Fil::courant()?;
        let partage = Arc::new((
            Mutex::new(Etat {
                battement: Instant::now(),
                piles: Vec::new(),
                fini: false,
            }),
            Condvar::new(),
        ));
        let sien = Arc::clone(&partage);
        std::thread::Builder::new()
            .name("guetteur".into())
            .spawn(move || guetter(&fil, &sien))?;
        Ok(Self { partage })
    }

    /// Le fil guetté bat : rend les piles lues depuis le battement d'avant.
    pub fn battre(&self) -> Vec<(Vec<String>, usize)> {
        let mut etat = prendre(&self.partage.0);
        etat.battement = Instant::now();
        std::mem::take(&mut etat.piles)
    }
}

impl Drop for Guetteur {
    fn drop(&mut self) {
        prendre(&self.partage.0).fini = true;
        self.partage.1.notify_one();
    }
}

fn guetter(fil: &Fil, (etat, reveil): &(Mutex<Etat>, Condvar)) {
    loop {
        let garde = prendre(etat);
        let attente = reveil.wait_timeout_while(garde, CADENCE, |e| !e.fini);
        let garde = attente.unwrap_or_else(|e| e.into_inner()).0;
        if garde.fini {
            return;
        }
        let battement = garde.battement;
        if battement.elapsed() < CADENCE {
            continue;
        }
        // Le verrou est rendu : le fil guetté l'attendrait, suspendu, sans jamais repartir.
        drop(garde);
        let pile = fil.pile();
        let mut garde = prendre(etat);
        if garde.battement == battement {
            ranger(&mut garde.piles, pile);
        }
    }
}

fn ranger(piles: &mut Vec<(Vec<String>, usize)>, pile: Vec<String>) {
    match piles.last_mut() {
        Some((derniere, fois)) if *derniere == pile => *fois += 1,
        _ => piles.push((pile, 1)),
    }
}

/// À la suite des messages : les piles les plus vues, dans l'ordre où elles sont venues.
pub fn decrire(piles: &[(Vec<String>, usize)]) -> String {
    let mut rangs: Vec<usize> = (0..piles.len()).collect();
    rangs.sort_by_key(|&rang| std::cmp::Reverse(piles[rang].1));
    rangs.truncate(PILES);
    rangs.sort_unstable();
    let mut dit = String::new();
    for rang in rangs {
        let (pile, fois) = &piles[rang];
        let appels = &pile[..pile.len().min(APPELS)];
        dit += &format!("\n    appels vus {fois} fois : {}", appels.join(" < "));
    }
    let tues = piles.len().saturating_sub(PILES);
    if tues > 0 {
        dit += &format!("\n    et {tues} autres piles");
    }
    dit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_piles_les_plus_vues_se_disent_dans_leur_ordre() {
        let mut piles = Vec::new();
        for nom in ["a", "b", "b", "c", "d", "e", "f", "g", "g"] {
            ranger(&mut piles, vec![nom.to_owned(), "main".to_owned()]);
        }
        let dit = decrire(&piles);
        assert!(dit.contains("vus 2 fois : b < main"), "{dit}");
        assert!(dit.contains("vus 2 fois : g < main"), "{dit}");
        assert!(dit.find("b < main") < dit.find("g < main"));
        assert!(dit.ends_with("et 1 autres piles"), "{dit}");
        assert_eq!(decrire(&[]), "");
    }

    #[test]
    fn un_fil_qui_ne_bat_plus_laisse_ses_appels() {
        let guetteur = Guetteur::commencer().unwrap();
        // Ses appels se lisent pendant cette attente, quand le guetteur le peut.
        loop {
            std::thread::sleep(CADENCE);
            if !prendre(&guetteur.partage.0).piles.is_empty() {
                break;
            }
        }
        let piles = guetteur.battre();
        assert!(!piles[0].0.is_empty());
    }
}
