//! Les essais de la navigation ; ceux de ses deux panneaux dans `tests/double.rs`.

mod a_plat;
mod caches;
mod double;
mod pages;

use super::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use recif_core::chemin::Repli;
use recif_core::grille::Forme;
use recif_core::raccourcis::Raccourcis;
use recif_core::reglages::Reglages;
use recif_core::tri::Colonne;
use recif_sys::liste::{ErreurListe, vraie_casse};

use super::double::Fermeture;
use super::rangee::adresse::{avant_plis, destinations_des_plis};
use crate::clavier;
use crate::raccourcis::Frappe;
use crate::registre::Registre;
use crate::sous_dossiers::{self, Ancre};
use recif_sys::essais::jonction;
use recif_sys::surveillance::Changement;

/// Ce que les essais lisent de la rangée active.
impl Navigation {
    pub fn saisie(&self) -> Option<&str> {
        self.active().saisie()
    }

    pub fn version_chemin(&self) -> u64 {
        self.active().version_chemin()
    }

    pub fn repli(&self) -> Option<&Repli> {
        self.active().repli()
    }
}

#[test]
fn depart_de_l_argument_sinon_des_reglages() {
    let profil = std::env::var("USERPROFILE").unwrap();
    assert_eq!(dossier_de_depart(None), Path::new(&profil));
    // Le réglage est écrit à la main : normalisé comme une saisie, variables comprises.
    reglages::poser(Reglages {
        dossier_demarrage: "\"%SystemDrive%/Windows/\"".into(),
        ..Reglages::default()
    });
    let systeme = std::env::var("SystemDrive").unwrap();
    assert_eq!(
        dossier_de_depart(None),
        PathBuf::from(format!(r"{systeme}\Windows"))
    );
    // L'argument arrive normalisé et absolu du lancement : il n'est plus touché. Un `%` y
    // est celui d'un nom, développé une seconde fois il changerait de dossier.
    assert_eq!(
        dossier_de_depart(Some(r"D:\essais\%TEMP%".into())),
        Path::new(r"D:\essais\%TEMP%")
    );
}

fn repli(replies: &[bool]) -> Repli {
    Repli {
        replies: replies.to_vec(),
        dernier: None,
    }
}

#[test]
fn plis_avant_le_premier_segment_visible_apres_la_racine() {
    assert_eq!(
        avant_plis(&repli(&[false, true, true, false, false])),
        Some(3)
    );
    // La racine repliée aussi : « … » ouvre le chemin.
    assert_eq!(avant_plis(&repli(&[true, true, false])), Some(2));
    assert_eq!(avant_plis(&repli(&[false, false, false])), None);
    assert_eq!(avant_plis(&repli(&[false])), None);
}

