//! Ce que partagent les processus au service de l'aperçu, `recif.exe` relancé avec un argument à
//! lui : celui des PDF (R423) et celui de la vidéo (R437). L'exe les lance ; ici, on ne connaît
//! d'eux que deux tubes et de quoi les tuer.

#[cfg(feature = "garde-essais")]
pub mod essais;
pub(crate) mod incidents;
pub(crate) mod octets;

use std::io::{self, Read, Write};
use std::sync::Arc;

pub use incidents::Noter;

/// Un processus lancé : ses deux tubes, et de quoi le tuer. Lâché, il finit.
pub struct Processus {
    pub entree: Box<dyn Write + Send>,
    pub sortie: Box<dyn Read + Send>,
    pub controle: Arc<dyn Controle>,
}

pub trait Controle: Send + Sync {
    /// Son numéro pour Windows, auquel ses fenêtres se reconnaissent.
    fn numero(&self) -> u32;
    /// Le tue sans attendre sa fin.
    fn tuer(&self);
    fn fini(&self) -> bool;
    /// Son code de fin, qu'il peut mettre un instant à donner ; aucun s'il ne finit pas.
    fn code_de_fin(&self) -> Option<u32>;
    /// Sa mémoire privée, en octets, si elle se lit.
    fn memoire(&self) -> Option<u64>;
}

pub type Lancer = Box<dyn Fn() -> io::Result<Processus> + Send + Sync>;
