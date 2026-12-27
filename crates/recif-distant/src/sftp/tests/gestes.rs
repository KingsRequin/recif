//! Renommer, créer, effacer.

use super::*;

fn un_monde() -> Serveur {
    Serveur::nouveau([
        ("/", Contenu::Dossier),
        ("/etc", Contenu::Dossier),
        ("/vers-etc", Contenu::Lien("/etc")),
        ("/srv", Contenu::Dossier),
        ("/srv/a", Contenu::Fichier(b"a".to_vec())),
        ("/srv/b", Contenu::Fichier(b"b".to_vec())),
        ("/srv/plein", Contenu::Dossier),
        ("/srv/plein/x", Contenu::Fichier(b"x".to_vec())),
        ("/srv/vide", Contenu::Dossier),
        ("/srv/vers-a", Contenu::Lien("/srv/a")),
        ("/srv/vers-plein", Contenu::Lien("/srv/plein")),
        ("/srv/casse", Contenu::Lien("/nulle/part")),
        ("/srv/racine", Contenu::Lien("/")),
        ("/srv/tube", Contenu::Tube),
        ("/mnt", Contenu::Dossier),
        ("/mnt/v", Contenu::Dossier),
    ])
}

fn noms(serveur: &Serveur) -> Vec<Vec<u8>> {
    serveur.etat().arbre.keys().cloned().collect()
}

#[test]
fn renommer_un_fichier_un_dossier_un_lien() {
    let serveur = un_monde();
    let mut s = session(&serveur);
    for (de, vers) in [
        ("/srv/a", "/srv/plein/été"),
        ("/srv/plein", "/srv/ailleurs"),
        ("/srv/casse", "/srv/ailleurs/casse"),
        ("/srv/tube", "/srv/t"),
    ] {
        let fait = s.renommer(&chemin(de), &chemin(vers), &jeton());
        assert_eq!(fait, Ok(()), "{de}");
    }
    let etat = serveur.etat();
    assert_eq!(etat.fichier("/srv/ailleurs/été"), Some(&b"a"[..]));
    assert_eq!(etat.fichier("/srv/ailleurs/x"), Some(&b"x"[..]));
    assert!(etat.arbre.contains_key(&b"/srv/ailleurs/casse"[..]));
}

#[test]
fn chaque_renommage_refuse_a_sa_panne() {
    let serveur = un_monde();
    serveur.etat().ecriture.volumes = vec!["/mnt/v"];
    let avant = noms(&serveur);
    let mut s = session(&serveur);
    for (de, vers, panne) in [
        ("/srv/a", "/srv/b", Panne::NomPris),
        ("/srv/plein", "/srv/vide", Panne::NomPris),
        ("/srv/a", "/srv/casse", Panne::NomPris),
        ("/srv/a", "/srv/a", Panne::NomPris),
        ("/srv/absent", "/srv/c", Panne::Introuvable),
        ("/srv/a", "/srv/absent/c", Panne::Introuvable),
        ("/srv/a", "/mnt/v/a", Panne::AutreVolume),
        ("/srv/plein", "/mnt/v/a", Panne::AutreVolume),
        ("/srv/plein", "/srv/plein/dedans", Panne::NomRefuse),
        ("/srv/plein", "/srv/vers-plein/dedans", Panne::NomRefuse),
        ("/etc", "/srv/etc", Panne::PremierNiveau),
        ("/", "/srv/tout", Panne::PremierNiveau),
        ("/srv/racine/etc", "/srv/etc", Panne::PremierNiveau),
        ("/vers-etc", "/srv/lien", Panne::PremierNiveau),
        // Il n'en reviendrait pas.
        ("/srv/plein", "/plein", Panne::PremierNiveau),
        ("/srv/vers-a", "/vers-a", Panne::PremierNiveau),
        ("/srv/vide", "/srv/racine/vide", Panne::PremierNiveau),
    ] {
        let fait = s.renommer(&chemin(de), &chemin(vers), &jeton());
        assert_eq!(fait, Err(panne), "{de} vers {vers}");
    }
    assert_eq!(noms(&serveur), avant);
}

