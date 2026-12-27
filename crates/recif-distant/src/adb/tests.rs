mod ecrire;
mod effacement;
mod ensemble;
mod gestes;
mod postes;
mod recopie;
mod regles;
mod telephone;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use super::liste::LOT;
use super::*;
use telephone::{Contenu, SERIE, Telephone, element, etat, fin_de_liste};

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(60);

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn chemin(octets: impl AsRef<[u8]>) -> CheminDistant {
    CheminDistant::new(octets).unwrap()
}

fn ouvrir(telephone: &Telephone) -> Result<SessionAdb, Panne> {
    let serie = Serie::new(SERIE).unwrap();
    SessionAdb::ouvrir(Arc::new(telephone.clone()), &serie, &jeton())
}

fn session(telephone: &Telephone) -> SessionAdb {
    ouvrir(telephone).unwrap()
}

fn lister(s: &mut SessionAdb, dossier: &str) -> (Vec<EntreeDistante>, Result<(), Panne>) {
    let mut vues = Vec::new();
    let fin = s.lister(&chemin(dossier), &jeton(), &mut |lot| {
        assert!(!lot.is_empty() && lot.len() <= LOT);
        vues.extend(lot);
        ControlFlow::Continue(())
    });
    (vues, fin)
}

fn lire(s: &mut SessionAdb, fichier: &str, au_plus: Option<u64>) -> (Vec<u8>, Result<u64, Panne>) {
    let mut lus = Vec::new();
    let fin = s.lire(&chemin(fichier), au_plus, &jeton(), &mut |bloc| {
        assert!(!bloc.is_empty() && bloc.len() <= 64 << 10);
        lus.extend(bloc);
        ControlFlow::Continue(())
    });
    (lus, fin)
}

/// Des octets dont aucun morceau ne ressemble à un autre.
fn contenu(taille: usize) -> Vec<u8> {
    let nombres = (0_u32..).flat_map(|n| n.wrapping_mul(2_654_435_761).to_be_bytes());
    nombres.take(taille).collect()
}

fn un_peu_de_tout() -> Telephone {
    Telephone::nouveau([
        ("/sdcard", Contenu::Lien("/interne")),
        ("/interne", Contenu::Dossier),
        ("/interne/a.txt", Contenu::Fichier(b"bonjour".to_vec())),
        ("/interne/dossier", Contenu::Dossier),
        ("/interne/ferme", Contenu::Ferme),
        ("/interne/muet", Contenu::SansPoints),
        ("/interne/sans-etat", Contenu::SansEtat),
        ("/interne/secret", Contenu::Secret),
        ("/interne/tube", Contenu::Tube),
        ("/interne/vers-a", Contenu::Lien("/interne/a.txt")),
        ("/interne/vers-dossier", Contenu::Lien("/interne/dossier")),
        ("/interne/casse", Contenu::Lien("/nulle/part")),
        ("/interne/boucle", Contenu::Lien("/interne/boucle")),
    ])
}

/// `LIS2` porte une erreur par entrée : celle-là se montre, et les autres aussi.
#[test]
fn une_erreur_d_une_entree_n_arrete_pas_la_liste() {
    let telephone = un_peu_de_tout();
    let mut s = session(&telephone);
    assert_eq!(s.depart(&jeton()), Ok(chemin("/sdcard")));
    let (vues, fin) = lister(&mut s, "/sdcard");
    assert_eq!(fin, Ok(()));
    let vues: Vec<_> = (vues.iter())
        .map(|e| (e.nom.affiche(), e.etat.genre, e.cible))
        .collect();
    let vues: Vec<_> = (vues.iter()).map(|(n, g, c)| (&n[..], *g, *c)).collect();
    assert_eq!(
        vues,
        [
            ("a.txt", Genre::Fichier, None),
            ("boucle", Genre::Lien, None),
            ("casse", Genre::Lien, None),
            ("dossier", Genre::Dossier, None),
            ("ferme", Genre::Dossier, None),
            ("muet", Genre::Dossier, None),
            ("sans-etat", Genre::Illisible, None),
            ("secret", Genre::Fichier, None),
            ("tube", Genre::Special, None),
            ("vers-a", Genre::Lien, Some(Genre::Fichier)),
            ("vers-dossier", Genre::Lien, Some(Genre::Dossier)),
        ]
    );
    // Un état par lien, aucun pour le reste, et une seule prise pour tout.
    let gestes = telephone.etat().gestes.clone();
    assert_eq!(gestes, [*b"LIS2", *b"STA2", *b"STA2", *b"STA2", *b"STA2"]);
    assert_eq!(telephone.compte("sync:"), 1);
}

