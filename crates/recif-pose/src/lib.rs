//! Récif se remplace lui-même : vérifier ce qu'on télécharge ([`manifeste`]), le préparer ([`source`]), attendre le bon
//! moment ([`attente`]), échanger ([`veilleur`]), et finir ou défaire ce qu'une coupure a laissé ([`reprise`]).
//! `scripts/install.ps1` passe par le même échange.
//!
//! Ce qui tient tout : `recif.exe` ne change que par un seul appel de Windows ([`disque::prendre_la_place`]), d'un fichier
//! entier à un autre. Tout le reste s'ajoute à côté. Où que cela s'arrête, `recif.exe` est la version d'avant ou la neuve.
//!
//! Rien ici ne dit un chemin : ce que les étapes annoncent va au journal tel quel.

pub mod attente;
pub mod cles;
#[cfg(any(test, feature = "garde-essais"))]
pub mod coupure;
pub mod disque;
pub mod epreuve;
pub mod lieux;
pub mod manifeste;
pub mod monde;
mod processus;
pub mod relecture;
pub mod reprise;
pub mod source;
pub mod veilleur;
mod verrou;

pub use attente::{Attente, Situation, peut_se_faire};
pub use cles::{Cle, PUBLIE};
pub use lieux::{Etats, Lieux};
pub use manifeste::{Fichier, Manifeste, Refus, Version, lire};
pub use reprise::{Reprise, reprendre};
pub use source::{Offre, Panne, Prete, Source, preparer};
pub use veilleur::{Etape, Issue, Monde, poser, revenir};

/// Vrai dans un essai, le petit Récif et l'exe de Récif que `cargo test` lance compris.
pub const EN_ESSAI: bool = cfg!(any(test, feature = "garde-essais"));

#[cfg(test)]
mod essais;