#[test]
fn creer_un_dossier() {
    let serveur = un_monde();
    let mut s = session(&serveur);
    assert_eq!(s.creer_dossier(&chemin("/srv/neuf"), &jeton()), Ok(()));
    assert_eq!(serveur.etat().fiche("/srv/neuf").droits, Some(0o755));
    for (ou, panne) in [
        ("/srv/neuf", Panne::NomPris),
        ("/srv/a", Panne::NomPris),
        ("/srv/casse", Panne::NomPris),
        ("/", Panne::NomPris),
        ("/srv/absent/neuf", Panne::Introuvable),
        ("/srv/a/neuf", Panne::PasUnDossier),
    ] {
        assert_eq!(s.creer_dossier(&chemin(ou), &jeton()), Err(panne), "{ou}");
    }
    // Pris entre-temps, il n'est pas à nous.
    let poser = |etat: &mut serveur::Etat| etat.poser("/srv/n", Contenu::Fichier(b"n".to_vec()));
    serveur.etat().ecriture.avant = Some((14, Box::new(poser)));
    assert_eq!(
        s.creer_dossier(&chemin("/srv/n"), &jeton()),
        Err(Panne::NomPris)
    );
}

#[test]
fn un_lien_efface_garde_sa_cible() {
    let serveur = un_monde();
    let mut s = session(&serveur);
    for lien in ["/srv/vers-a", "/srv/vers-plein", "/srv/casse"] {
        assert_eq!(s.supprimer_fichier(&chemin(lien), &jeton()), Ok(()));
        assert!(!serveur.etat().arbre.contains_key(lien.as_bytes()));
    }
    assert_eq!(serveur.etat().fichier("/srv/a"), Some(&b"a"[..]));
    assert_eq!(serveur.etat().fichier("/srv/plein/x"), Some(&b"x"[..]));
}

#[test]
fn chaque_suppression_refusee_a_sa_panne() {
    let serveur = un_monde();
    serveur.etat().poser("/srv/prive", Contenu::SansPassage);
    let cache = Contenu::Fichier(b"s".to_vec());
    serveur.etat().poser("/srv/prive/cache", cache);
    let avant = noms(&serveur);
    let mut s = session(&serveur);
    for (ou, panne) in [
        ("/srv/plein", Panne::PasUnFichier),
        ("/srv/absent", Panne::Introuvable),
        ("/vers-etc", Panne::PremierNiveau),
        ("/srv/racine/vers-etc", Panne::PremierNiveau),
    ] {
        assert_eq!(
            s.supprimer_fichier(&chemin(ou), &jeton()),
            Err(panne),
            "{ou}"
        );
    }
    for (ou, panne) in [
        ("/srv/plein", Panne::PasVide),
        // Rien ne s'y montre, mais il n'est pas vide pour autant.
        ("/srv/prive", Panne::DroitRefuse),
        ("/srv/a", Panne::PasUnDossier),
        ("/srv/vers-plein", Panne::PasUnDossier),
        ("/srv/absent", Panne::Introuvable),
        ("/etc", Panne::PremierNiveau),
        ("/", Panne::PremierNiveau),
        ("/srv/racine/etc", Panne::PremierNiveau),
    ] {
        let fait = s.supprimer_dossier_vide(&chemin(ou), &jeton());
        assert_eq!(fait, Err(panne), "{ou}");
    }
    assert_eq!(noms(&serveur), avant);
    assert_eq!(
        s.supprimer_dossier_vide(&chemin("/srv/vide"), &jeton()),
        Ok(())
    );
}

/// Seuls les dossiers et les liens de la racine sont protégés : un fichier y entre, en sort, et s'y efface.
#[test]
fn un_fichier_de_la_racine_reste_un_fichier() {
    let serveur = un_monde();
    let mut s = session(&serveur);
    let j = jeton();
    let (a, seul) = (chemin("/srv/a"), chemin("/seul"));
    assert_eq!(s.renommer(&a, &seul, &j), Ok(()));
    assert_eq!(s.renommer(&seul, &a, &j), Ok(()));
    assert_eq!(s.renommer(&a, &chemin("/srv/racine/seul"), &j), Ok(()));
    assert_eq!(s.supprimer_fichier(&seul, &j), Ok(()));
    // Un envoi manqué n'y reste pas.
    super::ecrire::envoyer(&mut s, "/", b"x").unwrap();
    let p = super::ecrire::provisoire("/");
    let etc = chemin("/etc");
    assert_eq!(s.mettre_en_place(&p, &etc, &j), Err(Panne::NomPris));
    assert_eq!(s.supprimer_fichier(&p, &j), Ok(()));
}

