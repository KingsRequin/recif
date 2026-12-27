//! Ce qu'un vrai lieu refuse, coupe ou confond, et que le faux doit faire aussi.

use super::*;

/// Des lots, puis la panne : ce qui a été remis l'a été pour de bon.
#[test]
fn une_liste_se_coupe_en_son_milieu() {
    for panne in [Panne::Coupee, Panne::NomImpossible] {
        let faux = Faux::default();
        let hote = faux.serveur("alpha");
        faux.par_lots_de(2);
        for n in 0..5 {
            faux.fichier(&hote, format!("/srv/{n}"), "x");
        }
        faux.couper_la_liste_apres(&hote, 3, panne);
        let mut s = session(&faux, &hote);
        let mut lots = Vec::new();
        let lu = s.lister(&chemin("/srv"), &jeton(), &mut |lot| {
            lots.push(lot.len());
            ControlFlow::Continue(())
        });
        assert_eq!((lu, &lots[..]), (Err(panne), &[2, 1][..]));
        assert_eq!(noms(&mut *s, "/srv"), Err(Panne::Coupee));
        assert_eq!(noms(&mut *session(&faux, &hote), "/srv").unwrap().len(), 5);
    }
}

/// Un téléphone, au départ : `IMG.jpg` et `img.jpg` y sont un seul fichier, dont le nom reste celui de sa création.
#[test]
fn sans_casse_deux_noms_n_en_font_qu_un() {
    let faux = Faux::default();
    let hote = faux.telephone("SERIE-1", "Téléphone d'essai");
    faux.fichier(&hote, "/sdcard/Été/IMG.jpg", "a");
    let j = jeton();
    let mut s = session(&faux, &hote);
    assert_eq!(
        s.etat(&chemin("/sdcard/été/img.JPG"), &j).unwrap().taille,
        1
    );
    assert_eq!(
        s.chemin_reel(&chemin("/sdcard/été/img.jpg"), &j),
        Ok(chemin("/sdcard/Été/IMG.jpg"))
    );
    // Le reste du téléphone la distingue.
    faux.fichier(&hote, "/data/a", "a");
    for autre in ["/SDCARD/été/img.jpg", "/data/A"] {
        assert_eq!(s.etat(&chemin(autre), &j), Err(Panne::Introuvable));
    }
    assert_eq!(
        s.creer_dossier(&chemin("/sdcard/ÉTÉ"), &j),
        Err(Panne::NomPris)
    );
    ecrire(&mut *s, "/sdcard/été", b"b").unwrap();
    let (p, i) = (provisoire("/sdcard/été"), chemin("/sdcard/été/img.jpg"));
    assert_eq!(s.mettre_en_place(&p, &i, &j), Err(Panne::NomPris));
    // Même changer la seule casse d'un nom : à l'appelant de passer par un autre.
    let img = chemin("/sdcard/Été/IMG.jpg");
    assert_eq!(s.renommer(&img, &i, &j), Err(Panne::NomPris));
    faux.distinguer_la_casse(&hote, true);
    assert_eq!(s.renommer(&img, &chemin("/sdcard/Été/img.jpg"), &j), Ok(()));
}

/// Relevé sur un vrai : regardé avant le renommage, le nouveau nom reste pris, par un élément qui n'est plus là.
#[test]
fn un_nom_accentue_regarde_trop_tot_reste_pris() {
    for (ancien, nouveau, regarde, pris) in [
        ("Été", "été", true, true),
        ("Été", "été", false, false),
        ("Ete", "ete", true, false),
    ] {
        let faux = Faux::default();
        let hote = faux.telephone("SERIE-1", "Téléphone d'essai");
        faux.fichier(&hote, format!("/sdcard/d/{ancien}"), "a");
        let [ancien, nouveau] = [ancien, nouveau].map(|nom| chemin(format!("/sdcard/d/{nom}")));
        let (mut s, j, milieu) = (session(&faux, &hote), jeton(), chemin("/sdcard/d/milieu"));
        if regarde {
            s.etat(&nouveau, &j).unwrap();
        }
        assert_eq!(s.renommer(&ancien, &milieu, &j), Ok(()));
        assert_eq!(s.etat(&nouveau, &j).is_ok(), pris);
        let attendu = if pris { Err(Panne::NomPris) } else { Ok(()) };
        assert_eq!(s.renommer(&milieu, &nouveau, &j), attendu);
    }
}

