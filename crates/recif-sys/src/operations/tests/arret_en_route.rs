//! Un arrêt pendant qu'un gros fichier se copie agit tout de suite : la source est intacte, et rien ne
//! reste à l'arrivée.

use std::process::{Command, Stdio};

use recif_core::entree::attr;

use super::*;

/// Windows dit son avancée par blocs d'un mégaoctet au plus : l'arrêt tombe au premier.
const GROS: u64 = 16 << 20;

/// Lance `demande`, l'arrête dès que Windows dit être au milieu du fichier, et rend son bilan.
fn arreter_en_route(demande: Demande, options: Options) -> Bilan {
    let reglages = Reglages {
        arreter_au_dela: Some(0),
        ..Reglages::default()
    };
    mener(demande, options, reglages)
}

/// Mène `demande` sous `reglages`, et rend son bilan.
pub(super) fn mener(demande: Demande, options: Options, reglages: Reglages) -> Bilan {
    // Directement au moteur : le garde-fou de `lancer` n'admet que le disque du dossier temporaire.
    let fil = std::thread::spawn(move || {
        let _com = ComSta::initialiser();
        let drapeaux = drapeaux(&demande, &options, ConfirmationCorbeille::Omise);
        assert!(drapeaux.contains(FOF_NO_UI));
        let drapeaux = reglages.conflit.appliquer(drapeaux);
        reglages_d_essai::pendant(reglages, || {
            let rappel = Rc::new(Rappel::new(Box::new(|_| {})));
            executer(&demande, &options, drapeaux, Annulation::new(), rappel)
        })
    });
    let bilan = fil.join().unwrap();
    crate::essais::jamais_au_premier_plan("opération sur les fichiers");
    bilan
}

fn gros_fichier(t: &Essai) -> PathBuf {
    let gros = t.fichier(r"a\gros.bin", "début");
    let fichier = fs::File::options().write(true).open(&gros).unwrap();
    fichier.set_len(GROS).unwrap();
    gros
}

fn verifier(bilan: &Bilan, gros: &Path, arrivee: &Path) {
    assert!(bilan.annulee, "{bilan:?}");
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(bilan.faite, None);
    assert!(noms(arrivee).is_empty(), "aucun fichier partiel");
    assert_eq!(fs::metadata(gros).unwrap().len(), GROS);
    let mut debut = [0; 6];
    std::io::Read::read_exact(&mut fs::File::open(gros).unwrap(), &mut debut).unwrap();
    assert_eq!(&debut, "début".as_bytes());
}

#[test]
fn arreter_la_copie_d_un_gros_fichier() {
    let t = essai();
    let gros = gros_fichier(&t);
    let b = t.dossier("b");
    let bilan = arreter_en_route(copier(vec![gros.clone()], &b), t.options());
    verifier(&bilan, &gros, &b);
    assert_eq!(bilan.perdus, Vec::<PathBuf>::new());
}

#[test]
fn arretee_pendant_un_remplacement_la_copie_dit_l_ancien_perdu() {
    let t = essai();
    let gros = gros_fichier(&t);
    let ancien = t.fichier(r"b\gros.bin", "ancien");
    let options = Options {
        remplacer: true,
        ..t.options()
    };
    let b = t.chemin("b");
    let bilan = arreter_en_route(copier(vec![gros.clone()], &b), options);
    verifier(&bilan, &gros, &b);
    assert_eq!(bilan.perdus, [ancien]);
}

#[test]
fn arretee_pendant_une_copie_renommee_l_ancien_est_encore_la() {
    let t = essai();
    let gros = gros_fichier(&t);
    t.fichier(r"b\gros.bin", "ancien");
    let demande = copier(vec![gros], &t.chemin("b"));
    let bilan = arreter_en_route(demande, t.options());
    assert!(bilan.annulee && bilan.perdus.is_empty(), "{bilan:?}");
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\gros.bin")).unwrap(),
        "ancien"
    );
    assert_eq!(noms(&t.chemin("b")).len(), 1);
}

/// Un dossier temporaire sur le disque de la compilation, s'il n'est pas celui de `t`.
pub(super) fn autre_volume(t: &Essai) -> Option<tempfile::TempDir> {
    let ici = Path::new(env!("CARGO_MANIFEST_DIR"));
    if lettre_du_chemin(ici) == lettre_du_chemin(&t.racine) {
        return None;
    }
    let cible = std::env::current_exe().unwrap();
    let dossier = tempfile::Builder::new()
        .prefix("recif-essai-")
        .tempdir_in(cible.parent().unwrap())
        .unwrap();
    (lettre_du_chemin(dossier.path()) != lettre_du_chemin(&t.racine)).then_some(dossier)
}