#[test]
fn noms_accentues_espaces_et_octets_invalides() {
    let noms = [
        "Été à la mer.jpg".as_bytes(),
        b" espaces  partout ",
        b"a\\b",
        b"a:b*?",
        b"\xFF\xFE brut",
        b"ligne\nretour",
        "日本語".as_bytes(),
        "e\u{301}".as_bytes(),
        &[b'n'; 765],
    ];
    let telephone = Telephone::nouveau([("/d", Contenu::Dossier)]);
    let fichiers = noms.map(|nom| ([b"/d/", nom].concat(), Contenu::Fichier(nom.to_vec())));
    telephone.etat().arbre.extend(fichiers);
    let mut s = session(&telephone);
    let (vues, fin) = lister(&mut s, "/d");
    assert_eq!(fin, Ok(()));
    let mut attendus = noms.to_vec();
    attendus.sort_unstable();
    let recus: Vec<_> = vues.iter().map(|e| e.nom.octets()).collect();
    assert_eq!(recus, attendus);
    // Le nom reçu rend le fichier.
    for vue in &vues {
        let mut lus = Vec::<u8>::new();
        let ici = chemin("/d").joindre(&vue.nom);
        let fin = s.lire(&ici, None, &jeton(), &mut |bloc| {
            lus.extend(bloc);
            ControlFlow::Continue(())
        });
        assert_eq!(fin, Ok(vue.etat.taille));
        assert_eq!(lus, vue.nom.octets());
    }
}

#[test]
fn plus_de_quatre_gigaoctets() {
    const GRAND: u64 = (5 << 32) + 7;
    let telephone = Telephone::nouveau([
        ("/d", Contenu::Dossier),
        ("/d/film", Contenu::Dit(GRAND, contenu(200_000))),
    ]);
    let mut s = session(&telephone);
    assert_eq!(lister(&mut s, "/d").0[0].etat.taille, GRAND);
    let etat = s.etat(&chemin("/d/film"), &jeton()).unwrap();
    assert_eq!((etat.taille, etat.modifie), (GRAND, Some(5_000_000_000)));
    let (lus, fin) = lire(&mut s, "/d/film", Some(100_000));
    assert_eq!(fin, Ok(100_000));
    assert!(lus == contenu(200_000)[..100_000]);
    // Le téléphone dit « fini » bien avant : le nombre rendu le montre, comme chez un serveur.
    assert_eq!(lire(&mut s, "/d/film", None).1, Ok(200_000));
}

#[test]
fn l_etat_dit_tout() {
    let mut s = session(&un_peu_de_tout());
    let attendu = Etat {
        genre: Genre::Fichier,
        taille: 7,
        modifie: Some(5_000_000_000),
        droits: Some(0o660),
        proprietaire: Some(1000),
        groupe: Some(100),
    };
    let j = jeton();
    let vers_a = chemin("/interne/vers-a");
    assert_eq!(s.etat(&chemin("/interne/a.txt"), &j), Ok(attendu));
    assert_eq!(s.etat_suivi(&vers_a, &j), Ok(attendu));
    assert_eq!(s.etat(&vers_a, &j).unwrap().genre, Genre::Lien);
    assert_eq!(s.place(&chemin("/sdcard"), &j), Ok(None));
}

