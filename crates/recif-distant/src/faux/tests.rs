use std::io::{self, Cursor};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_core::distant::{EntreeDistante, Voulu, nom_provisoire};

use super::*;

mod severite;

#[test]
fn multimedia_permet_la_lecture_depuis_la_racine_seulement() {
    let faux = Faux::default();
    let hote = faux.multimedia("Musique du salon");
    faux.fichier(&hote, "/Albums/Notes", "bonjour");
    assert_eq!(
        faux.multimedias(),
        [Multimedia::new("Musique du salon").unwrap()]
    );
    assert!(faux.serveurs().is_empty());
    assert!(matches!(
        faux.telephones(false, &jeton()),
        Err(Panne::AucunAppareil)
    ));
    let mut s = session(&faux, &hote);
    assert_eq!(s.depart(&jeton()), Ok(chemin("/")));
    assert_eq!(noms(&mut *s, "/").unwrap(), ["Albums"]);
    assert_eq!(
        ecrire(&mut *s, "/Albums", b"interdit"),
        Err(Panne::DroitRefuse)
    );
    let notes = chemin("/Albums/Notes");
    assert_eq!(
        s.supprimer_fichier(&notes, &jeton()),
        Err(Panne::DroitRefuse)
    );
    let mut lus = Vec::new();
    s.lire(&notes, Some(3), &jeton(), &mut |bloc| {
        lus.extend_from_slice(bloc);
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(lus, b"bon");
}

/// Un jeton qui ne périme pas.
fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn session(faux: &Faux, hote: &Hote) -> Box<dyn Lointain> {
    faux.ouvrir(hote, &jeton()).expect("une session")
}

fn noms(session: &mut dyn Lointain, ou: &str) -> Result<Vec<String>, Panne> {
    let mut noms = Vec::new();
    session.lister(&chemin(ou), &jeton(), &mut |lot| {
        noms.extend(lot.iter().map(|e| e.nom.affiche()));
        ControlFlow::Continue(())
    })?;
    noms.sort();
    Ok(noms)
}

fn provisoire(dossier: &str) -> CheminDistant {
    chemin(dossier).joindre(&nom_provisoire(7))
}

fn ecrire(session: &mut dyn Lointain, dossier: &str, contenu: &[u8]) -> Result<Etat, Panne> {
    session.ecrire_provisoire(
        &provisoire(dossier),
        &mut Cursor::new(contenu),
        contenu.len() as u64,
        &Voulu::default(),
        &jeton(),
        &mut |_| {},
    )
}

#[test]
fn un_dossier_se_liste_par_lots_et_ses_liens_disent_leur_cible() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.par_lots_de(2);
    for nom in ["a", "b", "c/dedans"] {
        faux.fichier(&hote, format!("/srv/{nom}"), "x");
    }
    faux.lien(&hote, "/srv/l", "../srv/c");
    faux.lien(&hote, "/srv/casse", "nulle/part");
    let mut s = session(&faux, &hote);
    let mut lots: Vec<Vec<EntreeDistante>> = Vec::new();
    s.lister(&chemin("/srv"), &jeton(), &mut |lot| {
        lots.push(lot);
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(lots.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 1]);
    let entrees: Vec<_> = lots.concat();
    let cible = |nom: &str| {
        entrees
            .iter()
            .find(|e| e.nom.affiche() == nom)
            .unwrap()
            .cible
    };
    assert_eq!(cible("l"), Some(Genre::Dossier));
    assert_eq!((cible("casse"), cible("a")), (None, None));
    // Un lien vers un dossier s'ouvre, et son chemin reste le sien.
    assert_eq!(noms(&mut *s, "/srv/l").unwrap(), ["dedans"]);
    assert_eq!(
        s.chemin_reel(&chemin("/srv/l/dedans"), &jeton()),
        Ok(chemin("/srv/c/dedans"))
    );
    assert_eq!(
        s.cible(&chemin("/srv/casse"), &jeton()).unwrap(),
        b"nulle/part"
    );
    assert_eq!(noms(&mut *s, "/srv/a"), Err(Panne::PasUnDossier));
    assert_eq!(noms(&mut *s, "/srv/zz"), Err(Panne::Introuvable));
    let arret = s.lister(&chemin("/srv"), &jeton(), &mut |_| ControlFlow::Break(()));
    assert_eq!(arret, Err(Panne::Arretee));
}

#[test]
fn des_liens_en_boucle_se_terminent() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.lien(&hote, "/srv/a", "b");
    faux.lien(&hote, "/srv/b", "a");
    let mut s = session(&faux, &hote);
    assert_eq!(
        s.etat_suivi(&chemin("/srv/a"), &jeton()),
        Err(Panne::LienSansFin)
    );
    assert_eq!(
        s.etat(&chemin("/srv/a"), &jeton()).unwrap().genre,
        Genre::Lien
    );
}

/// Les refus d'un vrai lieu, et l'arbre qui n'a pas bougé.
#[test]
fn ce_qu_un_vrai_lieu_refuse_se_refuse() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/plein/f", "f");
    faux.fichier(&hote, "/srv/g", "g");
    faux.fichier(&hote, "/srv/ferme/secret", "s");
    faux.special(&hote, "/srv/prise");
    faux.lien(&hote, "/srv/l", "plein");
    faux.monter(&hote, "/srv/disque");
    faux.interdire(&hote, "/srv/ferme");
    let avant = faux.tout(&hote);
    let mut s = session(&faux, &hote);
    let (j, c) = (jeton(), |ou: &str| chemin(ou));
    let lire =
        |s: &mut dyn Lointain, ou| s.lire(&c(ou), None, &j, &mut |_| ControlFlow::Continue(()));
    assert_eq!(
        s.renommer(&c("/srv/g"), &c("/srv/plein"), &j),
        Err(Panne::NomPris)
    );
    assert_eq!(
        s.renommer(&c("/srv/zz"), &c("/srv/y"), &j),
        Err(Panne::Introuvable)
    );
    assert_eq!(
        s.renommer(&c("/srv"), &c("/tmp"), &j),
        Err(Panne::PremierNiveau)
    );
    // Il n'en reviendrait pas ; un fichier, si.
    for reste in ["/srv/plein", "/srv/l"] {
        let monte = s.renommer(&c(reste), &c("/monte"), &j);
        assert_eq!(monte, Err(Panne::PremierNiveau));
    }
    assert_eq!(s.renommer(&c("/srv/g"), &c("/g"), &j), Ok(()));
    assert_eq!(s.renommer(&c("/g"), &c("/srv/g"), &j), Ok(()));
    assert_eq!(
        s.renommer(&c("/srv/plein"), &c("/srv/plein/x"), &j),
        Err(Panne::NomRefuse)
    );
    assert_eq!(
        s.renommer(&c("/srv/g"), &c("/srv/disque/g"), &j),
        Err(Panne::AutreVolume)
    );
    assert_eq!(s.creer_dossier(&c("/srv/g"), &j), Err(Panne::NomPris));
    assert_eq!(
        s.creer_dossier(&c("/srv/zz/y"), &j),
        Err(Panne::Introuvable)
    );
    assert_eq!(
        s.supprimer_dossier_vide(&c("/srv/plein"), &j),
        Err(Panne::PasVide)
    );
    assert_eq!(
        s.supprimer_dossier_vide(&c("/srv/l"), &j),
        Err(Panne::PasUnDossier)
    );
    assert_eq!(
        s.supprimer_dossier_vide(&c("/root"), &j),
        Err(Panne::PremierNiveau)
    );
    assert_eq!(
        s.supprimer_fichier(&c("/srv/plein"), &j),
        Err(Panne::PasUnFichier)
    );
    assert_eq!(
        s.supprimer_fichier(&c("/srv/ferme/secret"), &j),
        Err(Panne::DroitRefuse)
    );
    assert_eq!(lire(&mut *s, "/srv/plein"), Err(Panne::PasUnFichier));
    assert_eq!(lire(&mut *s, "/srv/prise"), Err(Panne::PasUnFichier));
    assert_eq!(faux.tout(&hote), avant);

    // La casse compte, et un lien effacé garde sa cible.
    assert_eq!(s.renommer(&c("/srv/g"), &c("/srv/G"), &j), Ok(()));
    assert_eq!(s.supprimer_fichier(&c("/srv/l"), &j), Ok(()));
    assert_eq!(s.renommer(&c("/srv/plein"), &c("/srv/vide"), &j), Ok(()));
    assert_eq!(faux.contenu(&hote, "/srv/vide/f").unwrap(), b"f");
    assert!(faux.voir(&hote, "/srv/plein").is_none());

    let telephone = faux.telephone("SERIE-1", "Téléphone d'essai");
    let mut s = session(&faux, &telephone);
    assert_eq!(
        s.creer_dossier(&c("/sdcard/a:b"), &j),
        Err(Panne::NomRefuse)
    );
    assert_eq!(s.creer_dossier(&c("/sdcard/été"), &j), Ok(()));
    // Le même numéro de disque, mais `rename` refuserait.
    for ou in ["/sdcard/Android/data/a/files", "/storage/1234-5678"] {
        faux.dossier(&telephone, ou);
    }
    for (de, vers, panne) in [
        (
            "/sdcard/été",
            "/sdcard/Android/data/a/été",
            Panne::AutreVolume,
        ),
        ("/sdcard/Android/obb", "/sdcard/obb", Panne::Introuvable),
        (
            "/sdcard/Android/data/a",
            "/sdcard/Android/data/b",
            Panne::NonPrisEnCharge,
        ),
        ("/storage/1234-5678", "/storage/carte", Panne::PremierNiveau),
    ] {
        assert_eq!(s.renommer(&c(de), &c(vers), &j), Err(panne), "{de}");
    }
    assert_eq!(s.est_protege(&c("/storage/1234-5678"), &j), Ok(true));
    // Chez une appli, `mv` viderait ce qui est là : rien ne s'envoie, ni ne se remplace, ni ne change de nom.
    let ici = "/sdcard/Android/media/a";
    faux.fichier(&telephone, format!("{ici}/x"), "ancien");
    let laisse = provisoire(ici);
    let (x, y) = (c(&format!("{ici}/x")), c(&format!("{ici}/y")));
    let refus = Err(Panne::NonPrisEnCharge);
    assert_eq!(ecrire(&mut *s, ici, b"neuf").map(|_| ()), refus);
    assert!(faux.voir(&telephone, laisse.octets()).is_none());
    faux.fichier(&telephone, laisse.octets(), "laissé");
    assert_eq!(s.mettre_en_place(&laisse, &y, &j), refus);
    assert_eq!(s.remplacer(&laisse, &x, &j), refus);
    assert_eq!(s.renommer(&x, &y, &j), refus);
    assert_eq!(faux.contenu(&telephone, x.octets()).unwrap(), b"ancien");
}

