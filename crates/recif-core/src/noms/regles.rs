//! Des copies faites l'une après l'autre dans un même dossier, de noms tirés au sort : aucun nom déjà
//! pris, aucun que Windows refuserait.

use essais_par_regles::prelude::*;

use super::*;

/// Des noms que Windows accepte, d'une à 255 unités : des points et des espaces où ils comptent, des
/// émojis (deux unités) où une coupe tomberait mal, une moitié de paire isolée.
fn nom() -> impl Strategy<Value = OsString> {
    let morceau = prop_oneof![
        6 => "[a-c]".prop_map(|s| s.encode_utf16().collect::<Vec<u16>>()),
        2 => Just(vec![u16::from(b'.')]),
        2 => Just(vec![u16::from(b' ')]),
        1 => Just("É".encode_utf16().collect()),
        2 => Just("😀".encode_utf16().collect()),
        1 => Just(" - Copie".encode_utf16().collect()),
        1 => Just(vec![0xD800]),
    ];
    let morceaux = prop_oneof![
        vec(morceau.clone(), 1..12),
        vec(morceau, 1..12).prop_flat_map(|debut| {
            // Un long nom : le même, son début répété.
            (1..=255_usize).prop_map(move |fin| {
                let lettres = std::iter::repeat_n(vec![u16::from(b'x')], fin);
                lettres.chain(debut.iter().cloned()).collect()
            })
        }),
    ];
    morceaux.prop_map(|morceaux| permis(&morceaux.concat()))
}

/// Le nom permis le plus proche : aucun tirage n'est rejeté, proptest n'en souffre que 65 536 en tout.
fn permis(unites: &[u16]) -> OsString {
    let mut unites = debut_entier(unites, LONGUEUR_MAX - 1).to_vec();
    // Un nom ne finit ni par un point, ni par une espace.
    if matches!(unites.last(), Some(&u) if u == u16::from(b'.') || u == u16::from(b' ')) {
        unites.push(u16::from(b'a'));
    }
    let nom = OsString::from_wide(&unites);
    assert_eq!(verifier_nom(&nom.to_string_lossy()), Ok(()));
    nom
}

/// Combien de caractères de ce nom n'ont que leur moitié.
fn moities(nom: &OsStr) -> usize {
    char::decode_utf16(nom.encode_wide())
        .filter(Result::is_err)
        .count()
}

proptest! {
    #![proptest_config(reglages(1000))]

    #[test]
    fn une_copie_a_un_nom_libre_que_windows_accepte(
        nom in nom(),
        est_dossier: bool,
        majuscules: bool,
        copies in 1..6_usize,
    ) {
        let mut dossier = vec![nom.clone()];
        for _ in 0..copies {
            let pris = |n: &OsStr| dossier.iter().any(|d| meme_nom(d, n));
            let copie = nom_de_copie(&nom, est_dossier, pris);
            prop_assert!(!pris(&copie), "{copie:?} est déjà pris");
            prop_assert_eq!(verifier_nom(&copie.to_string_lossy()), Ok(()), "{:?}", copie);
            prop_assert!(moities(&copie) <= moities(&nom), "un caractère coupé : {:?}", copie);
            // Le même nom écrit autrement est pris aussi.
            dossier.push(if majuscules { copie.to_ascii_uppercase() } else { copie });
        }
    }
}
