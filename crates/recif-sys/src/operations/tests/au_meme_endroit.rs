//! Copier ou déplacer un élément dans le dossier où il est déjà, sous les drapeaux de la vraie appli,
//! les fenêtres en moins (`Conflit::Fusionner`) : le renommage d'essai cachait que Windows refuse.

use windows_core::PCWSTR;

use super::super::arrivees::est_dossier;
use super::super::recolte::Trace;
use super::*;

/// Mène `demande` comme la vraie appli, sans fenêtre : à chaque question de Windows, « oui ».
fn faire_en_vrai(t: &Essai, demande: Demande) -> Bilan {
    t.faire_en(Conflit::Fusionner, demande)
}

fn copies(bilan: &Bilan) -> &[PathBuf] {
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    match &bilan.faite {
        Some(Faite::Copie { copies }) => copies,
        autre => panic!("pas une copie : {autre:?}"),
    }
}

fn lire(chemin: &Path) -> String {
    fs::read_to_string(chemin).unwrap()
}

#[test]
fn ces_essais_ont_les_drapeaux_de_la_vraie_appli() {
    let dossier = PathBuf::new();
    let essai = Options {
        sans_fenetre: true,
        ..Options::default()
    };
    // Ce qui montre une fenêtre, et le Ctrl+Z de l'explorateur : rien d'autre ne peut différer.
    let fenetres = FOF_NO_UI | FOFX_SHOWELEVATIONPROMPT | FOFX_ADDUNDORECORD;
    let sans_fenetres = |d: FILEOPERATION_FLAGS| d.0 & !fenetres.0;
    for demande in [
        copier(vec![], &dossier),
        Demande::Deplacer {
            sources: vec![],
            dossier,
        },
    ] {
        let d = |options: &Options| drapeaux(&demande, options, ConfirmationCorbeille::Omise);
        let vrais = d(&Options::default());
        assert_eq!(
            sans_fenetres(Conflit::Fusionner.appliquer(d(&essai))),
            sans_fenetres(vrais),
            "{demande:?}"
        );
        // Un nom pris par un élément venu d'ailleurs reste une question de Windows.
        assert_eq!(vrais.0 & FOF_RENAMEONCOLLISION.0, 0, "{demande:?}");
    }
}

#[test]
fn copier_dans_son_dossier_fait_des_copies_nommees() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    t.fichier(r"a\d.1\dedans.txt", "d");
    let (a, d) = (t.chemin("a"), t.chemin(r"a\d.1"));

    let bilan = faire_en_vrai(&t, copier(vec![x.clone(), d.clone()], &a));
    let attendues = [a.join("x - Copie.txt"), a.join("d.1 - Copie")];
    assert_eq!(copies(&bilan), attendues);
    assert_eq!(bilan.crees, attendues);
    let faite = bilan.faite.unwrap();

    let bilan = faire_en_vrai(&t, copier(vec![x.clone(), d.clone()], &a));
    assert_eq!(
        copies(&bilan),
        [a.join("x - Copie (2).txt"), a.join("d.1 - Copie (2)")]
    );
    assert_eq!(lire(&a.join("x - Copie (2).txt")), "x");
    assert_eq!(lire(&a.join(r"d.1 - Copie (2)\dedans.txt")), "d");

    // Ctrl+Z de la première : ses copies partent, les originaux et la seconde restent.
    let retour = faire_en_vrai(&t, Demande::Inverse(inverse(&faite)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(
        noms(&a),
        ensemble(["x.txt", "d.1", "x - Copie (2).txt", "d.1 - Copie (2)"])
    );
    assert_eq!(lire(&x), "x");
    assert_eq!(lire(&d.join("dedans.txt")), "d");
}

#[test]
fn un_nom_pris_ailleurs_garde_la_question_de_windows() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "neuf, plus long");
    let ancien = t.fichier(r"b\x.txt", "ancien");
    let b = t.chemin("b");
    // Sans fenêtre, Windows répond « oui » à sa question : le nom d'essai ne change pas.
    let bilan = faire_en_vrai(&t, copier(vec![x], &b));
    assert_eq!(copies(&bilan), std::slice::from_ref(&ancien));
    assert_eq!(noms(&b), ensemble(["x.txt"]));
    assert_eq!(lire(&ancien), "neuf, plus long");
}