/// OpenSSH saute sans rien dire ce qu'il ne peut pas regarder : une liste vide ne prouve rien.
#[test]
fn un_dossier_qui_ne_se_traverse_pas_n_est_pas_vide() {
    let serveur = un_monde();
    serveur.etat().poser("/srv/plein/y", Contenu::SansPassage);
    let cache = Contenu::Fichier(b"s".to_vec());
    serveur.etat().poser("/srv/plein/y/cache", cache);
    let avant = noms(&serveur);
    let mut s = session(&serveur);
    let (vues, fin) = lister(&mut s, "/srv/plein/y");
    assert_eq!((vues.len(), fin), (0, Err(Panne::DroitRefuse)));
    assert_eq!(lister(&mut s, "/srv/vide").1, Ok(()));
    // Un seul, et rien ne s'efface.
    let compte = crate::recenser(&mut s, &chemin("/srv/plein"), &jeton(), &mut |_| {});
    assert_eq!(compte.err(), Some(Panne::DroitRefuse));
    assert_eq!(noms(&serveur), avant);
}

/// Un volume monté dans le dossier, ou à sa place : l'effacer viderait un autre disque.
#[test]
fn un_volume_monte_ne_se_vide_pas() {
    let serveur = un_monde();
    serveur.etat().poser("/srv/plein/m", Contenu::Dossier);
    serveur.etat().ecriture.volumes = vec!["/srv/plein/m", "/mnt/v"];
    let mut s = session(&serveur);
    for (ou, attendu) in [
        ("/srv/plein", Some(Panne::VolumeMonte)),
        ("/srv/plein/m", Some(Panne::VolumeMonte)),
        ("/mnt/v", Some(Panne::VolumeMonte)),
        ("/srv/vide", None),
    ] {
        let compte = crate::recenser(&mut s, &chemin(ou), &jeton(), &mut |_| {});
        assert_eq!(compte.err(), attendu, "{ou}");
    }
    // Un hôte qui ne le dit pas n'empêche rien.
    serveur.etat().refuse_la_place = true;
    assert_eq!(s.volume(&chemin("/srv"), &jeton()), Ok(None));
    let compte = crate::recenser(&mut s, &chemin("/srv/plein"), &jeton(), &mut |_| {});
    assert_eq!(compte.map(|contenu| contenu.nombre()), Ok(3));
}

/// Chaque geste, sa réponse perdue : il n'est ni fait, ni refusé, on ne sait pas.
#[test]
fn rien_ne_se_suppose_d_une_reponse_perdue() {
    type Geste = fn(&mut SessionSftp) -> Result<(), Panne>;
    let gestes: [(u8, Geste); 4] = [
        (18, |s| {
            s.renommer(&chemin("/srv/a"), &chemin("/srv/c"), &jeton())
        }),
        (14, |s| s.creer_dossier(&chemin("/srv/c"), &jeton())),
        (13, |s| s.supprimer_fichier(&chemin("/srv/a"), &jeton())),
        (15, |s| {
            s.supprimer_dossier_vide(&chemin("/srv/vide"), &jeton())
        }),
    ];
    for (genre, geste) in gestes {
        let serveur = un_monde();
        serveur.etat().ecriture.perdre = Some(genre);
        let mut s = session(&serveur);
        assert_eq!(geste(&mut s), Err(Panne::Coupee));
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
        // Coupé avant que rien n'arrive à l'hôte : rien n'a changé, et ce n'est pas un refus non plus.
        let serveur = un_monde();
        let avant = noms(&serveur);
        let mut s = session(&serveur);
        serveur.etat().ecriture.recoit = Some(0);
        assert_eq!(geste(&mut s), Err(Panne::Coupee));
        assert_eq!(noms(&serveur), avant);
    }
}

/// Un lien du milieu se suit, comme partout.
#[test]
fn par_un_lien_du_milieu() {
    let serveur = un_monde();
    let mut s = session(&serveur);
    let fait = s.renommer(&chemin("/srv/vers-plein/x"), &chemin("/srv/y"), &jeton());
    assert_eq!(fait, Ok(()));
    assert_eq!(
        s.creer_dossier(&chemin("/srv/vers-plein/n"), &jeton()),
        Ok(())
    );
    assert!(serveur.etat().arbre.contains_key(&b"/srv/plein/n"[..]));
}
