use std::ffi::OsStr;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use recif_apercu::video::ModeLecture;
use recif_core::annulation::Inverse;
use recif_core::distant::commande::CommandeDeTerminal;
use recif_core::distant::{Alias, CheminDistant};

use super::*;
use crate::exterieur::SiEchec;
use crate::exterieur::{Exterieur, avec};
use crate::journal::essai::lignes_avec;

#[test]
fn fictif_par_defaut() {
    // Chaque test a son propre fil : rien n'y est posé.
    let fictif = avec(Exterieur::fictif).expect("fictif sans rien de posé");
    let poses = fictif.disques.borrow();
    let disques: Vec<(char, &str, u64, u64)> = poses
        .iter()
        .map(|d| (d.lettre, d.nom.as_str(), d.total / GO, d.libre / GO))
        .collect();
    assert_eq!(
        disques,
        [
            ('C', "Système", 1000, 412),
            ('D', "Projets", 2000, 1210),
            ('E', "Données", 4000, 2950),
        ]
    );
    assert!(poses.iter().all(|d| d.joignable));
    assert_eq!(
        fictif.variable("userprofile").as_deref(),
        Some(r"C:\Users\Essai")
    );
    assert_eq!(fictif.variable("APPDATA"), None);
    assert_eq!(fictif.espace('d'), Some((2000 * GO, 1210 * GO)));
    assert_eq!(fictif.espace('Z'), None);
    assert_eq!(*fictif.operations.borrow(), Operations::Simulees);
    assert!(fictif.presse_papiers.borrow().is_none());
}

fn chemins(liste: &[&str]) -> Vec<PathBuf> {
    liste.iter().map(PathBuf::from).collect()
}

#[test]
fn lancer_le_fictif_note_sans_lancer() {
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let (envoi, avis) = mpsc::channel();
    let si_echec: SiEchec = Arc::new(move |texte| envoi.send(texte).unwrap());
    // Un dossier qui n'existe pas : un vrai lancement échouerait, le fictif note.
    let t = PathBuf::from(r"C:\nulle-part\recif-7d1e");
    e.lancer(
        Programme::Terminal(t.clone()),
        None,
        si_echec.clone().into(),
    );
    assert_eq!(*fictif.lances.borrow(), [Programme::Terminal(t.clone())]);
    assert!(avis.try_recv().is_err(), "aucun échec");
    // En panne : noté aussi, et l'avis d'un lancement raté revient aussitôt.
    fictif.lancements_en_panne.set(true);
    e.lancer(Programme::ClaudeCode(t.clone()), None, si_echec.into());
    assert_eq!(
        avis.try_recv().unwrap(),
        format!("Claude Code ne s'est pas ouvert ({PANNE_DE_LANCEMENT}).")
    );
    assert_eq!(fictif.lances.borrow().len(), 2);
}

/// Un terminal chez un serveur, dans un essai : noté, pas lancé, et le journal ne nomme ni le serveur ni son dossier.
#[test]
fn l_essai_note_et_ne_lance_rien() {
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let (envoi, avis) = mpsc::channel();
    let si_echec: SiEchec = Arc::new(move |texte| envoi.send(texte).unwrap());
    let quoi = Programme::Distant {
        alias: Alias::new("serveur-6b1f").unwrap(),
        quoi: CommandeDeTerminal::Claude(CheminDistant::new("/srv/dossier-6b1f").unwrap()),
    };
    e.lancer(quoi.clone(), None, si_echec.into());
    assert_eq!(*fictif.lances.borrow(), [quoi]);
    assert!(avis.try_recv().is_err(), "aucun échec");
    assert_eq!(lignes_avec("6b1f"), Vec::<String>::new());
}

