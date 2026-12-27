//! Remplacer un fichier ; et ce qui se dit d'un changement dont la réponse manque.

use super::ecrire::*;
use super::serveur::ecriture::{Fiche, REMPLACER};
use super::*;

/// Coupé n'importe où, l'ancien est entier, ou bien le nouveau l'est, avec les droits et les propriétaires de l'ancien.
#[test]
fn un_remplacement_coupe_laisse_l_ancien_ou_le_nouveau() {
    let octets = contenu(40);
    let fiche = Fiche {
        droits: Some(0o4750),
        proprietaires: Some((33, 34)),
        modifie: None,
    };
    a_chaque_octet(
        |s| {
            envoyer(s, "/srv/d", &octets)?;
            s.remplacer(&provisoire("/srv/d"), &chemin("/srv/d/f"), &jeton())
        },
        |serveur, _, fait| {
            let etat = serveur.etat();
            let la = etat.fichier("/srv/d/f").expect("il a disparu");
            assert!(la == octets || la == b"ancien");
            assert!(fait.is_err() || la == octets);
            assert_eq!(etat.fiche("/srv/d/f").droits, fiche.droits);
            assert_eq!(etat.fiche("/srv/d/f").proprietaires, fiche.proprietaires);
            // Laissé là-bas, il n'est ouvert à personne de plus que l'ancien.
            for laisse in etat.provisoires() {
                let droits = etat.fiche(&laisse).droits;
                assert!([Some(0o600), fiche.droits].contains(&droits), "{droits:?}");
            }
        },
        |serveur| {
            let mut etat = serveur.etat();
            etat.poser("/srv/d/f", Contenu::Fichier(b"ancien".to_vec()));
            etat.ecriture.fiches.insert(b"/srv/d/f".to_vec(), fiche);
        },
    );
}

fn un_ancien(serveur: &Serveur) -> Fiche {
    let fiche = Fiche {
        droits: Some(0o600),
        proprietaires: Some((33, 34)),
        modifie: Some(5),
    };
    let mut etat = serveur.etat();
    etat.poser("/srv/d/f", Contenu::Fichier(b"ancien".to_vec()));
    etat.ecriture.fiches.insert(b"/srv/d/f".to_vec(), fiche);
    fiche
}

#[test]
fn proprietaire_refuse_rien_n_est_remplace() {
    let serveur = un_dossier();
    let fiche = un_ancien(&serveur);
    serveur.etat().ecriture.garde_les_proprietaires = true;
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let p = provisoire("/srv/d");
    let fait = s.remplacer(&p, &chemin("/srv/d/f"), &jeton());
    assert_eq!(fait, Err(Panne::ProprietaireRefuse));
    assert_eq!(serveur.etat().fichier("/srv/d/f"), Some(&b"ancien"[..]));
    assert_eq!(serveur.etat().fiche("/srv/d/f"), fiche);
    assert_eq!(serveur.etat().ecriture.remplacements, 0);
    assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
}

#[test]
fn un_remplacant_a_les_droits_de_l_ancien() {
    let serveur = un_dossier();
    let fiche = un_ancien(&serveur);
    serveur.etat().poser("/srv/lien", Contenu::Lien("/srv/d/f"));
    let mut s = session(&serveur);
    let voulu = Voulu {
        modifie: Some(77),
        droits: None,
    };
    envoyer_avec(&mut s, "/srv/d", b"nouveau", &voulu, &jeton()).unwrap();
    // Par un lien : c'est sa cible qui est remplacée, et le lien reste un lien.
    let (p, lien) = (provisoire("/srv/d"), chemin("/srv/lien"));
    assert_eq!(s.remplacer(&p, &lien, &jeton()), Ok(()));
    let etat = serveur.etat();
    assert_eq!(etat.ecriture.remplacements, 1);
    assert_eq!(etat.fichier("/srv/d/f"), Some(&b"nouveau"[..]));
    let attendue = Fiche {
        modifie: Some(77),
        ..fiche
    };
    assert_eq!(etat.fiche("/srv/d/f"), attendue);
    assert!(matches!(etat.arbre[&b"/srv/lien"[..]], Contenu::Lien(_)));
    assert!(etat.provisoires().is_empty());
}

