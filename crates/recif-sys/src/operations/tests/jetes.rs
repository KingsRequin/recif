//! Agir sur un élément jeté par son contenu `$R…`, dans une fausse corbeille au fond du dossier de l'essai :
//! il reprend son nom d'origine, et sa fiche `$I…` ne lui survit pas.

use super::*;
use crate::essais::fiche_de_corbeille;

/// Une fausse corbeille porte `contenu` sous `$R<code>`, jeté de `origine` ; le chemin du contenu.
pub(super) fn jeter(t: &Essai, code: &str, origine: &Path, contenu: &str) -> PathBuf {
    let sid = r"$Recycle.Bin\S-1-5-21-1";
    let jete = t.fichier(&format!(r"{sid}\$R{code}"), contenu);
    let fiche = fiche_de_corbeille(origine, 0, contenu.len() as u64);
    fs::write(fiche_de(&jete), fiche).unwrap();
    jete
}

fn fiche_de(jete: &Path) -> PathBuf {
    recif_core::corbeille::fiche_de(jete).unwrap()
}

/// Rien ne reste de l'élément : ni son contenu, ni sa fiche.
fn est_sorti(jete: &Path) -> bool {
    !jete.exists() && !fiche_de(jete).exists()
}

fn deplacer(sources: Vec<PathBuf>, dossier: &Path) -> Demande {
    Demande::Deplacer {
        sources,
        dossier: dossier.to_owned(),
    }
}