#[test]
fn un_fichier_qui_ne_s_ouvre_pas_se_dit_une_seule_fois() {
    // R251 : Windows ne montre pas sa boîte d'erreur (le réel ouvre avec `SEE_MASK_FLAG_NO_UI`),
    // l'avis de Récif est le seul message. Le fictif n'ouvre rien : aucune boîte, aucun
    // programme.
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let (envoi, avis) = mpsc::channel();
    let si_echec: SiEchec = Arc::new(move |texte| envoi.send(texte).unwrap());
    let fichier = PathBuf::from(r"C:\nulle-part\recif-7d1e\notes.txt");
    e.lancer(
        Programme::Ouvrir(fichier.clone()),
        None,
        si_echec.clone().into(),
    );
    assert!(avis.try_recv().is_err(), "ouvert : aucun avis");
    // En panne : un seul avis, celui de Récif. L'annulation et le repli « openas » du réel
    // se testent dans `recif-sys` (`ouvrir_avec_repli`), pas ici.
    fictif.lancements_en_panne.set(true);
    e.lancer(Programme::Ouvrir(fichier.clone()), None, si_echec.into());
    assert_eq!(
        avis.try_recv().unwrap(),
        format!("Le fichier ne s'est pas ouvert ({PANNE_DE_LANCEMENT}).")
    );
    assert!(avis.try_recv().is_err(), "un seul avis");
    assert_eq!(
        *fictif.lances.borrow(),
        [
            Programme::Ouvrir(fichier.clone()),
            Programme::Ouvrir(fichier)
        ]
    );
}

#[test]
fn plus_d_options_du_fictif() {
    // Le menu de Windows du fictif est noté, sans rien montrer : rien n'a été choisi.
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let x = PathBuf::from(r"t\x.txt");
    let choix = e.menu_windows(std::slice::from_ref(&x), false, false, (0, 0), None, false);
    assert!(matches!(choix, Ok(Choix::Rien)), "{choix:?}");
    assert_eq!(*fictif.lances.borrow(), [Programme::MenuWindows(vec![x])]);
    // Le fond : le dossier seul.
    let t = PathBuf::from("t");
    let choix = e.menu_windows(std::slice::from_ref(&t), true, true, (5, 6), Some(1), false);
    assert!(matches!(choix, Ok(Choix::Rien)), "{choix:?}");
    assert_eq!(
        fictif.lances.borrow()[1],
        Programme::MenuWindows(vec![t.clone()])
    );
    // En panne : noté aussi, et l'erreur revient.
    fictif.lancements_en_panne.set(true);
    let erreur = e
        .menu_windows(std::slice::from_ref(&t), true, false, (0, 0), None, false)
        .unwrap_err();
    assert_eq!(erreur.to_string(), PANNE_DE_LANCEMENT);
    assert_eq!(fictif.lances.borrow().len(), 3);
}

/// Lit le presse-papiers de `e` : le fictif répond aussitôt.
fn lire(e: &Exterieur) -> LectureDuPressePapiers {
    let (envoi, reception) = mpsc::channel();
    e.lire_fichiers(Arc::new(move |lecture| envoi.send(lecture).unwrap()));
    reception.try_recv().expect("le fictif répond aussitôt")
}

#[test]
fn presse_papiers_fictif() {
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let x = chemins(&[r"C:\a\x.txt", r"C:\a\y.txt"]);
    assert!(!e.a_des_fichiers());
    assert_eq!(lire(&e), Ok(None));
    e.copier_fichiers(&x, &[], true).unwrap();
    assert!(e.a_des_fichiers());
    assert!(e.coupe_a_nous(), "nos fichiers y sont");
    assert_eq!(
        lire(&e),
        Ok(Some(Fichiers {
            chemins: x.clone(),
            coupes: true,
            d_ailleurs: false
        }))
    );

    // Une autre appli y pose autre chose : ce ne sont plus les nôtres.
    fictif.presse_papiers.replace(Some(Fichiers {
        chemins: chemins(&[r"D:\autre.txt"]),
        coupes: true,
        d_ailleurs: true,
    }));
    assert!(!e.coupe_a_nous());

    // Du texte remplace les fichiers.
    e.copier_texte(OsStr::new("bonjour")).unwrap();
    assert_eq!(
        fictif.texte.borrow().as_deref(),
        Some(OsStr::new("bonjour"))
    );
    assert!(!e.a_des_fichiers());
    assert!(!e.coupe_a_nous());

    // En panne, chaque lecture et chaque écriture échoue, sans rien changer.
    fictif.panne.replace(Some(ErreurPressePapiers::Occupe));
    assert_eq!(
        e.copier_fichiers(&x, &[], false),
        Err(ErreurPressePapiers::Occupe)
    );
    assert_eq!(
        e.copier_texte(OsStr::new("x")),
        Err(ErreurPressePapiers::Occupe)
    );
    assert_eq!(
        fictif.texte.borrow().as_deref(),
        Some(OsStr::new("bonjour"))
    );
    assert_eq!(lire(&e), Err(ErreurPressePapiers::Occupe));
}