#[test]
fn des_sources_melees_suivent_chacune_leur_regle() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let ancien = t.fichier(r"a\y.txt", "ancien");
    let y = t.fichier(r"b\y.txt", "y neuf, plus long");
    // Le nom que prendrait la copie de `x.txt` arrive aussi d'ailleurs : il lui reste.
    let homonyme = t.fichier(r"b\x - Copie.txt", "homonyme");
    let a = t.chemin("a");

    let bilan = faire_en_vrai(&t, copier(vec![x.clone(), y, homonyme], &a));
    assert_eq!(
        copies(&bilan),
        [
            a.join("x - Copie (2).txt"),
            ancien.clone(),
            a.join("x - Copie.txt")
        ]
    );
    assert_eq!(lire(&x), "x");
    assert_eq!(lire(&ancien), "y neuf, plus long");
    assert_eq!(lire(&a.join("x - Copie (2).txt")), "x");
    assert_eq!(lire(&a.join("x - Copie.txt")), "homonyme");
    assert_eq!(noms(&a).len(), 4);
}

#[test]
fn le_meme_dossier_ecrit_autrement_est_reconnu() {
    let t = essai();
    t.fichier(r"a\x.txt", "x");
    let a = t.chemin("a");
    jonction(&t.chemin("lien"), &a);
    let majuscules = a.to_str().unwrap().to_uppercase();
    let ecritures = [
        PathBuf::from(majuscules),
        PathBuf::from(format!(r"{}\", a.display())),
        t.chemin("lien"),
    ];
    for (i, ecriture) in ecritures.iter().enumerate() {
        // Des deux côtés : le dossier visé, puis celui de la source.
        for (source, dossier) in [(&a, ecriture), (ecriture, &a)] {
            let bilan = faire_en_vrai(&t, copier(vec![source.join("x.txt")], dossier));
            assert_eq!(copies(&bilan).len(), 1, "{ecriture:?}");
        }
        assert_eq!(noms(&a).len(), 1 + 2 * (i + 1), "{ecriture:?}");
    }
    assert!(a.join("x - Copie (6).txt").exists());
    assert_eq!(lire(&a.join("x.txt")), "x");
}

#[test]
fn deplacer_laisse_en_paix_ce_qui_est_deja_la() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let y = t.fichier(r"b\y.txt", "y");
    let a = t.chemin("a");
    jonction(&t.chemin("lien"), &a);
    let deplacer = |sources| Demande::Deplacer {
        sources,
        dossier: a.clone(),
    };

    // Une partie vient d'ailleurs : elle seule se déplace, sans question ni reste.
    let bilan = faire_en_vrai(&t, deplacer(vec![x.clone(), y.clone()]));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!((bilan.tus, bilan.sautes, bilan.deja_la), (0, 0, 1));
    assert_eq!(bilan.restes, Vec::<PathBuf>::new());
    assert_eq!(
        bilan.faite,
        Some(Faite::Deplacement {
            paires: vec![(y, a.join("y.txt"))]
        })
    );

    // Tout est déjà là, par un chemin que l'appli ne reconnaît pas d'avance : ce n'est pas une erreur.
    let bilan = faire_en_vrai(&t, deplacer(vec![t.chemin(r"lien\x.txt")]));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(bilan.deja_la, 1);
    assert_eq!(bilan.faite, None);
    assert_eq!(noms(&a), ensemble(["x.txt", "y.txt"]));
    assert_eq!(lire(&x), "x");
}

/// Le shell refuse tout chemin `\\?\` : chaque opération y disait un élément présent disparu.
#[test]
fn un_dossier_ecrit_en_chemin_etendu_recoit_les_operations() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let etendu = |chemin: &Path| PathBuf::from(format!(r"\\?\{}", chemin.display()));
    let a = t.chemin("a");

    let bilan = faire_en_vrai(&t, copier(vec![x.clone()], &etendu(&a)));
    assert_eq!(copies(&bilan), [a.join("x - Copie.txt")]);
    let bilan = faire_en_vrai(&t, copier(vec![etendu(&x)], &a));
    assert_eq!(copies(&bilan), [a.join("x - Copie (2).txt")]);

    let bilan = faire_en_vrai(
        &t,
        Demande::Renommer {
            chemin: etendu(&x),
            nom: "y.txt".into(),
        },
    );
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(lire(&a.join("y.txt")), "x");
}