#[test]
fn plis_menent_aux_segments_replies_du_disque_au_plus_proche() {
    let segments = sous_dossiers::segments(Path::new(r"E:\Visuels\Logos\2026\Final"));
    let destination = |nom: &str, chemin: &str| Destination {
        nom: nom.into(),
        lieu: Lieu::sur(chemin.into()),
    };
    assert_eq!(
        destinations_des_plis(&segments, &repli(&[true, true, true, false, false])),
        [
            destination("E:", r"E:\"),
            destination("Visuels", r"E:\Visuels"),
            destination("Logos", r"E:\Visuels\Logos"),
        ]
    );
    assert!(destinations_des_plis(&segments, &repli(&[false; 5])).is_empty());
    // Le repli d'un autre chemin (des mesures en retard) ne mène nulle part.
    assert!(destinations_des_plis(&segments, &repli(&[false, true])).is_empty());
}

/// Un poste qui rapporte au canal du test, comme la boucle de Slint à la fenêtre.
fn poste(numero: u64, envoi: &mpsc::Sender<(u64, Evenement)>) -> Poste {
    let envoi = envoi.clone();
    Arc::new(move |evenement| {
        let _ = envoi.send((numero, evenement));
    })
}

/// Livre les réponses des ouvriers, chacune à la fenêtre de son numéro, jusqu'à `fini`.
fn livrer_jusqu_a(
    registre: &Registre<Navigation>,
    reception: &mpsc::Receiver<(u64, Evenement)>,
    fini: impl Fn() -> bool,
) {
    while !fini() {
        let (numero, evenement) = reception
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        if let Some(navigation) = registre.trouver(numero) {
            navigation.borrow_mut().recevoir(evenement);
        }
    }
}

/// Livre les réponses des ouvriers à `nav` jusqu'à ce qu'aucun de ses onglets ne lise plus.
fn finir(nav: &mut Navigation, reception: &mpsc::Receiver<(u64, Evenement)>) {
    finir_que(nav, reception, |_| true);
}

/// Livre les réponses des ouvriers à `nav` jusqu'à ce que `fini` soit vrai et qu'aucun de
/// ses onglets ne lise plus.
fn finir_que(
    nav: &mut Navigation,
    reception: &mpsc::Receiver<(u64, Evenement)>,
    fini: impl Fn(&Navigation) -> bool,
) {
    while !fini(nav) || nav.tous_les_panneaux().any(Panneau::lit_encore) {
        let (_, evenement) = reception
            .recv_timeout(Duration::from_secs(30))
            .expect("réponse d'un ouvrier");
        nav.recevoir(evenement);
    }
}

fn noms(navigation: &Navigation) -> Vec<String> {
    let contenu = navigation.panneau().contenu();
    contenu
        .entrees()
        .iter()
        .map(|e| e.nom.to_str().unwrap().to_owned())
        .collect()
}

#[test]
fn deux_fenetres_chacune_ses_reponses_et_ses_gestes() {
    let tmp = tempfile::tempdir().unwrap();
    for (dossier, fichier) in [("A", "a.txt"), ("B", "b.txt"), ("C", "c.txt")] {
        fs::create_dir(tmp.path().join(dossier)).unwrap();
        fs::write(tmp.path().join(dossier).join(fichier), b"x").unwrap();
    }
    let chemin = |d: &str| tmp.path().join(d);
    let (envoi, reception) = mpsc::channel();
    let mut registre = Registre::default();
    let mut ouvrir = |dossier: &Path| {
        let numero = registre.reserver();
        let nav = Navigation::new(dossier, poste(numero, &envoi));
        let nav = Rc::new(RefCell::new(nav));
        registre.inscrire(numero, &nav);
        (numero, nav)
    };
    let (_, a) = ouvrir(&chemin("A"));
    let (nb, b) = ouvrir(&chemin("B"));
    let lues = || !a.borrow().panneau().lit_encore() && !b.borrow().panneau().lit_encore();
    livrer_jusqu_a(&registre, &reception, lues);
    assert_eq!(noms(&a.borrow()), ["a.txt"]);
    assert_eq!(noms(&b.borrow()), ["b.txt"]);

    // A va dans C puis revient par le bouton Précédent de sa souris : B ne bouge pas.
    a.borrow_mut().aller(&chemin("C"));
    livrer_jusqu_a(&registre, &reception, lues);
    a.borrow_mut().geste(Sens::Precedent);
    livrer_jusqu_a(&registre, &reception, lues);
    assert_eq!(noms(&a.borrow()), ["a.txt"]);
    assert!(a.borrow().panneau().historique.peut_avancer());
    assert_eq!(noms(&b.borrow()), ["b.txt"]);
    assert!(!b.borrow().panneau().historique.peut_reculer());

    // A fermée pendant une lecture : ses réponses ne trouvent plus personne.
    a.borrow_mut().aller(&chemin("C"));
    drop(a);
    b.borrow_mut().aller(&chemin("C"));
    livrer_jusqu_a(&registre, &reception, || !b.borrow().panneau().lit_encore());
    assert_eq!(noms(&b.borrow()), ["c.txt"]);
    assert!(registre.trouver(nb).is_some());
}

/// Un instant strictement plus tard que `avant` : un choix fait ensuite lui est postérieur
/// même si l'horloge est grossière.
fn apres(avant: Instant) -> Instant {
    loop {
        let maintenant = Instant::now();
        if maintenant > avant {
            return maintenant;
        }
        std::hint::spin_loop();
    }
}

#[test]
fn les_touches_des_actions_ne_comptent_pas_pour_un_choix() {
    // R132 : Ctrl+V lance un collage dont la sélection de fin attend son arrivée. La touche
    // qui l'a lancé ne passe pas par `Panneau::choisir` : sinon elle compterait pour un
    // choix fait après le lancement, et la sélection de fin serait toujours écartée.
    let tmp = tempfile::tempdir().unwrap();
    for nom in ["a.txt", "b.txt"] {
        fs::write(tmp.path().join(nom), b"x").unwrap();
    }
    let (envoi, reception) = mpsc::channel();
    let mut registre = Registre::default();
    let numero = registre.reserver();
    let nav = Rc::new(RefCell::new(Navigation::new(
        tmp.path(),
        poste(numero, &envoi),
    )));
    registre.inscrire(numero, &nav);
    livrer_jusqu_a(&registre, &reception, || {
        !nav.borrow().panneau().lit_encore()
    });
    let choisi = |nom: &str| {
        nav.borrow()
            .panneau()
            .contenu()
            .selection
            .est_choisi(OsStr::new(nom))
    };

    let lancee = Instant::now();
    apres(lancee);
    let grille = Grille::nouvelle(Forme::details(784.0), 2, &[]);
    let gestes = [
        ("v", true, false, false),
        ("x", true, false, false),
        ("c", true, false, false),
        ("z", true, false, false),
        ("\u{7f}", false, false, false),
        ("\u{7f}", false, true, false),
        ("N", true, true, false),
        ("C", true, true, false),
        ("\n", false, false, true),
        ("\u{F735}", false, false, false),
    ];
    for (texte, ctrl, maj, alt) in gestes {
        let frappe = Frappe {
            texte,
            ctrl,
            maj,
            alt,
        };
        let touche = clavier::touche(frappe, false, &Raccourcis::default(), |_| None)
            .unwrap_or_else(|| panic!("{texte:?} n'est pas une touche de la liste"));
        assert!(
            matches!(touche, Touche::Action(_) | Touche::MenuContextuel),
            "{touche:?}"
        );
        assert_eq!(
            nav.borrow_mut().touche(touche, &grille, 600.0),
            None,
            "{touche:?}"
        );
    }
    nav.borrow_mut()
        .panneau_mut()
        .choisir_a_l_arrivee(vec!["b.txt".into()], false, lancee);
    assert!(choisi("b.txt"), "la sélection de fin du collage est posée");

    // Témoin : une touche qui choisit, après le lancement, l'écarte bien.
    let lancee = Instant::now();
    apres(lancee);
    nav.borrow_mut()
        .touche(Touche::Debut { maj: false }, &grille, 600.0);
    assert!(choisi("a.txt"));
    nav.borrow_mut()
        .panneau_mut()
        .choisir_a_l_arrivee(vec!["b.txt".into()], false, lancee);
    assert!(!choisi("b.txt"), "le choix de l'utilisateur tient");
    assert!(choisi("a.txt"));
}

#[test]
fn chercher_et_taper_un_chemin_comptent_pour_un_choix() {
    // R165 : Ctrl+F, une frappe dans la recherche ou Ctrl+L après le lancement d'une
    // création : l'élément créé n'est pas choisi à son arrivée. Sans geste (le témoin), il
    // l'est.
    let tmp = tempfile::tempdir().unwrap();
    for nom in ["a.txt", "b.txt"] {
        fs::write(tmp.path().join(nom), b"x").unwrap();
    }
    type Geste = fn(&mut Navigation);
    let gestes: [(&str, Geste); 4] = [
        ("aucun", |_| {}),
        ("Ctrl+F", |nav| nav.chercher(false)),
        ("frappe", |n| n.filtrer("")),
        ("Ctrl+L", Navigation::saisir),
    ];
    for (nom, geste) in gestes {
        let (envoi, reception) = mpsc::channel();
        let mut registre = Registre::default();
        let numero = registre.reserver();
        let nav = Rc::new(RefCell::new(Navigation::new(
            tmp.path(),
            poste(numero, &envoi),
        )));
        registre.inscrire(numero, &nav);
        livrer_jusqu_a(&registre, &reception, || {
            !nav.borrow().panneau().lit_encore()
        });
        // Deux instants pris de suite peuvent être égaux : le lancement est reculé.
        let lancee = Instant::now() - Duration::from_millis(1);
        geste(&mut nav.borrow_mut());
        nav.borrow_mut()
            .panneau_mut()
            .choisir_a_l_arrivee(vec!["b.txt".into()], false, lancee);
        let choisi = nav
            .borrow()
            .panneau()
            .contenu()
            .selection
            .est_choisi(OsStr::new("b.txt"));
        assert_eq!(choisi, nom == "aucun", "{nom}");
    }
}

#[test]
fn valider_le_texte_du_dossier_montre_ferme_la_recherche() {
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, _reception) = mpsc::channel();
    let mut nav = Navigation::new(tmp.path(), poste(1, &envoi));
    nav.chercher(false);
    assert!(nav.panneau().recherche().is_some());
    nav.saisir();
    let texte = nav.saisie().unwrap().to_owned();
    nav.valider_saisie(&texte);
    assert!(nav.panneau().recherche().is_none(), "recherche fermée");
    assert_eq!(nav.panneau().emplacement(), tmp.path(), "même dossier");
    assert!(nav.saisie().is_none());
}