#[test]
fn collage_fait_comme_le_reel() {
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let x = chemins(&[r"C:\a\x.txt", r"C:\a\y.txt"]);
    // Copier-coller : le presse-papiers garde ses fichiers.
    e.copier_fichiers(&x, &[], false).unwrap();
    e.collage_fait(&x, false);
    assert!(fictif.presse_papiers.borrow().is_some());
    // Couper-coller d'un autre ensemble : rien n'est vidé.
    e.copier_fichiers(&x, &[], true).unwrap();
    e.collage_fait(&x[..1], true);
    assert!(fictif.presse_papiers.borrow().is_some());
    // Le même ensemble, dans un autre ordre et une autre casse : vidé.
    e.collage_fait(&chemins(&[r"c:\A\Y.txt", r"C:\a\x.txt"]), true);
    assert!(fictif.presse_papiers.borrow().is_none());
}

/// Un rappel d'opération qui envoie chaque avancée sur un canal.
fn rappel_vers(envoi: &mpsc::Sender<Avancee>) -> Box<dyn Fn(Avancee) + Send> {
    let envoi = envoi.clone();
    Box::new(move |avancee| envoi.send(avancee).unwrap())
}

fn fin(reception: &Receiver<Avancee>) -> Bilan {
    match reception.try_recv() {
        Ok(Avancee::Fin(bilan)) => *bilan,
        autre => panic!("une fin attendue : {autre:?}"),
    }
}

#[test]
fn operations_simulees_sans_disque() {
    let fictif = Rc::new(Fictif::default());
    let e = Exterieur::Fictif(fictif.clone());
    let (envoi, reception) = mpsc::channel();
    let copie = Demande::Copier {
        sources: chemins(&[r"C:\nulle-part\x.txt"]),
        dossier: PathBuf::from(r"C:\ailleurs"),
    };
    e.operer(
        copie.clone(),
        Options::default(),
        Accords::default(),
        Annulation::new(),
        rappel_vers(&envoi),
    )
    .unwrap();
    let attendu = PathBuf::from(r"C:\ailleurs\x.txt");
    assert_eq!(
        fin(&reception),
        Bilan {
            faite: Some(Faite::Copie {
                copies: vec![attendu.clone()]
            }),
            crees: vec![attendu.clone()],
            ..Bilan::default()
        }
    );
    assert!(!attendu.exists());

    // Un bilan donné passe avant le calcul ; une opération retenue attend `finir`, et
    // arrêtée entre-temps, finit arrêtée sans rien avoir fait.
    let donne = Bilan {
        erreurs: vec!["raté".into()],
        ..Bilan::default()
    };
    fictif.bilans.borrow_mut().push_back(donne.clone());
    fictif.retenir.set(true);
    e.operer(
        copie.clone(),
        Options::default(),
        Accords::default(),
        Annulation::new(),
        rappel_vers(&envoi),
    )
    .unwrap();
    let arretee = Annulation::new();
    e.operer(
        copie,
        Options::default(),
        Accords::default(),
        arretee.clone(),
        rappel_vers(&envoi),
    )
    .unwrap();
    assert!(reception.try_recv().is_err(), "retenues jusqu'à finir");
    arretee.annuler();
    fictif.finir();
    assert_eq!(fin(&reception), donne);
    assert_eq!(
        fin(&reception),
        Bilan {
            annulee: true,
            ..Bilan::default()
        }
    );
    assert_eq!(fictif.demandes.borrow().len(), 3);
}

