use super::*;
use recif_core::distant::nom_provisoire;
use std::sync::Arc;

#[test]
fn multimedia_refuse_toute_ecriture_sans_joindre_le_serveur() {
    let mut s = Session(Multimedia::new("Médiathèque").unwrap());
    let jeton = Jeton::new(Arc::default(), 0);
    let racine = s.depart(&jeton).unwrap();
    assert_eq!(s.etat(&racine, &jeton).unwrap().genre, Genre::Dossier);
    let fichier = CheminDistant::new("/Fichiers/Photos/album").unwrap();
    let provisoire = racine.joindre(&nom_provisoire(1));
    assert_eq!(s.est_protege(&fichier, &jeton), Ok(true));
    let erreur = Err(Panne::DroitRefuse);
    assert_eq!(s.creer_dossier(&fichier, &jeton), erreur);
    assert_eq!(s.supprimer_dossier_vide(&fichier, &jeton), erreur);
    assert_eq!(s.supprimer_fichier(&fichier, &jeton), erreur);
    assert_eq!(s.renommer(&fichier, &provisoire, &jeton), erreur);
    assert_eq!(s.remplacer(&provisoire, &fichier, &jeton), erreur);
    assert_eq!(s.mettre_en_place(&provisoire, &fichier, &jeton), erreur);
    assert_eq!(
        s.ecrire_provisoire(
            &provisoire,
            &mut std::io::empty(),
            0,
            &Voulu::default(),
            &jeton,
            &mut |_| panic!()
        ),
        Err(Panne::DroitRefuse)
    );
}
