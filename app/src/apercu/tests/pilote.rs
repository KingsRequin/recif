//! Le pilote : une lecture par sujet, annulée et jetée quand le sujet change, les infos
//! immédiates, la dernière demande voulue de chaque sorte (R298).

use std::slice;

use recif_core::apercu::{Plusieurs, infos_immediates};

use super::*;
use crate::apercu::demandes::Sorte;
use crate::apercu::voulues::Voulues;

#[test]
fn reponse_perimee_jetee() {
    let mut b = Banc::retenu();
    let (a, autre) = (photo("a.jpg"), photo("b.jpg"));
    b.montrer(&a);
    let lecture_a = b.debut();
    b.montrer(&autre);
    let lecture_b = b.debut();
    assert_eq!(lecture_a.demande.chemin, chemin(&a));
    assert_eq!(lecture_b.demande.chemin, chemin(&autre));

    lecture_a.lacher();
    let reponse = b.reponse();
    assert_eq!(reponse.demande, lecture_a.demande);
    assert!(!b.apercu.recevoir(reponse), "réponse d'un sujet quitté");
    assert!(b.apercu.etat().lu.is_none());

    lecture_b.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert!(matches!(b.apercu.etat().lu, Some(Ok(Lu::Rien))));
    assert_eq!(b.apercu.etat().sujet, autre);
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn lecture_annulee_des_que_la_selection_change() {
    let mut b = Banc::new(|demande| {
        if demande.chemin.ends_with("a.jpg") {
            Conduite::JusquAuJeton
        } else {
            Conduite::Retenue
        }
    });
    let (a, autre) = (photo("a.jpg"), photo("b.jpg"));
    b.montrer(&a);
    let lecture_a = b.debut();
    b.montrer(&autre);
    let (finie, perimee) = b.fin();
    assert_eq!(finie, lecture_a.demande);
    assert!(
        perimee,
        "la lecture de A s'est arrêtée sans voir son jeton périmé"
    );
    let reponse = b.reponse();
    assert!(matches!(reponse.lu, Err(Echec::Annule)));
    assert!(!b.apercu.recevoir(reponse), "rien n'est montré pour A");
    assert!(b.apercu.etat().lu.is_none());

    // B, lui, va au bout.
    let lecture_b = b.debut();
    assert_eq!(lecture_b.demande.chemin, chemin(&autre));
    lecture_b.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert!(matches!(b.apercu.etat().lu, Some(Ok(Lu::Rien))));
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [lecture_a.demande, lecture_b.demande]);
}

#[test]
fn meme_sujet_ne_relance_pas() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    b.montrer(&a);
    b.montrer(&a);
    let lecture = b.debut();
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    // Montré de nouveau après sa réponse (un autre message de la barre) : rien ne repart.
    b.montrer(&a);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [lecture.demande]);
    assert!(matches!(b.apercu.etat().lu, Some(Ok(Lu::Rien))));
}

#[test]
fn infos_immediates_sans_lecture() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    let Sujet::Fichier { element, .. } = &a else {
        unreachable!()
    };
    b.montrer(&a);
    // Avant tout feu vert : ce que la liste sait, rien de lu.
    let immediates = infos_immediates(element, TYPE_JPEG);
    assert_eq!(b.apercu.etat().infos, immediates);
    assert!(b.apercu.etat().lu.is_none());

    // La lecture met ses infos en tête : celles de la liste restent en bas, à leur place.
    b.debut().lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    let mut attendues = vec![info_lue()];
    attendues.extend(immediates);
    assert_eq!(b.apercu.etat().infos, attendues);
}

#[test]
fn type_arrive_apres_le_sujet() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    let Sujet::Fichier { element, .. } = &a else {
        unreachable!()
    };
    // Le nom du type n'est pas encore lu : la ligne Type attend.
    b.apercu.montrer(a.clone(), None, "");
    b.debut().lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    // Le type arrive : seules les infos changent, sans relire, et l'info lue reste (R308).
    b.apercu.retyper(TYPE_JPEG);
    let mut attendues = vec![info_lue()];
    attendues.extend(infos_immediates(element, TYPE_JPEG));
    assert_eq!(b.apercu.etat().infos, attendues);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
    assert!(matches!(b.apercu.etat().lu, Some(Ok(Lu::Rien))));
}