/// Comme chez un vrai serveur : à son seul compte jusqu'à sa place, que lui donne la session qui l'a écrit.
#[test]
fn un_envoi_attend_sa_place_sans_se_montrer() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/f", "ancien");
    let (mut s, j) = (session(&faux, &hote), jeton());
    let etat = ecrire(&mut *s, "/srv", b"neuf").unwrap();
    assert_eq!(etat.droits, Some(0o600));
    let (p, g) = (provisoire("/srv"), chemin("/srv/g"));
    let mut autre = session(&faux, &hote);
    assert_eq!(autre.mettre_en_place(&p, &g, &j), Err(Panne::Interne));
    let f = chemin("/srv/f");
    assert_eq!(autre.remplacer(&p, &f, &j), Err(Panne::Interne));
    assert_eq!(s.mettre_en_place(&p, &g, &j), Ok(()));
    assert_eq!(faux.voir(&hote, "/srv/g").unwrap().droits, Some(0o644));
}

#[test]
fn un_envoi_n_ecrase_jamais() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/f", "ancien");
    faux.regler(&hote, "/srv/f", |etat| {
        etat.proprietaire = Some(33);
        etat.droits = Some(0o600);
    });
    faux.lien(&hote, "/srv/l", "f");
    let (mut s, j) = (session(&faux, &hote), jeton());
    // Le nom final ne se donne jamais à une écriture.
    let direct = s.ecrire_provisoire(
        &chemin("/srv/f"),
        &mut Cursor::new(b"neuf"),
        4,
        &Voulu::default(),
        &j,
        &mut |_| {},
    );
    assert_eq!(direct, Err(Panne::Interne));
    assert_eq!(ecrire(&mut *s, "/srv", b"neuf").unwrap().taille, 4);
    assert_eq!(ecrire(&mut *s, "/srv", b"neuf"), Err(Panne::NomPris));
    let (p, f) = (provisoire("/srv"), chemin("/srv/f"));
    assert_eq!(s.mettre_en_place(&p, &f, &j), Err(Panne::NomPris));
    // Pris entre la vérification et le renommage.
    faux.pendant(&hote, Geste::MettreEnPlace, |faux| {
        let hote = faux.serveurs().remove(0).alias;
        faux.fichier(&Hote::Serveur(hote), "/srv/libre", "un autre");
    });
    let libre = chemin("/srv/libre");
    assert_eq!(s.mettre_en_place(&p, &libre, &j), Err(Panne::NomPris));
    assert_eq!(faux.contenu(&hote, "/srv/libre").unwrap(), b"un autre");

    faux.rater(&hote, Geste::Remplacer, Panne::DroitRefuse);
    assert_eq!(s.remplacer(&p, &f, &j), Err(Panne::DroitRefuse));
    assert_eq!(faux.contenu(&hote, "/srv/f").unwrap(), b"ancien");
    // Par le lien, c'est sa cible qui change, et elle garde ses droits.
    assert_eq!(s.remplacer(&p, &chemin("/srv/l"), &j), Ok(()));
    assert_eq!(faux.contenu(&hote, "/srv/f").unwrap(), b"neuf");
    let etat = faux.voir(&hote, "/srv/f").unwrap();
    assert_eq!((etat.proprietaire, etat.droits), (Some(33), Some(0o600)));
    assert_eq!(faux.voir(&hote, "/srv/l").unwrap().genre, Genre::Lien);

    ecrire(&mut *s, "/srv", b"encore").unwrap();
    faux.refuser_le_proprietaire(&hote);
    assert_eq!(s.remplacer(&p, &f, &j), Err(Panne::ProprietaireRefuse));
    faux.sans_remplacement(&hote);
    assert_eq!(s.remplacer(&p, &f, &j), Err(Panne::NonPrisEnCharge));
    assert_eq!(faux.contenu(&hote, "/srv/f").unwrap(), b"neuf");
    assert!(
        faux.voir(&hote, p.octets()).is_some(),
        "à l'appelant de l'effacer"
    );
}

