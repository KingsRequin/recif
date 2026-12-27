//! Les noms de type : jamais le nom technique de la classe d'une extension.

use super::*;

#[test]
fn le_nom_technique_de_la_classe_ne_se_montre_pas() {
    let classes = ["Unknown".to_owned(), "txtfile".to_owned()];
    assert_eq!(nom_lisible("txtfile".into(), &classes), None);
    assert_eq!(nom_lisible("TxtFile ".into(), &classes), None);
    assert_eq!(nom_lisible("   ".into(), &[]), None);
    assert_eq!(
        nom_lisible("Document texte".into(), &classes),
        Some("Document texte".into())
    );
    assert_eq!(
        nom_lisible("Fichier GODOT".into(), &[]),
        Some("Fichier GODOT".into())
    );
}

#[test]
fn le_registre_ne_fait_jamais_montrer_une_classe() {
    // Il arrive que `.gitattributes` déclare `txtfile`, dont la clé manque : Windows en rend
    // le nom. Ailleurs, la classe a son nom lisible. Dans les deux cas, jamais une classe.
    for extension in ["gitattributes", "txt", "ini", "png"] {
        let classes = classes_de(extension);
        let nom = lire_nom_de_type(extension);
        assert!(
            nom.as_ref()
                .is_none_or(|n| !classes.iter().any(|c| c.eq_ignore_ascii_case(n))),
            "{extension} : {nom:?}, classes {classes:?}"
        );
    }
}
