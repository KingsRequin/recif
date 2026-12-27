use super::*;
use crate::image::entete::MEMOIRE_AU_PLUS;

/// Le chiffrage du SVG `texte`, qui ne se refuse pas d'office.
fn chiffre(texte: &str) -> Chiffrage {
    chiffrer(texte).expect("chiffré")
}

#[test]
fn le_texte_du_fichier_compte_cinq_fois_et_son_tampon_une() {
    // Une entité de 1 000 octets appelée dix fois, parmi quatre déclarations, et une section
    // CDATA : quinze morceaux. Dix `<` réservent dix nœuds (il y en a cinq : la racine, `svg`,
    // `desc`, son texte et sa section). Le texte du fichier compte son tampon et cinq copies,
    // le texte développé quatre, et le texte de `desc`, réécrit, sa chaîne.
    let texte = format!(
        r#"<!DOCTYPE svg [<!ENTITY a "{}"><!ENTITY b ""><!ENTITY c ""><!ENTITY d "">]><svg><desc>{}<![CDATA[y]]></desc></svg>"#,
        "x".repeat(1000),
        "&a;".repeat(10)
    );
    let c = chiffre(&texte);
    let longueur = texte.len() as u64;
    assert_eq!(
        c.memoire,
        longueur
            + longueur * 5
            + 10_000 * 4
            + (10 + 4 + 1) * PAR_MORCEAU
            + 10 * PAR_NOEUD
            + PAR_CHAINE
    );
    assert_eq!(c.comparaisons, 10 * 4);
    // Ce que la conversion garde hors de l'arbre : le tampon. Le texte développé se pèse sur
    // l'arbre, qui le recopie.
    assert_eq!(c.gardes, longueur);
    assert!(c.tient(MEMOIRE_AU_PLUS));
}

#[test]
fn chaque_declaration_d_espace_de_noms_recopie_une_liaison_par_prefixe() {
    // Dix préfixes déclarés à la racine, puis cinq enfants qui redéclarent l'espace de noms
    // par défaut : quinze déclarations de onze préfixes, quinze fois onze copies au plus.
    let declarations: String = (0..10).map(|i| format!(r#" xmlns:p{i}="u""#)).collect();
    let texte = format!(
        r#"<svg{declarations}>{}</svg>"#,
        r#"<div xmlns="u"/>"#.repeat(5)
    );
    let c = chiffre(&texte);
    // Le texte (son tampon et cinq copies), sept `<` et sept nœuds, quinze `=`, les copies.
    let longueur = texte.len() as u64;
    assert_eq!(
        c.memoire,
        longueur * 6 + 7 * PAR_NOEUD + 15 * PAR_ATTRIBUT + 15 * 11 * PAR_COPIE
    );
    assert_eq!(c.gardes, longueur + 15 * 11 * GARDE_PAR_COPIE);
    // Les copies comparées deux fois, les recherches (six balises, quinze attributs) parmi
    // onze liaisons, les paires d'attributs de la racine.
    assert_eq!(c.comparaisons, 2 * 15 * 11 + 11 * 21 + 45);
}

#[test]
fn chaque_chaine_recopiee_compte() {
    // Deux valeurs et deux textes réécrits par roxmltree, chacun dans sa chaîne : leurs octets
    // comptent avec le texte du fichier, et chaque chaîne ce que le tas prend en plus. Les
    // adresses réécrites restent, de plus, dans ce que la conversion garde.
    let texte = |valeur: &str, texte: &str| {
        format!(r#"<svg><g a="{valeur}" b="{valeur}"/>{texte}<desc>{texte}</desc></svg>"#)
    };
    let empruntes = chiffre(&texte(" ", " "));
    let reecrits = chiffre(&texte("\n", "\r"));
    assert_eq!(reecrits.memoire, empruntes.memoire + 4 * PAR_CHAINE);
    assert_eq!(reecrits.gardes, empruntes.gardes);
    let adresse = |valeur: &str| chiffre(&format!(r#"<svg xmlns:p="{valeur}"/>"#));
    assert_eq!(
        adresse("a\nb").gardes,
        adresse("a b").gardes + poids::chaine(3)
    );
}

#[test]
fn les_reserves_de_roxmltree_comptent() {
    // Un `=` réserve un attribut, au plus un pour cinq octets.
    let texte = format!("<svg><desc>{}</desc></svg>", "=".repeat(1000));
    let longueur = texte.len() as u64;
    assert_eq!(
        chiffre(&texte).memoire,
        longueur * 6 + 4 * PAR_NOEUD + longueur / 5 * PAR_ATTRIBUT
    );
    // Cent éléments suivis d'un texte : 102 `<` réservent 102 nœuds, mais il y en a 202 ; le
    // vecteur double à 204 places, et tient l'ancien pendant qu'il s'y recopie.
    let texte = format!("<svg>{}</svg>", "<g/>x".repeat(100));
    let longueur = texte.len() as u64;
    assert_eq!(
        chiffre(&texte).memoire,
        longueur * 6 + (204 + 102) * PAR_NOEUD
    );
}

#[test]
fn un_vecteur_trop_petit_double_jusqu_a_tenir() {
    assert_eq!(pointe(10, 10), 10);
    assert_eq!(pointe(10, 11), 20 + 10);
    assert_eq!(pointe(3, 7), 12 + 6);
    // Un vecteur sans réserve commence à quatre places.
    assert_eq!(pointe(0, 1), 4 + 2);
    assert_eq!(pointe(0, 0), 0);
}

#[test]
fn au_dela_de_la_garde_ou_du_plafond_l_analyse_ne_tient_pas() {
    let c = Chiffrage {
        memoire: MEMOIRE_AU_PLUS,
        comparaisons: COMPARAISONS_AU_PLUS,
        gardes: 0,
    };
    assert!(c.tient(MEMOIRE_AU_PLUS));
    // Ce qui reste de la garde pour un SVG lié.
    assert!(!c.tient(MEMOIRE_AU_PLUS - 1));
    assert!(
        !Chiffrage {
            memoire: MEMOIRE_AU_PLUS + 1,
            ..c
        }
        .tient(MEMOIRE_AU_PLUS)
    );
    assert!(
        !Chiffrage {
            comparaisons: COMPARAISONS_AU_PLUS + 1,
            ..c
        }
        .tient(MEMOIRE_AU_PLUS)
    );
}

#[test]
fn une_entite_balisee_se_refuse_d_office() {
    assert_eq!(
        chiffrer(r#"<!DOCTYPE svg [<!ENTITY a "<g/>">]><svg/>"#),
        None
    );
}
