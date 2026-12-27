//! Envoyer plusieurs petits fichiers à la fois : les promesses d'un seul, pour chacun.

use std::cell::RefCell;

use recif_core::distant::nom_provisoire;

use super::ecrire::{BLOC, a_chaque_octet, laisses, session_notee, un_dossier};
use super::*;
use crate::ensemble::Petit;
use crate::ensemble::Sort::{self, *};

const MODIFIE: i64 = 1_700_000_000;

fn petit(rang: u64, octets: Vec<u8>) -> Petit {
    Petit {
        provisoire: chemin("/srv/d").joindre(&nom_provisoire(100 + rang)),
        arrivee: chemin(format!("/srv/d/f{rang}").as_str()),
        octets,
        voulu: Voulu {
            modifie: Some(MODIFIE),
            droits: None,
        },
    }
}

fn petits(combien: u64) -> Vec<Petit> {
    let octets = |rang| contenu(rang as usize * 7);
    (0..combien).map(|rang| petit(rang, octets(rang))).collect()
}

fn est_la(sort: &Sort) -> bool {
    matches!(sort, La { .. })
}

/// Rien ne dit « là » d'un fichier absent ou incomplet, ni « refusé » ou « pas parti » d'un fichier arrivé.
fn juger_les_sorts(serveur: &Serveur, petits: &[Petit], sorts: &[Sort]) {
    let etat = serveur.etat();
    for (petit, sort) in petits.iter().zip(sorts) {
        let la = etat.fichier(&petit.arrivee.affiche());
        assert!(la.is_none_or(|la| la == petit.octets), "à moitié écrit");
        match sort {
            La { .. } => assert!(la.is_some()),
            Refuse(_) | PasParti => assert!(la.is_none()),
            Incertain(_) => {}
        }
    }
}

#[test]
fn ils_arrivent_tous_etape_par_etape() {
    let toutes = un_dossier().etat().extensions.clone();
    for extensions in [toutes, Vec::new()] {
        let serveur = un_dossier();
        serveur.etat().extensions = extensions;
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&serveur, ici.path());
        let mut envoyes = petits(50);
        envoyes[7].octets = contenu(5 * BLOC + 3);
        envoyes[9].voulu.droits = Some(0o640);
        let avant = serveur.etat().demandes.len();
        let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
        assert_eq!(fait, Ok(()));
        rejoindre(&mut s);
        for (rang, (petit, sort)) in envoyes.iter().zip(&sorts).enumerate() {
            let droits = if rang == 9 { 0o640 } else { 0o644 };
            let La { ecrit, droits: la } = sort else {
                panic!("{rang} : {sort:?}");
            };
            assert_eq!(*la, Some(droits));
            assert_eq!(ecrit.taille, petit.octets.len() as u64);
            assert_eq!(ecrit.modifie, Some(MODIFIE));
            // Vérifié avant que quiconque d'autre puisse le lire.
            assert_eq!(ecrit.droits, Some(0o600));
        }
        juger_les_sorts(&serveur, &envoyes, &sorts);
        let etat = serveur.etat();
        assert_eq!(etat.ecriture.naissances, [0o600; 50]);
        assert!(etat.provisoires().is_empty() && etat.ouvertes.is_empty());
        assert!(!ici.path().join("ailleurs.json").exists());
        // Chaque étape pour tous à la fois : leur nombre ne dépend pas de celui des fichiers.
        let mut etapes = etat.demandes[avant..].to_vec();
        etapes.dedup();
        assert!(etapes.len() <= 15, "{etapes:?}");
    }
    let serveur = un_dossier();
    assert_eq!(
        session(&serveur).envoyer_ensemble(&[], &jeton()),
        (Vec::new(), Ok(()))
    );
}

/// Pris avant l'envoi, ou juste avant le renommage : celui-là seul est refusé, et rien n'est écrasé.
#[test]
fn un_nom_pris_n_arrete_que_le_sien() {
    let serveur = un_dossier();
    let autre = || Contenu::Fichier(b"autre".to_vec());
    serveur.etat().poser("/srv/d/f3", autre());
    serveur
        .etat()
        .poser("/srv/d/f4", Contenu::Lien("/nulle/part"));
    let poser = move |etat: &mut serveur::Etat| etat.poser("/srv/d/f5", autre());
    serveur.etat().ecriture.avant = Some((18, Box::new(poser)));
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&serveur, ici.path());
    let envoyes = petits(10);
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert_eq!(fait, Ok(()));
    for (rang, sort) in sorts.iter().enumerate() {
        match rang {
            3..=5 => assert_eq!(*sort, Refuse(Panne::NomPris)),
            _ => assert!(est_la(sort), "{rang} : {sort:?}"),
        }
    }
    rejoindre(&mut s);
    let etat = serveur.etat();
    for pris in ["/srv/d/f3", "/srv/d/f5"] {
        assert_eq!(etat.fichier(pris), Some(&b"autre"[..]));
    }
    // Ceux-là n'ont même pas été envoyés.
    assert_eq!(etat.ecriture.naissances.len(), 8);
    assert!(etat.provisoires().is_empty() && etat.ouvertes.is_empty());
    assert!(!ici.path().join("ailleurs.json").exists());
}

