//! Ce qu'un autre change pendant un geste, ou juste après : ce qui se dit reste vrai.

use super::ecrire::*;
use super::serveur::ecriture::{Ecriture, Fiche, REMPLACER};
use super::*;

const F: &str = "/srv/d/f";

fn un_ancien(serveur: &Serveur, droits: u32) {
    let fiche = Fiche {
        droits: Some(droits),
        proprietaires: Some((33, 34)),
        modifie: Some(5),
    };
    let mut etat = serveur.etat();
    etat.poser(F, Contenu::Fichier(b"ancien".to_vec()));
    etat.ecriture.fiches.insert(F.into(), fiche);
}

fn apres(serveur: &Serveur, genre: u8, f: impl FnOnce(&mut serveur::Etat) + Send + 'static) {
    serveur.etat().ecriture.apres = Some((genre, Box::new(f)));
}

/// Remplacé pour de bon, puis réécrit ou effacé par un service avant qu'on ait relu : l'ancien n'est pas « intact ».
#[test]
fn ce_qui_est_fait_reste_fait_quoi_qu_il_arrive_ensuite() {
    for efface in [false, true] {
        let (serveur, ici) = (un_dossier(), tempfile::tempdir().unwrap());
        un_ancien(&serveur, 0o600);
        let mut s = session_notee(&serveur, ici.path());
        envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
        apres(&serveur, REMPLACER, move |etat| match efface {
            true => drop(etat.arbre.remove(F.as_bytes())),
            false => etat.poser(F, Contenu::Fichier(b"et encore autre chose".to_vec())),
        });
        let p = provisoire("/srv/d");
        assert_eq!(s.remplacer(&p, &chemin(F), &jeton()), Ok(()));
        assert_eq!(laisses(ici.path(), "/srv/d"), []);

        envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
        apres(&serveur, 18, move |etat| match efface {
            true => drop(etat.arbre.remove(&b"/srv/d/g"[..])),
            false => etat.poser("/srv/d/g", Contenu::Fichier(b"autre".to_vec())),
        });
        assert_eq!(s.mettre_en_place(&p, &chemin("/srv/d/g"), &jeton()), Ok(()));
        assert_eq!(laisses(ici.path(), "/srv/d"), []);
    }
}

type Geste = fn(&mut SessionSftp) -> Result<(), Panne>;

/// L'ancien nom est de nouveau porté, ou plus rien ne se relit : ni « fait », ni « refusé », et la session finit là-dessus.
#[test]
fn un_geste_que_rien_ne_prouve_se_dit_incertain() {
    let gestes: [(u8, &str, Contenu, Geste); 4] = [
        (18, "/srv/a", Contenu::Fichier(b"refait".to_vec()), |s| {
            s.renommer(&chemin("/srv/a"), &chemin("/srv/b"), &jeton())
        }),
        (13, "/srv/a", Contenu::Fichier(b"refait".to_vec()), |s| {
            s.supprimer_fichier(&chemin("/srv/a"), &jeton())
        }),
        (15, "/srv/vide", Contenu::Dossier, |s| {
            s.supprimer_dossier_vide(&chemin("/srv/vide"), &jeton())
        }),
        (14, "/srv/n", Contenu::Fichier(b"refait".to_vec()), |s| {
            s.creer_dossier(&chemin("/srv/n"), &jeton())
        }),
    ];
    for (genre, ou, contenu, geste) in gestes {
        let un_monde = || {
            let serveur = un_dossier();
            let mut etat = serveur.etat();
            etat.poser("/srv/a", Contenu::Fichier(b"a".to_vec()));
            etat.poser("/srv/vide", Contenu::Dossier);
            drop(etat);
            serveur
        };
        let serveur = un_monde();
        let mut s = session(&serveur);
        apres(&serveur, genre, move |etat| etat.poser(ou, contenu));
        assert_eq!(geste(&mut s), Err(Panne::Incertaine), "refait, {genre}");
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));

        let serveur = un_monde();
        let mut s = session(&serveur);
        apres(&serveur, genre, |etat| {
            etat.poser("/srv", Contenu::SansPassage);
        });
        assert_eq!(geste(&mut s), Err(Panne::Incertaine), "fermé, {genre}");
    }
}

