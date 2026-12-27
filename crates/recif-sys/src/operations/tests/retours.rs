//! Un Ctrl+Z ramène un dossier à une place qu'un autre a pu prendre : il ne s'y fond jamais, sauf pour finir ce qu'un
//! arrêt a laissé en deux.

use super::bureau::sur_un_bureau_a_part;
use super::*;

/// Comme la vraie appli : les drapeaux de Récif, sans aucun de ceux des essais, sauf que le Ctrl+Z de l'explorateur n'en
/// sait rien. Sur un bureau à part, une question de Windows ne se montrerait à personne.
fn comme_en_vrai(t: &Essai, demande: Demande) -> Bilan {
    let (envoi, reception) = mpsc::channel();
    let options = Options {
        racine: Some(t.racine.clone()),
        ..Options::default()
    };
    let reglages = Reglages {
        conflit: Conflit::Demander,
        ..Reglages::default()
    };
    let rappel = Box::new(move |avancee| {
        let _ = envoi.send(avancee);
    });
    reglages_d_essai::pendant(reglages, || {
        lancer(demande, options, Annulation::new(), rappel).unwrap();
    });
    t.attendre_fin(&reception)
}

fn renommer(t: &Essai, de: &str, vers: &str) -> Faite {
    let bilan = t.faire(Demande::Renommer {
        chemin: t.chemin(de),
        nom: vers.into(),
    });
    bilan.faite.unwrap_or_else(|| panic!("{:?}", bilan.erreurs))
}

#[test]
fn un_dossier_renomme_ne_revient_pas_dans_un_autre() {
    sur_un_bureau_a_part(
        "operations::tests::retours::un_dossier_renomme_ne_revient_pas_dans_un_autre",
        || {
            let t = essai();
            t.fichier(r"Photos\ancienne.jpg", "ancienne");
            let faite = renommer(&t, "Photos", "Photos 2025");
            t.fichier(r"Photos\neuve.jpg", "neuve");

            let bilan = comme_en_vrai(&t, Demande::Inverse(inverse(&faite)));
            assert_eq!(noms(&t.chemin("Photos")), ensemble(["neuve.jpg"]));
            assert_eq!(noms(&t.chemin("Photos 2025")), ensemble(["ancienne.jpg"]));
            assert_eq!(bilan.faite, None);
            assert_eq!(bilan.restes, [t.chemin("Photos 2025")]);
            let dit = format!(
                "un autre {} a pris sa place, {} reste où il est.",
                citer("Photos"),
                citer("Photos 2025")
            );
            assert_eq!(bilan.erreurs, [dit]);
        },
    );
}

fn deplacer(t: &Essai, sources: &[&str], dossier: &str) -> Faite {
    let demande = Demande::Deplacer {
        sources: sources.iter().map(|source| t.chemin(source)).collect(),
        dossier: t.dossier(dossier),
    };
    let bilan = t.faire(demande);
    bilan.faite.unwrap_or_else(|| panic!("{:?}", bilan.erreurs))
}

/// Un « Oui » donné d'avance à toute question de Windows : seul Récif refuse.
fn defaire(t: &Essai, faite: &Faite) -> Bilan {
    t.faire_en(Conflit::Fusionner, Demande::Inverse(inverse(faite)))
}

#[test]
fn de_plusieurs_elements_seul_celui_dont_la_place_est_prise_reste() {
    let t = essai();
    t.fichier(r"a\d\ancien.txt", "ancien");
    t.fichier(r"a\e\libre.txt", "libre");
    t.fichier(r"a\x.txt", "x");
    let faite = deplacer(&t, &[r"a\d", r"a\e", r"a\x.txt"], "b");
    t.fichier(r"a\d\neuf.txt", "neuf");

    let bilan = defaire(&t, &faite);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert!(bilan.erreurs[0].contains("a pris sa place"), "{bilan:?}");
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble(["neuf.txt"]));
    assert_eq!(noms(&t.chemin("a")), ensemble(["d", "e", "x.txt"]));
    assert_eq!(noms(&t.chemin("b")), ensemble(["d"]));
    // Ctrl+Z garde celui-là : la place libérée, il revient.
    let reste = faite.reste(&bilan.restes).unwrap();
    fs::remove_dir_all(t.chemin(r"a\d")).unwrap();
    let bilan = defaire(&t, &reste);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble(["ancien.txt"]));
}