#[test]
fn bilans_simules_de_chaque_demande() {
    let p = |s: &str| PathBuf::from(s);
    let element = ALaCorbeille {
        origine: p(r"C:\a\x.txt"),
        dans_la_corbeille: r"C:\$Recycle.Bin\Fictif\$R0".into(),
    };
    let cas = [
        (
            Demande::Deplacer {
                sources: vec![p(r"C:\a\x.txt")],
                dossier: p(r"C:\b"),
            },
            Some(Faite::Deplacement {
                paires: vec![(p(r"C:\a\x.txt"), p(r"C:\b\x.txt"))],
            }),
            vec![p(r"C:\b\x.txt")],
        ),
        (
            Demande::Corbeille {
                cibles: vec![p(r"C:\a\x.txt")],
            },
            Some(Faite::Corbeille {
                elements: vec![element.clone()],
            }),
            vec![],
        ),
        (
            Demande::Supprimer {
                cibles: vec![p(r"C:\a\x.txt")],
            },
            None,
            vec![],
        ),
        (
            Demande::Renommer {
                chemin: p(r"C:\a\x.txt"),
                nom: "z.txt".into(),
            },
            Some(Faite::Renommage {
                avant: p(r"C:\a\x.txt"),
                apres: p(r"C:\a\z.txt"),
            }),
            vec![p(r"C:\a\z.txt")],
        ),
        (
            Demande::Creer {
                dossier: p(r"C:\a"),
                nom: "Nouveau dossier".into(),
                genre: operations::Genre::Dossier,
            },
            Some(Faite::Creation {
                chemin: p(r"C:\a\Nouveau dossier"),
            }),
            vec![p(r"C:\a\Nouveau dossier")],
        ),
        (
            Demande::Inverse(Inverse::Restaurer(vec![element.clone()])),
            Some(Faite::Restauration {
                paires: vec![(element.dans_la_corbeille, element.origine)],
            }),
            vec![p(r"C:\a\x.txt")],
        ),
        (
            Demande::Copier {
                sources: vec![],
                dossier: p(r"C:\b"),
            },
            None,
            vec![],
        ),
    ];
    for (demande, faite, crees) in cas {
        let bilan = bilan_simule(&demande);
        assert_eq!((bilan.faite, bilan.crees), (faite, crees), "{demande:?}");
    }
}

#[test]
fn ordres_du_lecteur_notes_par_le_fictif() {
    let fictif = Rc::new(Fictif::default());
    let exterieur = Exterieur::Fictif(fictif.clone());
    let charger = OrdreLecteur::Charger {
        chemin: r"C:\Essai\extrait.mp4".into(),
        mode: ModeLecture::Video,
        hwnd: None,
        fond: 0x10_1113,
    };
    exterieur.lecteur(1, charger.clone());
    exterieur.lecteur(1, OrdreLecteur::Arreter);
    assert_eq!(
        *fictif.lecteur.borrow(),
        [(1, charger), (1, OrdreLecteur::Arreter)]
    );
}

#[test]
fn ordres_d_office_notes_par_le_fictif() {
    let fictif = Rc::new(Fictif::default());
    let exterieur = Exterieur::Fictif(fictif.clone());
    exterieur.office(1, OrdreOffice::Retirer);
    exterieur.office(2, OrdreOffice::Liberer);
    assert_eq!(
        *fictif.office.borrow(),
        [(1, OrdreOffice::Retirer), (2, OrdreOffice::Liberer)]
    );
}