#[test]
fn arreter_le_deplacement_d_un_gros_fichier_entre_deux_volumes() {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        eprintln!("un seul volume ici : rien à essayer");
        return;
    };
    let gros = gros_fichier(&t);
    let demande = Demande::Deplacer {
        sources: vec![gros.clone()],
        dossier: ailleurs.path().to_owned(),
    };
    let options = Options {
        racine: Some(ailleurs.path().to_owned()),
        ..t.options()
    };
    let bilan = arreter_en_route(demande, options);
    verifier(&bilan, &gros, ailleurs.path());
}

#[test]
fn arretee_avant_son_premier_element_une_operation_le_dit() {
    // Windows rend alors une réussite : le puits seul sait qu'il a arrêté.
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let b = t.dossier("b");
    let annulation = Annulation::new();
    annulation.annuler();
    let (envoi, reception) = mpsc::channel();
    let rappel = Box::new(move |a| drop(envoi.send(a)));
    lancer(copier(vec![x], &b), t.options(), annulation, rappel).unwrap();
    let bilan = t.attendre_fin(&reception);
    assert!(bilan.annulee && bilan.faite.is_none(), "{bilan:?}");
    assert!(noms(&b).is_empty());
}

#[test]
fn une_cible_remplacee_n_est_pas_supprimee() {
    for definitif in [true, false] {
        let t = essai();
        let x = t.fichier(r"a\x.txt", "x");
        let y = t.fichier(r"a\y.txt", "y");
        let temoins = [&x, &y].map(|c| Temoin::de(c).unwrap()).to_vec();
        fs::rename(&y, t.chemin(r"a\z.txt")).unwrap();
        t.fichier(r"a\y.txt", "autre");
        let cibles = vec![x.clone(), y.clone()];
        let demande = if definitif {
            Demande::Supprimer { cibles }
        } else {
            Demande::Corbeille { cibles }
        };
        let options = Options {
            temoins: Some(temoins),
            ..t.options()
        };
        let (envoi, reception) = mpsc::channel();
        let rappel = Box::new(move |a| drop(envoi.send(a)));
        lancer(demande, options, Annulation::new(), rappel).unwrap();
        let bilan = t.attendre_fin(&reception);
        assert!(bilan.autre_element && bilan.faite.is_none(), "{bilan:?}");
        assert!(x.exists() && y.exists(), "rien n'est parti");
    }
}

