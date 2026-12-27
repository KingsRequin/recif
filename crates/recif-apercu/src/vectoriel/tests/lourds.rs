//! Les SVG trop lourds à convertir (R352) : quelques Ko ou Mo qui demanderaient des centaines de
//! Mo à usvg (textes innombrables, bombe de `use`, marqueurs recopiés à chaque sommet, SVG lié
//! trop lourd). Ils sont refusés sur leur XML, avant toute conversion.

use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use super::*;

/// Un SVG de 100 × 100 au corps `corps`.
fn svg(corps: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100">{corps}</svg>"#
    )
}

fn trop_gros(dossier: &Path, nom: &str, contenu: &str) -> bool {
    let chemin = ecrire(dossier, nom, contenu);
    matches!(
        dessiner_svg(&chemin, (100, 100), &jeton()),
        Err(Echec::TropGros)
    )
}

/// 25 000 textes de cinq lettres (1 Mo) : 125 000 glyphes à mettre en forme.
fn textes() -> String {
    svg(&r#"<text x="1" y="12" font-size="12">Récif</text>"#.repeat(25_000))
}

#[test]
fn svg_trop_lourd_a_convertir_dit_trop_gros() {
    let dossier = tempfile::tempdir().unwrap();
    assert!(trop_gros(dossier.path(), "textes.svg", &textes()));
    // Dix niveaux de dix renvois : 10¹⁰ éléments, en 2 Ko.
    let mut bombe = String::from(r#"<defs><rect id="n0" width="1" height="1"/>"#);
    for niveau in 1..=10 {
        let _ = write!(bombe, r#"<g id="n{niveau}">"#);
        for _ in 0..10 {
            let _ = write!(bombe, r##"<use xlink:href="#n{}"/>"##, niveau - 1);
        }
        bombe.push_str("</g>");
    }
    bombe.push_str(r##"</defs><use xlink:href="#n10"/>"##);
    assert!(trop_gros(dossier.path(), "bombe.svg", &svg(&bombe)));
    // Un marqueur de dix carrés à chacun des 20 000 sommets d'un chemin : 200 000 éléments.
    let marqueur = format!(
        r#"<defs><marker id="m">{}</marker></defs>"#,
        r#"<rect width="1" height="1"/>"#.repeat(10)
    );
    let trace: String = (0..20_000)
        .map(|i| format!(" L{} {}", i % 100, i % 97))
        .collect();
    let marques = svg(&format!(
        r##"{marqueur}<path d="M0 0{trace}" marker-mid="url(#m)"/>"##
    ));
    assert!(trop_gros(dossier.path(), "marques.svg", &marques));
    // Le même aux bouts seulement, ou quelques textes : dessinés.
    let aux_bouts = marques.replace("marker-mid", "marker-end");
    assert!(
        dessiner_svg(
            &ecrire(dossier.path(), "bouts.svg", aux_bouts),
            (100, 100),
            &jeton()
        )
        .is_ok()
    );
    let peu = svg(&r#"<text x="1" y="12">Récif</text>"#.repeat(20));
    assert!(
        dessiner_svg(
            &ecrire(dossier.path(), "peu.svg", peu),
            (100, 100),
            &jeton()
        )
        .is_ok()
    );
}

#[test]
fn bombe_d_entites_trop_grosse() {
    // Un carré bleu et une entité de 10 Kio appelée 10 000 fois (50 Ko) : 100 Mo de texte,
    // assemblé puis recopié dans l'arbre XML. Refusée avant l'analyse.
    let dossier = tempfile::tempdir().unwrap();
    let bombe = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [<!ENTITY e \"{}\">]>\n{}",
        "x".repeat(10 << 10),
        svg(&format!(
            r##"<rect width="100" height="100" fill="#0000FF"/><desc>{}</desc>"##,
            "&e;".repeat(10_000)
        ))
    );
    assert!(trop_gros(dossier.path(), "entites.svg", &bombe));
    // Lié par-dessus un dessin rouge, il est laissé de côté.
    let leger = svg(
        r##"<rect width="100" height="100" fill="#FF0000"/><image width="100" height="100" xlink:href="entites.svg"/>"##,
    );
    let lue = dessiner_svg(
        &ecrire(dossier.path(), "leger.svg", leger),
        (100, 100),
        &jeton(),
    )
    .expect("lu");
    assert!(proche(pixel(&lue.image, 50, 50), ROUGE, 2));
}

#[test]
fn renvois_trop_longs_a_chercher_trop_gros() {
    // roxmltree cherche chaque renvoi parmi toutes les entités déclarées, une à une : 60 000
    // renvois à la dernière de 1 000 font 60 millions de comparaisons, au-delà du plafond ;
    // 40 000, 40 millions, en deçà.
    let dossier = tempfile::tempdir().unwrap();
    let recherches = |fois: usize| {
        let dtd: String = (0..1000)
            .map(|i| format!("<!ENTITY e{i:04} \"x\">"))
            .collect();
        let corps = format!("<desc>{}</desc>", "&e0999;".repeat(fois));
        format!("<!DOCTYPE svg [{dtd}]>\n{}", svg(&corps))
    };
    assert!(trop_gros(dossier.path(), "trop.svg", &recherches(60_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", recherches(40_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
    // Une même entité déclarée 999 fois compte 999 fois : roxmltree garde chaque déclaration
    // et cherche parmi toutes, doublons compris.
    let doublons = |fois: usize| {
        let dtd = format!("{}<!ENTITY z \"x\">", "<!ENTITY a \"\">".repeat(999));
        let corps = format!("<desc>{}</desc>", "&z;".repeat(fois));
        format!("<!DOCTYPE svg [{dtd}]>\n{}", svg(&corps))
    };
    assert!(trop_gros(dossier.path(), "doublons.svg", &doublons(60_000)));
    let chemin = ecrire(dossier.path(), "peu-de-doublons.svg", doublons(40_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

/// Un SVG bleu qui déclare l'entité `e` de valeur `valeur`, au corps `corps`.
fn appelle(valeur: &str, corps: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [<!ENTITY e \"{valeur}\">]>\n{}",
        svg(&format!(
            r##"<rect width="100" height="100" fill="#0000FF"/>{corps}"##
        ))
    )
}

#[test]
fn entite_balisee_trop_grosse() {
    // Une entité dont la valeur est du balisage : roxmltree en fait des éléments, et chaque
    // attribut de 6 octets lui coûte 72 octets. Ce coût ne se chiffre pas sur la longueur du
    // texte : l'entité est refusée sur sa seule valeur, avant l'analyse, quelle que soit sa
    // taille (ici 2 000 appels à un groupe de 100 attributs).
    let dossier = tempfile::tempdir().unwrap();
    let attributs: String = (0..100).map(|i| format!(" a{i:02}=''")).collect();
    let groupes = format!("<g>{}</g>", "&e;".repeat(2_000));
    let balisee = appelle(&format!("<g{attributs}/>"), &groupes);
    assert!(trop_gros(dossier.path(), "balisage.svg", &balisee));
}

#[test]
fn entite_qui_renvoie_trop_grosse() {
    // Une valeur qui contient un renvoi, même de caractère : roxmltree la recopie en morceaux
    // qui lui appartiennent. Refusée sur sa seule valeur (ici 10 Kio et `&#120;`, appelés 100
    // fois).
    let dossier = tempfile::tempdir().unwrap();
    let textes = format!("<desc>{}</desc>", "&e;".repeat(100));
    let renvoyante = appelle(&format!("{}&#120;", "x".repeat(10 << 10)), &textes);
    assert!(trop_gros(dossier.path(), "renvoi.svg", &renvoyante));
}

/// Un SVG de 100 × 100, bleu, dont la racine déclare les espaces de noms `p0` à
/// `p{prefixes - 1}` avant celui du SVG, au corps `corps`.
fn prefixe(prefixes: usize, corps: &str) -> String {
    let declarations: String = (0..prefixes)
        .map(|i| format!(r#" xmlns:p{i}="u""#))
        .collect();
    format!(
        r##"<svg{declarations} xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="#0000FF"/>{corps}</svg>"##
    )
}

#[test]
fn bombe_d_espaces_de_noms_trop_grosse() {
    // roxmltree recopie, à chaque élément qui déclare un espace de noms, toutes les liaisons
    // qu'il hérite : B déclarations de P préfixes font au plus B × P copies, chacune comparée.
    // Avec 2 600 préfixes à la racine et 2 600 enfants qui en déclarent un, l'analyse dépasse
    // le plafond des comparaisons ; avec 2 500 et 2 500, non.
    let dossier = tempfile::tempdir().unwrap();
    let bombe = |n: usize| prefixe(n, &r#"<g xmlns:z="u"/>"#.repeat(n));
    assert!(trop_gros(dossier.path(), "bombe.svg", &bombe(2_600)));
    let chemin = ecrire(dossier.path(), "assez.svg", bombe(2_500));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn bombe_d_espaces_de_noms_par_defaut_trop_grosse() {
    // roxmltree prend `z:xmlns` pour `xmlns` : chaque groupe redéclare l'espace de noms par
    // défaut et recopie les 248 liaisons de la racine. 247 préfixes et 100 000 groupes
    // (1,5 Mio) étaient chiffrés 20 Mio pour 114 Mio réels ; écrits `xmlns`, ils étaient déjà
    // refusés. 40 000 groupes se dessinent.
    let dossier = tempfile::tempdir().unwrap();
    let groupes = |n: usize| prefixe(247, &r#"<g z:xmlns="u"/>"#.repeat(n));
    assert!(trop_gros(dossier.path(), "trop.svg", &groupes(100_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", groupes(40_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn prefixes_trop_longs_a_chercher_trop_gros() {
    // roxmltree cherche l'espace de noms de chaque élément parmi les liaisons qu'il voit, une
    // à une : avec celui du SVG déclaré après 1 000 autres, 50 000 groupes font 50 millions
    // de comparaisons ; 40 000, 40 millions.
    let dossier = tempfile::tempdir().unwrap();
    let groupes = |n: usize| prefixe(1_000, &"<g/>".repeat(n));
    assert!(trop_gros(dossier.path(), "trop.svg", &groupes(50_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", groupes(40_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn attributs_trop_longs_a_comparer_trop_gros() {
    // roxmltree compare chaque attribut d'un élément à ceux qui le précèdent : 11 000
    // attributs font 60 millions de comparaisons ; 9 000, 40 millions.
    let dossier = tempfile::tempdir().unwrap();
    let attributs = |n: usize| {
        let attributs: String = (0..n).map(|i| format!(r#" a{i}="""#)).collect();
        svg(&format!(
            r##"<rect width="100" height="100" fill="#0000FF"{attributs}/>"##
        ))
    };
    assert!(trop_gros(dossier.path(), "trop.svg", &attributs(11_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", attributs(9_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

/// Un export de draw.io reconstitué : `etiquettes` boîtes bleues dont l'étiquette est un `<div>`
/// XHTML qui déclare son espace de noms (repris par un texte pour les lecteurs sans XHTML),
/// chacune suivie d'une flèche.
pub(super) fn draw_io(etiquettes: usize) -> String {
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" version="1.1" width="100" height="100" viewBox="0 0 100 100"><defs/><g>"#,
    );
    for i in 0..etiquettes {
        let _ = write!(
            svg,
            r##"<rect x="0" y="0" width="100" height="100" fill="#0000FF" stroke="#0000FF" pointer-events="all"/><g transform="translate(-0.5 -0.5)"><switch><foreignObject pointer-events="none" width="100%" height="100%" requiredFeatures="http://www.w3.org/TR/SVG11/feature#Extensibility" style="overflow: visible; text-align: left;"><div xmlns="http://www.w3.org/1999/xhtml" style="display: flex; align-items: unsafe center; justify-content: unsafe center; width: 98px; height: 1px; padding-top: 50px; margin-left: 1px;"><div style="box-sizing: border-box; font-size: 0px; text-align: center;"><div style="display: inline-block; font-size: 12px; font-family: Helvetica; color: rgb(0, 0, 0); line-height: 1.2; pointer-events: all; white-space: normal; overflow-wrap: normal;">Étape {i}</div></div></div></foreignObject><text x="50" y="54" fill="#0000FF" font-family="Helvetica" font-size="12px" text-anchor="middle">Étape {i}</text></switch></g><path d="M 50 60 L 50 93.63" fill="none" stroke="#0000FF" stroke-miterlimit="10" pointer-events="stroke"/>"##
        );
    }
    svg.push_str("</g></svg>");
    svg
}

#[test]
fn export_draw_io_dessine() {
    // draw.io déclare l'espace de noms XHTML à chaque étiquette : 1 200 déclarations, mais
    // deux préfixes seulement. Chaque élément voit au plus deux liaisons : l'export se dessine.
    let dossier = tempfile::tempdir().unwrap();
    let chemin = ecrire(dossier.path(), "draw.io.svg", draw_io(1_200));
    let lue = dessiner_svg(&chemin, (100, 100), &jeton()).expect("dessiné");
    assert!(proche(pixel(&lue.image, 10, 10), BLEU, 2));
}

#[test]
fn nom_d_attribut_trop_long_trop_gros() {
    // roxmltree compare les noms des attributs d'un élément deux à deux, octet par octet : un
    // nom (ou son préfixe) de plus de 256 octets rend le SVG trop gros.
    let dossier = tempfile::tempdir().unwrap();
    let nomme = |nom: &str| {
        svg(&format!(
            r##"<rect width="100" height="100" fill="#0000FF" {nom}=""/>"##
        ))
    };
    assert!(trop_gros(
        dossier.path(),
        "long.svg",
        &nomme(&"a".repeat(257))
    ));
    let prefixe = format!("{}:a", "xlink".repeat(52));
    assert!(trop_gros(dossier.path(), "prefixe.svg", &nomme(&prefixe)));
    let chemin = ecrire(dossier.path(), "assez.svg", nomme(&"a".repeat(256)));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn nom_d_entite_trop_long_trop_gros() {
    // roxmltree compare le nom de chaque renvoi à ceux des entités déclarées : un nom de plus
    // de 256 octets rend le SVG trop gros.
    let dossier = tempfile::tempdir().unwrap();
    let nommee = |n: usize| {
        let nom = "e".repeat(n);
        format!(
            "<!DOCTYPE svg [<!ENTITY {nom} \"x\">]>\n{}",
            svg(&format!(
                r##"<rect width="100" height="100" fill="#0000FF"/><desc>&{nom};</desc>"##
            ))
        )
    };
    assert!(trop_gros(dossier.path(), "long.svg", &nommee(257)));
    let chemin = ecrire(dossier.path(), "assez.svg", nommee(256));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn prefixe_trop_long_trop_gros() {
    // roxmltree compare les préfixes des liaisons à ceux des éléments et des attributs : un
    // préfixe déclaré de plus de 256 octets rend le SVG trop gros.
    let dossier = tempfile::tempdir().unwrap();
    let declare =
        |n: usize| prefixe(0, "").replace("<svg", &format!(r#"<svg xmlns:{}="u""#, "p".repeat(n)));
    assert!(trop_gros(dossier.path(), "long.svg", &declare(257)));
    let chemin = ecrire(dossier.path(), "assez.svg", declare(256));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn adresse_d_espace_de_noms_trop_longue_trop_grosse() {
    // roxmltree compare les adresses des espaces de noms de deux attributs de même nom local,
    // octet par octet : cinq adresses de 1 Mo différentes au dernier octet, et 1 000 éléments
    // aux cinq attributs `pN:a`, en comparent 10 Go. Une adresse de plus de 256 octets, entités
    // développées, rend le SVG trop gros.
    let dossier = tempfile::tempdir().unwrap();
    let adresse = |adresse: &str, entites: &str| {
        let declarations = format!(r#"<svg xmlns:p="{adresse}""#);
        format!(
            "<!DOCTYPE svg [{entites}]>\n{}",
            prefixe(0, r#"<g p:a=""/>"#).replace("<svg", &declarations)
        )
    };
    assert!(trop_gros(
        dossier.path(),
        "longue.svg",
        &adresse(&"u".repeat(257), "")
    ));
    let entite = format!("<!ENTITY u \"{}\">", "u".repeat(250));
    assert!(trop_gros(
        dossier.path(),
        "entite.svg",
        &adresse("1234567&u;", &entite)
    ));
    for (nom, assez) in [
        ("assez.svg", adresse(&"u".repeat(256), "")),
        ("entite-assez.svg", adresse("123456&u;", &entite)),
    ] {
        let chemin = ecrire(dossier.path(), nom, assez);
        assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok(), "{nom}");
    }
}

#[test]
fn texte_du_fichier_compte_avec_le_texte_developpe() {
    // roxmltree recopie aussi le texte du fichier (en morceaux, puis assemblé, puis dans
    // l'arbre) : il compte cinq fois, et son tampon une. Une entité de 8 Kio appelée 3 600 fois
    // (112,5 Mio chiffrés) et 3 Mio de texte dépassent la garde ; avec 2 Mio, non.
    let dossier = tempfile::tempdir().unwrap();
    let avec_texte = |octets: usize| {
        let corps = format!(
            "<desc>{}</desc><desc>{}</desc>",
            "&e;".repeat(3_600),
            "y".repeat(octets)
        );
        appelle(&"x".repeat(8 << 10), &corps)
    };
    assert!(trop_gros(dossier.path(), "trop.svg", &avec_texte(3 << 20)));
    let chemin = ecrire(dossier.path(), "assez.svg", avec_texte(2 << 20));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn premier_morceau_et_tampon_chiffres() {
    // roxmltree recopie le premier morceau d'un texte une fois de plus que le texte développé :
    // dans le nœud, copie qui vit encore quand la fusion assemble le texte et le recopie ; et le
    // tampon du fichier vit pendant toute l'analyse. 8 Mio et un octet de texte avant 3 000
    // renvois à 8 Kio, ou de retours chariot après eux, et une section CDATA de près de 16 Mio
    // finie par un retour chariot avant 2 000 renvois, passaient sous la garde (jusqu'à
    // 178 Mio réels). Le texte et 2 400 renvois se dessinent.
    let dossier = tempfile::tempdir().unwrap();
    let huit = "y".repeat((8 << 20) + 1);
    let renvois = |n: usize| "&e;".repeat(n);
    let decrit = |corps: String| appelle(&"x".repeat(8 << 10), &format!("<desc>{corps}</desc>"));
    let trop = [
        ("avant.svg", decrit(format!("{huit}{}", renvois(3_000)))),
        (
            "apres.svg",
            decrit(format!("{}{}", renvois(3_000), "\r".repeat((8 << 20) + 1))),
        ),
        (
            "section.svg",
            decrit(format!(
                "<![CDATA[{}\r]]>{}",
                "x".repeat((16 << 20) - (16 << 10)),
                renvois(2_000)
            )),
        ),
    ];
    for (nom, svg) in trop {
        // Sous la taille permise : seul le chiffrage le refuse.
        assert!(svg.len() as u64 <= SVG_AU_PLUS, "{nom}");
        assert!(trop_gros(dossier.path(), nom, &svg), "{nom}");
    }
    let chemin = ecrire(
        dossier.path(),
        "assez.svg",
        decrit(format!("{huit}{}", renvois(2_400))),
    );
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn tampon_et_texte_recopie_peses() {
    // Le tampon du fichier vit pendant la conversion, et l'arbre XML garde ce qu'il a recopié
    // du texte (un texte qui a un retour chariot) : la pesée compte l'un et l'autre. 100 000
    // carrés et 1 Mio de texte se dessinent ; avec 2 Mio de retours chariot, ou 16 000 textes de
    // cinq lettres et un commentaire de 4 Mio, ils dépassent la garde.
    let dossier = tempfile::tempdir().unwrap();
    let carres = |texte: &str| {
        let carres: String = (0..100_000)
            .map(|i| {
                format!(
                    r##"<rect x="{}" y="{}" width="1" height="1" fill="#2850DC"/>"##,
                    i % 1000,
                    i / 1000
                )
            })
            .collect();
        svg(&format!("{carres}<desc>{texte}</desc>"))
    };
    let textes = svg(&format!(
        "{}<!--{}-->",
        r#"<text x="1" y="12" font-size="12">Récif</text>"#.repeat(16_000),
        "y".repeat(4 << 20)
    ));
    assert!(trop_gros(
        dossier.path(),
        "retours.svg",
        &carres(&"\r".repeat(2 << 20))
    ));
    assert!(trop_gros(dossier.path(), "textes.svg", &textes));
    let chemin = ecrire(dossier.path(), "assez.svg", carres(&"y".repeat(1 << 20)));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn sections_cdata_innombrables_trop_grosses() {
    // Chaque section CDATA ajoute un morceau au texte qui l'entoure, comme un renvoi : 400 000
    // sections entre deux lettres (5,2 Mo) dépassent la garde ; 350 000, non.
    let dossier = tempfile::tempdir().unwrap();
    let sections = |n: usize| svg(&format!("<desc>{}</desc>", "b<![CDATA[]]>".repeat(n)));
    assert!(trop_gros(dossier.path(), "trop.svg", &sections(400_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", sections(350_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn attributs_innombrables_trop_lourds_a_convertir() {
    // L'arbre XML garde chaque attribut (72 octets) tant que usvg convertit : 69 614 groupes de
    // vingt attributs prenaient 144 Mo, alors que la pesée, mesurée sur des éléments de cinq
    // attributs, ne comptait pas les quinze autres. 60 000 groupes pèsent plus que la garde ;
    // 50 000, non.
    let dossier = tempfile::tempdir().unwrap();
    let vingt: String = ('a'..='t').map(|c| format!(" {c}=\"\"")).collect();
    let groupes = |n: usize| svg(&format!("<g{vingt}/>").repeat(n));
    assert!(trop_gros(dossier.path(), "trop.svg", &groupes(60_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", groupes(50_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn petites_valeurs_reecrites_trop_lourdes() {
    // Une valeur d'attribut qui a un saut de ligne, roxmltree la range dans une chaîne à lui
    // (34,8 octets sur le tas pour un octet), que l'arbre garde : 53 176 groupes de vingt
    // attributs `x="\n"` (la valeur comptée un octet) prenaient 141 Mo, 34 627 groupes de
    // trente-cinq, 155 Mo (R374). Ils dépassent la garde ; 20 000 groupes de vingt, non.
    let dossier = tempfile::tempdir().unwrap();
    let groupes = |attributs: usize, n: usize| {
        let groupe: String = ('a'..='z')
            .chain('A'..='Z')
            .take(attributs)
            .map(|c| format!(" {c}=\"\n\""))
            .collect();
        svg(&format!("<g{groupe}/>").repeat(n))
    };
    assert!(trop_gros(dossier.path(), "vingt.svg", &groupes(20, 53_176)));
    assert!(trop_gros(
        dossier.path(),
        "trente-cinq.svg",
        &groupes(35, 34_627)
    ));
    let chemin = ecrire(dossier.path(), "assez.svg", groupes(20, 20_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn signes_egal_innombrables_trop_gros() {
    // roxmltree réserve d'avance 72 octets par `=` du fichier (au plus un pour cinq octets),
    // même dans un texte : 7,5 millions de `=` dépassent la garde ; 6,5 millions, non.
    let dossier = tempfile::tempdir().unwrap();
    let egal = |n: usize| svg(&format!("<desc>{}</desc>", "=".repeat(n)));
    assert!(trop_gros(dossier.path(), "trop.svg", &egal(7_500_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", egal(6_500_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn declarations_d_entites_innombrables_trop_grosses() {
    // roxmltree garde chaque déclaration d'entité dans un vecteur qui double : 400 000
    // déclarations (5,6 Mo) dépassent la garde ; 350 000, non.
    let dossier = tempfile::tempdir().unwrap();
    let declarations = |n: usize| {
        format!(
            "<!DOCTYPE svg [{}]>\n{}",
            "<!ENTITY a ''>".repeat(n),
            svg(r##"<rect width="100" height="100" fill="#0000FF"/>"##)
        )
    };
    assert!(trop_gros(
        dossier.path(),
        "trop.svg",
        &declarations(400_000)
    ));
    let chemin = ecrire(dossier.path(), "assez.svg", declarations(350_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn noeuds_reserves_comptes() {
    // roxmltree réserve d'avance 72 octets par `<` du fichier (au plus 200 000), commentaires
    // compris : une entité de 8 Kio appelée 3 700 fois (115,6 Mio chiffrés) et 150 000
    // commentaires dépassent la garde ; avec 100 000, non.
    let dossier = tempfile::tempdir().unwrap();
    let commentes = |n: usize| {
        let corps = format!(
            "<desc>{}</desc>{}",
            "&e;".repeat(3_700),
            "<!---->".repeat(n)
        );
        appelle(&"x".repeat(8 << 10), &corps)
    };
    assert!(trop_gros(dossier.path(), "trop.svg", &commentes(150_000)));
    let chemin = ecrire(dossier.path(), "assez.svg", commentes(100_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn textes_apres_des_segments_enfouis_comptes() {
    // `<!--<!y-->x` : un commentaire, puis le texte « x », que le compte prenait pour la fin
    // d'une déclaration du DTD. 99 986 de ces motifs, dix `<!---->x` et une entité de 8 Kio
    // appelée 3 492 fois : 100 011 nœuds comptés pour 199 997 réels, et le vecteur des nœuds
    // doublait au-delà de sa réserve (142,5 Mio pour 128,0 chiffrés). Avec 2 000 renvois, il se
    // dessine.
    let dossier = tempfile::tempdir().unwrap();
    let enfouis = |renvois: usize| {
        let corps = format!(
            "{}{}<desc>{}</desc>",
            "<!--<!y-->x".repeat(99_986),
            "<!---->x".repeat(10),
            "&e;".repeat(renvois)
        );
        appelle(&"x".repeat(8 << 10), &corps)
    };
    assert!(trop_gros(dossier.path(), "trop.svg", &enfouis(3_492)));
    let chemin = ecrire(dossier.path(), "assez.svg", enfouis(2_000));
    assert!(dessiner_svg(&chemin, (100, 100), &jeton()).is_ok());
}

#[test]
fn svg_lie_trop_lourd_n_est_pas_dessine() {
    // Un dessin rouge qui lie, par-dessus, un SVG bleu aux 25 000 textes : le SVG lié est
    // laissé de côté, le rouge reste.
    let dossier = tempfile::tempdir().unwrap();
    let lourd = textes().replacen(
        "<text",
        r##"<rect width="100" height="100" fill="#0000FF"/><text"##,
        1,
    );
    ecrire(dossier.path(), "lourd.svg", lourd);
    let leger = svg(
        r##"<rect width="100" height="100" fill="#FF0000"/><image width="100" height="100" xlink:href="lourd.svg"/>"##,
    );
    let chemin = ecrire(dossier.path(), "leger.svg", leger);
    let lue = dessiner_svg(&chemin, (100, 100), &jeton()).expect("lu");
    assert!(
        proche(pixel(&lue.image, 50, 50), ROUGE, 2),
        "{:?}",
        pixel(&lue.image, 50, 50)
    );
}

#[test]
fn svg_lie_refuse_avant_son_analyse_s_il_ne_tient_pas_dans_ce_qui_reste() {
    // Une entité de 8 Kio appelée cent fois : l'analyse recopie ses 800 Kio en morceaux
    // (3,2 Mio chiffrés), l'arbre ne les garde qu'une fois (pesé moins de 1 Mio). Avec 2 Mio de
    // reste, le SVG lié n'est pas analysé, et rien n'est pris ; avec 4 Mio, son poids l'est
    // (R375).
    let dossier = tempfile::tempdir().unwrap();
    let lie = appelle(&"x".repeat(8 << 10), &"&e;".repeat(100));
    ecrire(dossier.path(), "lie.svg", lie);
    let options = Options {
        resources_dir: Some(dossier.path().to_path_buf()),
        ..Options::default()
    };
    let lire = |reste: u64| {
        let reste = Arc::new(AtomicU64::new(reste));
        let resolveur = liens::resolveur(Arc::clone(&reste));
        let lu = (resolveur.resolve_string)("lie.svg", &options).is_some();
        (lu, reste.load(Ordering::Relaxed))
    };
    assert_eq!(lire(2 << 20), (false, 2 << 20));
    let (lu, reste) = lire(4 << 20);
    assert!(lu && reste < 4 << 20, "{lu} {reste}");
}

#[test]
fn svgz_lie_decompresse_dans_ce_qui_reste() {
    // Un SVGZ lié qui décompresse 100 000 octets en prend jusqu'à trois fois autant, avec ses
    // octets compressés : avec moins de reste, sa décompression s'arrête avant (R375).
    let compresse = Arc::new(gzip(&[b' '; 100_000]));
    let besoin = compresse.len() as u64 + 300_000;
    assert!(liens::decompressee(Arc::clone(&compresse), besoin - 1).is_none());
    assert_eq!(
        liens::decompressee(compresse, besoin).map(|svg| svg.len()),
        Some(100_000)
    );
}

#[test]
fn images_liees_prises_sur_ce_qui_reste_de_la_garde() {
    // Chaque `<image>` relit son fichier, et l'arbre garde ses octets : cent renvois à une même
    // image de 8 Mio en tiendraient 800. Ce qui reste de la garde en laisse passer deux ici.
    let dossier = tempfile::tempdir().unwrap();
    let image = dossier.path().join("a.png");
    png(&image, 64, 64, |x, y| [x as u8 * 4, y as u8 * 4, 0, 255]);
    let taille = fs::metadata(&image).unwrap().len();
    let resolveur = liens::resolveur(Arc::new(AtomicU64::new(taille * 5 / 2)));
    let options = Options {
        resources_dir: Some(dossier.path().to_path_buf()),
        ..Options::default()
    };
    let lue = || (resolveur.resolve_string)("a.png", &options).is_some();
    assert_eq!([lue(), lue(), lue()], [true, true, false]);
}