/// Coupé à chaque octet, dans un sens puis dans l'autre : ce qui est passé est exact, le provisoire reste, et la session
/// ne sert plus.
#[test]
fn une_coupure_tombe_a_l_octet_demande() {
    let contenu = b"0123456789";
    for coupe in 0..contenu.len() {
        let faux = Faux::default();
        let hote = faux.serveur("alpha");
        faux.par_blocs_de(4);
        faux.fichier(&hote, "/srv/f", *contenu);
        faux.couper_apres(&hote, coupe as u64);
        let mut lus = Vec::new();
        let mut s = session(&faux, &hote);
        let lu = s.lire(&chemin("/srv/f"), None, &jeton(), &mut |bloc| {
            lus.extend_from_slice(bloc);
            ControlFlow::Continue(())
        });
        assert_eq!((lu, &lus[..]), (Err(Panne::Coupee), &contenu[..coupe]));
        assert_eq!(
            noms(&mut *s, "/srv"),
            Err(Panne::Coupee),
            "la session est morte"
        );

        faux.couper_apres(&hote, coupe as u64);
        let mut s = session(&faux, &hote);
        assert_eq!(ecrire(&mut *s, "/srv", contenu), Err(Panne::Coupee));
        let reste = faux.contenu(&hote, provisoire("/srv").octets());
        assert_eq!(reste.as_deref(), Some(&contenu[..coupe]));
        assert_eq!(noms(&mut *session(&faux, &hote), "/srv").unwrap().len(), 2);
    }
}