#[test]
fn chaque_refus_a_sa_panne() {
    let mut s = session(&un_peu_de_tout());
    for (dossier, attendu) in [
        ("/interne/dossier", Ok(())),
        // Rien ne vient, pas même « . » : vide, ou fermé ?
        ("/interne/muet", Ok(())),
        ("/interne/ferme", Err(Panne::DroitRefuse)),
        ("/interne/absent", Err(Panne::Introuvable)),
        ("/interne/a.txt", Err(Panne::PasUnDossier)),
        ("/interne/vers-a", Err(Panne::PasUnDossier)),
        ("/interne/casse", Err(Panne::LienSansFin)),
        ("/interne/boucle", Err(Panne::LienSansFin)),
    ] {
        assert_eq!(lister(&mut s, dossier), (Vec::new(), attendu), "{dossier}");
    }
    for (fichier, panne) in [
        ("/interne/dossier", Panne::PasUnFichier),
        // L'ouvrir retiendrait le téléphone pour toujours.
        ("/interne/tube", Panne::PasUnFichier),
        ("/interne/secret", Panne::DroitRefuse),
        ("/interne/absent", Panne::Introuvable),
        ("/interne/casse", Panne::LienSansFin),
    ] {
        assert_eq!(lire(&mut s, fichier, None).1, Err(panne), "{fichier}");
    }
    let j = jeton();
    for lien in ["/interne/casse", "/interne/boucle"] {
        assert_eq!(s.etat_suivi(&chemin(lien), &j), Err(Panne::LienSansFin));
    }
    // La session sert encore.
    assert_eq!(lire(&mut s, "/interne/vers-a", None).0, b"bonjour");
}

/// Le faux refuserait un chemin trop long en paniquant : il n'en voit aucun.
#[test]
fn un_chemin_trop_long_ne_part_pas() {
    let telephone = un_peu_de_tout();
    let long = format!("/{}", "x".repeat(1024));
    let mut s = session(&telephone);
    assert_eq!(lister(&mut s, &long).1, Err(Panne::CheminTropLong));
    assert_eq!(lire(&mut s, &long, None).1, Err(Panne::CheminTropLong));
    assert_eq!(s.etat(&chemin(&long), &jeton()), Err(Panne::CheminTropLong));
    assert!(telephone.etat().gestes.is_empty());
    // De même pour un lien dont seul le dossier tient : il se montre, sans sa cible.
    let dossier = format!("/{}", "d".repeat(1000));
    let lien = format!("{dossier}/{}", "l".repeat(100));
    let arbre = [
        (dossier.clone(), Contenu::Dossier),
        (lien, Contenu::Lien("/interne")),
    ];
    let arbre = arbre.map(|(chemin, contenu)| (chemin.into_bytes(), contenu));
    telephone.etat().arbre.extend(arbre);
    let (vues, fin) = lister(&mut s, &dossier);
    assert_eq!((vues.len(), vues[0].cible, fin), (1, None, Ok(())));
}

/// Un lien au milieu d'un grand dossier : tout arrive, dans l'ordre, chaque lien avec sa cible.
#[test]
fn un_grand_dossier_arrive_par_lots() {
    for un_lien_sur in [usize::MAX, 7] {
        let telephone = Telephone::nouveau([("/d", Contenu::Dossier)]);
        let fichiers = (0..20_000).map(|n| {
            let contenu = match n > 5000 && n % un_lien_sur == 0 {
                true => Contenu::Lien("/d"),
                false => Contenu::Tube,
            };
            (format!("/d/{n:05}").into_bytes(), contenu)
        });
        telephone.etat().arbre.extend(fichiers);
        let (vues, fin) = lister(&mut session(&telephone), "/d");
        assert_eq!((fin, vues.len()), (Ok(()), 20_000));
        assert!(vues.is_sorted_by(|a, b| a.nom < b.nom));
        for vue in vues {
            let lien = vue.etat.genre == Genre::Lien;
            assert_eq!(vue.cible, lien.then_some(Genre::Dossier));
        }
    }
}

#[test]
fn une_liste_sans_fin_s_arrete() {
    let telephone = Telephone::nouveau([]);
    for nom in [&b"."[..], b"x"] {
        let mut s = session(&telephone);
        s.elements_max = 500;
        let liste = |n: usize| {
            [
                element(nom, &etat(0, 0o100_600, 1)).repeat(n),
                fin_de_liste(),
            ]
        };
        telephone.etat().mensonge = Some(liste(500).concat());
        assert_eq!(lister(&mut s, "/d").1, Ok(()));
        telephone.etat().mensonge = Some(liste(501).concat());
        assert_eq!(lister(&mut s, "/d").1, Err(Panne::ReponseIllisible));
    }
}

