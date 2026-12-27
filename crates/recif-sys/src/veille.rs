//! Ce que fait un fil qui a des fenêtres, vu de Windows, pour les essais : les messages qu'il traite
//! ([`ecouter`]) et ses appels en cours, lus depuis un autre fil ([`Fil::pile`]).

mod messages;
mod pile;

pub use messages::{Ecoute, Message, Moment, ecouter};
pub use pile::Fil;