#[test]
fn arreter_une_copie() {
    let t = essai();
    let sources: Vec<PathBuf> = (0..20)
        .map(|i| t.fichier(&format!(r"a\f{i:02}.txt"), "x"))
        .collect();
    let b = t.dossier("b");

    // Entre deux éléments, et non à la première progression : elle part aussi au bout de 100 ms, parfois
    // avant la première copie.
    let reglages = Reglages {
        arreter_apres: Some(3),
        ..Reglages::default()
    };
    let bilan = mener(copier(sources, &b), t.options(), reglages);
    assert!(bilan.annulee);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let Some(Faite::Copie { copies }) = &bilan.faite else {
        panic!("trois copies sont faites : {bilan:?}");
    };
    assert_eq!(copies.len(), 3);
    for copie in copies {
        assert!(copie.is_file(), "{copie:?}");
    }
    let copiees: BTreeSet<OsString> = copies
        .iter()
        .map(|c| c.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(noms(&b), copiees);
}

/// Un dossier de trois gros fichiers et d'un petit, au fond : chacun son contenu.
fn gros_dossier(t: &Essai) -> PathBuf {
    for nom in ["1.bin", "2.bin", "3.bin"] {
        let gros = t.fichier(&format!(r"a\d\{nom}"), nom);
        let fichier = fs::File::options().write(true).open(gros).unwrap();
        fichier.set_len(GROS).unwrap();
    }
    t.fichier(r"a\d\sous\petit.txt", "petit");
    t.chemin(r"a\d")
}

/// Chaque fichier sous `dossier`, par son chemin relatif, avec tout son contenu.
fn contenus(dossier: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut lus = std::collections::BTreeMap::new();
    let mut a_lire = vec![dossier.to_owned()];
    while let Some(ici) = a_lire.pop() {
        for entree in fs::read_dir(ici).unwrap() {
            let chemin = entree.unwrap().path();
            if chemin.is_dir() {
                a_lire.push(chemin);
            } else {
                let relatif = chemin.strip_prefix(dossier).unwrap().to_owned();
                lus.insert(relatif, fs::read(&chemin).unwrap());
            }
        }
    }
    lus
}

#[test]
fn un_retour_arrete_entre_deux_volumes_se_reprend_entier() {
    // Windows annonce le dossier déplacé dès qu'il l'a créé, avant son contenu.
    for part in [0, 50, 90] {
        let t = essai();
        let Some(ailleurs) = autre_volume(&t) else {
            eprintln!("un seul volume ici : rien à essayer");
            return;
        };
        let ici = gros_dossier(&t);
        let avant = contenus(&ici);
        let origine = ailleurs.path().join("d");
        let faite = Faite::Deplacement {
            paires: vec![(origine.clone(), ici.clone())],
        };
        let options = Options {
            racine: Some(ailleurs.path().to_owned()),
            ..t.options()
        };
        let arret = Reglages {
            arreter_au_dela: Some(part),
            ..Reglages::default()
        };
        let demande = Demande::Inverse(inverse(&faite));
        let bilan = mener(demande, options.clone(), arret);
        assert!(bilan.annulee, "{part} : {bilan:?}");
        assert!(ici.exists(), "{part} : il en reste à ramener");
        let reste = faite.reste(&bilan.restes);
        let reste = reste.unwrap_or_else(|| panic!("{part} : Ctrl+Z n'a plus rien : {bilan:?}"));
        let fusion = Reglages {
            conflit: Conflit::Fusionner,
            ..Reglages::default()
        };
        // Comme le chantier : ce qui a commencé à revenir finit au même endroit.
        assert!(bilan.faite.is_some(), "{part} : {bilan:?}");
        let options = Options {
            en_deux: (bilan.en_deux.iter().any(|(de, _)| *de == ici))
                .then(|| CleDeChemin::de(&origine))
                .into_iter()
                .collect(),
            ..options
        };
        let bilan = mener(Demande::Inverse(inverse(&reste)), options, fusion);
        assert_eq!(bilan.erreurs, Vec::<String>::new(), "{part}");
        assert!(contenus(&origine) == avant, "{part} : contenu changé");
        assert!(!ici.exists(), "{part} : tout est parti");
        assert_eq!(noms(ailleurs.path()), ensemble(["d"]), "{part}");
        assert_eq!(reste.reste(&bilan.restes), None, "{part}");
    }
}

#[test]
fn un_retour_qui_echoue_sur_un_element_le_garde() {
    let t = essai();
    let sources = [r"b\x.txt", r"b\y.txt"].map(|c| t.fichier(c, c));
    let paires: Vec<_> = (sources.iter())
        .map(|b| (t.chemin("a").join(b.file_name().unwrap()), b.clone()))
        .collect();
    let faite = Faite::Deplacement { paires };
    let tenue = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&sources[1])
        .unwrap();
    let bilan = t.faire(Demande::Inverse(inverse(&faite)));
    drop(tenue);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!(bilan.restes, [sources[1].clone()]);
    // Disparu, il ne reste plus rien à ramener.
    let parti = t.chemin(r"b\z.txt");
    let bilan = t.faire(Demande::Inverse(Inverse::Deplacer(vec![(
        parti,
        t.chemin(r"a\z.txt"),
    )])));
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!(bilan.restes, Vec::<PathBuf>::new());
}

/// Tient `chemin` ouvert sans le partager : Windows ne peut ni le lire, ni le retirer.
pub(super) fn tenir(chemin: &Path) -> fs::File {
    let mut options = fs::File::options();
    options.read(true).share_mode(0).open(chemin).unwrap()
}