#[test]
fn au_repos_apres_la_reponse() {
    let mut b = Banc::retenu();
    assert!(b.apercu.attentes().is_empty());
    assert!(b.apercu.chemins_attendus().is_empty());
    let sujet = photo("a.jpg");
    b.montrer(&sujet);
    assert_eq!(b.apercu.attentes(), ["aperçu"]);
    assert_eq!(b.apercu.chemins_attendus(), [chemin(&sujet)]);
    let lecture = b.debut();
    assert_eq!(b.apercu.attentes(), ["aperçu"]);
    lecture.lacher();
    let reponse = b.reponse();
    // Faite, mais pas encore reçue par le fil de l'interface.
    assert_eq!(b.apercu.attentes(), ["aperçu"]);
    assert!(b.apercu.recevoir(reponse));
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn selection_vide_ne_lance_rien() {
    let mut b = Banc::retenu();
    b.apercu.montrer(Sujet::Rien, None, "");
    assert!(b.apercu.attentes().is_empty());
    // Plusieurs éléments : le résumé se fait sans lecture (R284).
    let plusieurs = Sujet::Plusieurs(Plusieurs {
        nombre: 2,
        taille: Some(5_033_164),
        dossiers_mesures: 0,
        familles: vec![(Famille::Image, 2)],
        premiers: vec![element("a.jpg", false), element("b.jpg", false)],
    });
    b.apercu.montrer(plusieurs.clone(), None, "");
    assert_eq!(b.apercu.attentes(), ["images de l'aperçu"]);
    let attendus = b.apercu.chemins_attendus();
    let noms: Vec<_> = attendus.iter().filter_map(|c| c.file_name()).collect();
    assert_eq!(noms, ["a.jpg", "b.jpg"]);
    b.recevoir_les_images();
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.apercu.etat().sujet, plusieurs);
    assert_eq!(b.apercu.etat().infos.len(), 2, "le résumé seul");
    assert!(b.releve().is_empty());
}

#[test]
fn un_sujet_vide_oublie_le_precedent() {
    let mut b = Banc::retenu();
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    b.apercu.montrer(Sujet::Rien, None, "");
    assert_eq!(b.apercu.etat().sujet, Sujet::Rien);
    assert!(b.apercu.etat().infos.is_empty());
    lecture.lacher();
    let reponse = b.reponse();
    assert!(!b.apercu.recevoir(reponse));
    assert!(b.apercu.etat().lu.is_none());
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [lecture.demande]);
}

#[test]
fn dossier_parcouru() {
    let mut b = Banc::retenu();
    let projets = element("Projets", true);
    b.apercu
        .montrer(Sujet::Dossier(projets.clone()), None, "Dossier de fichiers");
    assert_eq!(
        b.apercu.etat().infos,
        infos_immediates(&projets, "Dossier de fichiers")
    );
    let lecture = b.debut();
    assert_eq!(lecture.demande.quoi, Quoi::Parcours);
    assert_eq!(lecture.demande.chemin, projets.chemin);
    lecture.lacher();
}

#[test]
fn le_cadre_va_dans_la_demande() {
    let mut b = Banc::retenu();
    b.apercu.carte(Some(carte((600, 400))), EN_GRAND, 1.0);
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    assert_eq!(lecture.demande.quoi, contenu((600, 400)));
    assert_eq!(lecture.demande.genre, Genre::Image);
    lecture.lacher();
}

#[test]
fn reponse_remplacee_jetee() {
    // Une réponse du sujet montré dont la demande n'est plus la dernière voulue de sa sorte
    // (un cadre dépassé) : jetée, même si elle finit après la voulue (R298).
    let mut b = Banc::retenu();
    b.apercu.carte(Some(carte((600, 400))), EN_GRAND, 1.0);
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    let depassee = DemandeApercu {
        quoi: contenu((300, 200)),
        ..lecture.demande.clone()
    };
    let reponse = ReponseApercu {
        demande: depassee,
        lu: Ok(Lu::Rien),
        infos: Vec::new(),
        duree_ms: 0,
    };
    assert!(!b.apercu.recevoir(reponse));
    assert!(b.apercu.etat().lu.is_none());
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn derniere_voulue_de_chaque_sorte() {
    let contenu = |cadre| demande(PathBuf::from(r"D:\a.jpg"), Genre::Image, contenu(cadre));
    let (petite, grande) = (contenu((300, 200)), contenu((600, 400)));
    let mut voulues = Voulues::default();
    assert!(!voulues.attend(Sorte::Contenu));
    voulues.vouloir(petite.clone());
    assert!(voulues.est_voulue(&petite));
    assert!(voulues.attend(Sorte::Contenu));
    assert_eq!(voulues.a_faire(), slice::from_ref(&petite));
    // Le cadre change : la demande du même contenu remplace l'ancienne.
    voulues.vouloir(grande.clone());
    assert!(!voulues.est_voulue(&petite));
    assert!(voulues.est_voulue(&grande));
    assert_eq!(voulues.a_faire(), slice::from_ref(&grande));
    // Sa réponse montrée, elle n'est plus à faire, mais reste la voulue.
    voulues.repondue(&grande);
    assert!(voulues.a_faire().is_empty());
    assert!(!voulues.attend(Sorte::Contenu));
    assert!(voulues.est_voulue(&grande));
    voulues.oublier();
    assert!(!voulues.est_voulue(&grande));
}