#[test]
fn reponse_d_un_onglet_ferme_jetee() {
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel();
    let dossier = tmp.path();
    let mut nav = Navigation::new(dossier, poste(1, &envoi));
    let premier = nav.numero_onglet();
    nav.nouvel_onglet();
    let second = nav.numero_onglet();
    assert_ne!(premier, second);
    // Une réponse du second onglet, gardée le temps de le fermer (fermé, il fait taire
    // ses ouvriers : seule une réponse déjà partie peut encore arriver).
    let mut gardee = None;
    while gardee.is_none() {
        let (_, evenement) = reception
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        match &evenement {
            Evenement::Lecture { onglet, .. } if *onglet == second => {
                gardee = Some(evenement);
            }
            _ => {
                nav.recevoir(evenement);
            }
        }
    }
    assert_eq!(nav.fermer_onglet_de(Cote::Premier, 1), Fermeture::Onglet);
    assert_eq!(
        nav.recevoir(gardee.unwrap()),
        Effets::default(),
        "jetée : son onglet est fermé"
    );
    assert_eq!(nav.numero_onglet(), premier);
    assert_eq!(nav.fermer_onglet_de(Cote::Premier, 0), Fermeture::Fenetre);
}

#[test]
fn onglet_dont_le_disque_est_parti_se_relit() {
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel();
    let dossier = tmp.path();
    let mut nav = Navigation::new(dossier, poste(1, &envoi));
    let lettre = chemin::lettre_du_chemin(dossier).expect("dossier temporaire sur un disque");
    nav.nouvel_onglet_sur(dossier);
    // Les deux lectures finies : le second onglet est montré.
    finir(&mut nav, &reception);
    assert!(
        !nav.volumes_changes(|_| true, &[]),
        "tous les disques sont là"
    );
    assert!(nav.tous_les_panneaux().all(|p| !p.lit_encore()));
    // Son disque parti, chaque onglet se relit (et dira que son dossier n'existe plus).
    assert!(
        nav.volumes_changes(|l| l != lettre, &[]),
        "l'onglet montré est relu"
    );
    assert!(nav.tous_les_panneaux().all(Panneau::lit_encore));
}

