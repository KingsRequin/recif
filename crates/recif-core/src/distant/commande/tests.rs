use essais_par_regles::prelude::*;

use super::*;

/// Un petit shell : les mots d'une ligne, ou `None` si un signe hors des apostrophes y veut dire autre chose que lui-même.
pub(super) fn mots(ligne: &[u8]) -> Option<Vec<Vec<u8>>> {
    let (mut mots, mut mot) = (Vec::new(), None::<Vec<u8>>);
    let mut octets = ligne.iter().copied();
    while let Some(octet) = octets.next() {
        match octet {
            b' ' => mots.extend(mot.take()),
            b'\'' => {
                let mot = mot.get_or_insert_default();
                loop {
                    match octets.next()? {
                        b'\'' => break,
                        octet => mot.push(octet),
                    }
                }
            }
            // Un retour à la ligne échappé disparaîtrait.
            b'\\' => match octets.next()? {
                b'\n' => return None,
                octet => mot.get_or_insert_default().push(octet),
            },
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' => {
                mot.get_or_insert_default().push(octet);
            }
            _ => return None,
        }
    }
    mots.extend(mot);
    Some(mots)
}

fn chemin(octets: impl AsRef<[u8]>) -> CheminDistant {
    CheminDistant::new(octets).unwrap()
}

#[test]
fn le_petit_shell_voit_les_fautes() {
    let lus = |ligne: &str| mots(ligne.as_bytes());
    assert_eq!(
        lus(r"'a b'\''c' d"),
        Some(vec![b"a b'c".to_vec(), b"d".to_vec()])
    );
    for faute in [
        "'a", "a;b", "$(a)", "a\nb", "`a`", "a>b", "~", "a\\\nb", "*",
    ] {
        assert_eq!(lus(faute), None, "{faute}");
    }
}

#[test]
fn chaque_commande_au_signe_pres() {
    let (a, b) = (&chemin("/d/a b"), &chemin("/d/l'été"));
    for (commande, attendue) in [
        (
            Commande::Renommer { de: a, vers: b },
            r"ulimit -f 0 && '/system/bin/mv' '-nT' '--' '/d/a b' '/d/l'\''été'",
        ),
        (
            Commande::Remplacer { de: a, vers: b },
            r"ulimit -f 0 && '/system/bin/mv' '-fT' '--' '/d/a b' '/d/l'\''été'",
        ),
        (Commande::Effacer(a), "'/system/bin/rm' '-f' '--' '/d/a b'"),
        (
            Commande::EffacerTous(&[a, b]),
            r"'/system/bin/rm' '-f' '--' '/d/a b' '/d/l'\''été'",
        ),
        (
            Commande::Suite(&[Commande::Renommer { de: a, vers: b }, Commande::Effacer(a)]),
            r"ulimit -f 0 && '/system/bin/mv' '-nT' '--' '/d/a b' '/d/l'\''été'; echo $?; '/system/bin/rm' '-f' '--' '/d/a b'; echo $?",
        ),
        (
            Commande::EffacerDossier(a),
            "'/system/bin/rmdir' '--' '/d/a b'",
        ),
        (
            Commande::CreerDossier(a),
            "'/system/bin/mkdir' '-m' '755' '--' '/d/a b'",
        ),
        (
            Commande::Droits(0o100_640, a),
            "'/system/bin/chmod' '--' '640' '/d/a b'",
        ),
        (
            Commande::CheminReel(a),
            "'/system/bin/readlink' '-n' '-f' '--' '/d/a b'",
        ),
        (
            Commande::Cible(a),
            "'/system/bin/readlink' '-n' '--' '/d/a b'",
        ),
    ] {
        assert_eq!(String::from_utf8(commande.ligne()).unwrap(), attendue);
        assert!(!format!("{commande:?}").contains("a b"));
    }
}

#[test]
fn un_nom_piege_reste_un_nom() {
    for nom in [
        "'; rm -rf / #",
        "$(reboot)",
        "`reboot`",
        "a\nreboot\n",
        "\\",
        "\\'",
        "''",
        "-rf",
        "*",
        "a\u{202E}b",
    ] {
        let piege = chemin(format!("/d/{nom}"));
        let lus = mots(&Commande::Effacer(&piege).ligne()).expect("une ligne sûre");
        let attendus = ["/system/bin/rm", "-f", "--"].map(|m| m.as_bytes().to_vec());
        assert_eq!(lus[..3], attendus);
        assert_eq!(lus[3..], [piege.octets().to_vec()]);
    }
}

proptest! {
    #![proptest_config(reglages(2000))]

    /// N'importe quels octets, les signes du shell plus souvent qu'à leur tour.
    #[test]
    fn citer_rend_le_meme_octet(
        octets in prop::collection::vec(
            prop_oneof![prop::sample::select(b"'\\\"$`;&|<>*?~#!(){}[]\n\r\t -=".to_vec()), 1..=255_u8],
            0..40,
        ),
        autres in prop::collection::vec(1..=255_u8, 0..10),
    ) {
        let ligne = [citer(&octets), citer(&autres)].join(&b' ');
        prop_assert_eq!(mots(&ligne), Some(vec![octets, autres]));
    }

    #[test]
    fn deux_chemins_quelconques_restent_deux_mots(
        a in "/[^/\\x00]{1,20}",
        b in "/[^/\\x00]{1,20}",
    ) {
        if let (Some(a), Some(b)) = (CheminDistant::new(&a), CheminDistant::new(&b)) {
            let ligne = Commande::Renommer { de: &a, vers: &b }.ligne();
            let lus = mots(ligne.strip_prefix(SANS_ECRIRE).unwrap()).unwrap();
            prop_assert_eq!(&lus[3..], [a.octets().to_vec(), b.octets().to_vec()]);
        }
    }
}