#[test]
fn un_retour_dit_s_il_a_avance() {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        eprintln!("un seul volume ici : rien à essayer");
        return;
    };
    t.fichier(r"a\d\libre.txt", "libre");
    let tenu = t.fichier(r"a\d\sous\tenu.txt", "tenu");
    let ici = t.chemin(r"a\d");
    let retour = || {
        Demande::Inverse(Inverse::Deplacer(vec![(
            ici.clone(),
            ailleurs.path().join("d"),
        )]))
    };
    let options = Options {
        racine: Some(ailleurs.path().to_owned()),
        en_deux: HashSet::from([CleDeChemin::de(ailleurs.path().join("d"))]),
        ..t.options()
    };
    let fusion = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    let essayer = || mener(retour(), options.clone(), fusion);
    let tenue = tenir(&tenu);
    let bilan = essayer();
    assert!(!ici.join("libre.txt").exists(), "{bilan:?}");
    assert!(bilan.avance, "un fichier est revenu : {bilan:?}");
    assert!(bilan.restes.contains(&ici), "{bilan:?}");
    // Le dossier est déjà arrivé, le seul fichier qui reste est tenu.
    for _ in 0..2 {
        let bilan = essayer();
        assert!(!bilan.erreurs.is_empty(), "{bilan:?}");
        assert!(!bilan.avance, "rien n'est revenu : {bilan:?}");
        assert!(bilan.restes.contains(&ici), "{bilan:?}");
    }
    drop(tenue);
    let bilan = essayer();
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(bilan.avance, "{bilan:?}");
    assert!(!ici.exists());
}

#[test]
fn un_sous_dossier_reste_en_partie_dans_une_fusion_n_est_pas_parti() {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        eprintln!("un seul volume ici : rien à essayer");
        return;
    };
    t.fichier(r"a\d\y.txt", "y");
    t.fichier(r"a\d\sub\libre.txt", "libre");
    let tenu = t.fichier(r"a\d\sub\tenu.txt", "tenu");
    fs::create_dir(ailleurs.path().join("d")).unwrap();
    let options = Options {
        racine: Some(ailleurs.path().to_owned()),
        ..t.options()
    };
    let fusion = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    let tenue = tenir(&tenu);
    let demande = Demande::Deplacer {
        sources: vec![t.chemin(r"a\d")],
        dossier: ailleurs.path().to_owned(),
    };
    let bilan = mener(demande, options, fusion);
    drop(tenue);
    let faite = bilan.faite.clone().unwrap();
    let partis: Vec<_> = (faite.partis(&bilan.restes).iter())
        .map(|(avant, _)| avant.clone())
        .collect();
    assert_eq!(partis, [t.chemin(r"a\d\y.txt")], "{bilan:?}");
}

#[test]
fn la_corbeille_et_la_restauration_disent_si_elles_ont_avance() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let tenue = tenir(&x);
    let bilan = t.faire(Demande::Corbeille {
        cibles: vec![x.clone()],
    });
    assert!(!bilan.erreurs.is_empty() && !bilan.avance, "{bilan:?}");
    drop(tenue);
    let bilan = t.faire(Demande::Corbeille { cibles: vec![x] });
    assert!(bilan.avance, "{bilan:?}");
    let bilan = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert!(bilan.avance, "{bilan:?}");
}

/// Windows n'y ferait qu'un dossier vide, et retirerait le lien.
#[test]
fn un_lien_vers_un_dossier_ne_change_pas_de_disque() {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        eprintln!("un seul volume ici : rien à essayer");
        return;
    };
    t.fichier(r"cible\x.txt", "x");
    let (lien, cible) = (t.chemin("p"), t.chemin("cible"));
    for symbolique in [false, true] {
        if !symbolique {
            crate::essais::jonction(&lien, &cible);
        } else if let Err(e) = std::os::windows::fs::symlink_dir(&cible, &lien) {
            eprintln!("lien symbolique non essayé, sans le droit d'en créer : {e}");
            continue;
        }
        for demande in [
            Demande::Deplacer {
                sources: vec![lien.clone()],
                dossier: ailleurs.path().to_owned(),
            },
            Demande::Inverse(Inverse::Deplacer(vec![(
                lien.clone(),
                ailleurs.path().join("p"),
            )])),
        ] {
            let options = Options {
                racine: Some(ailleurs.path().to_owned()),
                ..t.options()
            };
            let bilan = mener(demande, options, Reglages::default());
            let arrives = noms(ailleurs.path());
            assert!(arrives.is_empty(), "{arrives:?} {bilan:?}");
            assert!(fs::symlink_metadata(&lien).unwrap().is_symlink());
            assert_eq!(fs::read_to_string(cible.join("x.txt")).unwrap(), "x");
            let refus = format!(
                "{} est un lien vers un autre dossier : il ne se déplace pas sur un autre disque",
                citer("p")
            );
            assert_eq!(bilan.erreurs, [refus]);
        }
        fs::remove_dir(&lien).unwrap();
    }
}

