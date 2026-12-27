//! Des noms tirés au sort : ce qui entre dans une liste en ressort au même octet.

use essais_par_regles::prelude::*;

use super::NomDistant;
use super::noms::{a_saisir, depuis_la_liste, depuis_la_saisie, en_liste};
use crate::signes::trompeurs;

/// Des octets quelconques, et les morceaux qui gênent : `\`, caractères réservés, UTF-8 coupé.
fn nom() -> impl Strategy<Value = NomDistant> {
    let morceau = prop_oneof![
        any::<u8>().prop_map(|octet| vec![octet]),
        any::<char>().prop_map(|c| c.to_string().into_bytes()),
        (0xF000..=0xF100_u32).prop_map(|c| char::from_u32(c).unwrap().to_string().into_bytes()),
        Just(b"\\".to_vec()),
        Just("\u{202E}".as_bytes().to_vec()),
        Just("\u{200D}".as_bytes().to_vec()),
        Just("\u{1F468}".as_bytes().to_vec()),
        Just("\n".as_bytes().to_vec()),
        Just(vec![0xEF, 0x80]),
        Just(vec![0xED, 0xA0, 0x80]),
    ];
    vec(morceau, 1..12).prop_filter_map("pas un nom", |morceaux| {
        let mut octets = morceaux.concat();
        octets.retain(|octet| !matches!(octet, b'/' | 0));
        NomDistant::new(octets)
    })
}

proptest! {
    #![proptest_config(reglages(2000))]

    #[test]
    fn un_nom_revient_intact(nom in nom()) {
        let ecrit = en_liste(&nom);
        prop_assert!(!ecrit.as_encoded_bytes().contains(&b'\\'));
        let relu = depuis_la_liste(&ecrit);
        prop_assert_eq!(relu.as_ref().map(NomDistant::octets), Some(nom.octets()));
        prop_assert!(depuis_la_saisie(ecrit.to_str().unwrap()) == Some(nom));
    }

    /// Un champ de saisie montre un nom sans tromper, et le rend au même octet.
    #[test]
    fn un_champ_rend_le_nom_exact(nom in nom()) {
        let champ = a_saisir(&en_liste(&nom));
        prop_assert!(!trompeurs(&champ).any(|(_, trompe)| trompe));
        prop_assert!(depuis_la_saisie(&champ) == Some(nom));
    }

    #[test]
    fn deux_noms_restent_differents(a in nom(), b in nom()) {
        prop_assert_eq!(a == b, en_liste(&a) == en_liste(&b));
    }
}