/// Un lien retient tout ce qui le suit : cela aussi a une borne.
#[test]
fn ce_qu_un_lien_retient_est_borne() {
    let telephone = Telephone::nouveau([("/d", Contenu::Dossier), ("/d/lien", Contenu::Dossier)]);
    let fichiers = element(&[b'n'; 1000], &etat(0, 0o100_600, 1)).repeat(500);
    let lien = element(b"lien", &etat(0, 0o120_777, 1));
    for (debut, attendu) in [(&b""[..], Ok(())), (&lien, Err(Panne::ReponseIllisible))] {
        let mut s = session(&telephone);
        s.retenus_max = 400_000;
        telephone.etat().mensonge = Some([debut, &fichiers, &fin_de_liste()].concat());
        assert_eq!(lister(&mut s, "/d").1, attendu);
    }
}

/// Périmé avant de commencer, ou session morte : le même mot pour chaque geste, même ceux qui ne demandent rien.
#[test]
fn chaque_geste_dit_un_arret_puis_une_session_morte() {
    let telephone = un_peu_de_tout();
    let mut s = session(&telephone);
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    let c = chemin("/interne/a.txt");
    let mut tous = |j: &Jeton| {
        [
            s.depart(j).err(),
            s.etat(&c, j).err(),
            s.place(&c, j).err(),
            s.chemin_reel(&c, j).err(),
            s.cible(&c, j).err(),
            s.creer_dossier(&c, j).err(),
            s.renommer(&c, &c, j).err(),
            s.supprimer_fichier(&c, j).err(),
        ]
    };
    assert_eq!(tous(&perime), [Some(Panne::Arretee); 8]);
    telephone.etat().avant_la_coupure = 0;
    assert_eq!(tous(&jeton())[1], Some(Panne::Coupee));
    assert_eq!(tous(&jeton()), [Some(Panne::Coupee); 8]);
}

#[test]
fn un_nom_impossible_arrete_tout() {
    for nom in [&b""[..], b"a/b", b"a\0", b"/etc/passwd"] {
        let telephone = un_peu_de_tout();
        let mut s = session(&telephone);
        let liste = [element(nom, &etat(0, 0o100_600, 1)), fin_de_liste()];
        telephone.etat().mensonge = Some(liste.concat());
        assert_eq!(lister(&mut s, "/sdcard").1, Err(Panne::NomImpossible));
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
    }
}

/// Une longueur démesurée se refuse avant qu'aucune place lui soit faite, et une réponse qui n'est pas la bonne aussi.
#[test]
fn une_reponse_hors_du_protocole_ferme_la_session() {
    let long = [&b"DNT2"[..], &etat(0, 0o100_600, 1), &[0xFF; 4]].concat();
    let bloc = [&b"DATA"[..], &((64 << 10) + 1_u32).to_le_bytes()].concat();
    let phrase = [&b"FAIL"[..], &[0xFF; 4]].concat();
    let bonjour = etat(0, 0o100_600, 7);
    let etat_puis = |suite: &[u8]| [&b"STA2"[..], &bonjour, suite].concat();
    for (liste, mensonge) in [
        (true, long),
        (true, b"DENT".to_vec()),
        (false, etat_puis(&bloc)),
        (false, etat_puis(b"DATA\0\0\0\0")),
        (false, etat_puis(&phrase)),
        (false, etat_puis(b"OKAY\0\0\0\0")),
        (false, [&b"LST2"[..], &bonjour].concat()),
    ] {
        let telephone = un_peu_de_tout();
        let mut s = session(&telephone);
        telephone.etat().mensonge = Some(mensonge);
        let fin = match liste {
            true => lister(&mut s, "/sdcard").1,
            false => lire(&mut s, "/interne/a.txt", None).1.map(|_| ()),
        };
        assert_eq!(fin, Err(Panne::ReponseIllisible));
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
    }
}

#[test]
fn un_fichier_revient_entier() {
    const BLOC: usize = 64 << 10;
    for taille in [0, 1, BLOC - 1, BLOC, BLOC + 1, 5 * BLOC + 7] {
        let telephone = Telephone::nouveau([("/f", Contenu::Fichier(contenu(taille)))]);
        let mut s = session(&telephone);
        let (lus, fin) = lire(&mut s, "/f", None);
        assert_eq!(fin, Ok(taille as u64));
        assert!(lus == contenu(taille), "{taille} octets");
        // Lu jusqu'au bout, il laisse la prise prête.
        assert_eq!(telephone.compte("sync:"), 1);
        for au_plus in [0, 1, BLOC, BLOC + 1, taille, taille + 1] {
            let attendus = au_plus.min(taille);
            let (lus, fin) = lire(&mut s, "/f", Some(au_plus as u64));
            assert_eq!(fin, Ok(attendus as u64));
            assert!(lus == contenu(taille)[..attendus]);
        }
    }
}