#[test]
fn onglet_dont_le_volume_revient_se_relit_sans_f5() {
    let tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path().join("volume");
    fs::create_dir(&racine).unwrap();
    fs::write(racine.join("a.txt"), b"a").unwrap();
    let (envoi, reception) = mpsc::channel();
    let dossier = racine.as_path();
    let mut nav = Navigation::new(dossier, poste(1, &envoi));
    let lettre = chemin::lettre_du_chemin(dossier).expect("dossier temporaire sur un disque");
    finir(&mut nav, &reception);

    // Le volume démonté (son dossier disparaît avec lui) : la liste des disques ne l'a plus.
    fs::remove_dir_all(&racine).unwrap();
    assert!(nav.volumes_changes(|l| l != lettre, &[]));
    finir(&mut nav, &reception);
    assert_eq!(nav.panneau().erreur, Some(ErreurListe::Introuvable));
    // Les listes suivantes qui ne l'ont toujours pas ne le relisent plus.
    assert!(!nav.volumes_changes(|l| l != lettre, &[]));
    assert!(!nav.panneau().lit_encore());
    // Présent sans être apparu (un autre disque a bougé) : rien.
    assert!(!nav.volumes_changes(|_| true, &[]));

    // Remonté : la liste le fait réapparaître, l'onglet se relit seul.
    fs::create_dir(&racine).unwrap();
    fs::write(racine.join("a.txt"), b"a").unwrap();
    assert!(
        nav.volumes_changes(|_| true, &[lettre]),
        "l'onglet montré est relu"
    );
    finir(&mut nav, &reception);
    assert_eq!(nav.panneau().erreur, None);
    assert_eq!(nav.panneau().contenu().entrees().len(), 1);
}

