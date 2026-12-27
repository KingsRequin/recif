//! Ce que les essais de l'exe prennent à la place d'un vrai processus.

use std::io::{self, PipeReader, PipeWriter};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::{Controle, Processus};

/// Un processus pour les essais : un fil de celui-ci, qui fait `servir` derrière de vrais tubes.
pub fn en_fil<R: Send + 'static>(
    servir: impl FnOnce(PipeReader, PipeWriter) -> R + Send + 'static,
) -> io::Result<Processus> {
    #[derive(Default)]
    struct EnFil(AtomicBool);

    impl Controle for EnFil {
        fn numero(&self) -> u32 {
            std::process::id()
        }

        fn tuer(&self) {
            self.0.store(true, Ordering::SeqCst);
        }

        fn fini(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }

        fn code_de_fin(&self) -> Option<u32> {
            None
        }

        fn memoire(&self) -> Option<u64> {
            None
        }
    }

    let (demandes, entree) = io::pipe()?;
    let (sortie, reponses) = io::pipe()?;
    thread::spawn(move || servir(demandes, reponses));
    Ok(Processus {
        entree: Box::new(entree),
        sortie: Box::new(sortie),
        controle: Arc::new(EnFil::default()),
    })
}