/// Sans `\\?\`, Windows retire le point final d'un nom : jamais un autre élément à la place.
#[test]
fn un_chemin_etendu_qui_mene_ailleurs_sans_son_prefixe_est_refuse() {
    let t = essai();
    let voisin = t.fichier("x", "voisin");
    let pointe = PathBuf::from(format!(r"\\?\{}.", voisin.display()));
    fs::write(&pointe, "pointé").unwrap();
    let bilan = faire_en_vrai(
        &t,
        Demande::Supprimer {
            cibles: vec![pointe.clone()],
        },
    );
    let refus = format!("Windows ne sait pas nommer cet élément : {}", citer("x."));
    assert_eq!(bilan.erreurs, [refus]);
    assert_eq!(lire(&voisin), "voisin");
    assert_eq!(lire(&pointe), "pointé");
    // Le ménage du dossier temporaire ne sait pas nommer ce fichier.
    fs::remove_file(&pointe).unwrap();
}

fn copier_par_windows(t: &Essai, source: &Path) {
    let drapeaux = FOF_NO_UI | FOF_RENAMEONCOLLISION;
    let operation = preparer(&t.options(), drapeaux).unwrap();
    let element = element_du_shell(source).unwrap();
    let dossier = element_du_shell(source.parent().unwrap()).unwrap();
    // SAFETY: éléments valides ; un nom nul laisse Windows choisir.
    unsafe {
        operation
            .CopyItem(&element, &dossier, PCWSTR::null(), None)
            .unwrap();
        operation.PerformOperations().unwrap();
    }
}

/// Sur un fichier sans extension, relever la traduction de « - Copie » du shell de ce PC.
fn marque_de_windows() -> String {
    let t = essai();
    let source = t.fichier(r"a\temoin", "x");
    copier_par_windows(&t, &source);
    let mut fichiers = noms(&t.chemin("a"));
    assert!(fichiers.remove(OsStr::new("temoin")));
    assert_eq!(fichiers.len(), 1);
    let copie = fichiers.pop_first().unwrap().into_string().unwrap();
    copie.strip_prefix("temoin").unwrap().to_owned()
}

/// Même place de la marque et même numérotation que Windows, quelle que soit sa langue.
#[test]
fn les_noms_des_copies_sont_ceux_de_windows() {
    let _com = ComSta::initialiser();
    let marque = marque_de_windows();
    for (nom, est_dossier) in [
        ("x.txt", false),
        ("archive.tar.gz", false),
        (".gitignore", false),
        ("..a", false),
        ("sans", false),
        ("Rapport v1.2 final", false),
        ("x - Copie.txt", false),
        ("v1.2", true),
    ] {
        let t = essai();
        let a = t.dossier("a");
        let source = a.join(nom);
        if est_dossier {
            fs::create_dir(&source).unwrap();
        } else {
            fs::write(&source, "x").unwrap();
        }
        let mut recif = noms(&a);
        let mut attendus = recif.clone();
        for _ in 0..2 {
            let copie =
                recif_core::noms::nom_de_copie(OsStr::new(nom), est_dossier, |n| recif.contains(n));
            // Seule la dernière marque est nouvelle : le nom d'origine peut déjà la porter.
            let (debut, fin) = copie.to_str().unwrap().rsplit_once(" - Copie").unwrap();
            assert!(attendus.insert(format!("{debut}{marque}{fin}").into()));
            recif.insert(copie);
            copier_par_windows(&t, &source);
            assert_eq!(noms(&a), attendus, "{nom}");
        }
    }
    crate::essais::jamais_au_premier_plan("opération sur les fichiers");
}