/// Une source qui ment sur sa taille, ou qui ne se lit plus, et une place trop petite : rien ne reste.
#[test]
fn un_envoi_rate_n_a_rien_laisse() {
    struct Illisible;
    impl Read for Illisible {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("illisible"))
        }
    }
    use std::io::Read;
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    let mut s = session(&faux, &hote);
    let mut essai = |source: &mut dyn Read, taille| {
        let (p, voulu) = (provisoire("/root"), Voulu::default());
        s.ecrire_provisoire(&p, source, taille, &voulu, &jeton(), &mut |_| {})
    };
    assert_eq!(essai(&mut Illisible, 3), Err(Panne::SourceIllisible));
    assert_eq!(essai(&mut Cursor::new(b"ab"), 3), Err(Panne::AChange));
    assert_eq!(essai(&mut Cursor::new(b"abcd"), 3), Err(Panne::AChange));
    let place = Place {
        libre: 3,
        total: 10,
    };
    faux.poser_la_place(&hote, Some(place));
    assert_eq!(essai(&mut Cursor::new(b"abcd"), 4), Err(Panne::PlacePleine));
    assert_eq!(faux.tout(&hote), ["/root/"]);
    assert_eq!(essai(&mut Cursor::new(b"abc"), 3).unwrap().taille, 3);
}