#[test]
fn onglet_en_erreur_dont_le_disque_revient_se_relit() {
    // Un lecteur optique vidé répond « pas prêt » (erreur 21), pas « n'existe plus ».
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel();
    let dossier = tmp.path();
    let mut nav = Navigation::new(dossier, poste(1, &envoi));
    let lettre = chemin::lettre_du_chemin(dossier).expect("dossier temporaire sur un disque");
    finir(&mut nav, &reception);
    nav.panneau_mut().erreur = Some(ErreurListe::Autre(21));
    assert!(!nav.volumes_changes(|_| true, &[]), "rien n'a changé");
    assert!(
        nav.volumes_changes(|_| true, &[lettre]),
        "le support est revenu : l'onglet montré est relu"
    );
    assert!(nav.panneau().lit_encore());
}

/// Un dossier temporaire, sous le chemin que le disque écrit (noms longs) : c'est celui que
/// les onglets montrent après leur lecture.
fn dossier_d_essai() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let racine = vraie_casse(tmp.path()).expect("dossier temporaire");
    (tmp, racine)
}

#[test]
fn onglets_rebases_apres_un_renommage_de_recif() {
    let (_tmp, t) = dossier_d_essai();
    for dossier in [r"a\b", r"z\b", "c"] {
        fs::create_dir_all(t.join(dossier)).unwrap();
    }
    fs::write(t.join(r"z\b\f.txt"), b"x").unwrap();
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    nav.aller(&t.join(r"a\b"));
    nav.nouvel_onglet_sur(&t.join("c"));
    nav.activer_onglet(0);
    finir(&mut nav, &reception);

    // Récif a renommé « a » en « z » : vient la suite `Deplace`. Le disque ne change pas
    // ici, « z\b » est prêt d'avance : NTFS refuse de renommer un parent d'un dossier
    // surveillé (R232).
    assert!(nav.chemins_deplaces(&Deplacements::de(&[(t.join("a"), t.join("z"))])));
    let emplacements: Vec<PathBuf> = nav
        .tous_les_panneaux()
        .map(|p| p.emplacement().clone())
        .collect();
    assert_eq!(
        emplacements,
        [t.join(r"z\b"), t.join("c")].map(PathBuf::from)
    );
    let lisent: Vec<bool> = nav.tous_les_panneaux().map(Panneau::lit_encore).collect();
    assert_eq!(lisent, [true, false], "seul l'onglet touché se relit");
    assert_eq!(
        nav.segments().iter().rev().nth(1).map(|s| s.nom.as_str()),
        Some("z"),
        "le chemin montré suit"
    );
    finir(&mut nav, &reception);
    assert_eq!(noms(&nav), ["f.txt"]);
    assert_eq!(nav.panneau().erreur, None);
    // L'historique est rebasé : Précédent mène à « z ».
    nav.precedent();
    assert_eq!(nav.panneau().emplacement(), t.join("z"));
    finir(&mut nav, &reception);

    // Ni l'ancien chemin ni dessous : rien ne change.
    assert!(!nav.chemins_deplaces(&Deplacements::de(&[(t.join("y"), t.join("w"))])));
    assert!(!nav.tous_les_panneaux().any(Panneau::lit_encore));
}

#[test]
fn les_deplacements_d_une_operation_suivis_d_un_coup() {
    // Une opération sur plusieurs éléments : leurs déplacements arrivent ensemble, et valent en même
    // temps (le second part du nom que prend le premier).
    let (_tmp, t) = dossier_d_essai();
    for dossier in ["a", "c", "y"] {
        fs::create_dir(t.join(dossier)).unwrap();
    }
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    nav.nouvel_onglet_sur(&t.join("c"));
    finir(&mut nav, &reception);
    let deplacements = [
        (t.join("a"), t.join("b")),
        (t.join("b"), t.join("y")),
        (t.join("c"), t.join("d")),
    ];
    assert!(nav.chemins_deplaces(&Deplacements::de(&deplacements)));
    let emplacements: Vec<PathBuf> = nav
        .tous_les_panneaux()
        .map(|p| p.emplacement().clone())
        .collect();
    assert_eq!(emplacements, [t.join("b"), t.join("d")].map(PathBuf::from));
    assert!(!nav.chemins_deplaces(&Deplacements::de(&[])));
}