/// Un provisoire déjà là n'est pas à nous, et un dossier absent ne se crée pas.
#[test]
fn ce_qui_ne_peut_pas_naitre_se_refuse() {
    let serveur = un_dossier();
    let envoyes = petits(3);
    let deja = envoyes[1].provisoire.affiche();
    serveur
        .etat()
        .poser(&deja, Contenu::Fichier(b"autre".to_vec()));
    let mut s = session(&serveur);
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert_eq!(fait, Ok(()));
    assert!(est_la(&sorts[0]) && est_la(&sorts[2]));
    assert!(matches!(sorts[1], Refuse(_)));
    assert_eq!(serveur.etat().fichier(&deja), Some(&b"autre"[..]));

    let absent = |nom: &str| chemin("/srv/absent").joindre(&chemin(nom).nom().unwrap());
    let mut perdus = petits(2);
    for petit in &mut perdus {
        petit.provisoire = absent(&petit.provisoire.affiche());
        petit.arrivee = absent(&petit.arrivee.affiche());
    }
    let refuses = vec![Refuse(Panne::Introuvable); 2];
    assert_eq!(s.envoyer_ensemble(&perdus, &jeton()), (refuses, Ok(())));

    // Ni un nom qui n'est pas provisoire, ni un autre dossier.
    let mut faux = petits(3);
    faux[1].provisoire = chemin("/srv/d/voisin");
    faux[2].arrivee = chemin("/srv/f2");
    faux[0].arrivee = chemin("/srv/d/neuf");
    let (sorts, fait) = s.envoyer_ensemble(&faux, &jeton());
    assert_eq!(fait, Ok(()));
    assert!(est_la(&sorts[0]));
    assert_eq!(sorts[1..], [Refuse(Panne::Interne); 2]);
    assert_eq!(
        serveur.etat().fichier("/srv/d/voisin"),
        Some(&b"voisin"[..])
    );
}

/// Un disque plein, ou qui n'a pas tout pris : ceux qui n'y tiennent pas sont refusés et effacés.
#[test]
fn un_disque_qui_refuse_ne_laisse_rien() {
    use recif_core::distant::sftp::statut;
    for vidage in [None, Some(statut::ECHEC)] {
        let serveur = un_dossier();
        match vidage {
            None => serveur.etat().ecriture.place = Some(100),
            vidage => serveur.etat().ecriture.vidage = vidage,
        }
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&serveur, ici.path());
        let envoyes = petits(20);
        let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
        assert_eq!(fait, Ok(()));
        assert!(sorts.contains(&Refuse(Panne::Autre)));
        assert_eq!(sorts.iter().any(est_la), vidage.is_none());
        juger_les_sorts(&serveur, &envoyes, &sorts);
        rejoindre(&mut s);
        let etat = serveur.etat();
        assert!(etat.provisoires().is_empty() && etat.ouvertes.is_empty());
        assert!(!ici.path().join("ailleurs.json").exists());
    }
}

/// Un hôte qui dit « fait » sans rien faire, ou « échec » en ayant donné le nom.
#[test]
fn un_menteur_ne_fait_pas_dire_que_c_est_la() {
    for a_moitie in [false, true] {
        let serveur = un_dossier();
        match a_moitie {
            true => serveur.etat().ecriture.a_moitie = true,
            false => serveur.etat().ecriture.ment = true,
        }
        let mut s = session(&serveur);
        let (sorts, fait) = s.envoyer_ensemble(&petits(5), &jeton());
        assert!(sorts[1..].iter().all(est_la));
        match a_moitie {
            true => {
                assert!(matches!(sorts[0], Incertain(_)));
                assert_eq!(fait, Err(Panne::Incertaine));
                assert_eq!(s.etat(&chemin("/srv"), &jeton()), Err(Panne::Coupee));
            }
            false => assert_eq!((sorts[0], fait), (Refuse(Panne::Autre), Ok(()))),
        }
    }
}