/// Un compte de l'hôte retire le provisoire et met à sa place un lien vers un fichier qui n'est pas à lui : ce fichier ne reçoit ni
/// droits ni propriétaire.
#[test]
fn un_lien_glisse_a_la_place_du_provisoire_ne_regle_rien() {
    const SECRET: &str = "/etc/secret";
    let sienne = Fiche {
        droits: Some(0o600),
        proprietaires: Some((0, 0)),
        modifie: Some(1),
    };
    // Dès la première question, ou juste avant le premier réglage.
    for genre in [17, 10] {
        let serveur = un_dossier();
        un_ancien(&serveur, 0o666);
        let p = provisoire("/srv/d");
        {
            let mut etat = serveur.etat();
            etat.poser("/etc", Contenu::Dossier);
            etat.poser(SECRET, Contenu::Fichier(b"secret".to_vec()));
            etat.ecriture.fiches.insert(SECRET.into(), sienne);
        }
        let mut s = session(&serveur);
        // La taille même du lien : elle ne le trahit pas.
        envoyer(&mut s, "/srv/d", b"onze octets").unwrap();
        let ici = p.affiche();
        let glisser = move |etat: &mut serveur::Etat| etat.glisser_un_lien(&ici, SECRET);
        serveur.etat().ecriture.avant = Some((genre, Box::new(glisser)));
        let fait = s.remplacer(&p, &chemin(F), &jeton());
        let etat = serveur.etat();
        assert_eq!(etat.fiche(SECRET), sienne, "{genre}");
        assert_eq!(etat.fichier(SECRET), Some(&b"secret"[..]));
        assert_eq!(fait, Err(Panne::AChange));
        assert_eq!(etat.fichier(F), Some(&b"ancien"[..]));
    }
}

/// Entier, mais pas encore à sa place : une coupure le laisse là-bas, et personne d'autre ne doit pouvoir le lire.
#[test]
fn un_provisoire_laisse_n_est_lisible_que_de_son_compte() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    let voulu = Voulu {
        modifie: Some(77),
        droits: Some(0o644),
    };
    let etat = envoyer_avec(&mut s, "/srv/d", b"secret", &voulu, &jeton()).unwrap();
    assert_eq!((etat.droits, etat.modifie), (Some(0o600), Some(77)));
    let p = provisoire("/srv/d");
    assert_eq!(serveur.etat().fiche(&p.affiche()).droits, Some(0o600));
    // Un nom pris n'y change rien.
    let voisin = chemin("/srv/d/voisin");
    assert_eq!(
        s.mettre_en_place(&p, &voisin, &jeton()),
        Err(Panne::NomPris)
    );
    assert_eq!(serveur.etat().fiche(&p.affiche()).droits, Some(0o600));
    drop(s);

    // Une autre session ne tient pas ce fichier : elle ne peut que l'effacer.
    let mut s = session(&serveur);
    un_ancien(&serveur, 0o600);
    assert_eq!(
        s.mettre_en_place(&p, &chemin("/srv/d/g"), &jeton()),
        Err(Panne::Interne)
    );
    assert_eq!(s.remplacer(&p, &chemin(F), &jeton()), Err(Panne::Interne));
    assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
}