#[test]
fn un_onglet_qui_redevient_actif_suit_son_dossier_renomme_ailleurs() {
    let (_tmp, t) = dossier_d_essai();
    for dossier in ["a", "c"] {
        fs::create_dir(t.join(dossier)).unwrap();
    }
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    nav.nouvel_onglet_sur(&t.join("c"));
    finir(&mut nav, &reception);

    // Renommé par un autre programme : aucune notification dans le dossier lui-même.
    fs::rename(t.join("a"), t.join("z")).unwrap();
    nav.activer_onglet(0);
    finir_que(&mut nav, &reception, |nav| {
        nav.panneau().emplacement() == t.join("z")
    });
    assert_eq!(nav.panneau().erreur, None);
    assert_eq!(nav.segments().last().map(|s| s.nom.as_str()), Some("z"));

    // La fenêtre qui redevient active fait vérifier tous ses onglets.
    fs::rename(t.join("c"), t.join("y")).unwrap();
    nav.verifier_chemins();
    finir_que(&mut nav, &reception, |nav| {
        nav.tous_les_panneaux().nth(1).unwrap().emplacement() == t.join("y")
    });
    assert_eq!(nav.onglet_actif(), 0);
}

#[test]
fn une_fenetre_cachee_ne_suit_rien() {
    let (_tmp, t) = dossier_d_essai();
    for dossier in ["a", "z", "c"] {
        fs::create_dir(t.join(dossier)).unwrap();
    }
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    nav.suspendre();
    // Ni un renommage de Récif ni un disque parti ne la font relire.
    assert!(!nav.chemins_deplaces(&Deplacements::de(&[(t.join("a"), t.join("z"))])));
    assert_eq!(nav.panneau().emplacement(), t.join("a"));
    assert!(!nav.volumes_changes(|_| false, &[]));
    assert!(!nav.panneau().lit_encore());
    // Remontrée, elle repart d'un onglet neuf, et suit de nouveau.
    nav.recommencer(&t.join("c"));
    assert!(nav.panneau().lit_encore());
    finir(&mut nav, &reception);
    assert!(nav.chemins_deplaces(&Deplacements::de(&[(t.join("c"), t.join("z"))])));
    finir(&mut nav, &reception);
    assert_eq!(nav.panneau().emplacement(), t.join("z"));
}

