//! Ce qui entre dans l'historique, et ce qui n'y entre pas.

use super::*;
use crate::liaison::essais::sejour_en_cours;

#[test]
fn cinq_dossiers_traverses_en_deux_secondes_n_entrent_pas() {
    let e = Essai::nouveau();
    for nom in ["b", "c", "d", "e", "f"] {
        e.aller(&e.chemin(nom));
        e.passer(400);
    }
    assert_eq!(retenus(), Vec::<PathBuf>::new());
    e.passer(2_599);
    assert_eq!(retenus(), Vec::<PathBuf>::new());
    e.passer(1);
    assert_eq!(retenus(), [e.chemin("f")]);
    // Et plus rien ne bat.
    assert!(!sejour_en_cours(e.numero));
}

/// Suspendue ou réduite, la fenêtre ne montre aucun dossier : le compte repart à son retour.
#[test]
fn une_fenetre_qui_ne_se_voit_pas_ne_note_rien() {
    let e = Essai::nouveau();
    e.passer(1_000);
    liaison::visibilite(e.numero, false);
    assert!(!sejour_en_cours(e.numero));
    e.passer(10_000);
    assert!(retenus().is_empty());
    liaison::visibilite(e.numero, true);
    e.passer(2_999);
    assert!(retenus().is_empty());
    liaison::suspendre(e.numero);
    assert!(!sejour_en_cours(e.numero));
    e.passer(10_000);
    assert!(retenus().is_empty());
}

#[test]
fn un_dossier_introuvable_n_entre_pas() {
    let e = Essai::nouveau();
    fs::remove_dir(e.chemin("b")).unwrap();
    e.aller(&e.chemin("b"));
    e.passer(10_000);
    assert_eq!(retenus(), Vec::<PathBuf>::new());
}

#[test]
fn agir_dans_un_dossier_le_note_aussitot() {
    let e = Essai::nouveau();
    e.action(Action::NouveauDossier);
    assert_eq!(retenus(), [e.chemin("a")]);
    assert!(!sejour_en_cours(e.numero));
}

#[test]
fn un_fichier_entre_une_fois_son_appli_lancee() {
    let e = Essai::avec(|racine| fs::write(racine.join(r"a\note.txt"), "").unwrap());
    let note = e.chemin(r"a\note.txt");
    e.fictif.lancements_en_panne.set(true);
    e.ouvrir(&note);
    assert_eq!(e.fictif.lances.borrow().len(), 1);
    assert!(retenus().is_empty(), "raté");
    e.fictif.lancements_en_panne.set(false);
    e.ouvrir(&note);
    assert_eq!(retenus(), std::slice::from_ref(&note));
    // VS Code sur ce fichier, un terminal dans son dossier.
    e.choisir(&[&note]);
    e.action(Action::VsCode);
    e.action(Action::Terminal);
    assert_eq!(retenus(), [e.chemin("a"), note]);
    let dossiers: Vec<_> = recents::avec(|r| {
        r.elements()
            .iter()
            .map(|e| e.est_dossier)
            .collect::<Vec<_>>()
    });
    assert_eq!(dossiers, [true, false]);
}

/// Le programme part, l'historique s'efface, puis Windows dit que le programme est parti.
#[test]
fn un_lancement_en_route_ne_ressuscite_pas_l_historique() {
    let e = Essai::avec(|racine| fs::write(racine.join(r"a\note.txt"), "").unwrap());
    let rang = e.rang(&e.chemin(r"a\note.txt"));
    (e.ui.global::<Panneaux>()).invoke_ouvrir_ligne(UN, rang);
    while e.fictif.lances.borrow().is_empty() {
        e.un_travail();
    }
    recents::effacer_tout();
    e.tourner();
    assert!(retenus().is_empty());
    // De même du séjour commencé avant.
    e.passer(10_000);
    assert!(retenus().is_empty());
}

#[test]
fn ce_que_recif_renomme_suit() {
    let e = Essai::nouveau();
    e.passer(3_000);
    e.deplacer("a", "z");
    assert_eq!(retenus(), [e.chemin("z")]);
}