#[test]
fn un_hote_que_personne_n_a_ajoute() {
    let faux = Faux::default();
    let telephone = Hote::Telephone(Serie::new("SERIE-9").unwrap());
    let serveur = Hote::Serveur(Alias::new("omega").unwrap());
    let ouvrir = |hote| faux.ouvrir(hote, &jeton()).err();
    assert_eq!(ouvrir(&telephone), Some(Panne::TelephoneParti));
    assert_eq!(ouvrir(&serveur), Some(Panne::Injoignable));
}

#[test]
fn un_dossier_protege_se_lit_seulement() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/p/f", "f");
    faux.fichier(&hote, "/srv/g", "g");
    faux.dossier(&hote, "/srv/p/d");
    faux.proteger(&hote, "/srv/p");
    let avant = faux.tout(&hote);
    let (mut s, j) = (session(&faux, &hote), jeton());
    assert_eq!(noms(&mut *s, "/srv/p").unwrap(), ["d", "f"]);
    let (f, d, neuf) = (chemin("/srv/p/f"), chemin("/srv/p/d"), chemin("/srv/p/n"));
    let refus = Err(Panne::DroitRefuse);
    assert_eq!(s.creer_dossier(&neuf, &j), refus);
    assert_eq!(s.renommer(&f, &chemin("/srv/n"), &j), refus);
    assert_eq!(s.renommer(&chemin("/srv/g"), &neuf, &j), refus);
    assert_eq!(s.supprimer_fichier(&f, &j), refus);
    assert_eq!(s.supprimer_dossier_vide(&d, &j), refus);
    assert_eq!(ecrire(&mut *s, "/srv/p", b"x"), Err(Panne::DroitRefuse));
    assert_eq!(faux.tout(&hote), avant);
    // Le dossier lui-même est dans un autre, qui, lui, s'écrit.
    assert_eq!(s.renommer(&chemin("/srv/p"), &chemin("/srv/q"), &j), Ok(()));
}

/// Le remplacement d'un coup ne vaut que dans un même dossier, celui de la cible.
#[test]
fn un_remplacement_part_du_dossier_de_la_cible() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/a/f", "ancien");
    faux.lien(&hote, "/srv/l", "a/f");
    let mut s = session(&faux, &hote);
    ecrire(&mut *s, "/srv", b"neuf").unwrap();
    let loin = s.remplacer(&provisoire("/srv"), &chemin("/srv/l"), &jeton());
    assert_eq!(loin, Err(Panne::Interne));
    assert_eq!(faux.contenu(&hote, "/srv/a/f").unwrap(), b"ancien");
}

#[test]
fn ce_qui_s_efface_rend_sa_place() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    let libre = |libre| {
        faux.poser_la_place(&hote, Some(Place { libre, total: 100 }));
    };
    let mut s = session(&faux, &hote);
    let (j, root) = (jeton(), chemin("/root"));
    libre(10);
    // Une source plus courte que promis.
    let (p, voulu) = (provisoire("/root"), Voulu::default());
    let rate = s.ecrire_provisoire(&p, &mut Cursor::new(b"abc"), 4, &voulu, &j, &mut |_| {});
    assert_eq!(rate, Err(Panne::AChange));
    let place = |s: &mut dyn Lointain| s.place(&root, &j).unwrap().unwrap().libre;
    assert_eq!(place(&mut *s), 10);
    ecrire(&mut *s, "/root", b"abc").unwrap();
    assert_eq!(place(&mut *s), 7);
    faux.fichier(&hote, "/root/f", "ancien");
    s.remplacer(&p, &chemin("/root/f"), &j).unwrap();
    assert_eq!(place(&mut *s), 13, "l'ancien n'y est plus");
    s.supprimer_fichier(&chemin("/root/f"), &j).unwrap();
    assert_eq!(place(&mut *s), 16);
}

