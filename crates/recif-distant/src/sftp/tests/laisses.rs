//! Ce qu'une session coupée a laissé là-bas (R2213).

use recif_core::distant::{Alias, Hote, nom_provisoire};

use super::ecrire::*;
use super::*;
use crate::carnet::{Carnet, Suivi};

/// L'écriture suivante dans ce dossier efface ce qu'une session coupée y a laissé, et rien d'autre.
#[test]
fn un_provisoire_qui_n_est_pas_au_carnet_reste() {
    let serveur = un_dossier();
    let ici = tempfile::tempdir().unwrap();
    let note = chemin("/srv/d").joindre(&nom_provisoire(1));
    let (mut s, octets) = (session_notee(&serveur, ici.path()), contenu(20 * BLOC));
    serveur.etat().ecriture.recoit = Some(10 * BLOC);
    let source = &mut Cursor::new(&octets);
    let taille = octets.len() as u64;
    let voulu = Voulu::default();
    let fait = s.ecrire_provisoire(&note, source, taille, &voulu, &jeton(), &mut |_| {});
    assert_eq!(fait, Err(Panne::Coupee));
    drop(s);
    serveur.etat().ecriture.recoit = None;
    assert!(serveur.etat().fichier(&note.affiche()).is_some());
    assert_eq!(laisses(ici.path(), "/srv/d"), std::slice::from_ref(&note));

    // Le même nom, mais personne ne l'a noté : c'est peut-être celui d'un autre PC.
    let inconnu = chemin("/srv/d").joindre(&nom_provisoire(2)).affiche();
    serveur
        .etat()
        .poser(&inconnu, Contenu::Fichier(b"x".to_vec()));
    // Une écriture ailleurs ne va pas voir ici.
    let mut s = session_notee(&serveur, ici.path());
    envoyer(&mut s, "/srv", b"y").unwrap();
    assert!(serveur.etat().fichier(&note.affiche()).is_some());
    envoyer(&mut s, "/srv/d", b"z").unwrap();
    assert!(serveur.etat().fichier(&note.affiche()).is_none());
    assert!(serveur.etat().fichier(&inconnu).is_some());
    drop(s);
    assert_eq!(laisses(ici.path(), "/srv/d"), [provisoire("/srv/d")]);
}

/// Un nom noté que porte maintenant autre chose qu'un fichier : il s'oublie, et reste.
#[test]
fn un_provisoire_note_devenu_autre_chose_reste() {
    let serveur = un_dossier();
    let ici = tempfile::tempdir().unwrap();
    let note = chemin("/srv/d").joindre(&nom_provisoire(1));
    let carnet = Arc::new(Carnet::nouveau(ici.path().join("ailleurs.json")));
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    Suivi::nouveau(carnet.clone(), hote.clone()).noter(&note);
    serveur
        .etat()
        .poser(&note.affiche(), Contenu::Lien("/srv/d/voisin"));
    let mut s = session(&serveur);
    s.noter_dans(Suivi::nouveau(carnet.clone(), hote.clone()));
    envoyer(&mut s, "/srv/d", b"z").unwrap();
    assert!(serveur.etat().arbre.contains_key(note.octets()));
    assert_eq!(
        serveur.etat().fichier("/srv/d/voisin"),
        Some(&b"voisin"[..])
    );
    assert!(
        Suivi::nouveau(carnet, hote)
            .laisses(&chemin("/srv/d"))
            .is_empty()
    );
}
