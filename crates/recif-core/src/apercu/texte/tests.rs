use super::*;

fn lu(texte: &str, encodage: Encodage) -> Option<(String, Encodage)> {
    Some((texte.to_owned(), encodage))
}

fn lignes(texte: &str) -> Vec<String> {
    borner(texte, true).lignes
}

#[test]
fn utf8_avec_et_sans_bom() {
    assert_eq!(decoder("réc".as_bytes()), lu("réc", Encodage::Utf8));
    assert_eq!(
        decoder("\u{FEFF}réc".as_bytes()),
        lu("réc", Encodage::Utf8),
        "le BOM ne se montre pas"
    );
}

#[test]
fn utf16_avec_bom() {
    let petit = [0xFF, 0xFE, b'r', 0, 0xE9, 0, b'c', 0];
    let grand = [0xFE, 0xFF, 0, b'r', 0, 0xE9, 0, b'c'];
    assert_eq!(decoder(&petit), lu("réc", Encodage::Utf16));
    assert_eq!(decoder(&grand), lu("réc", Encodage::Utf16));
    // Coupé au milieu d'une unité (2 Mo lus) : le reste se lit.
    assert_eq!(decoder(&petit[..7]), lu("ré", Encodage::Utf16));
}

#[test]
fn windows_1252_par_defaut() {
    assert_eq!(decoder(&[0xE9, 0x80]), lu("é€", Encodage::Windows1252));
}

#[test]
fn binaire_n_est_pas_du_texte() {
    assert_eq!(decoder(b"MZ\x90\0\x03"), None);
    let mut octets = vec![b'a'; SONDE - 1];
    octets.push(0);
    assert_eq!(decoder(&octets), None, "le dernier octet de la sonde");
    // Au-delà de la sonde, un NUL ne dit plus rien (R269).
    let mut octets = vec![b'a'; SONDE];
    octets.push(0);
    assert!(decoder(&octets).is_some());
}

#[test]
fn texte_borne_a_2000_lignes_et_2_mo() {
    let trois_mille: String = (1..=3000).map(|i| format!("ligne {i}\n")).collect();
    let entier = borner(&trois_mille, true);
    assert_eq!(entier.lignes.len(), LIGNES_MAX);
    assert_eq!(entier.lignes[1999], "ligne 2000");
    assert_eq!(entier.coupe, Coupe::Lignes { total: Some(3000) });
    let debut = borner(&trois_mille, false);
    assert_eq!(debut.lignes.len(), LIGNES_MAX);
    assert_eq!(debut.coupe, Coupe::Lignes { total: None });
    let sans_fin = borner(&"a".repeat(OCTETS_MAX), false);
    assert_eq!(sans_fin.lignes.len(), 1);
    assert_eq!(sans_fin.coupe, Coupe::Octets);
}

#[test]
fn exactement_2000_lignes_ne_se_coupent_pas() {
    let texte = "x\n".repeat(LIGNES_MAX);
    let borne = borner(&texte, true);
    assert_eq!((borne.lignes.len(), borne.coupe), (2000, Coupe::Aucune));
}

#[test]
fn chaque_fin_de_ligne_compte_une_fois() {
    assert_eq!(lignes("a\r\nb\nc\rd\n"), ["a", "b", "c", "d"]);
    assert_eq!(lignes("a\n\nb"), ["a", "", "b"]);
    assert!(lignes("").is_empty());
}

#[test]
fn ligne_geante_coupee() {
    let borne = borner(&"a".repeat(5000), true);
    assert_eq!(borne.lignes, [format!("{}…", "a".repeat(CARACTERES_MAX))]);
    let juste = "é".repeat(CARACTERES_MAX);
    assert_eq!(
        lignes(&juste),
        std::slice::from_ref(&juste),
        "2 000 tiennent entiers"
    );
}

#[test]
fn tabulations_developpees() {
    assert_eq!(
        lignes("\tx\nab\tx\nabcd\tx"),
        ["    x", "ab  x", "abcd    x"]
    );
}

#[test]
fn caracteres_de_commande_en_espaces() {
    // Un saut de page ou une séparation de ligne couperait la ligne en deux à l'écran.
    assert_eq!(lignes("a\u{1B}[0m\u{0C}b\u{2028}c"), ["a [0m b c"]);
}

