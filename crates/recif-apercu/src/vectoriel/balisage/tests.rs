use super::*;

/// Le balisage de `texte`, sans entité : une valeur se développe en elle-même.
fn compte(texte: &str) -> Balisage {
    balisage(texte, |valeur| valeur.len() as u64).expect("compté")
}

/// Le texte de chaque balise ouvrante de `texte`, après son `<`.
fn ouvrantes(texte: &str) -> impl Iterator<Item = &str> {
    texte
        .split('<')
        .skip(1)
        .filter(|segment| sorte(segment) == Sorte::Ouvrante)
}

#[test]
fn chaque_xmlns_d_une_balise_est_une_declaration() {
    // Le SVG, xlink, un préfixe et l'espace de noms par défaut redéclarés dans des enfants : quatre
    // déclarations de trois préfixes. Un `xmlns` hors d'une balise ne compte pas.
    let texte = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><g xmlns:p="u"/><div xmlns="http://www.w3.org/1999/xhtml"/><!-- xmlns:q --><desc>xmlns:r</desc></svg>"#;
    let b = compte(texte);
    assert_eq!((b.declarations, b.prefixes), (4, 3));
    // Une balise dans un commentaire compte (un majorant).
    let b = compte(r#"<svg xmlns="u"><!-- <g xmlns:q="u"/> --></svg>"#);
    assert_eq!((b.declarations, b.prefixes), (2, 2));
    // Un texte vide n'a que la racine du document.
    let vide = Balisage {
        noeuds: 1,
        ..Balisage::default()
    };
    assert_eq!(compte(""), vide);
}

#[test]
fn une_partie_locale_xmlns_declare_l_espace_de_noms_par_defaut() {
    // roxmltree prend pour `xmlns` tout nom de partie locale `xmlns`, quel que soit son préfixe :
    // `z:xmlns` et `p:xmlns` redéclarent l'espace de noms par défaut, comme `xmlns`. Quatre
    // déclarations de deux préfixes (le défaut et `p`).
    let b = compte(r#"<svg xmlns="u" xmlns:p="u"><g z:xmlns="u"/><g p:xmlns="u"/></svg>"#);
    assert_eq!((b.declarations, b.prefixes), (4, 2));
    // `xmlns:xmlns` déclare le préfixe `xmlns`, distinct du défaut.
    let b = compte(r#"<svg xmlns="u"><g xmlns:xmlns="u"/></svg>"#);
    assert_eq!((b.declarations, b.prefixes), (2, 2));
    // Son adresse se compare comme les autres : 256 octets au plus, entités développées.
    assert!(balisage("<g z:xmlns='&u;'/>", |_| 256).is_some());
    assert!(balisage("<g z:xmlns='&u;'/>", |_| 257).is_none());
}

#[test]
fn une_adresse_reecrite_se_compte() {
    // roxmltree réécrit l'adresse qui a un renvoi (développé), une tabulation, un saut de ligne
    // ou un retour chariot, et garde la copie ; les autres empruntent le texte du fichier.
    let b = balisage(
        "<svg xmlns='u' xmlns:p='&u;' xmlns:q='a\tb'><g z:xmlns='a\nb'/><g xmlns='\r'/></svg>",
        |valeur| {
            if valeur == "&u;" {
                40
            } else {
                valeur.len() as u64
            }
        },
    )
    .expect("compté");
    assert_eq!(
        (b.adresses_reecrites, b.octets_des_adresses),
        (4, 40 + 3 + 3 + 1)
    );
}

#[test]
fn chaque_texte_ou_valeur_reecrit_se_compte() {
    // roxmltree range dans une chaîne à lui chaque valeur d'attribut qui a un renvoi, une
    // tabulation, un saut de ligne ou un retour chariot, chaque texte qui a un renvoi ou un
    // retour chariot, chaque section CDATA qui a un retour chariot.
    let texte = "<svg a='&u;' b='x\ty' c='\n' d='\r' e='z'><g/>\r<desc>&amp;</desc>\t\
                 <![CDATA[\r]]><![CDATA[&]]><g f='&#9;'/></svg>";
    assert_eq!(compte(texte).chaines, 4 + 2 + 1 + 1);
    // Ni une valeur, ni un texte, ni une section qui n'ont rien de tel ; ni le prologue.
    assert_eq!(
        compte("<?xml version='1.0'?>\r\n<svg a='z'>\n<desc> </desc><![CDATA[]]></svg>").chaines,
        0
    );
}

#[test]
fn chaque_balise_ouvrante_lit_ses_attributs() {
    // Un `=` ou un `>` dans une valeur, de l'une ou l'autre sorte de guillemets, ne compte pas ;
    // ni un texte, un commentaire, une instruction, une section CDATA ou une balise fermante.
    let texte = r#"<?xml version="1.0"?><svg a="1" b='2'><g c="x=y" d='">'/><desc>e = f</desc><!-- g=h --><![CDATA[i=j]]></svg>"#;
    let lus: Vec<Vec<(&str, &str)>> = ouvrantes(texte).map(|b| attributs(b).collect()).collect();
    assert_eq!(
        lus,
        [
            vec![("a", "1"), ("b", "2")],
            vec![("c", "x=y"), ("d", "\">")],
            vec![]
        ]
    );
    let b = compte(texte);
    assert_eq!((b.recherches, b.paires), (3 + 3 + 1, 1 + 1));
    // Des espaces autour du `=`, un préfixe, un nom qui suit une valeur sans espace.
    let lus: Vec<(&str, &str)> = attributs("g  a = '1'\n xlink:href=\"#x\"b='2'/>").collect();
    assert_eq!(lus, [("a", "1"), ("xlink:href", "#x"), ("b", "2")]);
    // Une balise sans fin s'arrête au `<` suivant, qu'aucune valeur ne contient.
    let nombres: Vec<usize> = ouvrantes("<g a='' b=''<g c=''/>")
        .map(|b| attributs(b).count())
        .collect();
    assert_eq!(nombres, [2, 1]);
}

#[test]
fn chaque_segment_a_sa_sorte() {
    let sortes: Vec<Sorte> = r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY a "">]><?xml-stylesheet href="s.css"?><svg><!-- c --><![CDATA[d]]></svg>"#
        .split('<')
        .skip(1)
        .map(sorte)
        .collect();
    use Sorte::*;
    assert_eq!(
        sortes,
        [
            Declaration,
            Declaration,
            Declaration,
            Commentaire,
            Ouvrante,
            Commentaire,
            Section,
            Fermante
        ]
    );
}

#[test]
fn les_noeuds_les_chevrons_et_les_egalites_se_comptent() {
    // La racine, `svg`, l'instruction, le commentaire, `g`, la section CDATA et quatre textes
    // (après `svg`, le commentaire, `g` et la section) ; rien pour le texte qui suit le DTD ou
    // une déclaration, avant la racine. Un `=` compte partout, même dans un texte.
    let texte = r#"<?xml version="1.0"?>
<!DOCTYPE svg [<!ENTITY a "">]>
<svg> <?pi x?><!-- c -->t<g a="1"/>u<![CDATA[d=e]]>v</svg>"#;
    let b = compte(texte);
    assert_eq!(b.chevrons, 9);
    assert_eq!(b.egalites, 3);
    assert_eq!(b.noeuds, 1 + 5 + 4);
    assert_eq!(b.sections, 1);
}

#[test]
fn le_texte_qui_suit_un_segment_enfoui_compte() {
    // Après le début de la racine, `<!y` et `<?xml` ne sont que du texte d'un commentaire (ou
    // d'une instruction, d'une section CDATA) : le texte qui suit le commentaire est un nœud.
    // La racine du document, `svg`, deux commentaires et deux textes.
    let b = compte("<svg><!--<!y-->x<!--<?xml ?>-->y</svg>");
    assert_eq!(b.noeuds, 1 + 1 + 2 + 2);
    // Dans le prologue, roxmltree n'accepte aucun texte : la racine du document, le
    // commentaire et `svg`.
    assert_eq!(compte("<!-- c -->\n<svg/>").noeuds, 3);
}

#[test]
fn les_paires_d_un_element_sont_comparees_jusqu_au_plafond_de_roxmltree() {
    let element = |n: usize| {
        let attributs: String = (0..n).map(|i| format!(" a{i}=''")).collect();
        format!("<g{attributs}/>")
    };
    assert_eq!(compte(&element(1_000)).paires, 1_000 * 999 / 2);
    // Au-delà de 65 535 attributs, roxmltree refuse l'élément sans les comparer.
    assert_eq!(compte(&element(70_000)).paires, 65_535 * 65_534 / 2);
}

#[test]
fn un_nom_ou_une_adresse_de_plus_de_256_octets_se_refuse() {
    let n = |n: usize| "n".repeat(n);
    let lu = |texte: &str| balisage(texte, |valeur| valeur.len() as u64).is_some();
    // Le nom local ou le préfixe d'un attribut, le préfixe d'une déclaration.
    assert!(lu(&format!("<g {}=''/>", n(256))));
    assert!(!lu(&format!("<g {}=''/>", n(257))));
    assert!(lu(&format!("<g {}:{}=''/>", n(256), n(256))));
    assert!(!lu(&format!("<g {}:a=''/>", n(257))));
    assert!(!lu(&format!("<g a:{}=''/>", n(257))));
    assert!(!lu(&format!("<g xmlns:{}='u'/>", n(257))));
    // L'adresse d'un espace de noms, telle que la développe `longueur_developpee`.
    assert!(lu(&format!("<g xmlns='{}'/>", n(256))));
    assert!(!lu(&format!("<g xmlns:p='{}'/>", n(257))));
    assert!(balisage("<g xmlns='&u;'/>", |_| 256).is_some());
    assert!(balisage("<g xmlns='&u;'/>", |_| 257).is_none());
    // La valeur d'un autre attribut n'est pas une adresse.
    assert!(lu(&format!("<g a='{}'/>", n(1_000))));
}
