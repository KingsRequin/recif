use super::*;

#[test]
fn lettres_au_dela_du_francais() {
    assert!(egaux_sans_casse_ni_accents("Ÿ", "y"));
    assert!(egaux_sans_casse_ni_accents("Straße", "STRASSE"));
    assert!(egaux_sans_casse_ni_accents("Ørsted", "orsted"));
    assert!(egaux_sans_casse_ni_accents("Łódź", "lodz"));
    assert!(egaux_sans_casse_ni_accents("Đakovo", "dakovo"));
    assert!(egaux_sans_casse_ni_accents("Ångström", "angstrom"));
    assert!(egaux_sans_casse_ni_accents("İstanbul", "istanbul"));
    assert_eq!(replie("ŒUVRE Æ ß"), "oeuvre ae ss");
}

#[test]
fn seules_les_diacritiques_tombent() {
    // Le dakuten de « が » est une marque combinante, mais il change la lettre.
    assert!(!egaux_sans_casse_ni_accents("が", "か"));
    assert!(!egaux_sans_casse_ni_accents("ガイド", "カイド"));
    // Voyelles écrites par des marques : devanagari (ि, espaçante), thaï (ั), hébreu (ָ).
    assert!(!egaux_sans_casse_ni_accents("कि", "क"));
    assert!(!egaux_sans_casse_ni_accents("กั", "ก"));
    assert!(!egaux_sans_casse_ni_accents("שָׁ", "ש"));
    assert_eq!(replie("किताब"), "किताब");
    // Les accents latins tombent toujours, cédille, tilde et diacritiques étendues comprises.
    assert!(egaux_sans_casse_ni_accents("Ça", "ca"));
    assert!(egaux_sans_casse_ni_accents("Ñandú", "nandu"));
    assert!(egaux_sans_casse_ni_accents("Ẫ", "a"));
    // Une marque des blocs étendus (U+1DC0–1DFF, U+20D0–20FF, U+FE20–FE2F) aussi.
    assert!(egaux_sans_casse_ni_accents(
        "a\u{1DC4}b\u{20D7}c\u{FE20}",
        "abc"
    ));
}

#[test]
fn un_nom_decompose_venu_d_un_mac_vaut_le_meme_compose() {
    // « été » en NFD : chaque « e » suivi de l'accent aigu combinant.
    let decompose = "e\u{301}te\u{301}";
    assert_ne!(decompose, "été");
    assert!(egaux_sans_casse_ni_accents(decompose, "été"));
    assert!(egaux_sans_casse_ni_accents(decompose, "ETE"));
    assert_eq!(replie(decompose), "ete");
}

#[test]
fn casse_et_accents_ignores() {
    assert!(egaux_sans_casse_ni_accents("PROJETS", "Projets"));
    assert!(egaux_sans_casse_ni_accents("Systeme", "Système"));
    assert!(egaux_sans_casse_ni_accents("DONNÉES", "données"));
    assert!(!egaux_sans_casse_ni_accents("Jeux", "Jeu"));
    assert!(!egaux_sans_casse_ni_accents("", "a"));
}
