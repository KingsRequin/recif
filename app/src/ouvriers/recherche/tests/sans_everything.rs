//! Everything arrêté, en chargement, muet, ou sans le disque du dossier : « Ici » lit les sous-dossiers
//! lui-même.

use super::*;

/// Un dossier d'essai : trois « note » dans des sous-dossiers, une dans le dossier même.
fn dossier() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    for nom in [
        "note.txt",
        r"a\note.txt",
        r"a\image.png",
        r"b\c\notes\x.txt",
        r"target\note.o",
    ] {
        let chemin = tmp.path().join(nom);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, "x").unwrap();
    }
    tmp
}

/// Ce qu'on y trouve sans Everything, dans l'ordre des noms.
const TROUVES: [&str; 3] = [r"a\note.txt", r"b\c\notes", r"target\note.o"];

fn ici(onglet: u64, texte: &str, dossier: &Path) -> DemandeRecherche {
    let mut demande = demande(onglet, texte);
    demande.recherche.portee = Portee::Ici;
    demande.dossier = Some(dossier.to_path_buf());
    demande
}

/// Comme [`ici`], dans l'onglet qui a demandé `avant` : elle seule vaut encore.
fn puis(avant: &DemandeRecherche, texte: &str, dossier: &Path) -> DemandeRecherche {
    let mut demande = ici(avant.onglet, texte, dossier);
    demande.courante = Arc::clone(&avant.courante);
    (demande.courante).store(demande.generation, Ordering::Relaxed);
    demande
}

impl Banc {
    /// Les lots puis la fin du parcours de `de` : ce qu'il a trouvé, dans l'ordre des noms.
    #[track_caller]
    fn parcouru(&self, de: &DemandeRecherche) -> (Vec<String>, BilanDuParcours) {
        let mut noms = Vec::new();
        loop {
            match self.recue() {
                Trouvailles::Lot {
                    generation,
                    entrees,
                    ..
                } => {
                    assert_eq!(generation, de.generation);
                    noms.extend(entrees.into_iter().map(|e| e.nom.into_string().unwrap()));
                }
                Trouvailles::Parcouru {
                    generation, bilan, ..
                } => {
                    assert_eq!(generation, de.generation);
                    noms.sort();
                    return (noms, bilan);
                }
                autre => panic!("{autre:?}"),
            }
        }
    }
}

#[test]
fn ici_se_parcourt_et_dit_pourquoi() {
    let tmp = dossier();
    let arrete = Sans::Arrete { installe: true };
    for (everything, attendu) in [
        (None, arrete),
        (Some((false, "C")), Sans::EnChargement),
        // Un disque qu'il ne connaît pas : jamais « 0 résultat ».
        (Some((true, "")), Sans::HorsIndex),
    ] {
        let banc = Banc::avec(everything, canonique, |_| panic!("aucune requête"));
        let demande = ici(1, "note", tmp.path());
        banc.chercher_aussitot(&demande);
        assert_eq!(banc.sans(&demande), attendu);
        let (noms, bilan) = banc.parcouru(&demande);
        assert_eq!(noms, TROUVES, "{attendu:?}");
        assert_eq!(bilan, BilanDuParcours::default());
        banc.rien_d_autre();
    }
}

#[test]
fn partout_ne_parcourt_rien() {
    for (everything, attendu) in [
        (None, Sans::Arrete { installe: true }),
        (Some((false, "C")), Sans::EnChargement),
    ] {
        let banc = Banc::avec(everything, canonique, |_| panic!("aucune requête"));
        let demande = demande(1, "note");
        banc.chercher_aussitot(&demande);
        assert_eq!(banc.sans(&demande), attendu);
        banc.rien_d_autre();
    }
}

