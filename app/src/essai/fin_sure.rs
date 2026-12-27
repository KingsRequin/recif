//! La fin d'un essai qui écoute le clavier : elle vient même si l'interface qu'il surveille ne rend plus jamais la main.
//! Un fil à part l'attend ; il ne passe ni par la boucle de l'interface, ni par rien que celle-ci puisse tenir.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::ouvriers::lancer;

/// Le temps laissé à la dernière ligne du journal, dont le fil est peut-être figé lui aussi.
const DERNIERE_LIGNE: Duration = Duration::from_secs(1);

/// La fin armée. La lâcher ne la retient pas : seul [`Self::desarmer`] le fait.
pub struct FinSure(Arc<AtomicBool>);

impl FinSure {
    /// L'écoute est retirée : le processus peut vivre plus longtemps.
    pub fn desarmer(self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Au bout de `duree`, `dire`, puis `finir`, que `dire` ait fini ou non. À appeler avant de poser l'écoute ; en erreur,
/// ne pas la poser.
pub fn armer(
    duree: Duration,
    dire: impl FnOnce() + Send + 'static,
    finir: impl FnOnce() + Send + 'static,
) -> io::Result<FinSure> {
    armer_apres(move || thread::sleep(duree), dire, finir)
}

fn armer_apres(
    attendre: impl FnOnce() + Send + 'static,
    dire: impl FnOnce() + Send + 'static,
    finir: impl FnOnce() + Send + 'static,
) -> io::Result<FinSure> {
    let desarmee = Arc::<AtomicBool>::default();
    let du_fil = Arc::clone(&desarmee);
    lancer("recif-essai-fin", move || {
        attendre();
        if du_fil.load(Ordering::Relaxed) {
            return;
        }
        let (fait, attente) = mpsc::channel::<()>();
        // Sans ce fil, l'attente finit aussitôt.
        let _ = lancer("recif-essai-dit", move || {
            let _fait = fait;
            dire();
        });
        let _ = attente.recv_timeout(DERNIERE_LIGNE);
        finir();
    })?;
    Ok(FinSure(desarmee))
}

#[cfg(test)]
mod tests {
    use super::*;

    const COURTE: Duration = Duration::from_millis(50);
    /// Ne passe que si la fin ne vient pas.
    const JAMAIS: Duration = Duration::from_secs(20);

    /// L'interface est ce fil : il attend, et sa boucle ne tourne pas.
    #[test]
    fn la_fin_vient_meme_si_l_interface_ne_rend_jamais_la_main() {
        let (envoi, recus) = mpsc::channel();
        let dit = envoi.clone();
        armer(
            COURTE,
            move || dit.send("ligne").unwrap(),
            move || envoi.send("fin").unwrap(),
        )
        .unwrap();
        assert_eq!(recus.recv_timeout(JAMAIS), Ok("ligne"));
        assert_eq!(recus.recv_timeout(JAMAIS), Ok("fin"));
    }

    /// Le bilan reste à l'écran aussi longtemps que l'utilisateur le lit.
    #[test]
    fn desarmee_elle_ne_vient_pas() {
        let (envoi, recus) = mpsc::channel();
        let (ouvrir, porte) = mpsc::channel::<()>();
        let attendre = move || {
            let _ = porte.recv();
        };
        let dit = envoi.clone();
        let fin = armer_apres(
            attendre,
            move || dit.send("ligne").unwrap(),
            move || envoi.send("fin").unwrap(),
        );
        fin.unwrap().desarmer();
        drop(ouvrir);
        // Le fil a fini sans rien envoyer.
        assert_eq!(
            recus.recv_timeout(JAMAIS),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn un_journal_fige_ne_retient_pas_la_fin() {
        let (envoi, recus) = mpsc::channel();
        let (_tenu, fige) = mpsc::channel::<()>();
        armer(
            COURTE,
            move || {
                let _ = fige.recv();
            },
            move || envoi.send("fin").unwrap(),
        )
        .unwrap();
        assert_eq!(recus.recv_timeout(JAMAIS), Ok("fin"));
    }
}
