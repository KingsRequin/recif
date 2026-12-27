//! Ce qui ne se lit pas : ce que l'aperçu en dit, et ce que le lecteur reçoit.

use super::*;

#[test]
fn une_video_illisible_le_dit_et_arrete_le_lecteur() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Erreur);
    assert_eq!(s.ordres(), [Arreter], "les 30 s s'arment");
    let v = vue(s.b.apercu.etat());
    assert_eq!(v.message, "Aperçu impossible : le fichier est illisible.");
    assert!(s.b.apercu.lire_ou_pause(s.t).is_empty());
    assert_eq!(s.apres(ms(30_000)), [Liberer]);
    assert_eq!(vue(s.b.apercu.etat()).message, v.message);
}

#[test]
fn lecteur_absent_dit_absent() {
    let mut s = Salle::sur("a.mp4");
    s.b.recevoir_les_images();
    s.dit(EvenementLecteur::Absent);
    let v = vue(s.b.apercu.etat());
    assert_eq!(v.message, "Le lecteur de Récif est absent.");
    assert!(v.peut_ouvrir, "le bouton Ouvrir");
    assert_eq!(v.genre, GenreVue::Video, "sous l'affiche");
    // Sans affiche, la fiche.
    let mut s = Salle::sur("sans affiche.mp4");
    s.b.recevoir_les_images();
    assert_eq!(vue(s.b.apercu.etat()).genre, GenreVue::Video);
    s.dit(EvenementLecteur::Absent);
    let v = vue(s.b.apercu.etat());
    assert_eq!(v.genre, GenreVue::Fiche);
    assert_eq!(v.message, "Le lecteur de Récif est absent.");
}

#[test]
fn la_fenetre_pas_prete_fait_attendre() {
    let mut s = Salle::nouvelle(Some((640, 360)));
    s.choisir(&film("a.mp4"));
    s.t += DELAI;
    let (ordres, delai) = s.b.apercu.suivre_la_lecture(FOND, false, s.t);
    assert!(ordres.is_empty() && delai.is_some());
    assert_eq!(s.ordres(), [charger("a.mp4")]);
}

#[test]
fn une_video_en_echec_se_relit_quand_le_fichier_change() {
    // Choisie pendant sa copie, elle est illisible ; finie, elle se lit.
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Erreur);
    assert_eq!(s.ordres(), [Arreter]);
    let mut entiere = film("a.mp4");
    if let Sujet::Fichier { element, .. } = &mut entiere {
        element.taille += 1;
    }
    s.choisir(&entiere);
    assert_eq!(vue(s.b.apercu.etat()).message, "");
    assert_eq!(s.apres(DELAI), [charger("a.mp4")]);
}