#[test]
fn copier_un_element_jete_lui_rend_son_nom_et_ne_le_sort_pas() {
    let t = essai();
    let jete = jeter(&t, "ABCDEF.txt", &t.chemin(r"photos\été.txt"), "vagues");
    let b = t.dossier("b");

    let bilan = t.faire(copier(vec![jete.clone()], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(noms(&b), ensemble(["été.txt"]));
    assert_eq!(fs::read_to_string(b.join("été.txt")).unwrap(), "vagues");
    let copies = vec![b.join("été.txt")];
    assert_eq!(bilan.faite, Some(Faite::Copie { copies }));
    assert!(jete.exists() && fiche_de(&jete).exists());
}

#[test]
fn deplacer_un_element_jete_le_restaure_ailleurs_et_efface_sa_fiche() {
    let t = essai();
    let jete = jeter(&t, "ABCDEF.txt", &t.chemin(r"photos\été.txt"), "vagues");
    let b = t.dossier("b");

    let bilan = t.faire(deplacer(vec![jete.clone()], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(b.join("été.txt")).unwrap(), "vagues");
    assert!(est_sorti(&jete));
    // Ctrl+Z remet à la corbeille : revenir au `$R…`, sans fiche, le perdrait.
    let paires = vec![(jete, b.join("été.txt"))];
    let faite = Faite::Restauration { paires };
    assert_eq!(bilan.faite, Some(faite.clone()));
    let retour = t.faire(Demande::Inverse(inverse(&faite)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    let Some(Faite::Corbeille { elements }) = retour.faite else {
        panic!("à la corbeille : {retour:?}");
    };
    assert_eq!(elements[0].origine, b.join("été.txt"));
    assert_eq!(noms(&b), BTreeSet::new());
}

#[test]
fn un_dossier_jete_reprend_son_nom_avec_ce_qu_il_contient() {
    let t = essai();
    let sid = t.dossier(r"$Recycle.Bin\S-1-5-21-1");
    let jete = sid.join("$RDOSSIE");
    fs::create_dir(&jete).unwrap();
    fs::write(jete.join("dedans.txt"), "dedans").unwrap();
    let fiche = fiche_de_corbeille(&t.chemin("vacances"), 0, 6);
    fs::write(fiche_de(&jete), fiche).unwrap();
    let b = t.dossier("b");

    let bilan = t.faire(deplacer(vec![jete.clone()], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(b.join(r"vacances\dedans.txt").exists());
    assert!(est_sorti(&jete));
}

#[test]
fn deux_elements_jetes_sous_le_meme_nom_arrivent_tous_les_deux() {
    let t = essai();
    let origine = t.chemin(r"photos\a.txt");
    let un = jeter(&t, "AAAAAA.txt", &origine, "un");
    let deux = jeter(&t, "BBBBBB.txt", &origine, "deux");
    let b = t.dossier("b");

    let bilan = t.faire(copier(vec![un, deux], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let mut contenus: Vec<String> = noms(&b)
        .iter()
        .map(|nom| fs::read_to_string(b.join(nom)).unwrap())
        .collect();
    contenus.sort();
    assert_eq!(contenus, ["deux", "un"]);
}

#[test]
fn restaurer_n_ecrase_pas_ce_qui_a_pris_sa_place() {
    let t = essai();
    let origine = t.fichier(r"photos\a.txt", "le nouveau venu");
    let jete = jeter(&t, "AAAAAA.txt", &origine, "l'ancien");
    let elements = vec![ALaCorbeille {
        origine: origine.clone(),
        dans_la_corbeille: jete.clone(),
    }];

    let bilan = t.faire(Demande::Inverse(Inverse::Restaurer(elements)));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(&origine).unwrap(), "le nouveau venu");
    assert!(est_sorti(&jete));
    let Some(Faite::Restauration { paires }) = bilan.faite else {
        panic!("restauré : {bilan:?}");
    };
    assert_eq!(fs::read_to_string(&paires[0].1).unwrap(), "l'ancien");
}

fn jeter_un_dossier(t: &Essai, code: &str, origine: &Path) -> PathBuf {
    let jete = t.dossier(&format!(r"$Recycle.Bin\S-1-5-21-1\$R{code}"));
    fs::write(jete.join("dedans.txt"), "l'ancien").unwrap();
    fs::write(fiche_de(&jete), fiche_de_corbeille(origine, 0, 8)).unwrap();
    jete
}

fn restaurer(elements: &[(&PathBuf, &PathBuf)]) -> Demande {
    let elements = elements.iter().map(|(origine, jete)| ALaCorbeille {
        origine: (*origine).clone(),
        dans_la_corbeille: (*jete).clone(),
    });
    Demande::Inverse(Inverse::Restaurer(elements.collect()))
}

/// Windows fondrait les deux dossiers sans rien demander.
#[test]
fn un_dossier_jete_ne_se_fond_pas_dans_celui_qui_a_pris_sa_place() {
    let t = essai();
    let b = t.dossier("b");
    let origine = t.fichier(r"b\vacances\dedans.txt", "le nouveau venu");
    let origine = origine.parent().unwrap().to_path_buf();
    let jete = jeter_un_dossier(&t, "DOSSIE", &origine);
    for demande in [
        restaurer(&[(&origine, &jete)]),
        deplacer(vec![jete.clone()], &b),
    ] {
        let bilan = t.faire(demande);
        let nom = citer("vacances");
        assert_eq!(
            bilan.erreurs,
            [format!(
                "un autre {nom} a pris sa place, il reste à la corbeille."
            )]
        );
        assert!(jete.join("dedans.txt").exists() && fiche_de(&jete).exists());
        assert_eq!(noms(&b), ensemble(["vacances"]));
        let venu = fs::read_to_string(origine.join("dedans.txt")).unwrap();
        assert_eq!(venu, "le nouveau venu");
    }
}

/// Un autre programme recrée le dossier pendant la restauration, une fois sa place vue libre.
#[test]
fn un_dossier_restaure_ne_se_fond_pas_dans_un_nouveau_venu() {
    let t = essai();
    let (fichier, dossier) = (t.chemin(r"b\a.txt"), t.chemin(r"b\vacances"));
    let un = jeter(&t, "AAAAAA.txt", &fichier, "un");
    let jete = jeter_un_dossier(&t, "DOSSIE", &dossier);
    let (envoi, reception) = mpsc::channel();
    let venu = dossier.clone();
    let rappel = Box::new(move |avancee| {
        if !venu.exists() {
            fs::create_dir(&venu).unwrap();
        }
        let _ = envoi.send(avancee);
    });
    let reglages = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    let demande = restaurer(&[(&fichier, &un), (&dossier, &jete)]);
    reglages_d_essai::pendant(reglages, || {
        lancer(demande, t.options(), Annulation::new(), rappel).unwrap();
    });
    let bilan = t.attendre_fin(&reception);
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert_eq!(noms(&dossier), BTreeSet::new());
    assert!(jete.join("dedans.txt").exists() && fiche_de(&jete).exists());
}

/// Jetés l'un après l'autre du même endroit, puis restaurés ensemble.
#[test]
fn deux_elements_de_meme_origine_se_restaurent_sans_se_perdre() {
    let t = essai();
    let fichier = t.chemin(r"b\a.txt");
    let un = jeter(&t, "AAAAAA.txt", &fichier, "un");
    let deux = jeter(&t, "BBBBBB.txt", &fichier, "deux");
    let bilan = t.faire(restaurer(&[(&fichier, &un), (&fichier, &deux)]));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let b = t.chemin("b");
    let lire = |nom: &OsString| fs::read_to_string(b.join(nom)).unwrap();
    let mut lus: Vec<String> = noms(&b).iter().map(lire).collect();
    lus.sort();
    assert_eq!(lus, ["deux", "un"]);

    let dossier = t.chemin(r"c\vacances");
    let un = jeter_un_dossier(&t, "CCCCCC", &dossier);
    let deux = jeter_un_dossier(&t, "DDDDDD", &dossier);
    let bilan = t.faire(restaurer(&[(&dossier, &un), (&dossier, &deux)]));
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert!(est_sorti(&un));
    assert!(deux.join("dedans.txt").exists() && fiche_de(&deux).exists());
    assert_eq!(noms(&t.chemin("c")), ensemble(["vacances"]));
}

/// Un fichier et un dossier jetés du même endroit : le second reste, la vraie raison se dit, et le lot continue.
#[test]
fn un_fichier_et_un_dossier_de_meme_origine_n_arretent_pas_le_lot() {
    for (dossier_d_abord, ailleurs) in [(false, false), (true, false), (false, true), (true, true)]
    {
        let t = essai();
        let (origine, apres) = (t.chemin(r"b\vacances"), t.chemin(r"b\z.txt"));
        let fichier = jeter(&t, "AAAAAA", &origine, "un fichier");
        let dossier = jeter_un_dossier(&t, "DOSSIE", &origine);
        let suivant = jeter(&t, "BBBBBB.txt", &apres, "la suite");
        let (premier, second) = match dossier_d_abord {
            true => (&dossier, &fichier),
            false => (&fichier, &dossier),
        };
        let b = t.dossier("b");
        let bilan = t.faire(match ailleurs {
            true => deplacer(vec![premier.clone(), second.clone(), suivant.clone()], &b),
            false => restaurer(&[(&origine, premier), (&origine, second), (&apres, &suivant)]),
        });
        assert_eq!(
            bilan.erreurs,
            [format!(
                "deux éléments de ce lot s'appelaient {}, le second reste à la corbeille.",
                citer("vacances")
            )]
        );
        assert!(est_sorti(premier) && est_sorti(&suivant));
        assert!(second.exists() && fiche_de(second).exists());
        assert_eq!(noms(&b), ensemble(["vacances", "z.txt"]));
    }
}

/// L'élément est bien revenu : une fiche qui reste n'en fait pas un échec.
#[test]
fn une_fiche_qui_resiste_ne_fait_pas_dire_un_echec() {
    let t = essai();
    let origine = t.chemin(r"photos\a.txt");
    let jete = jeter(&t, "AAAAAA.txt", &origine, "x");
    let verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(fiche_de(&jete))
        .unwrap();
    let bilan = t.faire(restaurer(&[(&origine, &jete)]));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(origine.exists() && fiche_de(&jete).exists());
    drop(verrou);
}

#[test]
fn supprimer_un_element_jete_efface_aussi_sa_fiche() {
    let t = essai();
    let jete = jeter(&t, "ABCDEF.txt", &t.chemin("été.txt"), "x");
    let voisin = jeter(&t, "GHIJKL.txt", &t.chemin("été.txt"), "y");

    let bilan = t.faire(Demande::Supprimer {
        cibles: vec![jete.clone()],
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(est_sorti(&jete));
    assert!(voisin.exists() && fiche_de(&voisin).exists());
}

#[test]
fn un_contenu_qui_resiste_garde_sa_fiche_et_se_dit_par_son_nom_d_origine() {
    let t = essai();
    let jete = jeter(&t, "ABCDEF.txt", &t.chemin("été.txt"), "x");
    // Ouvert sans rien partager : ni effacé, ni déplacé.
    let _verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&jete)
        .unwrap();
    let b = t.dossier("b");

    for demande in [
        Demande::Supprimer {
            cibles: vec![jete.clone()],
        },
        deplacer(vec![jete.clone()], &b),
    ] {
        let bilan = t.faire(demande);
        assert!(fiche_de(&jete).exists());
        let [erreur] = &bilan.erreurs[..] else {
            panic!("une erreur : {bilan:?}");
        };
        assert!(erreur.starts_with(&citer("été.txt")), "{erreur}");
    }
}

#[test]
fn un_element_sorti_de_la_corbeille_entre_temps_ne_se_colle_pas() {
    let t = essai();
    let jete = jeter(&t, "ABCDEF.txt", &t.chemin("été.txt"), "x");
    fs::remove_file(&jete).unwrap();
    let b = t.dossier("b");

    let bilan = t.faire(copier(vec![jete], &b));
    assert_eq!(bilan.erreurs, ["Un élément n'est plus dans la corbeille."]);
    assert_eq!(noms(&b), BTreeSet::new());
}

#[test]
fn la_corbeille_ne_se_jette_pas_et_ne_se_mele_pas_au_reste() {
    let t = essai();
    let jete = jeter(&t, "ABCDEF.txt", &t.chemin("été.txt"), "x");
    let autre = t.fichier("autre.txt", "y");
    let b = t.dossier("b");

    let bilan = t.faire(Demande::Corbeille {
        cibles: vec![jete.clone()],
    });
    assert_eq!(bilan.erreurs, ["Un élément est déjà dans la corbeille."]);
    let bilan = t.faire(deplacer(vec![jete.clone(), autre.clone()], &b));
    assert_eq!(
        bilan.erreurs,
        ["Des éléments de la corbeille et d'autres ne se déplacent pas ensemble."]
    );
    assert!(jete.exists() && fiche_de(&jete).exists() && autre.exists());
}

#[test]
fn l_explorateur_n_apprend_pas_a_remettre_un_element_jete_sans_sa_fiche() {
    let options = Options::default();
    let jete = PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21-1\$RABCDEF.txt");
    let sortie = deplacer(vec![jete], Path::new(r"C:\b"));
    let lus = drapeaux(&sortie, &options, ConfirmationCorbeille::Omise);
    assert!(!lus.contains(FOFX_ADDUNDORECORD) && !lus.contains(FOF_ALLOWUNDO));
    // Un nom pris à l'arrivée se demande : ni renommé, ni remplacé d'office.
    for muet in [FOF_RENAMEONCOLLISION, FOF_NOCONFIRMATION, FOF_NO_UI] {
        assert!(!lus.contains(muet), "{muet:?}");
    }
}

/// `Projet\sous\note.txt` jeté, puis `Projet\sous`, puis `Projet` : les trois, du plus profond au plus haut.
fn jeter_trois_niveaux(t: &Essai) -> [(PathBuf, PathBuf); 3] {
    let projet = t.chemin(r"b\Projet");
    let (sous, note) = (projet.join("sous"), projet.join(r"sous\note.txt"));
    let jetes = [
        jeter(t, "AAAAAA.txt", &note, "la note"),
        jeter_un_dossier(t, "BBBBBB", &sous),
        jeter_un_dossier(t, "CCCCCC", &projet),
    ];
    let [a, b, c] = jetes;
    [(note, a), (sous, b), (projet, c)]
}

/// Chacun revient à sa place, quel que soit l'ordre du choix : les dossiers d'abord, sans que Récif en recrée un
/// vide à la place du vrai. Ctrl+Z reprend le contenu avant son dossier.
#[test]
fn un_dossier_et_ce_qui_en_fut_jete_avant_reviennent_ensemble() {
    for ordre in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let t = essai();
        let jetes = jeter_trois_niveaux(&t);
        let choisis = ordre.map(|i| (&jetes[i].0, &jetes[i].1));
        let bilan = t.faire(restaurer(&choisis));
        assert_eq!(bilan.erreurs, Vec::<String>::new(), "{ordre:?}");
        assert!(!bilan.annulee && bilan.restes.is_empty() && bilan.tus == 0);
        let [(note, _), (sous, _), (projet, _)] = &jetes;
        assert_eq!(fs::read_to_string(note).unwrap(), "la note");
        assert!(sous.join("dedans.txt").exists() && projet.join("dedans.txt").exists());
        assert!(jetes.iter().all(|(_, jete)| est_sorti(jete)), "{ordre:?}");

        let faite = bilan.faite.expect("une seule entrée au journal");
        let Inverse::Corbeille(a_jeter) = inverse(&faite) else {
            panic!("à la corbeille : {faite:?}");
        };
        let attendus = [note, sous, projet];
        assert!(a_jeter.iter().eq(attendus), "{a_jeter:?}");
        // Dans cet ordre, Windows prend chacun à part. Effacés ici : la vraie corbeille ne sert pas aux essais.
        let retour = t.faire(Demande::Supprimer { cibles: a_jeter });
        assert_eq!(retour.erreurs, Vec::<String>::new());
        assert_eq!(retour.tus, 0);
        assert_eq!(noms(&t.chemin("b")), BTreeSet::new());

        // Jetés de nouveau par ce Ctrl+Z, ils reviennent de même.
        let jetes = jeter_trois_niveaux(&t);
        let choisis: Vec<_> = jetes.iter().map(|(o, j)| (o, j)).collect();
        let bilan = t.faire(restaurer(&choisis));
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert!(jetes.iter().all(|(o, j)| o.exists() && est_sorti(j)));
    }
}

/// Un dossier du lot qui ne revient pas retient ce qui en fut jeté : un dossier recréé prendrait sa place.
#[test]
fn sans_son_dossier_le_contenu_reste_a_la_corbeille() {
    let t = essai();
    let jetes = jeter_trois_niveaux(&t);
    let dedans = jetes[2].1.join("dedans.txt");
    let verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dedans)
        .unwrap();
    let ailleurs = t.chemin(r"b\z.txt");
    let seul = jeter(&t, "ZZZZZZ.txt", &ailleurs, "z");
    let mut choisis: Vec<_> = jetes.iter().map(|(o, j)| (o, j)).collect();
    choisis.push((&ailleurs, &seul));
    let bilan = t.faire(restaurer(&choisis));
    assert_eq!(bilan.erreurs.len(), 3, "{bilan:?}");
    assert_eq!(bilan.restes.len(), 3, "{bilan:?}");
    for (origine, jete) in &jetes {
        assert!(!origine.exists() && jete.exists() && fiche_de(jete).exists());
    }
    assert!(ailleurs.exists() && est_sorti(&seul));
    drop(verrou);

    let choisis: Vec<_> = jetes.iter().map(|(o, j)| (o, j)).collect();
    let bilan = t.faire(restaurer(&choisis));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
}
