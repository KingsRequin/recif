//! Ce que les outils confient au chantier : leurs demandes, leurs étiquettes dans Ctrl+Z, et le bouton « Annuler » d'un
//! avis.

use recif_core::etiquettes::{Cible, Couleur, Etiquettes, Retrait};

use super::*;

fn copier(b: &mut Banc, nom: &str) {
    let source = PathBuf::from(r"C:\a").join(nom);
    let copie = depot(vec![source], r"C:\d".into(), EffetsDepot::COPIE);
    let _ = b.chantier.deposer(copie);
    let _ = b.au_repos();
}

/// Trois éléments viennent de recevoir une étiquette.
fn un_retrait() -> Retrait {
    let cibles = [1, 2, 3].map(|numero| Cible {
        chemin: format!(r"C:\a\{numero}").into(),
        identite: None,
        creation: numero,
    });
    Etiquettes::default().poser(&cibles, Some(Couleur::Rouge), 0)
}

#[test]
fn ctrl_z_defait_les_etiquettes_a_leur_place() {
    let mut b = simule();
    copier(&mut b, "x");
    let retrait = un_retrait();
    b.chantier.noter_sur_les_etiquettes(retrait.clone());
    let libelle = "l'étiquette de 3 éléments";
    assert_eq!(b.chantier.annulable().as_deref(), Some(libelle));
    let defaire = Suite::DefaireSurLesEtiquettes {
        fenetre: FENETRE,
        rang: 2,
        retrait: retrait.clone(),
    };
    assert_eq!(b.chantier.annuler(FENETRE), std::slice::from_ref(&defaire));
    // Les étiquettes n'ont pas pu : il revient à sa place, sous une copie faite depuis.
    copier(&mut b, "z");
    b.chantier.rendre_aux_etiquettes(2, retrait.clone());
    let premier = b.chantier.annulable();
    assert_eq!(premier.as_deref(), Some("la copie de 1 élément"));
    // Le bouton de l'avis le défait, où qu'il soit, une seule fois.
    let defait = b
        .chantier
        .annuler_sur_les_etiquettes(FENETRE, retrait.clone());
    assert_eq!(defait, [defaire]);
    let encore = b.chantier.annuler_sur_les_etiquettes(FENETRE, retrait);
    assert_eq!(encore, []);
    assert_eq!(
        b.fictif.demandes.borrow().len(),
        2,
        "le disque n'y est pour rien"
    );
}

/// « Annuler », dans l'avis d'une opération, ne défait jamais une autre qu'elle.
#[test]
fn le_bouton_d_un_avis_ne_defait_que_son_operation() {
    let mut b = simule();
    copier(&mut b, "x");
    copier(&mut b, "z");
    let suites = b.chantier.annuler_l_operation(FENETRE, 1);
    let dit = "Autre chose a été fait depuis : Ctrl+Z défait d'abord le plus récent.";
    assert_eq!(avis(&suites), [dit]);
    assert_eq!(b.fictif.demandes.borrow().len(), 2);
    let _ = b.chantier.annuler_l_operation(FENETRE, 2);
    let _ = b.au_repos();
    let demandes = b.fictif.demandes.borrow().clone();
    assert!(
        matches!(demandes[2..], [Demande::Inverse(_)]),
        "{demandes:?}"
    );
    // Déjà défaite : rien n'a été fait depuis, et rien ne reste à faire.
    assert_eq!(b.chantier.annuler_l_operation(FENETRE, 2), []);
    assert_eq!(b.fictif.demandes.borrow().len(), 3);
}