/// Un fichier à la place d'un dossier, ou l'inverse.
#[test]
fn un_element_d_un_autre_genre_retient_aussi_le_retour() {
    let t = essai();
    t.fichier(r"a\d\ancien.txt", "ancien");
    t.fichier(r"a\x", "x");
    let faite = deplacer(&t, &[r"a\d", r"a\x"], "b");
    t.fichier(r"a\d", "neuf");
    t.fichier(r"a\x\neuf.txt", "neuf");

    let bilan = defaire(&t, &faite);
    assert_eq!(bilan.erreurs.len(), 2, "{bilan:?}");
    assert_eq!(noms(&t.chemin("b")), ensemble(["d", "x"]));
    assert_eq!(fs::read_to_string(t.chemin(r"a\d")).unwrap(), "neuf");
    assert_eq!(noms(&t.chemin(r"a\x")), ensemble(["neuf.txt"]));
}

/// Le dossier parti, un lien vers sa nouvelle place a pris l'ancienne.
#[test]
fn un_dossier_ne_revient_pas_a_travers_une_jonction_vers_lui() {
    let t = essai();
    t.fichier(r"a\d\ancien.txt", "ancien");
    let faite = deplacer(&t, &[r"a\d"], "b");
    jonction(&t.chemin(r"a\d"), &t.chemin(r"b\d"));

    let bilan = defaire(&t, &faite);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["ancien.txt"]));
}

/// Déplacé dans son propre dossier, Windows demanderait s'il faut fondre le dossier dans lui-même.
#[test]
fn un_changement_de_casse_se_defait() {
    sur_un_bureau_a_part(
        "operations::tests::retours::un_changement_de_casse_se_defait",
        || {
            let t = essai();
            t.fichier(r"photos\x.jpg", "x");
            t.fichier("note.txt", "note");
            for nom in ["photos", "note.txt"] {
                let faite = renommer(&t, nom, &nom.to_uppercase());
                let bilan = comme_en_vrai(&t, Demande::Inverse(inverse(&faite)));
                assert_eq!(bilan.erreurs, Vec::<String>::new());
                let retour = Faite::Deplacement {
                    paires: vec![(t.chemin(&nom.to_uppercase()), t.chemin(nom))],
                };
                assert_eq!(bilan.faite, Some(retour));
            }
            assert_eq!(noms(&t.racine), ensemble(["photos", "note.txt"]));
            assert_eq!(noms(&t.chemin("photos")), ensemble(["x.jpg"]));
        },
    );
}

/// La place était libre au départ du Ctrl+Z ; un autre programme la prend avant que Windows n'y vienne.
#[test]
fn une_place_prise_pendant_le_retour_l_arrete() {
    let t = essai();
    t.fichier(r"a\x.txt", "x");
    t.fichier(r"a\d\ancien.txt", "ancien");
    let faite = deplacer(&t, &[r"a\x.txt", r"a\d"], "b");
    let (envoi, reception) = mpsc::channel();
    let neuf = t.chemin(r"a\d");
    let rappel = Box::new(move |avancee| {
        // Dès le premier élément revenu.
        let _ = fs::create_dir(&neuf);
        let _ = envoi.send(avancee);
    });
    let reglages = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    reglages_d_essai::pendant(reglages, || {
        let demande = Demande::Inverse(inverse(&faite));
        lancer(demande, t.options(), Annulation::new(), rappel).unwrap();
    });
    let bilan = t.attendre_fin(&reception);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble([]));
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["ancien.txt"]));
}

/// Un retour arrêté en route finit en se fondant dans ce qui est déjà revenu.
#[test]
fn ce_qui_est_en_deux_se_fond() {
    let t = essai();
    t.fichier(r"b\d\reste.txt", "reste");
    t.fichier(r"a\d\revenu.txt", "revenu");
    let faite = Faite::Deplacement {
        paires: vec![(t.chemin(r"a\d"), t.chemin(r"b\d"))],
    };
    assert_eq!(defaire(&t, &faite).erreurs.len(), 1);
    let options = Options {
        en_deux: HashSet::from([CleDeChemin::de(t.chemin(r"A\D"))]),
        ..t.options()
    };
    let fusion = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    let bilan = super::arret_en_route::mener(Demande::Inverse(inverse(&faite)), options, fusion);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let deux = ensemble(["reste.txt", "revenu.txt"]);
    assert_eq!(noms(&t.chemin(r"a\d")), deux);
    assert!(noms(&t.chemin("b")).is_empty());
}