#[test]
fn rien_ne_se_demande_sur_le_fil_de_l_interface() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.jamais_sur_ce_fil();
    let ici = |f: &dyn Fn()| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err();
    assert!(ici(&|| drop(faux.ouvrir(&hote, &jeton()))));
    assert!(ici(&|| drop(faux.serveurs())));
    assert!(ici(&|| drop(faux.telephones(true, &jeton()))));
    assert_eq!(
        faux.tout(&hote),
        ["/root/"],
        "un essai, lui, regarde d'où il veut"
    );
    let autre = faux.clone();
    let fil = std::thread::spawn(move || autre.ouvrir(&hote, &jeton()).is_ok());
    assert!(fil.join().unwrap());
}

/// Un fichier renvoyé se reconnaît à l'état que rend son écriture, une fois à sa place.
#[test]
fn l_etat_ecrit_est_celui_du_fichier_remplace() {
    use recif_core::distant::Original;
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/f", "ancien");
    let (mut s, f) = (session(&faux, &hote), chemin("/srv/f"));
    let lu = Original::de(f.clone(), &s.etat(&f, &jeton()).unwrap());
    let ecrit = ecrire(&mut *s, "/srv", b"neuf").unwrap();
    s.remplacer(&provisoire("/srv"), &f, &jeton()).unwrap();
    let la = s.etat(&f, &jeton()).unwrap();
    assert!(!lu.est_encore(&la) && Original::de(f, &ecrit).est_encore(&la));
}

/// Le lien est là, mais ne mène nulle part : il n'est pas « absent ».
#[test]
fn un_lien_casse_n_est_pas_introuvable() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fichier(&hote, "/srv/a", "x");
    faux.lien(&hote, "/srv/casse", "rien");
    faux.lien(&hote, "/srv/vers-casse", "casse");
    faux.lien(&hote, "/srv/sous-un-fichier", "a/b");
    let mut s = session(&faux, &hote);
    let j = jeton();
    for lien in ["/srv/casse", "/srv/vers-casse", "/srv/sous-un-fichier"] {
        let lien = chemin(lien);
        let sans_fin = Err(Panne::LienSansFin);
        assert_eq!(s.etat_suivi(&lien, &j).map(|_| ()), sans_fin);
        assert_eq!(s.chemin_reel(&lien, &j).map(|_| ()), sans_fin);
        assert_eq!(s.place(&lien, &j).map(|_| ()), sans_fin);
        let liste = s.lister(&lien, &j, &mut |_| ControlFlow::Continue(()));
        assert_eq!(liste, sans_fin);
        let lu = s.lire(&lien, None, &j, &mut |_| ControlFlow::Continue(()));
        assert_eq!(lu.map(|_| ()), sans_fin);
        assert_eq!(s.etat(&lien, &j).unwrap().genre, Genre::Lien);
    }
    // Rien n'est là, ni lien ni autre chose.
    for absent in ["/srv/rien", "/srv/casse/x"] {
        assert_eq!(
            s.etat_suivi(&chemin(absent), &j),
            Err(Panne::Introuvable),
            "{absent}"
        );
    }
    // Comme chez un serveur : seul un lien qui finit le chemin est « cassé ».
    let dessous = chemin("/srv/casse/x");
    let absent = Err(Panne::Introuvable);
    assert_eq!(s.etat(&dessous, &j).map(|_| ()), absent);
    assert_eq!(s.cible(&dessous, &j).map(|_| ()), absent);
    assert_eq!(s.creer_dossier(&dessous, &j), absent);
    assert_eq!(s.renommer(&chemin("/srv/a"), &dessous, &j), absent);
}
