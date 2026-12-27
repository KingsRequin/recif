use super::*;

#[test]
fn des_blocs_et_des_echappements() {
    let texte = "\"Racine\"\r\n{\r\n\t\"chemin\"\t\t\"D:\\\\Jeux d'été\\\\Steam\"\r\n\t\"jeux\" { \"10\" \"5\" }\r\n}\r\n";
    let lu = analyser(texte).unwrap();
    // La casse d'une clé ne compte pas.
    let racine = lu.prendre("RACINE").unwrap();
    assert_eq!(racine.texte("Chemin"), Some(r"D:\Jeux d'été\Steam"));
    assert_eq!(racine.paires().len(), 2);
    // Un bloc n'est pas un texte, ni l'inverse.
    assert_eq!(racine.texte("jeux"), None);
    assert_eq!(racine.prendre("jeux").unwrap().texte("10"), Some("5"));
    assert_eq!(analyser("a b").unwrap().prendre("a"), None);
}

#[test]
fn des_commentaires_des_conditions_et_des_mots_nus() {
    let texte = "// un \"mot\" { \nracine // la suite\n{ cle valeur [$WIN32]\n \"q\" \"a \\\"b\\\"\\n\\tc\" \
                 \"url\" \"https://exemple.test\" [!$X360] vide \"\" }";
    let lu = analyser(texte).unwrap();
    let racine = lu.prendre("racine").unwrap();
    assert_eq!(racine.texte("cle"), Some("valeur"));
    assert_eq!(racine.texte("q"), Some("a \"b\"\n\tc"));
    assert_eq!(racine.texte("url"), Some("https://exemple.test"));
    assert_eq!(racine.texte("vide"), Some(""));
    assert_eq!(racine.paires().len(), 4);
}

#[test]
fn la_premiere_des_cles_repetees_l_emporte() {
    let lu = analyser("a 1 A 2").unwrap();
    assert_eq!(lu.texte("a"), Some("1"));
}

#[test]
fn un_fichier_mal_ferme_est_refuse() {
    for texte in [
        "a { b c",
        "a { b { c d }",
        "a \"b",
        "a \"b\\",
        "a }",
        "}",
        "{ a b }",
        "a { b }",
        "a",
        "a { b c } }",
        "a b [$WIN32",
    ] {
        assert_eq!(analyser(texte), None, "{texte}");
    }
    assert_eq!(analyser(" \n// rien\n"), Some(Bloc::default()));
}

#[test]
fn la_profondeur_est_bornee() {
    let niveaux = |n: usize| format!("{}{}", "a{".repeat(n), "}".repeat(n));
    assert!(analyser(&niveaux(PROFONDEUR_MAX)).is_some());
    assert_eq!(analyser(&niveaux(PROFONDEUR_MAX + 1)), None);
    // Autant qu'un fichier peut en contenir : ni pile débordée, ni lenteur.
    assert_eq!(analyser(&"a{".repeat(500_000)), None);
}