/// Refusé par l'hôte à la dernière demande, il a été refermé : il prend encore un autre nom, mais plus les droits d'un ancien.
#[test]
fn un_provisoire_refuse_se_place_encore() {
    let serveur = un_dossier();
    un_ancien(&serveur, 0o600);
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let (p, g) = (provisoire("/srv/d"), chemin("/srv/d/g"));
    let poser = |etat: &mut serveur::Etat| etat.poser("/srv/d/g", Contenu::Dossier);
    serveur.etat().ecriture.avant = Some((18, Box::new(poser)));
    assert_eq!(s.mettre_en_place(&p, &g, &jeton()), Err(Panne::NomPris));
    assert_eq!(s.remplacer(&p, &chemin(F), &jeton()), Err(Panne::AChange));
    assert_eq!(serveur.etat().fichier(F), Some(&b"ancien"[..]));
    assert_eq!(s.mettre_en_place(&p, &chemin("/srv/d/h"), &jeton()), Ok(()));
    assert_eq!(serveur.etat().fiche("/srv/d/h").droits, Some(0o644));

    // Un propriétaire refusé ne referme rien : « garder les deux » lui rend les droits voulus.
    serveur.etat().ecriture.garde_les_proprietaires = true;
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let refuse = s.remplacer(&p, &chemin(F), &jeton());
    assert_eq!(refuse, Err(Panne::ProprietaireRefuse));
    assert_eq!(s.mettre_en_place(&p, &chemin("/srv/d/i"), &jeton()), Ok(()));
    assert_eq!(serveur.etat().fiche("/srv/d/i").droits, Some(0o644));
    assert!(serveur.etat().ouvertes.is_empty());

    // Abandonné, il ne reste pas ouvert là-bas.
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
    assert_eq!(ouverts(&serveur, &mut s), 0);
}

/// L'hôte a refusé tard, le provisoire déjà habillé comme l'ancien : « garder les deux » ne lui laisse pas ces droits sans le dire.
#[test]
fn un_provisoire_habille_en_ancien_ne_prend_pas_un_autre_nom() {
    let serveur = un_dossier();
    un_ancien(&serveur, 0o600);
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let (p, g) = (provisoire("/srv/d"), chemin("/srv/d/g"));
    serveur.etat().ecriture.occupe = true;
    assert_eq!(s.remplacer(&p, &chemin(F), &jeton()), Err(Panne::Autre));
    assert_eq!(serveur.etat().fichier(F), Some(&b"ancien"[..]));
    assert_eq!(s.mettre_en_place(&p, &g, &jeton()), Err(Panne::AChange));
    assert_eq!(serveur.etat().fichier("/srv/d/g"), None);
    assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));

    // Refusé avant d'être refermé, il redevient ce qu'il était, propriétaires compris.
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let siens = serveur.etat().fiche(&p.affiche()).proprietaires;
    let ici = p.affiche();
    let changer = move |etat: &mut serveur::Etat| {
        let fiche = etat.ecriture.fiches.get_mut(ici.as_bytes()).unwrap();
        fiche.droits = Some(0o640);
    };
    // Le premier réglage est celui des propriétaires, le second celui des droits, qu'un autre défait aussitôt.
    let ensuite =
        move |etat: &mut serveur::Etat| etat.ecriture.apres = Some((10, Box::new(changer)));
    apres(&serveur, 10, ensuite);
    let refuse = s.remplacer(&p, &chemin(F), &jeton());
    assert_eq!(refuse, Err(Panne::ProprietaireRefuse));
    assert_eq!(s.mettre_en_place(&p, &g, &jeton()), Ok(()));
    let fiche = serveur.etat().fiche("/srv/d/g");
    assert_eq!((fiche.droits, fiche.proprietaires), (Some(0o644), siens));
}

/// Un remplacement ne se dit refusé que si l'ancien est intact, et fait que si le provisoire est parti.
#[test]
fn un_remplacement_se_juge_sur_ce_qui_est_la() {
    for (occupe, change) in [(true, F), (false, "/srv/d/p")] {
        let serveur = un_dossier();
        un_ancien(&serveur, 0o600);
        let mut s = session(&serveur);
        envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
        let p = provisoire("/srv/d");
        let ou = match occupe {
            true => change.to_owned(),
            false => p.affiche(),
        };
        serveur.etat().ecriture.occupe = occupe;
        apres(&serveur, REMPLACER, move |etat| {
            etat.poser(&ou, Contenu::Fichier(b"refait par un autre".to_vec()));
        });
        let fait = s.remplacer(&p, &chemin(F), &jeton());
        assert_eq!(fait, Err(Panne::Incertaine), "{occupe}");
    }
}