#[test]
fn un_hote_muet_ne_retient_que_ce_qui_lui_parle() {
    let faux = Faux::default();
    let (muet, autre) = (faux.serveur("alpha"), faux.serveur("beta"));
    let mut s = session(&faux, &muet);
    faux.taire(&muet, true);
    assert!(noms(&mut *session(&faux, &autre), "/root").is_ok());
    let courante = Arc::new(AtomicU64::new(0));
    let arret = Jeton::new(courante.clone(), 0);
    let fil = std::thread::spawn(move || s.depart(&arret));
    courante.store(1, Ordering::Release);
    assert_eq!(fil.join().unwrap(), Err(Panne::Arretee));
    let (copie, hote) = (faux.clone(), muet.clone());
    let fil = std::thread::spawn(move || copie.ouvrir(&hote, &jeton()).map(|_| ()));
    faux.taire(&muet, false);
    assert_eq!(fil.join().unwrap(), Ok(()));
}

#[test]
fn les_pannes_se_comptent_et_se_disent() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fermer(&hote, Some(Panne::HoteInconnu));
    assert_eq!(faux.ouvrir(&hote, &jeton()).err(), Some(Panne::HoteInconnu));
    assert_eq!(faux.sessions_ouvertes(), 0);
    faux.fermer(&hote, None);
    let mut s = session(&faux, &hote);
    assert_eq!(
        (faux.sessions_ouvertes(), faux.compte(Geste::Ouvrir)),
        (1, 2)
    );
    faux.rater(&hote, Geste::Lister, Panne::NomImpossible);
    assert_eq!(noms(&mut *s, "/root"), Err(Panne::NomImpossible));
    assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
    drop(s);
    assert_eq!(faux.sessions_ouvertes(), 0);

    assert_eq!(faux.telephones(true, &jeton()), Err(Panne::AucunAppareil));
    let telephone = faux.telephone("SERIE-1", "Téléphone d'essai");
    faux.fermer(&telephone, Some(Panne::NonAutorise));
    let appareils = faux.telephones(true, &jeton()).unwrap();
    assert_eq!(appareils[0].panne, Some(Panne::NonAutorise));
    assert!(!format!("{appareils:?} {faux:?}").contains("essai"));
}

#[test]
fn un_gros_fichier_ne_se_lit_que_jusqu_ou_on_veut() {
    let faux = Faux::default();
    let hote = faux.telephone("SERIE-1", "Téléphone d'essai");
    faux.gros_fichier(&hote, "/sdcard/film", 5 << 30);
    let mut s = session(&faux, &hote);
    let film = chemin("/sdcard/film");
    assert_eq!(s.etat(&film, &jeton()).unwrap().taille, 5 << 30);
    let lu = s.lire(&film, Some(100_000), &jeton(), &mut |_| {
        ControlFlow::Continue(())
    });
    assert_eq!((lu, faux.octets_lus()), (Ok(100_000), 100_000));
    // Changé pendant la lecture : l'état d'après le dit.
    faux.pendant(&hote, Geste::Lire, |faux| {
        let serie = faux.telephones(false, &jeton()).unwrap().remove(0).serie;
        faux.fichier(&Hote::Telephone(serie), "/sdcard/film", "court");
    });
    s.lire(&film, Some(1), &jeton(), &mut |_| ControlFlow::Continue(()))
        .unwrap();
    assert_eq!(s.etat(&film, &jeton()).unwrap().taille, 5);
}

/// De quoi essayer une copie qui se méfie : une taille fausse, un dossier dans lui-même, une liste sans fin.
#[test]
fn un_hote_sait_mentir() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/d/a", "abc");
    faux.mentir_sur_la_taille(&hote, "/d/a", 0);
    faux.boucler(&hote, "/d", "encore");
    faux.lister_sans_fin(&hote, "/puits");
    let mut session = session(&faux, &hote);
    let session = &mut *session;

    let a = chemin("/d/a");
    assert_eq!(session.etat(&a, &jeton()).unwrap().taille, 0);
    let mut lus = Vec::new();
    let nombre = session.lire(&a, None, &jeton(), &mut |bloc| {
        lus.extend_from_slice(bloc);
        ControlFlow::Continue(())
    });
    assert_eq!((nombre, &lus[..]), (Ok(3), &b"abc"[..]));

    for ou in ["/d", "/d/encore", "/d/encore/encore/encore"] {
        assert_eq!(noms(session, ou).unwrap(), ["a", "encore"], "{ou}");
    }

    let mut vus = 0;
    let _ = session.lister(&chemin("/puits"), &jeton(), &mut |lot| {
        vus += lot.len();
        match vus {
            ..5_000 => ControlFlow::Continue(()),
            _ => ControlFlow::Break(()),
        }
    });
    assert!(vus >= 5_000, "{vus}");
}
