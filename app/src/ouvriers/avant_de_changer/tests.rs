use std::sync::Arc;

use recif_core::distant::{CheminDistant, Hote};
use recif_distant::faux::Geste;
use recif_distant::{Annuaire, Faux};

use super::*;

fn chemin(chemin: &str) -> CheminDistant {
    CheminDistant::new(chemin).unwrap()
}

/// Ce que la question citerait pour ces fichiers, envoyés dans `/sdcard/DCIM`.
fn cites(faux: &Faux, hote: &Hote, noms: &[&str]) -> Vec<String> {
    let jeton = Jeton::new(Arc::default(), 0);
    let vers = LieuDistant {
        hote: hote.clone(),
        chemin: chemin("/sdcard/DCIM"),
    };
    let arrivants = noms.iter().map(|nom| NomDistant::new(*nom).unwrap());
    let arrivants: Vec<_> = arrivants.map(|nom| (nom, false)).collect();
    let mut session = faux.ouvrir(hote, &jeton).unwrap();
    let pris = noms_pris(&mut *session, &vers, &arrivants, &jeton).unwrap();
    pris.iter().map(|pris| pris.nom.affiche()).collect()
}

/// R2600 : un téléphone répond encore d'un nom déjà regardé, que plus rien ne porte. La question ne le cite pas, et ne lit la
/// liste qu'une fois, si un nom répond.
#[test]
fn la_question_ne_cite_pas_un_nom_fantome() {
    let faux = Faux::default();
    let hote = faux.telephone("SERIE-1", "Essai");
    faux.fichier(&hote, "/sdcard/DCIM/Été.jpg", "x");
    faux.fichier(&hote, "/sdcard/DCIM/Noël.jpg", "x");
    faux.fichier(&hote, "/sdcard/DCIM/a.jpg", "x");
    assert!(cites(&faux, &hote, &["b.jpg", "c.jpg"]).is_empty());
    assert_eq!(faux.compte(Geste::Lister), 0);
    // La casse seule diffère : c'est bien lui.
    assert_eq!(cites(&faux, &hote, &["été.jpg"]), ["été.jpg"]);
    assert_eq!(faux.compte(Geste::Lister), 1);

    // Ni la façon d'écrire l'accent.
    assert_eq!(cites(&faux, &hote, &["noe\u{308}l.jpg"]).len(), 1);
    faux.fichier(&hote, "/sdcard/DCIM/a\u{300}.jpg", "x");
    assert_eq!(cites(&faux, &hote, &["\u{e0}.jpg"]).len(), 1);
    assert_eq!(faux.compte(Geste::Lister), 3);

    let jeton = Jeton::new(Arc::default(), 0);
    let mut session = faux.ouvrir(&hote, &jeton).unwrap();
    let (de, vers) = ("/sdcard/DCIM/Été.jpg", "/sdcard/DCIM/vacances.jpg");
    (session.renommer(&chemin(de), &chemin(vers), &jeton)).unwrap();
    assert!(
        session
            .etat(&chemin("/sdcard/DCIM/été.jpg"), &jeton)
            .is_ok()
    );
    let noms = ["été.jpg", "NOËL.jpg", "a.jpg", "b.jpg"];
    assert_eq!(cites(&faux, &hote, &noms), ["NOËL.jpg", "a.jpg"]);
    assert_eq!(faux.compte(Geste::Lister), 4);
}
