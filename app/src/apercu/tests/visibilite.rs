//! La visibilité de l'aperçu (R296) : fermé, caché de lui-même, fenêtre réduite ou cachée, il ne
//! lit rien ; revenu, il lit son sujet, même inchangé.

use super::*;

#[test]
fn apercu_ferme_ne_lit_rien() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    b.apercu.voir(Visibilite::Ferme);
    assert!(!b.apercu.est_visible());
    b.montrer(&a);
    assert!(b.apercu.attentes().is_empty(), "aucune lecture ne part");
    assert!(b.apercu.travaux.au_repos());
    assert!(b.releve().is_empty());
    assert_eq!(b.apercu.etat().sujet, a, "le sujet est tenu à jour");

    b.apercu.voir(Visibilite::Vu);
    assert!(b.apercu.est_visible());
    assert_eq!(b.apercu.attentes().len(), 1, "une demande pour A");
    let lecture = b.debut();
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert_eq!(b.releve(), [lecture.demande]);
    assert!(matches!(b.apercu.etat().lu, Some(Ok(Lu::Rien))));
}

#[test]
fn fermer_pendant_une_lecture_l_annule() {
    let mut b = Banc::new(|_| Conduite::JusquAuJeton);
    let a = photo("a.jpg");
    b.montrer(&a);
    let lecture = b.debut();
    b.apercu.voir(Visibilite::Ferme);
    let (finie, perimee) = b.fin();
    assert_eq!(finie, lecture.demande);
    assert!(perimee, "la lecture de A a vu son jeton périmé");
    let reponse = b.reponse();
    assert!(matches!(reponse.lu, Err(Echec::Annule)));
    assert!(!b.apercu.recevoir(reponse), "rien n'est montré pour A");
    assert!(b.apercu.etat().lu.is_none());
    assert!(b.apercu.attentes().is_empty(), "les voulues sont vidées");
}

#[test]
fn revenu_visible_relit_le_meme_sujet() {
    // `montrer` sort tôt pour un même sujet : revenu visible, l'aperçu relit quand même, car ce
    // qu'il montrait a été oublié à la fermeture.
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    b.montrer(&a);
    let premiere = b.debut();
    premiere.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));

    b.apercu.voir(Visibilite::Ferme);
    assert!(b.apercu.etat().lu.is_none(), "rien n'est gardé fermé");
    b.montrer(&a);
    b.apercu.voir(Visibilite::Vu);
    let seconde = b.debut();
    assert_eq!(seconde.demande.chemin, chemin(&a));
    assert_ne!(seconde.demande.generation, premiere.demande.generation);
    seconde.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert_eq!(b.releve().len(), 2);
}

#[test]
fn meme_visibilite_ne_relance_rien() {
    // Un changement de place qui garde l'aperçu visible ne relance rien.
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    b.montrer(&a);
    let lecture = b.debut();
    b.apercu.voir(Visibilite::Vu);
    lecture.lacher();
    let reponse = b.reponse();
    assert!(
        b.apercu.recevoir(reponse),
        "la lecture en cours vaut toujours"
    );
    assert_eq!(b.releve(), [lecture.demande]);
    b.apercu.voir(Visibilite::Ferme);
    b.apercu.voir(Visibilite::Ferme);
    b.apercu.voir(Visibilite::Vu);
    let relue = b.debut();
    relue.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert_eq!(b.releve().len(), 2, "une seule relecture au retour");
}
