//! Les affichages retenus par dossier : lus au lancement, écrits peu après le dernier réglage.

use std::time::Duration;

use recif_core::stockage::lire_json;
use recif_core::vues::{Affichage, GenreVue, Vue};

use super::session::Banc;
use super::*;

fn affichage(genre: GenreVue) -> Affichage {
    Affichage {
        vue: Vue {
            genre,
            ..Vue::default()
        },
        ..Affichage::default()
    }
}

/// L'état écrit, une fois l'écrivain passé.
fn ecrit(b: &Banc) -> Etat {
    b.vie(|vie| assert!(vie.ecrivain.vider(Duration::from_secs(60))));
    lire_json::<Etat>(&b.chemin("etat.json")).valeurs
}

#[test]
fn les_affichages_s_ecrivent_une_fois_apres_le_dernier_reglage() {
    let b = Banc::vide();
    let (a, c) = (b.chemin("a"), b.chemin("c"));
    vues::retenir(&a, &affichage(GenreVue::Compacte));
    b.passer(Duration::from_millis(400));
    vues::retenir(&c, &affichage(GenreVue::Compacte));
    b.passer(Duration::from_millis(499));
    assert!(
        ecrit(&b).vues.est_vide(),
        "le dernier réglage repart de zéro"
    );
    b.passer(Duration::from_millis(1));
    let lus = ecrit(&b).vues;
    assert_eq!(lus.de(&a), affichage(GenreVue::Compacte));
    assert_eq!(lus.de(&c), affichage(GenreVue::Compacte));
    assert!(!b.vie(|vie| vie.minuterie_vues.running()), "rien au repos");
}

#[test]
fn les_affichages_sont_ecrits_avant_l_arret() {
    let b = Banc::vide();
    vues::retenir(&b.chemin("a"), &affichage(GenreVue::Compacte));
    b.vie(Vie::ranger_la_session);
    assert_eq!(
        ecrit(&b).vues.de(&b.chemin("a")),
        affichage(GenreVue::Compacte)
    );
    assert!(!b.vie(|vie| vie.minuterie_vues.running()));
}

#[test]
fn les_affichages_ecrits_reviennent_au_lancement() {
    let b = Banc::vide();
    let a = b.chemin("a");
    vues::retenir(&a, &affichage(GenreVue::Compacte));
    b.vie(Vie::ecrire);
    let etat = ecrit(&b);
    vues::avec_retenues(|vues| *vues = Default::default());
    drop(Vie::nouvelle(etat, Ecrivain::aucun(), true));
    let lu = vues::avec_retenues(|vues| vues.de(&a));
    assert_eq!(lu, affichage(GenreVue::Compacte));
}

#[test]
fn un_dossier_renomme_par_recif_garde_son_affichage() {
    let b = Banc::vide();
    vues::retenir(&b.chemin(r"a\sous"), &affichage(GenreVue::Compacte));
    b.vie(Vie::ecrire);
    b.deplacer(&[("a", "z")]);
    let suivi = vues::avec_retenues(|vues| vues.de(&b.chemin(r"z\sous")));
    assert_eq!(suivi, affichage(GenreVue::Compacte));
    b.passer(Duration::from_millis(500));
    assert_eq!(ecrit(&b).vues.de(&b.chemin(r"z\sous")), suivi);
}