/// Ni dans un dossier du même nom, sur son disque : le lien y disparaîtrait.
#[test]
fn un_lien_vers_un_dossier_ne_se_fond_pas_dans_un_autre() {
    let t = essai();
    let cible = t.dossier("cible");
    t.dossier("liens");
    t.fichier(r"b\p\y.txt", "y");
    let lien = t.chemin(r"liens\p");
    crate::essais::jonction(&lien, &cible);
    let demande = Demande::Deplacer {
        sources: vec![lien.clone()],
        dossier: t.chemin("b"),
    };
    let bilan = t.faire_en(Conflit::Fusionner, demande);
    assert!(fs::symlink_metadata(&lien).unwrap().is_symlink());
    let refus = format!(
        "{} est un lien vers un autre dossier : il ne remplace pas un élément du même nom",
        citer("p")
    );
    assert_eq!(bilan.erreurs, [refus]);
    assert_eq!(noms(&t.chemin(r"b\p")), ensemble(["y.txt"]));
}

/// Un lien vers un dossier, au fond d'un dossier : Windows n'en fait qu'un dossier vide. La cible n'est jamais touchée, et
/// un lien vers un fichier arrive avec son contenu.
#[test]
fn les_liens_au_fond_d_un_dossier_se_comptent() {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let mener_un = |copie: bool, autre_disque: bool, fusion: bool| {
        let t = essai();
        let ailleurs = autre_volume(&t);
        if autre_disque && ailleurs.is_none() {
            eprintln!("un seul volume ici : rien à essayer");
            return;
        }
        let arrivee = match &ailleurs {
            Some(ailleurs) if autre_disque => ailleurs.path().to_owned(),
            _ => t.dossier("ici"),
        };
        let cible = t.dossier("cible");
        let x = t.fichier(r"cible\x.txt", "x");
        t.fichier(r"projet\src\code.txt", "code");
        let projet = t.chemin("projet");
        crate::essais::jonction(&projet.join("jonction"), &cible);
        crate::essais::jonction(&projet.join(r"src\jonction"), &cible);
        let mut attendus = 2;
        // Sans le droit de créer un lien symbolique, les jonctions suffisent.
        if symlink_dir(&cible, projet.join("symbolique")).is_ok() {
            symlink_file(&x, projet.join("fichier.txt")).unwrap();
            attendus = 3;
        }
        if fusion {
            fs::create_dir(arrivee.join("projet")).unwrap();
        }
        let sources = vec![projet.clone()];
        let demande = match copie {
            true => copier(sources, &arrivee),
            false => Demande::Deplacer {
                sources,
                dossier: arrivee.clone(),
            },
        };
        let options = Options {
            racine: Some(arrivee.clone()),
            ..t.options()
        };
        let reglages = Reglages {
            conflit: Conflit::Fusionner,
            ..Reglages::default()
        };
        let bilan = mener(demande, options, reglages);
        let quoi =
            format!("copie {copie}, autre disque {autre_disque}, fusion {fusion} : {bilan:?}");
        assert_eq!(noms(&cible), ensemble(["x.txt"]), "{quoi}");
        assert_eq!(fs::read_to_string(&x).unwrap(), "x", "{quoi}");
        assert_eq!(bilan.erreurs, Vec::<String>::new(), "{quoi}");
        let est_un_lien = |projet: &Path| {
            fs::symlink_metadata(projet.join("jonction")).is_ok_and(|vu| vu.is_symlink())
        };
        let arrive = arrivee.join("projet");
        assert_eq!(est_un_lien(&projet), copie, "{quoi}");
        assert_eq!(est_un_lien(&arrive), !copie && !autre_disque, "{quoi}");
        if attendus == 3 {
            assert_eq!(fs::read_to_string(arrive.join("fichier.txt")).unwrap(), "x");
        }
        let dits = match (copie, autre_disque) {
            (true, _) => (attendus, 0),
            (false, true) => (0, attendus),
            (false, false) => (0, 0),
        };
        assert_eq!((bilan.liens_non_copies, bilan.liens_perdus), dits, "{quoi}");
    };
    for copie in [true, false] {
        for autre_disque in [false, true] {
            for fusion in [false, true] {
                mener_un(copie, autre_disque, fusion);
            }
        }
    }
}