#[test]
fn ce_qui_ne_se_remplace_pas() {
    let serveur = un_dossier();
    un_ancien(&serveur);
    serveur
        .etat()
        .poser("/srv/dehors", Contenu::Fichier(b"dehors".to_vec()));
    serveur
        .etat()
        .poser("/srv/casse", Contenu::Lien("/nulle/part"));
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let p = provisoire("/srv/d");
    for (arrivee, panne) in [
        ("/srv/d", Panne::PasUnFichier),
        ("/srv/d/absent", Panne::Introuvable),
        ("/srv/casse", Panne::LienSansFin),
        // Le provisoire n'est pas à côté de lui.
        ("/srv/dehors", Panne::Interne),
    ] {
        assert_eq!(s.remplacer(&p, &chemin(arrivee), &jeton()), Err(panne));
    }
    // Sans `posix-rename`, il faudrait effacer l'ancien d'abord : refusé.
    serveur.etat().extensions = vec![recif_core::distant::sftp::extension::LIMITES];
    assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let fait = s.remplacer(&p, &chemin("/srv/d/f"), &jeton());
    assert_eq!(fait, Err(Panne::NonPrisEnCharge));
    assert_eq!(serveur.etat().fichier("/srv/d/f"), Some(&b"ancien"[..]));
}

/// Fait, mais la réponse s'est perdue : la session finit sans rien prétendre, et une neuve voit ce qu'il en est.
#[test]
fn une_reponse_perdue_ne_se_devine_pas() {
    for (genre, remplace) in [(18, false), (REMPLACER, true)] {
        let serveur = un_dossier();
        if remplace {
            un_ancien(&serveur);
        }
        let mut s = session(&serveur);
        envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
        serveur.etat().ecriture.perdre = Some(genre);
        let (p, f) = (provisoire("/srv/d"), chemin("/srv/d/f"));
        let fait = match remplace {
            true => s.remplacer(&p, &f, &jeton()),
            false => s.mettre_en_place(&p, &f, &jeton()),
        };
        assert_eq!(fait, Err(Panne::Coupee));
        serveur.etat().ecriture.envoie = None;
        let mut s = session(&serveur);
        assert_eq!(s.etat(&p, &jeton()), Err(Panne::Introuvable));
        assert_eq!(s.etat(&f, &jeton()).unwrap().taille, 7);
    }
}

/// Un hôte qui dit « fait » sans le faire : la relecture le voit.
#[test]
fn un_hote_qui_ment_ne_passe_pas() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    // Le provisoire part ailleurs, et la réponse vient d'un autre geste que celui qu'on croit.
    let oter = |etat: &mut serveur::Etat| etat.ecriture.ment = true;
    serveur.etat().ecriture.avant = Some((18, Box::new(oter)));
    let fait = s.mettre_en_place(&provisoire("/srv/d"), &chemin("/srv/d/f"), &jeton());
    assert_eq!(fait, Err(Panne::Autre));
}

/// Un geste parti se finit : « Arrêter » lui laisse le temps de dire ce qu'il a fait.
#[test]
fn un_renommage_parti_dit_ce_qu_il_a_fait() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let arreter = move |_: &mut serveur::Etat| courante.store(1, Ordering::Release);
    serveur.etat().ecriture.avant = Some((18, Box::new(arreter)));
    let (p, f) = (provisoire("/srv/d"), chemin("/srv/d/f"));
    assert_eq!(s.mettre_en_place(&p, &f, &j), Ok(()));
    // Mais rien ne part après un arrêt.
    assert_eq!(s.renommer(&f, &p, &j), Err(Panne::Arretee));
    assert_eq!(serveur.etat().compte(18), 1);
    assert_eq!(s.etat(&f, &jeton()).unwrap().taille, 7);
}

/// Arrêté alors que l'hôte se tait : on ne sait pas, et on ne l'attend pas trente secondes.
#[test]
fn un_renommage_muet_se_laisse_arreter() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let taire = move |etat: &mut serveur::Etat| {
        etat.muet = true;
        courante.store(1, Ordering::Release);
    };
    serveur.etat().ecriture.avant = Some((18, Box::new(taire)));
    let debut = Instant::now();
    let fait = s.mettre_en_place(&provisoire("/srv/d"), &chemin("/srv/d/f"), &j);
    assert_eq!(fait, Err(Panne::Muet));
    assert!(debut.elapsed() < GARDE_FOU / 2);
    assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
}
