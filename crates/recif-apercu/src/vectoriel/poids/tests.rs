//! La pesée des SVG sur leur XML : renvois déroulés, marqueurs recopiés, textes et feuilles de
//! style.

use std::fmt::Write as _;

use super::*;

fn poids(svg: &str) -> u64 {
    let options = resvg::usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    octets(&Document::parse_with_options(svg, options).unwrap())
}

fn svg(corps: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">{corps}</svg>"#
    )
}

#[test]
fn un_petit_dessin_pese_peu() {
    let deux = poids(&svg(
        r#"<rect width="1" height="1"/><rect width="1" height="1"/>"#,
    ));
    assert!(
        (3 * PAR_ELEMENT..3 * PAR_ELEMENT + 1000).contains(&deux),
        "{deux}"
    );
}

#[test]
fn le_texte_recopie_par_l_arbre_pese() {
    // Un texte qui a un retour chariot, ou une valeur d'attribut qui a un saut de ligne, est
    // réécrit par roxmltree dans une chaîne que l'arbre garde : elle pèse. Sans eux, l'arbre
    // emprunte le tampon du fichier, compté à part.
    let emprunte = poids(&svg("<desc>abcdefg</desc>"));
    assert_eq!(poids(&svg("<desc>abc\rdef</desc>")), emprunte + chaine(7));
    let attribut = poids(&svg(r#"<g a="abc def"/>"#));
    assert_eq!(poids(&svg("<g a=\"abc\ndef\"/>")), attribut + chaine(7));
}

#[test]
fn une_chaine_recopiee_pese_ce_que_le_tas_en_prend() {
    // Mesuré en release (`cout_des_chaines_recopiees`) : une chaîne de 1 à 8 octets en prend
    // 34,8 sur le tas, de 9 à 24 octets 52, de 25 à 40 octets 67,3, de 1 024 octets 1 139.
    for (longueur, tas) in [
        (1, 35),
        (8, 35),
        (9, 52),
        (24, 52),
        (25, 68),
        (1_024, 1_139),
    ] {
        assert!(chaine(longueur) >= tas, "{longueur} : {}", chaine(longueur));
    }
    // Une valeur d'un seul octet réécrite pèse sa chaîne entière.
    let espace = poids(&svg(r#"<g a=" "/>"#));
    assert_eq!(poids(&svg("<g a=\"\n\"/>")), espace + chaine(1));
}

#[test]
fn les_attributs_au_dela_de_cinq_par_element_pesent() {
    // Deux groupes de cinq attributs vides, puis de vingt : trois éléments (la racine, sans
    // attribut, et les deux groupes) en couvrent quinze, et quarante en laissent vingt-cinq de
    // plus, que l'arbre XML tient.
    let groupes = |attributs: usize| {
        let attributs: String = (0..attributs).map(|i| format!(r#" a{i}="""#)).collect();
        poids(&svg(&format!("<g{attributs}/>").repeat(2)))
    };
    assert_eq!(groupes(20), groupes(5) + 25 * PAR_ATTRIBUT);
    // Un élément sans attribut laisse sa part aux autres.
    let racine_et_un = poids(&svg(&format!(
        "<g{}/>",
        (0..10).map(|i| format!(r#" a{i}="""#)).collect::<String>()
    )));
    assert_eq!(racine_et_un, 2 * PAR_ELEMENT);
}

#[test]
fn un_use_recopie_ce_qu_il_designe() {
    let un = poids(&svg(r#"<defs><path id="p" d="M0 0 L10 10"/></defs>"#));
    let dix = poids(&svg(&format!(
        r##"<defs><path id="p" d="M0 0 L10 10"/></defs>{}"##,
        r##"<use xlink:href="#p"/>"##.repeat(10)
    )));
    let chemin = PAR_ELEMENT + 13 * PAR_OCTET;
    assert!(dix >= un + 10 * chemin, "{un} puis {dix}");
}

#[test]
fn une_bombe_de_use_pese_des_milliards() {
    // Dix niveaux de dix renvois : 10¹⁰ éléments déroulés.
    let mut corps = String::from(r#"<defs><rect id="n0" width="1" height="1"/>"#);
    for niveau in 1..=10 {
        let _ = write!(corps, r#"<g id="n{niveau}">"#);
        for _ in 0..10 {
            let _ = write!(corps, r##"<use href="#n{}"/>"##, niveau - 1);
        }
        corps.push_str("</g>");
    }
    corps.push_str(r##"</defs><use href="#n10"/>"##);
    assert!(poids(&svg(&corps)) > 10_000_000_000 * PAR_ELEMENT);
}

#[test]
fn un_renvoi_circulaire_ne_boucle_pas() {
    let cercle = poids(&svg(
        r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>"##,
    ));
    assert!(cercle < 10 * PAR_ELEMENT, "{cercle}");
}

#[test]
fn une_chaine_trop_profonde_est_trop_lourde() {
    // 2 000 renvois en chaîne, chacun désignant le suivant dans le fichier : la pesée descend
    // la chaîne et s'arrête à sa profondeur, sans épuiser la pile.
    let chaine = |ordre: &mut dyn Iterator<Item = u32>| {
        let mut corps = String::from(r#"<defs><rect id="n0" width="1" height="1"/>"#);
        for rang in ordre {
            let _ = write!(
                corps,
                r##"<g id="n{rang}"><use href="#n{}"/></g>"##,
                rang - 1
            );
        }
        corps.push_str(r##"</defs><use href="#n2000"/>"##);
        poids(&svg(&corps))
    };
    assert_eq!(chaine(&mut (1..=2000).rev()), u64::MAX);
    // Dans l'autre ordre, chaque maillon est déjà pesé quand le suivant le désigne : la pesée
    // reste plate, mais chaque maillon compte toute la chaîne qu'il déroule, bien au-delà de la
    // garde.
    assert!(chaine(&mut (1..=2000)) > 1 << 30);
}

#[test]
fn un_marqueur_se_recopie_a_chaque_sommet() {
    let marqueur = r#"<defs><marker id="m"><rect width="1" height="1"/><rect width="1" height="1"/></marker></defs>"#;
    let trace: String = (0..1000).map(|i| format!(" L{i} {i}")).collect();
    let au_milieu = poids(&svg(&format!(
        r##"{marqueur}<path d="M0 0{trace}" marker-mid="url(#m)"/>"##
    )));
    assert!(au_milieu > 1000 * 3 * PAR_ELEMENT, "{au_milieu}");
    // Aux bouts seulement : deux recopies.
    let aux_bouts = poids(&svg(&format!(
        r##"{marqueur}<path d="M0 0{trace}" marker-end="url(#m)"/>"##
    )));
    assert!(
        aux_bouts < 20 * PAR_ELEMENT + trace.len() as u64 * PAR_OCTET,
        "{aux_bouts}"
    );
}

#[test]
fn chaque_caractere_d_un_texte_compte() {
    let texte = poids(&svg(&format!("<text>{}</text>", "a".repeat(1000))));
    assert!(texte >= 1000 * PAR_CARACTERE, "{texte}");
    // Hors d'un texte (une feuille de style, un titre), les caractères ne sont pas des glyphes.
    let titre = poids(&svg(&format!("<title>{}</title>", "a".repeat(1000))));
    assert!(titre < 10 * PAR_ELEMENT, "{titre}");
}

#[test]
fn une_feuille_de_style_trop_longue_pour_ses_elements_est_trop_lourde() {
    let regles: String = (0..1000)
        .map(|i| format!(".c{i} {{ fill: red }}"))
        .collect();
    let elements = r#"<rect width="1" height="1"/>"#;
    assert_eq!(
        poids(&svg(&format!(
            "<style>{regles}</style>{}",
            elements.repeat(60_000)
        ))),
        u64::MAX
    );
    assert!(
        poids(&svg(&format!(
            "<style>{regles}</style>{}",
            elements.repeat(100)
        ))) < u64::MAX
    );
}
