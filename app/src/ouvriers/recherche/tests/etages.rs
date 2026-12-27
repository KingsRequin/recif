//! Les étages qu'Everything rend, d'une demande à ses entrées, et ce qui l'interrompt.

use super::*;

#[test]
fn un_dossier_ouvert_par_une_jonction_se_cherche_sous_son_chemin_reel() {
    let tmp = tempfile::tempdir().unwrap();
    let (cible, lien) = (tmp.path().join("Cible"), tmp.path().join("lien"));
    fs::create_dir(&cible).unwrap();
    jonction(&lien, &cible);
    let reel = fs::canonicalize(&cible).unwrap();
    let reel = reel.to_str().unwrap().strip_prefix(r"\\?\").unwrap();
    let resultats = [
        // L'index peut écrire le chemin sous une autre casse.
        fichier(&format!(r"{}\Été\b.txt", reel.to_uppercase())),
        fichier(&format!(r"{reel}\Été\a.txt")),
        // Ni un voisin au nom plus long, ni le dossier même.
        fichier(&format!(r"{reel}.txt\c.txt")),
        fichier(reel),
    ];
    let banc = Banc::nouveau(move |demande| reponse(demande, 4, &resultats));
    let mut demande = demande(1, "*");
    demande.recherche.portee = Portee::Ici;
    demande.dossier = Some(lien);
    banc.chercher_aussitot(&demande);
    let (endroit, total, noms, _) = banc.etage(&demande);
    assert_eq!((endroit, total), (Endroit::SousDossiers, 2));
    assert_eq!(noms, [r"Été\a.txt", r"Été\b.txt"]);
    let requete = banc.requete().texte;
    assert!(requete.contains(&format!(r#""{reel}\*\*""#)), "{requete}");
}

/// La réponse vient avec l'envoi : le client ne demande qu'avant si elle sert. Dépassée depuis, elle ne se
/// rend pas.
#[test]
fn une_reponse_depassee_pendant_son_tri_ne_se_rend_pas() {
    let fausse = Fausse::new(Reglages {
        charge: true,
        disques: "C",
        repondre: Box::new(|demande| Suite {
            pendant: reponse(demande, 1, &[fichier(r"C:\note.txt")]).apres,
            ..Suite::default()
        }),
    });
    let client = fausse::client(fausse.classe()).unwrap();
    let demande = demande(1, "note");
    let etages = || recif_core::requete::etages(&demande.recherche, demande.dossier(), false);
    let mener = |questions_a_jour: usize| {
        let questions = Cell::new(0);
        let a_jour = || {
            questions.set(questions.get() + 1);
            questions.get() <= questions_a_jour
        };
        let rendues = Cell::new(0);
        let rendre = |_| rendues.set(rendues.get() + 1);
        let fait = interroger(&client, &demande, None, etages(), &a_jour, &rendre);
        (fait, rendues.get())
    };
    assert_eq!(mener(1), (Err(Erreur::Annule), 0));
    assert_eq!(mener(usize::MAX), (Ok(None), 2));
}

#[test]
fn sans_texte_ni_filtre_rien_ne_part() {
    let banc = Banc::nouveau(vide);
    for (portee, endroit) in [
        (Portee::Ici, Endroit::Dossier),
        (Portee::Partout, Endroit::Courant),
    ] {
        let mut demande = demande(1, " ");
        demande.recherche.portee = portee;
        banc.chercher_aussitot(&demande);
        assert_eq!(banc.etage(&demande), (endroit, 0, Vec::new(), true));
    }
    banc.rien_d_autre();
}

#[test]
fn ce_que_recif_ne_reconnait_pas_ne_se_montre_pas() {
    let resultats = [
        fichier(r"D:\cœur.png"),
        // Everything replie « œ » en « o ».
        fichier(r"D:\cour.png"),
        // Pas une image pour Récif.
        fichier(r"D:\coeur.txt"),
        Resultat {
            attributs: attr::CACHE,
            ..fichier(r"D:\coeur caché.png")
        },
        fichier(r"D:\a\Coeur 10.png"),
        fichier(r"D:\b\coeur 9.png"),
    ];
    let banc = Banc::nouveau(move |demande| reponse(demande, 12_000, &resultats));
    let mut demande = demande(1, "coeur");
    demande.recherche.filtres.basculer(Famille::Image);
    banc.chercher_aussitot(&demande);
    let (_, total, noms, _) = banc.etage(&demande);
    // Des noms entiers, dans l'ordre de Récif ; le compte ôte ceux qu'il a écartés.
    let attendus = [r"D:\b\coeur 9.png", r"D:\a\Coeur 10.png", r"D:\cœur.png"];
    assert_eq!((noms, total), (attendus.map(String::from).into(), 11_997));
    assert_eq!(banc.requete().limite, 10_000);
}

#[test]
fn la_requete_suit_la_colonne() {
    let attendus = [
        (Colonne::Nom, 1, 2),
        (Colonne::Modifie, 13, 14),
        (Colonne::Taille, 5, 6),
        (Colonne::Type, 1, 1),
    ];
    for (colonne, montant, descendant) in attendus {
        for (croissant, attendu) in [(true, montant), (false, descendant)] {
            let tri = Tri {
                colonne,
                croissant,
                ..Tri::default()
            };
            assert_eq!(tri_ipc(&tri) as u32, attendu, "{tri:?}");
        }
    }
}

#[test]
fn un_resultat_devient_une_entree() {
    let modifie = recif_core::entree::DateLocale {
        annee: 2026,
        ..Default::default()
    };
    let trouve = |est_dossier, taille| Trouve {
        chemin: PathBuf::from(r"C:\a\b"),
        est_dossier,
        taille,
        modifie_ms: 5,
        modifie,
        attributs: 0x20,
    };
    let attendue = Entree {
        nom: "b".into(),
        est_dossier: false,
        taille: 7,
        modifie_ms: 5,
        modifie,
        attributs: 0x20,
        endroit: Endroit::Technique,
        jete: None,
        recent: None,
        ailleurs: None,
    };
    let depuis = Some(Path::new(r"\\?\c:\A"));
    let entree = |trouve, base| entree(trouve, base, Endroit::Technique);
    assert_eq!(entree(trouve(false, Some(7)), depuis), Some(attendue));
    let taille = |trouve| entree(trouve, None).unwrap().taille;
    assert_eq!(taille(trouve(true, Some(7))), 7, "celle d'un dossier");
    assert_eq!(taille(trouve(true, None)), 0, "inconnue");
}

#[test]
fn un_refus_en_route_se_dit_apres_les_etages_rendus() {
    let mut premiere = true;
    let banc = Banc::nouveau(move |demande| match std::mem::take(&mut premiere) {
        true => vide(demande),
        false => refus(),
    });
    let demande = demande(1, "a");
    banc.chercher_aussitot(&demande);
    let (endroit, _, _, finie) = banc.etage(&demande);
    assert_eq!((endroit, finie), (Endroit::Courant, false));
    assert_eq!(banc.sans(&demande), Sans::Muet);
    // « Partout » n'a que lui : rien ne se parcourt.
    banc.requete();
    banc.requete();
    banc.rien_d_autre();
}

#[test]
fn un_rappel_qui_panique_recoit_sa_fin_et_l_ouvrier_sert_encore() {
    let banc = Banc::nouveau(vide);
    // Il panique au premier étage ; puis un autre, à chaque appel.
    for toujours in [false, true] {
        let demande = demande(1, "a");
        let envoi = banc.envoi.clone();
        let retour = move |trouvailles: Trouvailles| {
            let un_etage = matches!(trouvailles, Trouvailles::Etage { .. });
            let _ = envoi.send(trouvailles);
            assert!(!un_etage && !toujours, "panique voulue");
        };
        banc.ouvrier.chercher(demande.clone(), Arc::new(retour));
        banc.avancer(50);
        assert!(!banc.etage(&demande).3);
        assert_eq!(banc.recue(), demande.echec(Echec::Interne));
        banc.requete();
    }
    let suivante = demande(2, "b");
    banc.chercher_aussitot(&suivante);
    banc.servie(&suivante);
    assert_eq!(banc.clients.load(Ordering::SeqCst), 1);
    banc.requete();
    banc.requete();
    banc.rien_d_autre();
}

#[test]
fn sans_client_la_recherche_echoue_et_le_suivant_se_rouvre() {
    let essais = Arc::<AtomicUsize>::default();
    let compte = Arc::clone(&essais);
    let ouvrir = move || {
        compte.fetch_add(1, Ordering::SeqCst);
        Err(io::Error::other("panne voulue"))
    };
    let ouvrier = Ouvrier::nouveau(Acces {
        ouvrir: Box::new(ouvrir),
        ..Acces::default()
    });
    let (envoi, recues) = mpsc::channel();
    for tour in 1..=2 {
        let (demande, envoi) = (demande(1, "a"), envoi.clone());
        let retour = move |trouvailles| envoi.send(trouvailles).unwrap();
        ouvrier.chercher(demande.clone(), Arc::new(retour));
        let recue = recues.recv_timeout(GARDE_FOU).unwrap();
        assert_eq!(recue, demande.echec(Echec::Interne));
        assert_eq!(essais.load(Ordering::SeqCst), tour);
    }
}

/// `cargo test -p recif -j 1 -- --ignored --nocapture le_vrai_everything` : lecture seule, et aucun nom de
/// fichier n'est écrit. Un mot tapé lettre par lettre, puis ce que rend l'ouvrier.
#[test]
#[ignore = "parle au vrai Everything : à lancer à la main"]
fn le_vrai_everything_par_l_ouvrier() {
    let (envoi, recues) = mpsc::channel();
    let mut derniere = demande(1, "");
    for fin in 1..=6 {
        derniere = demande(1, &"config"[..fin]);
        let envoi = envoi.clone();
        let retour = move |trouvailles| envoi.send((Instant::now(), trouvailles)).unwrap();
        chercher(derniere.clone(), Arc::new(retour));
        thread::sleep(Duration::from_millis(12));
    }
    let frappe = Instant::now() - Duration::from_millis(12);
    loop {
        let (heure, trouvailles) = recues.recv_timeout(GARDE_FOU).unwrap();
        let Trouvailles::Etage {
            generation,
            endroit,
            total,
            entrees,
            finie,
            ..
        } = trouvailles
        else {
            panic!("{trouvailles:?}");
        };
        let duree = (heure - frappe).as_millis();
        let rendus = entrees.len();
        println!("{endroit:?} : total {total}, rendus {rendus}, {duree} ms après la frappe");
        assert_eq!(generation, derniere.generation);
        assert!(entrees.iter().all(|e| Path::new(&e.nom).is_absolute()));
        if finie {
            break;
        }
    }
}