/// Un lien déjà en erreur, ou protégé de Windows (« Ma musique » dans Documents), n'est pas un lien de plus à dire.
#[test]
fn ni_un_lien_protege_ni_un_lien_en_erreur_ne_se_comptent() {
    let t = essai();
    let cible = t.dossier("cible");
    let ici = t.dossier("ici");
    let projet = t.dossier("projet");
    for lien in ["compte", "protege", "deja"] {
        crate::essais::jonction(&projet.join(lien), &cible);
    }
    let protege = attr::CACHE | attr::SYSTEME;
    crate::attributs::poser(&projet.join("protege"), protege).unwrap();
    fs::create_dir(ici.join("projet")).unwrap();
    crate::essais::jonction(&ici.join(r"projet\deja"), &cible);
    let bilan = t.faire_en(Conflit::Fusionner, copier(vec![projet], &ici));
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert!(bilan.erreurs[0].contains("deja"), "{bilan:?}");
    assert_eq!(bilan.liens_non_copies, 1, "{bilan:?}");
}

/// Un dossier refusé pour un lien cassé n'a rien copié : ses autres liens ne se comptent pas à part.
#[test]
fn les_liens_d_un_dossier_refuse_ne_se_comptent_pas() {
    let t = essai();
    let cible = t.dossier("cible");
    let projet = t.dossier("projet");
    crate::essais::jonction(&projet.join("a bon"), &cible);
    crate::jonction::creer(&projet.join("z casse"), &t.dossier(r"absent\z")).unwrap();
    fs::remove_dir_all(t.chemin("absent")).unwrap();
    let ici = t.dossier("ici");
    let bilan = t.faire(copier(vec![projet], &ici));
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert!(bilan.erreurs[0].contains("un lien cassé"), "{bilan:?}");
    assert_eq!(bilan.liens_non_copies, 0, "{bilan:?}");
    assert_eq!(noms(&ici), ensemble([]));
}

/// Ce que l'enfant de [`un_lien_casse_ne_bloque_pas`] doit faire : le geste, l'arrivée, les sources.
const LIEN_CASSE: &str = "RECIF_ESSAI_LIEN_CASSE";
const FINI: &str = "bilan de l'enfant : ";

/// Windows tourne sans fin sur un lien dont la cible n'a plus de dossier, sourd à l'arrêt : l'opération se fait donc
/// dans un autre processus, ce même essai, arrêté s'il ne finit pas.
#[test]
fn un_lien_casse_ne_bloque_pas() {
    if let Ok(cas) = std::env::var(LIEN_CASSE) {
        return dans_l_enfant(&cas);
    }
    for sorte in ["jonction", "dossier", "fichier"] {
        for au_sommet in [false, true] {
            for geste in ["copier", "déplacer", "fondre", "supprimer"] {
                essayer_un_lien_casse(sorte, au_sommet, geste);
            }
        }
    }
}

fn essayer_un_lien_casse(sorte: &str, au_sommet: bool, geste: &str) {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let t = essai();
    let ailleurs = autre_volume(&t);
    let arrivee = match (&ailleurs, geste) {
        (Some(ailleurs), "déplacer") => ailleurs.path().to_owned(),
        (None, "déplacer") => return eprintln!("un seul volume ici : rien à essayer"),
        _ => t.dossier("ici"),
    };
    let p = t.dossier("p");
    let lien = p.join("lien");
    let absent = t.dossier(r"absent\z");
    let cree = match sorte {
        "jonction" => crate::jonction::creer(&lien, &absent),
        "dossier" => symlink_dir(&absent, &lien),
        _ => symlink_file(&absent, &lien),
    };
    if let Err(e) = cree {
        return eprintln!("lien {sorte} non essayé : {e}");
    }
    fs::remove_dir_all(t.chemin("absent")).unwrap();
    if geste == "fondre" && !au_sommet {
        fs::create_dir(arrivee.join("p")).unwrap();
    }
    let source = if au_sommet { &lien } else { &p };
    let quoi = format!("{sorte}, au sommet {au_sommet}, {geste}");
    let dit = bilan_de_l_enfant(&quoi, geste, &arrivee, &[source]);
    let verbe = if geste == "copier" {
        "copier"
    } else {
        "déplacer"
    };
    let refus = match (geste, au_sommet) {
        ("fondre" | "supprimer", _) => None,
        ("déplacer", true) if sorte != "fichier" => Some(format!(
            "{} est un lien vers un autre dossier : il ne se déplace pas sur un autre disque",
            citer("lien")
        )),
        (_, true) => Some(format!(
            "{} est un lien cassé que Windows ne sait pas {verbe}",
            citer("lien")
        )),
        (_, false) => Some(format!(
            "{} contient {}, un lien cassé que Windows ne sait pas {verbe}",
            citer("p"),
            citer("lien")
        )),
    };
    let attendu: Vec<String> = refus.into_iter().collect();
    assert_eq!(dit, format!("{attendu:?}"), "{quoi}");
    let reste = fs::symlink_metadata(&lien).is_ok();
    assert_eq!(reste, !attendu.is_empty(), "{quoi}");
}

