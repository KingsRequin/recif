//! Les règles de l'ordre des noms, sur des noms tirés au hasard.

use essais_par_regles::prelude::*;

use super::*;

const SIGNES: &str = "/\\ -'!#$%&(),.;@[]^_`{|}~+=€…😀🎵";
const LETTRES: &str = "aAbzZéÉœßøがñกै";

fn parmi(caracteres: &str) -> impl Strategy<Value = char> + use<> {
    prop::sample::select(caracteres.chars().collect::<Vec<_>>())
}

/// Un nom court : les mêmes caractères y reviennent souvent, et deux noms se ressemblent.
fn nom() -> impl Strategy<Value = String> {
    let caractere = prop_oneof![
        3 => parmi(SIGNES),
        3 => parmi("00129"),
        3 => parmi(LETTRES),
        // Un accent combinant, comme dans un nom venu d'un Mac.
        1 => Just('\u{301}'),
    ];
    vec(caractere, 0..7).prop_map(String::from_iter)
}

proptest! {
    #![proptest_config(reglages(4096))]

    #[test]
    fn l_ordre_des_noms_est_total(a in nom(), b in nom(), c in nom()) {
        let ordre = comparer_naturel(&a, &b);
        prop_assert_eq!(comparer_naturel(&b, &a), ordre.reverse());
        prop_assert_eq!(ordre == Ordering::Equal, a == b);
        let mut noms = [a, b, c];
        noms.sort_by(|a, b| comparer_naturel(a, b));
        let [a, b, c] = &noms;
        prop_assert_ne!(comparer_naturel(a, b), Ordering::Greater);
        prop_assert_ne!(comparer_naturel(b, c), Ordering::Greater);
        prop_assert_ne!(comparer_naturel(a, c), Ordering::Greater);
    }

    /// Même quand les deux noms commencent pareil, au milieu d'un nombre ou d'un accent compris.
    #[test]
    fn les_cles_rangent_comme_les_noms(debut in nom(), a in nom(), b in nom()) {
        let (a, b) = (format!("{debut}{a}"), format!("{debut}{b}"));
        let cle = |nom: &str| CleNaturelle::new(Cow::Owned(nom.to_owned()));
        prop_assert_eq!(comparer_cles(&cle(&a), &cle(&b)), comparer_naturel(&a, &b));
    }

    /// À la même place : la fin du nom, un signe, un nombre, une lettre.
    #[test]
    fn a_chaque_place_les_signes_puis_les_nombres_puis_les_lettres(
        debut in nom(),
        signe in parmi(SIGNES),
        chiffre in parmi("0129"),
        lettre in parmi(LETTRES),
        suites in [nom(), nom(), nom()],
    ) {
        // Un chiffre qui en suit un autre allonge son nombre : ce n'est plus la même place.
        let debut = format!("{debut}x");
        let [s, n, l] = suites;
        let rangs = [
            debut.clone(),
            format!("{debut}{signe}{s}"),
            format!("{debut}{chiffre}{n}"),
            format!("{debut}{lettre}{l}"),
        ];
        for paire in rangs.windows(2) {
            prop_assert_eq!(comparer_naturel(&paire[0], &paire[1]), Ordering::Less, "{:?}", paire);
        }
    }
}
