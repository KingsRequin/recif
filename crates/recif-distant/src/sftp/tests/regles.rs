//! Un serveur qui dit n'importe quoi : une panne au pire.

use std::sync::LazyLock;

use essais_par_regles::prelude::*;

use super::{deja_dit, session, tout_demander, un_peu_de_tout};

/// Ce qu'a envoyé un vrai échange.
static ENVOYE: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let serveur = un_peu_de_tout();
    tout_demander(&mut session(&serveur));
    serveur.etat().envoye.clone()
});

proptest! {
    #![proptest_config(reglages(400))]

    #[test]
    fn des_octets_abimes_ne_paniquent_pas(
        abimes in vec((any::<proptest::sample::Index>(), any::<u8>()), 1..4),
    ) {
        let mut octets = ENVOYE.clone();
        for (place, octet) in abimes {
            let place = place.index(octets.len());
            octets[place] = octet;
        }
        if let Ok(mut s) = deja_dit(&octets) {
            let j = super::jeton();
            use crate::Lointain;
            let _ = s.depart(&j);
            let _ = super::lister(&mut s, "/srv");
            let _ = super::lire(&mut s, "/srv/vers-a", None);
            let _ = s.etat(&super::chemin("/srv/a.txt"), &j);
        }
    }
}