/// Les erreurs que l'enfant a dites de `geste` ; arrêté, lui seul, s'il ne finit pas.
fn bilan_de_l_enfant(quoi: &str, geste: &str, arrivee: &Path, sources: &[&Path]) -> String {
    let mut cas = vec![OsStr::new(geste), arrivee.as_os_str()];
    cas.extend(sources.iter().map(|source| source.as_os_str()));
    let nom = "operations::tests::arret_en_route::un_lien_casse_ne_bloque_pas";
    let mut enfant = Command::new(std::env::current_exe().unwrap())
        .args([nom, "--exact", "--nocapture"])
        .env(LIEN_CASSE, cas.join("|".as_ref()))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let limite = Instant::now() + Duration::from_secs(15);
    while enfant.try_wait().unwrap().is_none() {
        if Instant::now() > limite {
            enfant.kill().unwrap();
            enfant.wait().unwrap();
            panic!("{quoi} : l'opération ne finit pas");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let sortie = enfant.wait_with_output().unwrap();
    let sortie = String::from_utf8_lossy(&sortie.stdout);
    let dit = sortie
        .split_once(FINI)
        .unwrap_or_else(|| panic!("{quoi} : {sortie}"));
    dit.1.lines().next().unwrap().to_owned()
}

fn dans_l_enfant(cas: &str) {
    let mut cas = cas.split('|');
    let (geste, arrivee) = (cas.next().unwrap(), PathBuf::from(cas.next().unwrap()));
    let sources: Vec<PathBuf> = cas.map(PathBuf::from).collect();
    let demande = match geste {
        "copier" => copier(sources, &arrivee),
        "supprimer" => Demande::Supprimer { cibles: sources },
        _ => Demande::Deplacer {
            sources,
            dossier: arrivee.clone(),
        },
    };
    let options = Options {
        sans_fenetre: true,
        racine: Some(arrivee),
        ..Options::default()
    };
    let reglages = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    println!("{FINI}{:?}", mener(demande, options, reglages).erreurs);
}

const RIEN: &str = "[]";

/// « aa » part avant « p », dont le lien se casserait en route. Le conseil de l'avis marche : « aa » revenu, « p »
/// d'abord.
#[test]
fn un_lien_vers_ce_qui_part_avant_ne_bloque_pas() {
    for sorte in ["jonction", "fichier", "à travers un lien"] {
        for au_sommet in [false, true] {
            // Un lien de dossier ne change pas de disque, quoi qu'il vise.
            if au_sommet && sorte != "fichier" {
                continue;
            }
            essayer_un_depart(sorte, au_sommet);
        }
    }
}

fn essayer_un_depart(sorte: &str, au_sommet: bool) {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        return eprintln!("un seul volume ici : rien à essayer");
    };
    let ailleurs = ailleurs.path();
    let y = t.fichier(r"aa\x\y\z.txt", "z");
    let (aa, p) = (t.chemin("aa"), t.dossier("p"));
    let zz = p.join("zz");
    let cree = match sorte {
        "jonction" => crate::jonction::creer(&zz, y.parent().unwrap()),
        "fichier" => std::os::windows::fs::symlink_file(r"..\aa\x\y\z.txt", &zz),
        _ => {
            // La cible ne bouge pas, mais le chemin qui y mène passe par « aa ».
            crate::essais::jonction(&aa.join("pont"), &t.dossier(r"fixe\f"));
            crate::jonction::creer(&zz, &aa.join("pont"))
        }
    };
    if let Err(e) = cree {
        return eprintln!("lien {sorte} non essayé : {e}");
    }
    let quoi = format!("{sorte}, au sommet {au_sommet}");
    let mener =
        |arrivee: &Path, sources: &[&Path]| bilan_de_l_enfant(&quoi, "déplacer", arrivee, sources);
    let source = if au_sommet { &zz } else { &p };
    let (nom, contient) = match au_sommet {
        true => (citer("zz"), "est un lien".to_owned()),
        false => (citer("p"), format!("contient {}, un lien", citer("zz"))),
    };
    let a = citer("aa");
    let refus = format!(
        "{nom} {contient} vers {a}, qui part avant lui : ramenez {a}, puis déplacez {nom} d'abord"
    );
    assert_eq!(
        mener(ailleurs, &[&aa, source]),
        format!("{:?}", [refus]),
        "{quoi}"
    );
    assert!(fs::symlink_metadata(&zz).is_ok(), "{quoi}");
    assert!(!aa.exists(), "{quoi}");
    assert_eq!(mener(&t.racine, &[&ailleurs.join("aa")]), RIEN, "{quoi}");
    if sorte == "à travers un lien" {
        // Le pont n'est pas revenu : c'est un lien de dossier, déjà dit perdu.
        return;
    }
    assert_eq!(mener(ailleurs, &[source, &aa]), RIEN, "{quoi}");
    assert!(!source.exists() && !aa.exists(), "{quoi}");
    if sorte == "fichier" {
        let arrive = ailleurs.join(if au_sommet { "zz" } else { r"p\zz" });
        assert_eq!(fs::read_to_string(arrive).unwrap(), "z", "{quoi}");
    }
}

#[test]
fn un_lien_vers_son_propre_dossier_change_de_disque() {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        return eprintln!("un seul volume ici : rien à essayer");
    };
    t.fichier(r"p\a\b\y.txt", "y");
    let p = t.chemin("p");
    crate::essais::jonction(&p.join("zz"), &p.join(r"a\b"));
    let autre = t.fichier(r"autre\o.txt", "o");
    let sources = [autre.parent().unwrap(), &p];
    let dit = bilan_de_l_enfant("son propre dossier", "déplacer", ailleurs.path(), &sources);
    assert_eq!(dit, RIEN);
    assert!(!p.exists());
}