/// « Photos » arrive, un autre programme refait un « Photos » au départ, puis le fichier suivant échoue : ce nouveau n'est
/// pas un reste du premier.
#[test]
fn un_nouveau_venu_au_depart_n_est_pas_un_reste() {
    let t = essai();
    t.fichier(r"a\d\ancien.txt", "ancien");
    let tenu = t.fichier(r"a\tenu.txt", "tenu");
    let _tenu = super::arret_en_route::tenir(&tenu);
    let (envoi, reception) = mpsc::channel();
    let (d, arrive) = (t.chemin(r"a\d"), t.chemin(r"b\d"));
    let neuf = d.clone();
    let rappel = Box::new(move |avancee| {
        if arrive.exists() {
            let _ = fs::create_dir(&neuf);
        }
        let _ = envoi.send(avancee);
    });
    let demande = Demande::Deplacer {
        sources: vec![d.clone(), tenu],
        dossier: t.dossier("b"),
    };
    lancer(demande, t.options(), Annulation::new(), rappel).unwrap();
    let bilan = t.attendre_fin(&reception);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert!(d.exists() && bilan.restes.contains(&d), "{bilan:?}");
    assert_eq!(bilan.en_deux, []);
}

/// « x » part avant le dossier qui le contient : pour le rendre, Récif refait ce dossier, qui n'est donc pas à un autre.
#[test]
fn un_dossier_revient_dans_celui_que_recif_a_refait() {
    let t = essai();
    t.fichier(r"a\d\sous\x.txt", "x");
    t.fichier(r"a\d\y.txt", "y");
    let faite = deplacer(&t, &[r"a\d\sous\x.txt", r"a\d"], "b");
    assert_eq!(noms(&t.chemin("b")), ensemble(["x.txt", "d"]));
    let bilan = defaire(&t, &faite);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(noms(&t.chemin("b")).is_empty(), "{bilan:?}");
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble(["sous", "y.txt"]));
    assert_eq!(noms(&t.chemin(r"a\d\sous")), ensemble(["x.txt"]));
}

/// De même, mais un fichier tenu retient le dossier : la place reste la sienne, et le second Ctrl+Z l'y rend.
#[test]
fn un_dossier_arrete_dans_celui_que_recif_a_refait_finit_de_revenir() {
    let t = essai();
    for nom in ["x.txt", "tenu.txt"] {
        t.fichier(&format!(r"a\d\{nom}"), nom);
    }
    let faite = deplacer(&t, &[r"a\d\x.txt", r"a\d"], "b");
    let tenu = super::arret_en_route::tenir(&t.chemin(r"b\d\tenu.txt"));
    let bilan = defaire(&t, &faite);
    drop(tenu);
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble(["x.txt"]));
    assert_eq!(bilan.en_deux, [(t.chemin(r"b\d"), t.chemin(r"a\d"))]);

    let reste = faite.reste(&bilan.restes).unwrap();
    let options = Options {
        en_deux: (bilan
            .en_deux
            .iter()
            .map(|(_, place)| CleDeChemin::de(place)))
        .collect(),
        ..t.options()
    };
    let fusion = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    let bilan = super::arret_en_route::mener(Demande::Inverse(inverse(&reste)), options, fusion);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble(["x.txt", "tenu.txt"]));
    assert!(noms(&t.chemin("b")).is_empty());
}

/// « x » ne revient pas, et le dossier, vide sans lui, si : celui que Récif avait refait est désormais le sien.
#[test]
fn un_dossier_vide_rendu_dans_celui_que_recif_a_refait_reste() {
    let t = essai();
    t.fichier(r"a\d\sous\x.txt", "x");
    let faite = deplacer(&t, &[r"a\d\sous\x.txt", r"a\d"], "b");
    let _tenu = super::arret_en_route::tenir(&t.chemin(r"b\x.txt"));
    let bilan = defaire(&t, &faite);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!(noms(&t.chemin("b")), ensemble(["x.txt"]));
    assert!(t.chemin(r"a\d\sous").exists(), "{bilan:?}");
}

/// Celui où rien n'est venu se fondre ne reste pas, même sous un dossier rendu.
#[test]
fn un_dossier_refait_pour_rien_s_en_va() {
    let t = essai();
    t.fichier(r"a\d\sous\x.txt", "x");
    let faite = deplacer(&t, &[r"a\d\sous\x.txt", r"a\d"], "b");
    fs::remove_dir(t.chemin(r"b\d\sous")).unwrap();
    let _tenu = super::arret_en_route::tenir(&t.chemin(r"b\x.txt"));
    defaire(&t, &faite);
    assert_eq!(noms(&t.chemin("a")), ensemble(["d"]));
    assert!(noms(&t.chemin(r"a\d")).is_empty());
}