#[test]
fn un_refus_apres_le_premier_etage_se_rattrape_par_le_parcours() {
    let tmp = dossier();
    let mut requetes = 0;
    // Le dossier temporaire est technique (`AppData`), et n'aurait qu'un étage : son chemin réel non.
    let banc = Banc::avec(
        Some((true, "C")),
        |_| Ok(PathBuf::from(r"C:\essai")),
        move |demande| {
            requetes += 1;
            match requetes {
                2 => refus(),
                _ => reponse(demande, 1, &[fichier(r"C:\essai\a\note.txt")]),
            }
        },
    );
    let demande = ici(1, "note", tmp.path());
    banc.chercher_aussitot(&demande);
    let (endroit, _, noms, finie) = banc.etage(&demande);
    assert_eq!((endroit, finie), (Endroit::SousDossiers, false));
    assert_eq!(noms, [r"a\note.txt"]);
    assert_eq!(banc.sans(&demande), Sans::Muet);
    // Tout se relit, l'étage déjà rendu compris.
    assert_eq!(banc.parcouru(&demande).0, TROUVES);
    banc.requete();
    banc.requete();
    banc.rien_d_autre();
}

#[test]
fn sans_client_ici_se_parcourt_quand_meme() {
    let tmp = dossier();
    let panne = |_: &str| Err(io::Error::other("panne voulue"));
    let banc = Banc::avec_ce_client(panne, None, canonique, vide);
    let demande = ici(1, "note", tmp.path());
    banc.chercher_aussitot(&demande);
    assert_eq!(banc.sans(&demande), Sans::Muet);
    assert_eq!(banc.parcouru(&demande).0, TROUVES);
    banc.rien_d_autre();
}

/// Ses délais retiendraient les autres onglets à chaque frappe.
#[test]
fn un_everything_muet_ne_se_redemande_pas_avant_dix_secondes() {
    let tmp = dossier();
    let mut requetes = 0;
    // Il se tait à la première requête et à la troisième.
    let banc = Banc::avec_ce_client(
        fausse::client_presse,
        Some((true, "C")),
        canonique,
        move |demande| {
            requetes += 1;
            if requetes % 2 == 1 && requetes < 4 {
                return Suite::default();
            }
            Suite {
                pendant: vide(demande).apres,
                ..Suite::default()
            }
        },
    );
    let chercher = |onglet, insister| {
        let demande = DemandeRecherche {
            insister,
            ..ici(onglet, "note", tmp.path())
        };
        banc.chercher_aussitot(&demande);
        demande
    };
    let muet = |demande: &DemandeRecherche| {
        assert_eq!(banc.sans(demande), Sans::Muet);
        assert_eq!(banc.parcouru(demande).0, TROUVES);
    };
    muet(&chercher(1, false));
    banc.requete();
    // Ni cet onglet ni un autre ne l'attend, et « Partout » le dit aussitôt.
    muet(&chercher(1, false));
    muet(&chercher(2, false));
    let partout = demande(3, "note");
    banc.chercher_aussitot(&partout);
    assert_eq!(banc.sans(&partout), Sans::Muet);
    assert!(banc.requetes.try_recv().is_err(), "redemandé trop tôt");

    // F5 insiste ; il répond, et plus rien ne s'oppose aux suivantes.
    let insiste = chercher(1, true);
    assert!(banc.etage(&insiste).3);
    muet(&chercher(1, false));
    banc.requete();
    banc.requete();
    // Dix secondes plus tard, une frappe suffit.
    banc.avancer(9_900);
    muet(&chercher(1, false));
    assert!(banc.requetes.try_recv().is_err(), "redemandé trop tôt");
    banc.avancer(100);
    let suivante = chercher(1, false);
    assert!(banc.etage(&suivante).3);
    banc.requete();
    banc.rien_d_autre();
}

#[test]
fn un_everything_muet_qui_s_arrete_ne_passe_plus_pour_muet() {
    let tmp = dossier();
    let mut banc =
        Banc::avec_ce_client(fausse::client_presse, Some((true, "C")), canonique, |_| {
            Suite::default()
        });
    let muette = ici(1, "note", tmp.path());
    banc.chercher_aussitot(&muette);
    assert_eq!(banc.sans(&muette), Sans::Muet);
    banc.parcouru(&muette);
    banc.fausse = None;
    let arrete = ici(1, "note", tmp.path());
    banc.chercher_aussitot(&arrete);
    assert_eq!(banc.sans(&arrete), Sans::Arrete { installe: true });
    banc.parcouru(&arrete);
}