/// « Ma musique » d'une vieille sauvegarde : Windows la saute. Un lien de fichier protégé, non.
#[test]
fn une_jonction_protegee_et_cassee_ne_retient_pas_son_dossier() {
    for fichier in [false, true] {
        let t = essai();
        let (p, ici) = (t.dossier("p"), t.dossier("ici"));
        t.fichier(r"p\ok.txt", "ok");
        let absent = t.dossier(r"absent\z");
        let lien = p.join("lien");
        if !fichier {
            crate::essais::jonction(&lien, &absent);
        } else if let Err(e) = std::os::windows::fs::symlink_file(&absent, &lien) {
            return eprintln!("lien de fichier non essayé : {e}");
        }
        fs::remove_dir_all(t.chemin("absent")).unwrap();
        crate::attributs::poser(&lien, attr::CACHE | attr::SYSTEME).unwrap();
        let dit = bilan_de_l_enfant(&format!("fichier {fichier}"), "copier", &ici, &[&p]);
        assert_eq!(dit == RIEN, !fichier, "{dit}");
        assert_eq!(ici.join(r"p\ok.txt").exists(), !fichier, "{dit}");
    }
}

/// À l'arrivée, « m » mène à un autre disque : ce qui s'y fond ne se renomme plus, il se copie.
#[test]
fn fondre_a_travers_une_jonction_ne_bloque_pas() {
    let t = essai();
    let Some(ailleurs) = autre_volume(&t) else {
        return eprintln!("un seul volume ici : rien à essayer");
    };
    let (m, ici) = (t.dossier(r"p\m"), t.dossier(r"ici\p"));
    let absent = t.dossier(r"absent\z");
    crate::essais::jonction(&m.join("lien"), &absent);
    fs::remove_dir_all(t.chemin("absent")).unwrap();
    crate::essais::jonction(&ici.join("m"), ailleurs.path());
    let dit = bilan_de_l_enfant("à travers", "fondre", &t.chemin("ici"), &[&t.chemin("p")]);
    let refus = format!(
        "{} contient {}, un lien cassé que Windows ne sait pas déplacer",
        citer("p"),
        citer("lien")
    );
    assert_eq!(dit, format!("{:?}", [refus]));
}