#[test]
fn json_reindente_garde_l_ordre_et_les_nombres() {
    let sortie = reindenter_json(r#"{"b":1.50,"a":[1,2]}"#).unwrap();
    assert_eq!(
        sortie.lines().collect::<Vec<_>>(),
        [
            "{",
            "  \"b\": 1.50,",
            "  \"a\": [",
            "    1,",
            "    2",
            "  ]",
            "}"
        ]
    );
}

#[test]
fn json_laisse_les_chaines_et_les_vides() {
    let sortie = reindenter_json(r#"{"a, {b}\"[":"x: y","v":{ },"w":[]}"#).unwrap();
    assert_eq!(
        sortie.lines().collect::<Vec<_>>(),
        [
            "{",
            r#"  "a, {b}\"[": "x: y","#,
            "  \"v\": {},",
            "  \"w\": []",
            "}"
        ]
    );
}

#[test]
fn json_invalide_non_reindente() {
    assert_eq!(reindenter_json(r#"{"a": }"#), None);
    assert_eq!(reindenter_json(r#"{"a": 1} suite"#), None);
}

#[test]
fn json_reindente_reste_borne() {
    // Un tableau d'un million d'éléments ne fait pas un million de lignes.
    let long = format!("[{}1]", "1,".repeat(900_000));
    let sortie = reindenter_json(&long).unwrap();
    assert!(sortie.lines().count() > LIGNES_MAX);
    assert!(sortie.len() < 20_000, "{} octets", sortie.len());
    // Trop imbriqué, il garde sa ligne.
    let profond = format!("{}{}", "[".repeat(200_000), "]".repeat(200_000));
    assert_eq!(reindenter_json(&profond), None);
}

#[test]
fn la_coupe_se_dit() {
    let lignes = |total| Coupe::Lignes { total };
    assert_eq!(Coupe::Aucune.phrase(), "");
    assert_eq!(Coupe::Octets.phrase(), "2 premiers Mo");
    assert_eq!(lignes(None).phrase(), "2 000 premières lignes");
    assert_eq!(
        lignes(Some(14_532)).phrase(),
        "2 000 premières lignes sur 14 532"
    );
    // Les infos disent le nombre de lignes du fichier, ou ce qu'on en sait.
    assert_eq!(Coupe::Aucune.lignes(12), "12");
    assert_eq!(lignes(Some(14_532)).lignes(2000), "14 532");
    assert_eq!(lignes(None).lignes(2000), "plus de 2 000");
    assert_eq!(Coupe::Octets.lignes(8), "plus de 8");
}

#[test]
fn colonnes_d_un_texte() {
    assert_eq!(colonnes("réc"), 3);
    assert_eq!(colonnes("日本 a"), 6, "un idéogramme prend deux colonnes");
    assert_eq!(colonnes("e\u{301}"), 1, "un accent combiné n'en prend pas");
}

/// Un signe composé prend la place de son dessin, pas celle de ses caractères.
#[test]
fn un_signe_compose_prend_la_largeur_de_son_dessin() {
    let mut rates = Vec::new();
    for (texte, attendues) in [
        ("👍🏿", 2),
        ("👨\u{200D}👩\u{200D}👧", 2),
        ("1\u{FE0F}\u{20E3}", 2),
        ("🇫🇷", 2),
        ("🇫", 1),
        (
            "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
            2,
        ),
        ("\u{1112}\u{1161}\u{11AB}", 2),
        ("ש\u{5C1}\u{5B8}", 1),
        ("ท\u{E35}\u{E48}", 1),
        // Des voyelles qui prennent de la place : hindi, tamoul, thaï.
        ("क\u{93F}", 2),
        ("नमस\u{94D}त\u{947}", 6),
        ("க\u{BCA}", 2),
        ("น\u{E49}\u{E33}", 2),
        // Khmer et birman.
        ("ក\u{17B6}", 2),
        ("က\u{1031}", 2),
        // Un katakana demi-chasse et sa marque.
        ("ｶ\u{FF9E}", 2),
        ("ﾊ\u{FF9F}", 2),
        // Le premier caractère, seul, n'en prend qu'une.
        ("✌🏽", 2),
        ("☝🏽", 2),
        ("✍🏽", 2),
        ("❤\u{200D}🔥", 2),
        ("famille 👨\u{200D}👩\u{200D}👧 et pouce 👍🏿 fin", 26),
    ] {
        if colonnes(texte) != attendues {
            rates.push(format!(
                "{texte} : {}, attendu {attendues}",
                colonnes(texte)
            ));
        }
    }
    assert!(rates.is_empty(), "{rates:#?}");
}

#[test]
fn les_emojis_du_plan_de_base_prennent_deux_colonnes() {
    for (texte, attendues) in [
        ("✅", 2),
        ("⚠️", 2),
        ("⭐", 2),
        ("✓", 1),
        ("⚠", 1),
        ("a", 1),
    ] {
        assert_eq!(colonnes(texte), attendues, "{texte}");
    }
}