/// L'hôte dit avoir échoué, et le nouveau nom porte pourtant ce qui partait : ce n'est pas un nom pris par un autre.
#[test]
fn un_renommage_a_moitie_fait_n_est_pas_un_refus() {
    for reecrit in [false, true] {
        let serveur = un_dossier();
        serveur.etat().ecriture.a_moitie = true;
        if reecrit {
            // Et l'ancien nom est parti quand même.
            apres(&serveur, 18, |etat| {
                etat.arbre.remove(&b"/srv/d/voisin"[..]);
                etat.poser(
                    "/srv/d/n",
                    Contenu::Fichier(b"et encore autre chose".to_vec()),
                );
            });
        }
        let mut s = session(&serveur);
        let fait = s.renommer(&chemin("/srv/d/voisin"), &chemin("/srv/d/n"), &jeton());
        assert_eq!(fait, Err(Panne::Incertaine), "{reecrit}");
    }
}

/// Combien de fichiers restent ouverts là-bas, une fois servies les fermetures, dont personne n'attend la réponse.
fn ouverts(serveur: &Serveur, s: &mut SessionSftp) -> usize {
    s.etat(&chemin("/srv"), &jeton()).unwrap();
    serveur.etat().ouvertes.len()
}

/// Effacé là-bas par un autre, un envoi ne laisse ni fichier ouvert, ni souvenir : le même nom ressert sans confusion.
#[test]
fn un_provisoire_disparu_s_oublie() {
    for demande in [false, true] {
        let serveur = un_dossier();
        let mut s = session(&serveur);
        envoyer(&mut s, "/srv/d", b"perdu").unwrap();
        let (p, g) = (provisoire("/srv/d"), chemin("/srv/d/g"));
        serveur.etat().arbre.remove(p.octets());
        if demande {
            let absent = s.supprimer_fichier(&p, &jeton());
            assert_eq!(absent, Err(Panne::Introuvable));
            assert_eq!(ouverts(&serveur, &mut s), 0);
        }
        envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
        assert_eq!(ouverts(&serveur, &mut s), 1);
        assert_eq!(s.mettre_en_place(&p, &g, &jeton()), Ok(()));
        assert_eq!(serveur.etat().fiche("/srv/d/g").droits, Some(0o644));
        assert_eq!(ouverts(&serveur, &mut s), 0);
    }
}

/// Un volume sans liens durs : l'hôte ne voit pas un lien cassé, et l'écraserait. C'est à nous de le voir.
#[test]
fn sans_liens_durs_un_lien_casse_ne_s_ecrase_pas() {
    let serveur = un_dossier();
    serveur.etat().ecriture = Ecriture {
        sans_liens_durs: true,
        ..Ecriture::default()
    };
    serveur.etat().poser(F, Contenu::Lien("/nulle/part"));
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let p = provisoire("/srv/d");
    assert_eq!(
        s.mettre_en_place(&p, &chemin(F), &jeton()),
        Err(Panne::NomPris)
    );
    assert_eq!(
        s.renommer(&chemin("/srv/d/voisin"), &chemin(F), &jeton()),
        Err(Panne::NomPris)
    );
    assert!(matches!(
        serveur.etat().arbre[F.as_bytes()],
        Contenu::Lien(_)
    ));
}

/// « Refusé » ne se croit que d'un fichier encore là : parti quand même, c'est fait ; illisible, rien ne le dit.
#[test]
fn un_effacement_refuse_se_relit() {
    let cas: [(Option<Contenu>, Result<(), Panne>); 2] = [
        (None, Ok(())),
        (Some(Contenu::SansPassage), Err(Panne::Incertaine)),
    ];
    for (ensuite, attendu) in cas {
        let serveur = un_dossier();
        serveur
            .etat()
            .poser("/srv/a", Contenu::Fichier(b"a".to_vec()));
        let mut s = session(&serveur);
        // Devenu un dossier, il se refuse.
        serveur.etat().ecriture.avant =
            Some((13, Box::new(|etat| etat.poser("/srv/a", Contenu::Dossier))));
        apres(&serveur, 13, move |etat| match ensuite {
            None => drop(etat.arbre.remove(&b"/srv/a"[..])),
            Some(ferme) => etat.poser("/srv", ferme),
        });
        let fait = s.supprimer_fichier(&chemin("/srv/a"), &jeton());
        assert_eq!(fait, attendu);
    }
}
