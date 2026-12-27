//! Tout ce que Récif écrit dans Windows : une liste fermée de clés de l'utilisateur, sauvegardées avant, et
//! rendues comme elles étaient ; et les choix de la page de réglages qui valent hors de lui ([`reglages`]). Les clés visent la porte (`recif-porte.exe`), jamais `recif.exe`, qu'une
//! installation renomme (R1402).

pub mod assistants;
pub mod choix;
pub mod cles;
pub mod clic_droit;
#[cfg(any(test, feature = "garde-essais"))]
pub mod essais;
pub mod explorateur;
#[cfg(any(test, feature = "garde-essais"))]
pub mod faux;
mod fichiers;
pub mod installation;
pub mod lieu;
pub mod paquets;
pub mod pose;
pub mod registre;
pub mod reglages;
mod sauvegarde;

/// Vrai dans un essai, l'exe de la porte que `cargo test` lance compris : rien ne s'ouvre, rien ne s'écrit dans les
/// clés de Windows.
pub const EN_ESSAI: bool = cfg!(any(test, feature = "garde-essais"));