#[test]
fn un_chemin_reel_inconnu_n_empeche_pas_de_chercher() {
    let tmp = dossier();
    let refus = |_: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
    let banc = Banc::avec(Some((true, "C")), refus, |_| panic!("aucune requête"));
    let demande = ici(1, "note", tmp.path());
    banc.chercher_aussitot(&demande);
    assert_eq!(banc.sans(&demande), Sans::DossierInconnu);
    assert_eq!(banc.parcouru(&demande).0, TROUVES);

    // Le dossier même a disparu : ce n'est pas « aucun résultat ».
    let absent = ici(1, "note", &tmp.path().join("absent"));
    banc.chercher_aussitot(&absent);
    assert_eq!(banc.sans(&absent), Sans::DossierInconnu);
    assert_eq!(banc.recue(), absent.echec(Echec::Dossier));
    banc.rien_d_autre();
}

/// La recherche se ferme et se rouvre : une autre recherche, le même onglet, et toujours le même fil.
#[test]
fn rouvrir_la_recherche_sur_un_disque_muet_n_ajoute_pas_de_fil() {
    let (reveil, sommeil) = mpsc::channel::<()>();
    let (dire, lus) = mpsc::channel();
    let sommeil = Mutex::new(sommeil);
    let chemin_reel = move |_: &Path| {
        let _ = dire.send(());
        let _ = sommeil.lock().unwrap().recv();
        Err(io::Error::from(io::ErrorKind::TimedOut))
    };
    let banc = Banc::avec(Some((true, "C")), chemin_reel, vide);
    let coupe = Path::new(r"\\mort\partage\dossier");
    for recherche in 1..=5 {
        let demande = DemandeRecherche {
            fil: 1,
            ..ici(recherche, "note", coupe)
        };
        banc.chercher_aussitot(&demande);
        if recherche == 1 {
            lus.recv_timeout(GARDE_FOU).expect("le partage se lit");
        }
    }
    // Servie après eux : le fil unique leur a tous passé la main.
    let apres = demande(9, "note");
    banc.chercher_aussitot(&apres);
    banc.servie(&apres);
    assert_eq!(banc.ouvrier.0.fils.nombre(), 1);
    drop(reveil);
}