/// Un dossier que le disque ne laisse pas lire n'a pas d'extension : « v1.2 - Copie », comme Windows.
#[test]
fn un_dossier_illisible_se_reconnait_quand_meme() {
    let _com = ComSta::initialiser();
    let t = essai();
    let archive = t.chemin("a.zip");
    // Une archive vide : le shell la montre comme un dossier.
    let mut vide = b"PK\x05\x06".to_vec();
    vide.resize(22, 0);
    fs::write(&archive, vide).unwrap();
    for (chemin, attendu) in [
        (t.dossier("v1.2"), true),
        (t.fichier("x.txt", "x"), false),
        (archive, false),
        (t.chemin("parti"), false),
    ] {
        let lu = est_dossier(Trace::Illisible, &chemin);
        assert_eq!(lu, attendu, "{chemin:?}");
    }
}

#[test]
fn renommer_sur_un_nom_pris_ne_touche_a_rien() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let y = t.fichier(r"a\Y.txt", "y");
    let d = t.fichier(r"a\d\1.txt", "d");
    let e = t.fichier(r"a\e\2.txt", "e");
    // Un second nom du même fichier est un autre élément.
    let lien = t.chemin(r"a\lien.txt");
    fs::hard_link(&x, &lien).unwrap();
    let dossier = |fichier: &Path| fichier.parent().unwrap().to_owned();
    let avant = noms(&t.chemin("a"));
    for (chemin, nom) in [
        (x.clone(), "y.txt"),
        (x.clone(), "lien.txt"),
        (x.clone(), "D"),
        (dossier(&d), "e"),
    ] {
        let nom = nom.into();
        let bilan = faire_en_vrai(&t, Demande::Renommer { chemin, nom });
        assert_eq!(bilan.erreurs, ["Un élément porte déjà ce nom."]);
        assert_eq!(bilan.faite, None);
        assert_eq!(noms(&t.chemin("a")), avant);
    }
    assert_eq!([&x, &y, &d, &e].map(|c| lire(c)), ["x", "y", "d", "e"]);

    // Changer la casse de son propre nom reste permis, pour un dossier aussi.
    for (chemin, nom) in [(x, "X.txt"), (dossier(&d), "D")] {
        let nom = nom.into();
        let bilan = faire_en_vrai(&t, Demande::Renommer { chemin, nom });
        assert_eq!(bilan.erreurs, Vec::<String>::new());
    }
    assert_eq!(
        noms(&t.chemin("a")),
        ensemble(["X.txt", "Y.txt", "D", "e", "lien.txt"])
    );
}

/// Un autre programme crée « d - Copie » pendant la copie de `x.txt`, qui passe avant : Récif a déjà choisi
/// les noms, et la première progression est dite sur le fil de l'opération.
#[test]
fn une_copie_nommee_ne_se_fond_pas_dans_un_nouveau_venu() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let dedans = t.fichier(r"a\d\dedans.txt", "d");
    let z = t.fichier(r"a\z.txt", "z");
    let a = t.chemin("a");
    let venu = a.join("d - Copie");
    let (envoi, reception) = mpsc::channel();
    let rappel = {
        let venu = venu.clone();
        Box::new(move |avancee| {
            if !venu.exists() {
                fs::create_dir(&venu).unwrap();
                fs::write(venu.join("autre.txt"), "autre").unwrap();
            }
            let _ = envoi.send(avancee);
        })
    };
    let demande = copier(vec![x, dedans.parent().unwrap().to_owned(), z], &a);
    let reglages = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    reglages_d_essai::pendant(reglages, || {
        lancer(demande, t.options(), Annulation::new(), rappel).unwrap();
    });
    let bilan = t.attendre_fin(&reception);
    assert_eq!(noms(&venu), ensemble(["autre.txt"]), "{bilan:?}");
    let attendue = format!(
        "{} vient d'être créé par un autre programme : l'opération s'est arrêtée là.",
        recif_core::citation::citer("d - Copie")
    );
    assert_eq!(bilan.erreurs, [attendue]);
    assert!(!bilan.annulee, "{bilan:?}");
    // Ce qui était fait le reste, et Ctrl+Z ne toucherait qu'à cela.
    let copie = a.join("x - Copie.txt");
    assert_eq!(
        bilan.faite,
        Some(Faite::Copie {
            copies: vec![copie]
        })
    );
    assert_eq!(
        noms(&a),
        ensemble(["x.txt", "x - Copie.txt", "d", "d - Copie", "z.txt"])
    );
    assert_eq!(lire(&dedans), "d");
}