/// Tout ce qui se demande en lecture ; chaque pas dit s'il a réussi, et rien n'arrive de travers.
fn tout_demander(s: &mut SessionAdb) -> Vec<Result<(), Panne>> {
    let (vues, liste) = lister(s, "/sdcard");
    assert!(liste.is_err() || vues.len() == 11);
    let (lus, lecture) = lire(s, "/interne/vers-a", None);
    assert!(b"bonjour".starts_with(&lus[..]));
    assert!(lecture.is_err() || lus == b"bonjour");
    let etat = s.etat(&chemin("/interne/a.txt"), &jeton()).map(|_| ());
    vec![liste, lecture.map(|_| ()), etat]
}

/// Combien de demandes réussissent quand tout se coupe après `coupe` octets ; aucune session, `None`.
fn reussis_avant(coupe: usize) -> Option<usize> {
    let telephone = un_peu_de_tout();
    telephone.etat().avant_la_coupure = coupe;
    let faits = match ouvrir(&telephone) {
        Err(panne) => {
            assert_eq!(panne, Panne::Coupee);
            return None;
        }
        Ok(mut s) => tout_demander(&mut s),
    };
    // Ce qui réussit vient avant la coupure ; elle vaut ensuite pour tout.
    let bons = faits.iter().take_while(|fait| fait.is_ok()).count();
    assert!(faits[bons..].iter().all(|fait| *fait == Err(Panne::Coupee)));
    Some(bons)
}

#[test]
fn coupe_a_chaque_octet() {
    // Chaque demande passe d'un fil à l'autre : sur un PC occupé, une coupure à la fois attendrait surtout son tour.
    const A_LA_FOIS: usize = 32;
    let telephone = un_peu_de_tout();
    assert_eq!(tout_demander(&mut session(&telephone)), [Ok(()); 3]);
    let entier = telephone.etat().envoyes;
    assert!(entier > 1500);
    let suivante = AtomicUsize::new(0);
    let une_part = || {
        let coupes = std::iter::repeat_with(|| suivante.fetch_add(1, Ordering::Relaxed));
        let coupes = coupes.take_while(|coupe| *coupe <= entier);
        coupes.map(|c| (c, reussis_avant(c))).collect::<Vec<_>>()
    };
    let mut tous: Vec<_> = thread::scope(|fils| {
        let parts = [(); A_LA_FOIS].map(|()| fils.spawn(une_part));
        parts
            .into_iter()
            .flat_map(|part| part.join().unwrap())
            .collect()
    });
    tous.sort_unstable();
    assert_eq!(tous.len(), entier + 1);
    let reussis = tous.iter().map(|(_, reussis)| *reussis);
    assert!(reussis.is_sorted(), "plus d'octets, moins de réponses");
    assert_eq!((tous[0].1, tous[entier].1), (None, Some(3)));
}

/// Arrêtée, une lecture laisse des octets en route : la prise se lâche, et la suivante n'en voit rien.
#[test]
fn un_arret_laisse_la_session_utilisable() {
    let octets = contenu(1 << 20);
    let telephone = un_peu_de_tout();
    let grand = (b"/grand".to_vec(), Contenu::Fichier(octets.clone()));
    telephone.etat().arbre.extend([grand]);
    let mut s = session(&telephone);
    let mut stop = |_: &[u8]| ControlFlow::Break(());
    let arret = s.lire(&chemin("/grand"), None, &jeton(), &mut stop);
    assert_eq!(arret, Err(Panne::Arretee));
    let arret = s.lister(
        &chemin("/sdcard"),
        &jeton(),
        &mut |_| ControlFlow::Break(()),
    );
    assert_eq!(arret, Err(Panne::Arretee));
    // Périmé pendant la lecture.
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let arret = s.lire(&chemin("/grand"), None, &j, &mut |_| {
        courante.store(1, Ordering::Release);
        ControlFlow::Continue(())
    });
    assert_eq!(arret, Err(Panne::Arretee));
    assert!(lire(&mut s, "/grand", None).0 == octets);
}
