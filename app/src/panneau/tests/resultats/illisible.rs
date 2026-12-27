//! Un dossier qui ne se lit pas : « Ici » n'y cherche rien, « Partout » si.

use super::*;

/// La lecture en cours finit sur un refus.
fn refuser(b: &mut Banc) {
    let echec = Lecture::Fin {
        generation: b.p.generation,
        resultat: Err(ErreurListe::AccesRefuse),
        bilan: None,
    };
    b.p.recevoir(echec);
}

#[test]
fn ici_n_y_cherche_rien_avant_qu_il_revienne() {
    let mut b = banc(&["rapport.txt"]);
    b.p.lire(true, false);
    refuser(&mut b);
    b.p.filtrer("rap");
    assert!(b.demandes().is_empty(), "une lettre");
    assert!(!b.p.cherche_encore());
    b.p.se_montrer(false);
    b.p.se_montrer(true);
    assert!(b.demandes().is_empty(), "l'onglet se remontre");
    assert_eq!(noms(&b.p), [""; 0]);
    assert_eq!(b.p.erreur_montree(), Some(ErreurListe::AccesRefuse));
    // F5 attend de savoir s'il se lit.
    b.p.actualiser();
    assert!(b.demandes().is_empty(), "F5");
    b.lire();
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    assert_eq!(noms(&b.p).len(), 2);
}

#[test]
fn partout_y_cherche_quand_meme() {
    let mut b = banc(&["rapport.txt"]);
    b.p.lire(true, false);
    refuser(&mut b);
    b.p.filtrer("rap");
    let mut recherche = b.p.recherche().unwrap().clone();
    recherche.portee = Portee::Partout;
    b.demandes();
    b.p.chercher(recherche);
    assert!(b.p.cherche_encore());
    let a = b.demande();
    b.etage(&a, Courant, &[r"C:\rapport.txt"], true);
    assert_eq!(noms(&b.p), [r"C:\rapport.txt"]);
}

/// Au réveil, le choix gardé attend que le dossier se lise, même la recherche fermée entre-temps.
#[test]
fn le_choix_garde_attend_que_le_dossier_se_lise() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    b.choisir("rapport.txt");
    b.p.endormir();
    b.p.reveiller();
    refuser(&mut b);
    b.p.fermer_recherche();
    b.p.actualiser();
    b.lire();
    assert_eq!(choisis(&b.p), ["rapport.txt"]);
}
