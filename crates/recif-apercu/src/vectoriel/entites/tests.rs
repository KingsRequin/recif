use super::*;

/// Un SVG dont le DTD déclare `entites` et dont le corps est `corps`.
fn svg(entites: &str, corps: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE svg [
{entites}
]>
<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{corps}</svg>"#
    )
}

/// Le développement (octets, renvois, déclarations) des entités d'un SVG au DTD `entites` et
/// au corps `corps`.
fn developpement_de(entites: &str, corps: &str) -> Option<(u64, u64, u64)> {
    developpement(&svg(entites, corps)).map(|d| (d.octets, d.renvois, d.declarees))
}

#[test]
fn sans_entite_rien_a_developper() {
    let texte = r#"<svg xmlns="http://www.w3.org/2000/svg"><desc>&amp; &#38; &lt;</desc></svg>"#;
    assert_eq!(developpement(texte), Some(Developpement::default()));
}

#[test]
fn chaque_renvoi_du_document_developpe_son_entite() {
    // Dans un texte comme dans un attribut.
    let d = developpement_de(
        r#"<!ENTITY a "xyz">"#,
        r#"<desc>&a;&a;</desc><g id="&a;"/>"#,
    );
    assert_eq!(d, Some((9, 3, 1)));
    // Les renvois de caractères et les entités prédéfinies ne comptent pas.
    let d = developpement_de(
        r#"<!ENTITY a "xyz">"#,
        "<desc>&#38;&#x26;&amp;&lt;&a;</desc>",
    );
    assert_eq!(
        d.map(|(octets, renvois, _)| (octets, renvois)),
        Some((3, 1))
    );
}

#[test]
fn une_valeur_balisee_ou_qui_renvoie_est_refusee() {
    // Du balisage, un renvoi à une autre entité, à elle-même, à un caractère ou à une entité
    // prédéfinie : refusées, même si le document ne les appelle pas.
    for valeur in ["<g/>", "&a;&a;", "x&b;", "x&#120;", "&amp;", "<!-- -->"] {
        let entites = format!(r#"<!ENTITY a 'xyz'> <!ENTITY b "{valeur}">"#);
        assert_eq!(developpement_de(&entites, ""), None, "{valeur}");
    }
    // Dix niveaux de dix renvois : la bombe de « lol » est refusée dès son deuxième niveau.
    let mut entites = String::from(r#"<!ENTITY l0 "lol">"#);
    for niveau in 1..=10 {
        entites.push_str(&format!(
            r#"<!ENTITY l{niveau} "{}">"#,
            format!("&l{};", niveau - 1).repeat(10)
        ));
    }
    assert_eq!(developpement_de(&entites, "<desc>&l10;</desc>"), None);
    // Une adresse, un style, des guillemets de l'autre sorte : lus.
    let lisibles = r#"<!ENTITY ns "http://ns.adobe.com/Graphs/1.0/"> <!ENTITY st0 "fill:#FFF;"> <!ENTITY q 'un "mot"'>"#;
    let d = developpement_de(lisibles, r#"<g style="&st0;"/>"#);
    assert_eq!(
        d.map(|(octets, _, declarees)| (octets, declarees)),
        Some((10, 3))
    );
}

#[test]
fn un_nom_s_arrete_aux_seuls_espaces_de_xml() {
    // U+1680 est une espace pour Unicode, mais peut être dans un nom XML : le nom est entier.
    let d = developpement_de(
        "<!ENTITY a\u{1680}b \"0123456789\">",
        "<desc>&a\u{1680}b;</desc>",
    );
    assert_eq!(
        d.map(|(octets, _, declarees)| (octets, declarees)),
        Some((10, 1))
    );
}

#[test]
fn chaque_declaration_compte_et_vaut_sa_plus_longue_valeur() {
    // roxmltree garde chaque déclaration et cherche parmi toutes ; il développe la première,
    // que cache peut-être un commentaire : la plus longue compte.
    let d = developpement_de(
        r#"<!-- <!ENTITY a "x"> --> <!ENTITY a "0123456789"> <!ENTITY a "">"#,
        "<desc>&a;</desc>",
    );
    assert_eq!(d, Some((10, 1, 3)));
}

#[test]
fn les_entites_parametres_externes_et_les_noms_longs() {
    // Une entité paramètre n'est pas gardée : elle ne compte pas, sa valeur non plus. Une
    // entité externe ne se lit pas : rien à développer, mais elle compte parmi les
    // déclarations. Un nom de 256 octets se reconnaît entier.
    let long = "n".repeat(256);
    let d = developpement_de(
        &format!(r#"<!ENTITY e SYSTEM "e.xml"> <!ENTITY % p "<pp>"> <!ENTITY {long} "abcd">"#),
        &format!("<desc>&e;&{long};&{long};</desc>"),
    );
    assert_eq!(d, Some((8, 3, 2)));
}

#[test]
fn un_nom_d_entite_de_plus_de_256_octets_se_refuse() {
    // roxmltree compare le nom de chaque renvoi à ceux des déclarations, octet par octet.
    let declare = |nom: &str| developpement_de(&format!(r#"<!ENTITY {nom} "x">"#), "");
    assert_eq!(declare(&"n".repeat(257)), None);
    // Le nom d'une entité paramètre ne se compare pas.
    let parametre = format!(r#"<!ENTITY % {} "x">"#, "n".repeat(257));
    assert_eq!(developpement_de(&parametre, ""), Some((0, 0, 0)));
}

#[test]
fn une_valeur_se_developpe_avec_ses_renvois() {
    let texte = svg(r#"<!ENTITY a "abcde"> <!ENTITY a "ab">"#, "");
    let d = developpement(&texte).expect("développé");
    // Chaque renvoi s'ajoute à la valeur, à sa plus longue définition ; un nom inconnu, un
    // renvoi de caractère ou une entité prédéfinie, rien.
    assert_eq!(d.longueur_developpee("u&a;&a;"), 1 + 5 + 5);
    assert_eq!(d.longueur_developpee("&b;&#38;&amp;"), 13);
}
