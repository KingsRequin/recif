//! Une lettre tapée dans la liste (R836), et le résultat seul qu'Entrée ouvre (R838).

use recif_core::grille::Forme;

use super::*;
use crate::contenu::Defilement;

/// Défile la liste, en Détails, de `haut` pixels.
fn defiler(p: &Panneau, haut: f32) {
    p.partage().borrow_mut().defilement = Defilement {
        haut,
        forme: Some(Forme::details(784.0)),
        hauteur: 200.0,
    };
}

#[test]
fn chaque_filtre_montre_ses_premiers_resultats() {
    let tmp = tempfile::tempdir().unwrap();
    let fichiers: Vec<String> = (0..60).map(|i| format!("f{i:02}.txt")).collect();
    let fichiers: Vec<&str> = fichiers.iter().map(String::as_str).collect();
    remplir(tmp.path(), &[], &fichiers);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    let haut = |p: &Panneau| p.contenu().defilement.haut;

    // Un élément choisi plus bas ne retient pas la vue.
    p.choisir(|s, entrees| s.cliquer(entrees, 40, Modificateurs::default()));
    defiler(&p, 1100.0);
    p.ouvrir_recherche();
    p.filtrer("");
    assert_eq!(haut(&p), 1100.0, "ouvrir le champ ne filtre rien");
    p.ecrire_dans_la_recherche('f');
    assert_eq!(haut(&p), 0.0);
    assert_eq!(p.contenu().curseur(), Some(40), "le choix reste");

    // Défilés, les résultats gardent leur place quand le dossier se relit, ou que le même texte revient.
    defiler(&p, 310.0);
    p.actualiser();
    attendre(&mut p, &rx);
    p.filtrer("f");
    assert_eq!(haut(&p), 310.0);
    // Une lettre effacée change aussi les résultats ; la recherche fermée, non.
    p.filtrer("");
    assert_eq!(haut(&p), 0.0);
    defiler(&p, 310.0);
    p.fermer_recherche();
    assert_eq!(haut(&p), 310.0);
}

#[test]
fn chaque_lettre_s_ajoute_et_filtre() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["Étés"], &["etang.txt", "notes.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);

    p.ecrire_dans_la_recherche('E');
    assert_eq!(texte_cherche(&p), Some("E"), "ouverte avec sa lettre");
    assert_eq!(noms(&p), ["Étés", "etang.txt", "notes.txt"]);
    p.ecrire_dans_la_recherche('t');
    assert_eq!(texte_cherche(&p), Some("Et"));
    assert_eq!(noms(&p), ["Étés", "etang.txt"]);
    p.ecrire_dans_la_recherche('é');
    assert_eq!(noms(&p), ["Étés"], "sans casse ni accents");
    // Fermée, elle repart de zéro.
    p.fermer_recherche();
    p.ecrire_dans_la_recherche('n');
    assert_eq!(texte_cherche(&p), Some("n"));
}

#[test]
fn un_resultat_seul_demande_une_recherche_et_une_lecture_finie() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["seul.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    p.filtrer("s");
    assert!(!p.un_seul_resultat(), "la lecture peut en trouver d'autres");
    attendre(&mut p, &rx);
    assert!(p.un_seul_resultat());
    p.filtrer("");
    assert!(!p.un_seul_resultat(), "un champ vide ne trouve rien");
    p.filtrer("s");
    assert!(p.un_seul_resultat());
    p.filtrer("sx");
    assert!(!p.un_seul_resultat());
}