/// Coupé n'importe où, chaque nom final est entier ou absent, et chaque provisoire laissé est au carnet.
#[test]
fn coupe_a_chaque_octet_rien_n_est_a_moitie() {
    let sorts = RefCell::new(Vec::new());
    a_chaque_octet(
        |s| {
            let (rendus, fait) = s.envoyer_ensemble(&petits(3), &jeton());
            *sorts.borrow_mut() = rendus;
            fait
        },
        |serveur, ici, fait| {
            let sorts = sorts.borrow();
            juger_les_sorts(serveur, &petits(3), &sorts);
            match fait {
                Ok(()) => assert!(sorts.iter().all(est_la)),
                Err(panne) => {
                    assert_eq!(panne, Panne::Coupee);
                    assert!(!sorts.iter().any(|sort| matches!(sort, Refuse(_))));
                }
            }
            let notes = laisses(ici, "/srv/d");
            for reste in serveur.etat().provisoires() {
                assert!(notes.contains(&chemin(reste.as_str())), "oublié là-bas");
            }
        },
        |_| {},
    );
}

/// Arrêté à chaque étape : plus rien ne part vers sa place, rien ne reste, et la session sert encore.
#[test]
fn un_arret_ne_laisse_rien() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    let avant = serveur.etat().demandes.len();
    s.envoyer_ensemble(&petits(40), &jeton()).1.unwrap();
    let mut genres = serveur.etat().demandes[avant..].to_vec();
    genres.sort_unstable();
    genres.dedup();
    assert!(genres.len() >= 7, "{genres:?}");
    for genre in genres {
        let serveur = un_dossier();
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&serveur, ici.path());
        let courante = Arc::new(AtomicU64::new(0));
        let j = Jeton::new(courante.clone(), 0);
        let arreter = move |_: &mut serveur::Etat| courante.store(1, Ordering::Release);
        serveur.etat().ecriture.avant = Some((genre, Box::new(arreter)));
        let envoyes = petits(40);
        let (sorts, fait) = s.envoyer_ensemble(&envoyes, &j);
        // Vu au dernier moment, l'arrêt n'a plus rien à arrêter.
        let tous = sorts.iter().all(est_la);
        assert_eq!(fait.is_ok(), tous, "{genre} : {fait:?}");
        assert!(tous || fait == Err(Panne::Arretee), "{genre} : {fait:?}");
        juger_les_sorts(&serveur, &envoyes, &sorts);
        rejoindre(&mut s);
        let etat = serveur.etat();
        assert!(etat.provisoires().is_empty(), "{genre}");
        assert!(etat.ouvertes.is_empty(), "{genre}");
        assert!(!ici.path().join("ailleurs.json").exists(), "{genre}");
    }
}

/// Une ligne qui met `delai` à prendre chaque gros paquet, et dont le premier déclenche l'arrêt.
struct Lente {
    vers: Box<dyn Write + Send>,
    delai: Duration,
    courante: Arc<AtomicU64>,
    /// Le poids des gros paquets partis.
    partis: Arc<AtomicU64>,
}

impl Write for Lente {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        if octets.len() > 4096 {
            std::thread::sleep(self.delai);
            self.courante.store(1, Ordering::Release);
            (self.partis).fetch_add(octets.len() as u64, Ordering::Relaxed);
        }
        self.vers.write_all(octets).map(|()| octets.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.vers.flush()
    }
}

/// Arrêté sur une ligne lente : 2 Mio au plus restent à partir, chaque fichier ouvert se referme et s'efface, et la session sert encore.
#[test]
fn un_arret_sur_une_ligne_lente_efface_tout() {
    for (combien, taille, morceau, delai) in
        [(64, 60 << 10, 32 << 10, 70), (16, 255 << 10, 255 << 10, 50)]
    {
        let serveur = un_dossier();
        serveur.etat().extensions.clear();
        let courante = Arc::new(AtomicU64::new(0));
        let partis = Arc::new(AtomicU64::new(0));
        let mut bouts = serveur.joindre();
        bouts.entree = Box::new(Lente {
            vers: bouts.entree,
            delai: Duration::from_millis(delai),
            courante: courante.clone(),
            partis: partis.clone(),
        });
        let mut s = SessionSftp::ouvrir(bouts, GARDE_FOU, &jeton()).unwrap();
        s.ecriture = morceau;
        let envoyes: Vec<_> = (0..combien)
            .map(|rang| petit(rang, contenu(taille)))
            .collect();
        let (sorts, fait) = s.envoyer_ensemble(&envoyes, &Jeton::new(courante, 0));
        assert_eq!(fait, Err(Panne::Arretee));
        assert!(sorts.iter().all(|sort| *sort == PasParti));
        rejoindre(&mut s);
        let etat = serveur.etat();
        assert!(etat.provisoires().is_empty() && etat.ouvertes.is_empty());
        let partis = partis.load(Ordering::Relaxed);
        assert!(partis <= (2 << 20) + (32 << 10), "{partis} octets en vol");
    }
}
