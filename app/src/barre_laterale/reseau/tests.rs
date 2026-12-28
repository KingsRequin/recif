use super::*;
use std::sync::Arc;

#[test]
fn ouvrir_un_disque_conserve_son_chemin_et_replier_garde_le_repere() {
    let retour: Retour<Rapport> = Arc::new(|_| panic!("aucun accès réel"));
    let disque = PathBuf::from(r"\\Maison\Disque partagé");
    let autre = PathBuf::from(r"\\Maison\Albums");
    let fictif = exterieur::avec(Exterieur::fictif).unwrap();
    fictif.partages.replace(vec![disque.clone(), autre.clone()]);
    let mut r = Reseau::default();
    r.relire(&retour);
    assert_eq!(r.vues().count(), 1);
    r.raccourcis.push(autre.clone());
    assert_eq!(r.ouvrir(0, &retour), None);
    assert_eq!(r.vues().count(), 3);
    assert_eq!(r.vues().nth(1).unwrap().nom, "Disque partagé");
    assert_eq!(r.ouvrir(1, &retour), Some(disque.clone()));
    assert_eq!(r.ouvrir(2, &retour), Some(autre));
    assert_eq!(
        r.rang(Path::new(r"\\maison\Disque partagé\Photos")),
        Some(1)
    );
    assert_eq!(r.rang(Path::new(r"\\maison\Disque partagé bis")), Some(0));
    fictif
        .partages
        .replace(vec![PathBuf::from(r"\\Maison\Archives")]);
    r.actualiser_disques(&retour);
    assert_eq!(r.vues().nth(1).unwrap().nom, "Archives");
    r.ouvrir(0, &retour);
    assert_eq!(r.vues().count(), 2);
    assert_eq!(r.rang(&disque), Some(0));
    assert_eq!(r.rang(Path::new(r"C:\Photos")), None);
}

#[test]
fn la_decouverte_multimedia_est_independante_du_voisinage() {
    let mut r = Reseau {
        lecture_medias: true,
        lecture_voisinage: true,
        ..Reseau::default()
    };
    let nom = Multimedia::new("Box du salon").unwrap();
    r.recevoir(Lecture::Multimedia(Some(vec![nom.clone()])));
    assert!(!r.lecture_medias && r.lecture_voisinage);
    r.recevoir(Lecture::Voisinage(Ok(vec![]), Ok(vec![])));
    assert!(!r.lecture_voisinage);
    assert_eq!(r.multimedias, [nom]);
}

#[test]
fn une_machine_partie_ne_revient_pas_avec_sa_reponse() {
    let chemin = PathBuf::from(r"\\Maison");
    let mut r = Reseau::default();
    r.machines.push(Machine {
        chemin: chemin.clone(),
        etat: Etat::Lecture,
    });
    r.recevoir(Lecture::Disques(
        chemin.clone(),
        Err(io::ErrorKind::PermissionDenied.into()),
    ));
    assert!(r.vues().next().unwrap().infobulle.contains("Accès refusé"));
    r.recevoir(Lecture::Voisinage(Ok(vec![]), Ok(vec![])));
    r.recevoir(Lecture::Disques(
        chemin,
        Ok(vec![PathBuf::from(r"\\Maison\Albums")]),
    ));
    assert_eq!(r.vues().count(), 0);
}
