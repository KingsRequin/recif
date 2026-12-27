//! Les réglages communs des essais par règles : proptest tire des suites de gestes, et réduit celle qui
//! enfreint une règle à la plus courte.
//!
//! La suite ordinaire tire toujours les mêmes, d'une graine fixe : son résultat ne change pas d'une fois
//! sur l'autre. `just chercher` en tire de neuves (`scripts/chercher.ps1`), par deux variables :
//! `RECIF_REGLES_GRAINE`, la graine, et `RECIF_REGLES_FOIS`, par combien multiplier le nombre de tirages.

use proptest::test_runner::{Config, RngSeed};

/// Ce qu'un module d'essais par règles emploie.
pub mod prelude {
    pub use proptest;
    pub use proptest::collection::vec;
    pub use proptest::prelude::*;

    pub use crate::reglages;
}

/// Celle de la suite ordinaire.
const GRAINE: u64 = 20_261_223;

/// Une variable d'environnement qui est un nombre ; mal écrite, elle fait échouer l'essai plutôt que de
/// chercher autre chose que ce qu'on demande.
fn nombre(variable: &str) -> Option<u64> {
    let texte = std::env::var(variable).ok()?;
    let nombre = texte.parse();
    Some(nombre.unwrap_or_else(|_| panic!("{variable} n'est pas un nombre : {texte:?}")))
}

/// `tirages` suites dans la suite ordinaire.
pub fn reglages(tirages: u32) -> Config {
    let fois = nombre("RECIF_REGLES_FOIS").unwrap_or(1);
    let tirages = u64::from(tirages).saturating_mul(fois);
    Config {
        cases: u32::try_from(tirages).unwrap_or(u32::MAX),
        rng_seed: RngSeed::Fixed(nombre("RECIF_REGLES_GRAINE").unwrap_or(GRAINE)),
        // Rien ne s'écrit dans le dépôt : l'exemple réduit et la graine disent tout.
        failure_persistence: None,
        // Quatre fois le nombre de tirages, par défaut : trop peu pour réduire quand il y en a peu.
        max_shrink_iters: 20_000,
        ..Config::default()
    }
}