/// Un partage coupé : lire son chemin réel ne revient pas.
#[test]
fn un_disque_muet_ne_retient_ni_les_autres_onglets_ni_un_autre_disque() {
    let tmp = dossier();
    let (reveil, sommeil) = mpsc::channel::<()>();
    let (dire, lus) = mpsc::channel();
    let sommeil = Mutex::new(sommeil);
    let chemin_reel = move |chemin: &Path| {
        if chemin.starts_with(r"\\mort\partage") {
            let _ = dire.send(());
            let _ = sommeil.lock().unwrap().recv();
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        canonique(chemin)
    };
    let banc = Banc::avec(Some((true, "C")), chemin_reel, vide);
    let coupe = Path::new(r"\\mort\partage\dossier");
    let premiere = ici(1, "n", coupe);
    banc.chercher_aussitot(&premiere);
    lus.recv_timeout(GARDE_FOU).expect("le partage se lit");
    // Cinq frappes de plus dans le même onglet n'en demandent pas plus au partage.
    for texte in ["no", "not", "note", "note.", "note.t"] {
        banc.chercher_aussitot(&puis(&premiere, texte, coupe));
        while !banc.ouvrier.0.etat().file.est_vide() {
            thread::yield_now();
        }
    }
    let ailleurs = demande(2, "note");
    banc.chercher_aussitot(&ailleurs);
    banc.servie(&ailleurs);
    // Le même onglet, passé sur un disque qui répond.
    let revenu = puis(&premiere, "note", tmp.path());
    banc.chercher_aussitot(&revenu);
    assert!(banc.etage(&revenu).3);
    assert!(lus.try_recv().is_err(), "le partage relu");
    reveil.send(()).unwrap();
    drop(reveil);
    for _ in 0..3 {
        banc.requete();
    }
    banc.rien_d_autre();
}

#[test]
fn la_lettre_suivante_arrete_le_parcours_et_repart() {
    let tmp = dossier();
    let banc = Banc::avec(None, canonique, vide);
    let (donner, feu_vert) = mpsc::channel::<()>();
    let (envoi, feu_vert) = (banc.envoi.clone(), Mutex::new(feu_vert));
    let premiere = ici(1, "not", tmp.path());
    // Le premier lot attend l'essai : le parcours est au milieu de son travail.
    let retour = move |trouvailles: Trouvailles| {
        let lot = matches!(trouvailles, Trouvailles::Lot { .. });
        let _ = envoi.send(trouvailles);
        if lot {
            let _ = feu_vert.lock().unwrap().recv();
        }
    };
    banc.ouvrier.chercher(premiere.clone(), Arc::new(retour));
    banc.avancer(50);
    banc.sans(&premiere);
    assert!(matches!(banc.recue(), Trouvailles::Lot { .. }));
    let seconde = puis(&premiere, "note", tmp.path());
    banc.chercher_aussitot(&seconde);
    donner.send(()).unwrap();
    // Plus rien de la première, pas même sa fin.
    assert_eq!(banc.sans(&seconde), Sans::Arrete { installe: true });
    assert_eq!(banc.parcouru(&seconde).0, TROUVES);
    // Un seul fil pour les deux, qui finit avec elles.
    let fils = Arc::clone(&banc.ouvrier.0.fils);
    banc.rien_d_autre();
    while fils.nombre() > 0 {
        thread::yield_now();
    }
}

#[test]
fn everything_revient_et_repart_d_une_frappe_a_l_autre() {
    let tmp = dossier();
    let mut banc = Banc::avec(None, canonique, vide);
    let chercher = |banc: &Banc, texte| {
        let demande = ici(1, texte, tmp.path());
        banc.chercher_aussitot(&demande);
        demande
    };
    let demande = chercher(&banc, "no");
    assert!(matches!(banc.sans(&demande), Sans::Arrete { .. }));
    banc.parcouru(&demande);

    banc.fausse = Some(Fausse::sous_la_classe(
        banc.classe.clone(),
        Reglages {
            charge: true,
            disques: "C",
            repondre: Box::new(vide),
        },
    ));
    let demande = chercher(&banc, "not");
    assert!(banc.etage(&demande).3, "la frappe suivante le reprend");

    banc.fausse = None;
    let demande = chercher(&banc, "note");
    assert!(matches!(banc.sans(&demande), Sans::Arrete { .. }));
    assert_eq!(banc.parcouru(&demande).0, TROUVES);
    // Toujours le même client.
    assert_eq!(banc.clients.load(Ordering::SeqCst), 1);
    banc.rien_d_autre();
}

/// Chaque frappe retombe sur la même panne : le journal la dit une fois, jusqu'à ce que ça remarche.
#[test]
fn une_panne_se_dit_une_fois_par_dossier_et_par_cause() {
    let (un, deux) = (dossier(), dossier());
    let cause = Arc::new(Mutex::new(Some(io::ErrorKind::PermissionDenied)));
    let actuelle = Arc::clone(&cause);
    let chemin_reel = move |chemin: &Path| match *actuelle.lock().unwrap() {
        Some(cause) => Err(io::Error::from(cause)),
        None => canonique(chemin),
    };
    let banc = Banc::avec(Some((true, "")), chemin_reel, vide);
    let frapper = |dossier: &Path| {
        let demande = ici(1, "note", dossier);
        banc.chercher_aussitot(&demande);
        banc.sans(&demande);
        banc.parcouru(&demande);
        banc.incidents.try_iter().count()
    };
    let poser = |nouvelle| *cause.lock().unwrap() = nouvelle;
    assert_eq!([(); 3].map(|()| frapper(un.path())), [1, 0, 0]);
    assert_eq!([(); 2].map(|()| frapper(deux.path())), [1, 0]);
    poser(Some(io::ErrorKind::TimedOut));
    assert_eq!([(); 2].map(|()| frapper(un.path())), [1, 0], "autre cause");
    poser(None);
    assert_eq!(frapper(un.path()), 0);
    poser(Some(io::ErrorKind::TimedOut));
    assert_eq!([(); 2].map(|()| frapper(un.path())), [1, 0], "de nouveau");
}

/// De même quand rien ne permet de parler à Everything, et quand le dossier ne se lit pas.
#[test]
fn chaque_frappe_ne_redit_ni_le_client_ni_le_dossier_illisible() {
    let panne = |_: &str| Err(io::Error::other("panne voulue"));
    let banc = Banc::avec_ce_client(panne, None, canonique, vide);
    let tmp = dossier();
    let absent = tmp.path().join("absent");
    let mut dits = Vec::new();
    for _ in 0..3 {
        let demande = ici(1, "note", &absent);
        banc.chercher_aussitot(&demande);
        banc.sans(&demande);
        assert_eq!(banc.recue(), demande.echec(Echec::Dossier));
        let partout = demande_partout();
        banc.chercher_aussitot(&partout);
        assert_eq!(banc.recue(), partout.echec(Echec::Interne));
        dits.push(banc.incidents.try_iter().count());
    }
    // Le chemin réel du dossier, sa lecture, et le client.
    assert_eq!(dits, [3, 0, 0]);
}

fn demande_partout() -> DemandeRecherche {
    demande(2, "note")
}

/// Une demande dépassée au moment où son parcours allait partir : il ne prend pas, derrière le fil du disque,
/// la place de la demande qui la remplace.
#[test]
fn un_parcours_depasse_ne_prend_pas_la_place_du_suivant() {
    let tmp = dossier();
    let (dire, lus) = mpsc::channel();
    let (reveil, sommeil) = mpsc::channel::<()>();
    let sommeil = Mutex::new((0, sommeil));
    let chemin_reel = move |chemin: &Path| {
        let mut sommeil = sommeil.lock().unwrap();
        sommeil.0 += 1;
        let _ = dire.send(sommeil.0);
        // Le disque tarde à la deuxième.
        if sommeil.0 == 2 {
            let _ = sommeil.1.recv();
        }
        canonique(chemin)
    };
    let banc = Banc::avec(None, chemin_reel, vide);
    let (donner, feu_vert) = mpsc::channel::<()>();
    let (envoi, feu_vert) = (banc.envoi.clone(), Mutex::new(feu_vert));
    let depassee = ici(1, "n", tmp.path());
    let retour = move |trouvailles: Trouvailles| {
        let _ = envoi.send(trouvailles);
        let _ = feu_vert.lock().unwrap().recv();
    };
    (banc.ouvrier).chercher(depassee.clone(), Arc::new(retour));
    banc.avancer(50);
    banc.sans(&depassee);
    assert_eq!(lus.recv_timeout(GARDE_FOU), Ok(1));
    banc.chercher_aussitot(&puis(&depassee, "no", tmp.path()));
    assert_eq!(lus.recv_timeout(GARDE_FOU), Ok(2));
    let derniere = puis(&depassee, "note", tmp.path());
    banc.chercher_aussitot(&derniere);
    // Servie après elle : la dernière attend déjà derrière le fil du disque.
    let temoin = demande(9, "note");
    banc.chercher_aussitot(&temoin);
    banc.sans(&temoin);
    donner.send(()).unwrap();
    let limite = Instant::now() + GARDE_FOU;
    // Reste le fil du disque.
    while banc.ouvrier.0.fils.nombre() > 1 {
        assert!(Instant::now() < limite, "un fil de trop");
        thread::yield_now();
    }
    reveil.send(()).unwrap();
    banc.sans(&derniere);
    assert_eq!(banc.parcouru(&derniere).0, TROUVES);
    banc.rien_d_autre();
}