#[test]
fn un_renommage_de_recif_suivi_sous_un_autre_nom_du_dossier() {
    // L'onglet montre « reel\a » par une jonction, « vue\a » ; Récif renomme « reel\a » :
    // l'onglet ne se rebase pas (son chemin n'est pas sous l'ancien), mais sa surveillance
    // relit aussitôt son chemin réel, et il suit.
    let (_tmp, t) = dossier_d_essai();
    fs::create_dir_all(t.join(r"reel\a")).unwrap();
    fs::create_dir(t.join("vue")).unwrap();
    jonction(&t.join(r"vue\a"), &t.join(r"reel\a"));
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join(r"vue\a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    fs::rename(t.join(r"reel\a"), t.join(r"reel\b")).unwrap();
    assert!(!nav.chemins_deplaces(&Deplacements::de(&[(t.join(r"reel\a"), t.join(r"reel\b"))])));
    finir_que(&mut nav, &reception, |nav| {
        nav.panneau().emplacement() == t.join(r"reel\b")
    });
    assert_eq!(nav.panneau().erreur, None);
    fs::remove_dir(t.join(r"vue\a")).unwrap();
}

/// Ouvre le menu du dernier segment du chemin montré (le dossier d'essai lui-même).
fn derouler_le_dernier(nav: &mut Navigation) {
    let dernier = nav.segments().len() - 1;
    nav.derouler(dernier, 100.0);
    assert!(nav.menu().is_some());
}

#[test]
fn un_renommage_de_recif_ferme_le_menu_du_chemin_qu_il_change() {
    let (_tmp, t) = dossier_d_essai();
    for dossier in ["a", "z"] {
        fs::create_dir(t.join(dossier)).unwrap();
    }
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    derouler_le_dernier(&mut nav);
    // Un autre dossier : le chemin montré ne change pas, le menu reste.
    assert!(!nav.chemins_deplaces(&Deplacements::de(&[(t.join("y"), t.join("w"))])));
    assert!(nav.menu().is_some());
    assert!(nav.chemins_deplaces(&Deplacements::de(&[(t.join("a"), t.join("z"))])));
    assert!(nav.menu().is_none());
    finir(&mut nav, &reception);
}

#[test]
fn un_deplacement_vu_par_la_surveillance_ferme_le_menu_du_chemin() {
    let (_tmp, t) = dossier_d_essai();
    fs::create_dir(t.join("a")).unwrap();
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    derouler_le_dernier(&mut nav);
    fs::rename(t.join("a"), t.join("z")).unwrap();
    nav.verifier_chemins();
    let mut menu_ferme = false;
    while nav.panneau().emplacement() != t.join("z") {
        let (_, evenement) = reception
            .recv_timeout(Duration::from_secs(30))
            .expect("réponse d'un ouvrier");
        menu_ferme |= nav.recevoir(evenement).menu;
    }
    assert!(menu_ferme, "les effets disent le menu fermé");
    assert!(nav.menu().is_none());
    finir(&mut nav, &reception);
}

#[test]
fn un_chemin_tape_resout_point_et_point_point() {
    let (_tmp, t) = dossier_d_essai();
    for dossier in ["a", "c"] {
        fs::create_dir(t.join(dossier)).unwrap();
    }
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    nav.saisir();
    nav.valider_saisie(&format!(r"{}\a\.\..\c\", t.display()));
    // À la lettre : un `Path` ne compare pas les `.` du milieu.
    assert_eq!(
        nav.panneau().emplacement().as_os_str(),
        t.join("c").as_os_str()
    );
    finir(&mut nav, &reception);
    assert_eq!(nav.panneau().erreur, None);
    assert_eq!(nav.segments().last().map(|s| s.nom.as_str()), Some("c"));
}

#[test]
fn la_vraie_casse_d_un_chemin_tape_laisse_le_menu_ouvert() {
    let (_tmp, t) = dossier_d_essai();
    fs::create_dir(t.join("a")).unwrap();
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    // Tapé en majuscule : la lecture dira « a ». Le menu ouvert pendant la lecture reste.
    nav.aller(&t.join("A"));
    derouler_le_dernier(&mut nav);
    finir_que(&mut nav, &reception, |nav| {
        nav.panneau().emplacement() == t.join("a")
    });
    assert!(nav.menu().is_some());
}

#[test]
fn salve_de_la_surveillance_du_dossier_montre_dite_dans_les_effets() {
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel();
    let dossier = tmp.path();
    let mut nav = Navigation::new(dossier, poste(1, &envoi));
    let recevoir = |nav: &mut Navigation| {
        let (_, evenement) = reception
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        nav.recevoir(evenement)
    };
    // La lecture, puis la surveillance armée : aucune salve encore.
    while nav.panneau().lit_encore() {
        assert!(!recevoir(&mut nav).surveillance);
    }
    fs::write(tmp.path().join("nouveau.txt"), b"x").unwrap();
    let effets = loop {
        let effets = recevoir(&mut nav);
        if effets.liste {
            break effets;
        }
    };
    assert!(effets.surveillance, "{effets:?}");
    assert_eq!(noms(&nav), ["nouveau.txt"]);
}

#[test]
fn nouvel_onglet_sur_un_dossier_le_montre_sans_toucher_aux_autres() {
    let (envoi, _reception) = mpsc::channel();
    let mut nav = Navigation::new(Path::new(r"Q:\un\deux"), poste(1, &envoi));
    nav.saisir();
    nav.nouvel_onglet_sur(Path::new(r"Q:\autre"));
    assert_eq!(nav.onglet_actif(), 1);
    assert_eq!(nav.panneau().emplacement(), Path::new(r"Q:\autre"));
    assert_eq!(nav.segments().len(), 2, "le chemin montré suit l'onglet");
    assert!(nav.saisie().is_none());
    let emplacements: Vec<PathBuf> = nav.tous_les_panneaux().map(|p| p.emplacement()).collect();
    assert_eq!(
        emplacements,
        [r"Q:\un\deux", r"Q:\autre"].map(PathBuf::from)
    );
    // Ctrl+T : sur le dossier montré.
    nav.nouvel_onglet();
    assert_eq!(nav.onglet_actif(), 2);
    assert_eq!(nav.panneau().emplacement(), Path::new(r"Q:\autre"));
}

#[test]
fn chemin_demande_relatif_refuse() {
    let depart = dossier_de_depart(None);
    for relatif in ["sous", r"C:sous", r"\sous", ".."] {
        assert_eq!(dossier_de_depart(Some(relatif.into())), depart, "{relatif}");
    }
    for absolu in [r"E:\Visuels", r"\\serveur\partage", r"\\?\C:\long"] {
        assert_eq!(dossier_de_depart(Some(absolu.into())), Path::new(absolu));
    }
}

#[test]
fn recommencer_laisse_un_seul_onglet_sur_le_dossier() {
    let (envoi, _reception) = mpsc::channel();
    let mut nav = Navigation::new(Path::new(r"Q:\un\deux"), poste(1, &envoi));
    nav.nouvel_onglet_sur(Path::new(r"Q:\autre"));
    let ancien = nav.numero_onglet();
    nav.saisir();
    nav.recommencer(Path::new(r"Q:\neuf\dossier"));
    let emplacements: Vec<PathBuf> = nav.tous_les_panneaux().map(|p| p.emplacement()).collect();
    assert_eq!(emplacements, [r"Q:\neuf\dossier"].map(PathBuf::from));
    assert_eq!(nav.onglet_actif(), 0);
    assert_ne!(nav.numero_onglet(), ancien, "un onglet neuf");
    assert_eq!(nav.segments().len(), 3, "le chemin montré suit");
    assert!(nav.saisie().is_none());
}

#[test]
fn menu_des_plis_vient_du_dernier_repli() {
    let (envoi, _reception) = mpsc::channel();
    let mut nav = Navigation::new(Path::new(r"Q:\un\deux\trois"), poste(1, &envoi));
    assert_eq!(nav.segments().len(), 4);
    // Sans mesures, rien ne se replie : « … » ne mène nulle part.
    nav.derouler_plis(40.0);
    assert!(nav.menu().is_none());
    for i in 0..4 {
        assert!(nav.mesure_segment(Cote::Premier, i, 100.0));
    }
    assert!(
        !nav.mesure_segment(Cote::Premier, 0, 100.0),
        "la même mesure ne change rien"
    );
    assert!(nav.mesure_chemin(Cote::Premier, 250.0));
    // Le second panneau, qui n'est pas là, s'annonce quand même : ses mesures ne vont pas au
    // premier, dont le chemin tiendrait entier dans 900 px.
    assert!(!nav.mesure_segment(Cote::Second, 0, 1.0));
    assert!(!nav.mesure_chemin(Cote::Second, 900.0));
    assert!(!nav.replier_chemin(Cote::Second));
    assert!(nav.replier_chemin(Cote::Premier));
    assert!(
        !nav.replier_chemin(Cote::Premier),
        "le même repli ne change rien"
    );
    nav.derouler_plis(40.0);
    let menu = nav.menu().expect("menu des plis");
    assert_eq!(menu.ancre, Ancre::Plis);
    let Some(Ok(destinations)) = &menu.destinations else {
        panic!("destinations des plis");
    };
    let noms: Vec<&str> = destinations.iter().map(|d| d.nom.as_str()).collect();
    assert_eq!(noms, ["un", "deux"]);
    // Un autre chemin : ses segments se remesurent, l'ancien repli ne vaut plus.
    let version = nav.version_chemin();
    nav.aller(Path::new(r"Q:\autre"));
    assert!(nav.version_chemin() > version);
    assert!(nav.repli().is_none());
    assert!(nav.menu().is_none());
}

#[test]
fn nom_du_dossier_est_le_dernier_segment() {
    assert_eq!(
        nom_du_dossier(Path::new(r"E:\Visuels\PetitRenard-Logo")),
        "PetitRenard-Logo"
    );
    assert_eq!(nom_du_dossier(Path::new(r"E:\")), "E:");
}
