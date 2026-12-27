mod doutes;
mod ecrire;
mod ensemble;
mod gestes;
mod laisses;
mod menteurs;
mod regles;
mod remplacer;
mod serveur;

use std::io::{self, Cursor, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use recif_core::distant::sftp::Nomme;

use super::conduite::EN_VOL_MAX;
use super::envoi::{Attente, TOUR};
use super::*;
use serveur::{Contenu, Puits, Refusee, Serveur, jeton};

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(60);

fn chemin(texte: &str) -> CheminDistant {
    CheminDistant::new(texte).unwrap()
}

fn session(serveur: &Serveur) -> SessionSftp {
    SessionSftp::ouvrir(serveur.joindre(), GARDE_FOU, &jeton()).unwrap()
}

/// Une connexion où l'on écrit pour rien, et d'où vient `sortie`.
fn a_sens_unique(sortie: impl Read + Send + 'static) -> Bouts {
    Bouts {
        flux: Box::new(Refusee),
        entree: Box::new(Puits),
        sortie: Box::new(sortie),
    }
}

/// Attend que le serveur ait reçu tout ce qui est parti : il répond dans l'ordre.
fn rejoindre(s: &mut SessionSftp) {
    s.depart(&jeton()).unwrap();
}

/// Une session dont le serveur a déjà tout dit.
fn deja_dit(octets: &[u8]) -> Result<SessionSftp, Panne> {
    let bouts = a_sens_unique(Cursor::new(octets.to_vec()));
    SessionSftp::ouvrir(bouts, GARDE_FOU, &jeton())
}

fn lister(s: &mut SessionSftp, dossier: &str) -> (Vec<EntreeDistante>, Result<(), Panne>) {
    let mut vues = Vec::new();
    let fin = s.lister(&chemin(dossier), &jeton(), &mut |lot| {
        vues.extend(lot);
        ControlFlow::Continue(())
    });
    (vues, fin)
}

fn lire(s: &mut SessionSftp, fichier: &str, au_plus: Option<u64>) -> (Vec<u8>, Result<u64, Panne>) {
    let mut lus = Vec::new();
    let fin = s.lire(&chemin(fichier), au_plus, &jeton(), &mut |bloc| {
        assert!(!bloc.is_empty());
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

fn un_peu_de_tout() -> Serveur {
    Serveur::nouveau([
        ("/", Contenu::Dossier),
        ("/srv", Contenu::Dossier),
        ("/srv/a.txt", Contenu::Fichier(b"bonjour".to_vec())),
        ("/srv/dossier", Contenu::Dossier),
        ("/srv/ferme", Contenu::Ferme),
        ("/srv/tube", Contenu::Tube),
        ("/srv/vers-a", Contenu::Lien("/srv/a.txt")),
        ("/srv/vers-dossier", Contenu::Lien("/srv/dossier")),
        ("/srv/casse", Contenu::Lien("/nulle/part")),
        ("/srv/boucle", Contenu::Lien("/srv/boucle")),
    ])
}

#[test]
fn un_dossier_se_liste_et_ses_liens_disent_leur_cible() {
    let serveur = un_peu_de_tout();
    let mut s = session(&serveur);
    assert_eq!(s.depart(&jeton()), Ok(chemin("/home/essai")));
    let (vues, fin) = lister(&mut s, "/srv");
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
            ("tube", Genre::Special, None),
            ("vers-a", Genre::Lien, Some(Genre::Fichier)),
            ("vers-dossier", Genre::Lien, Some(Genre::Dossier)),
        ]
    );
    rejoindre(&mut s);
    // Un `STAT` par lien, aucun pour le reste ; et rien ne reste ouvert là-bas.
    assert_eq!(serveur.etat().compte(17), 4);
    assert!(serveur.etat().ouvertes.is_empty());
    assert_eq!(lister(&mut s, "/srv/dossier"), (Vec::new(), Ok(())));
}

#[test]
fn l_etat_dit_tout() {
    let mut s = session(&un_peu_de_tout());
    let attendu = Etat {
        genre: Genre::Fichier,
        taille: 7,
        modifie: Some(2_400_000_000),
        droits: Some(0o644),
        proprietaire: Some(1000),
        groupe: Some(100),
    };
    let j = jeton();
    assert_eq!(s.etat(&chemin("/srv/a.txt"), &j), Ok(attendu));
    assert_eq!(s.etat_suivi(&chemin("/srv/vers-a"), &j), Ok(attendu));
    assert_eq!(
        s.etat(&chemin("/srv/vers-a"), &j).unwrap().genre,
        Genre::Lien
    );
    assert_eq!(
        s.chemin_reel(&chemin("/srv/vers-a"), &j),
        Ok(chemin("/srv/a.txt"))
    );
    assert_eq!(
        s.cible(&chemin("/srv/casse"), &j),
        Ok(b"/nulle/part".to_vec())
    );
    let place = Place {
        libre: 200 * 4096,
        total: 1000 * 4096,
    };
    assert_eq!(s.place(&chemin("/srv"), &j), Ok(Some(place)));
}

#[test]
fn chaque_refus_a_sa_panne() {
    let mut s = session(&un_peu_de_tout());
    for (dossier, panne) in [
        ("/srv/ferme", Panne::DroitRefuse),
        ("/srv/absent", Panne::Introuvable),
        ("/srv/a.txt", Panne::PasUnDossier),
        ("/srv/vers-a", Panne::PasUnDossier),
        ("/srv/casse", Panne::LienSansFin),
        ("/srv/boucle", Panne::LienSansFin),
    ] {
        assert_eq!(lister(&mut s, dossier).1, Err(panne), "{dossier}");
    }
    for (fichier, panne) in [
        ("/srv/dossier", Panne::PasUnFichier),
        // L'ouvrir retiendrait le serveur pour toujours.
        ("/srv/tube", Panne::PasUnFichier),
        ("/srv/absent", Panne::Introuvable),
        ("/srv/casse", Panne::LienSansFin),
    ] {
        assert_eq!(lire(&mut s, fichier, None).1, Err(panne), "{fichier}");
    }
    let long = format!("/{}", "x".repeat(CHEMIN_MAX));
    assert_eq!(s.etat(&chemin(&long), &jeton()), Err(Panne::NomRefuse));
    assert_eq!(s.cible(&chemin("/srv/a.txt"), &jeton()), Err(Panne::Autre));
    // La session sert encore.
    assert_eq!(lire(&mut s, "/srv/vers-a", None).0, b"bonjour");
}

#[test]
fn cinquante_mille_elements_arrivent_par_lots() {
    let serveur = Serveur::nouveau([("/grand", Contenu::Dossier)]);
    let noms = (0..50_000).map(|n| format!("/grand/{n:05}").into_bytes());
    let fichiers = noms.map(|nom| (nom, Contenu::Tube));
    serveur.etat().arbre.extend(fichiers);
    let mut s = session(&serveur);
    let (mut vus, mut plus_grand) = (0, 0);
    let fin = s.lister(&chemin("/grand"), &jeton(), &mut |lot| {
        vus += lot.len();
        plus_grand = plus_grand.max(lot.len());
        ControlFlow::Continue(())
    });
    assert_eq!((fin, vus, plus_grand), (Ok(()), 50_000, 100));
    assert_eq!(serveur.etat().compte(17), 0);
}

#[test]
fn un_nom_impossible_arrete_tout() {
    for nom in [&b""[..], b"a/b", b"a\0", b"/etc/passwd"] {
        let serveur = un_peu_de_tout();
        serveur.etat().mensonges.push(nom);
        let mut s = session(&serveur);
        assert_eq!(lister(&mut s, "/srv").1, Err(Panne::NomImpossible));
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
    }
}

/// Lectures en rafale, réponses courtes, tailles au bord des blocs : le fichier revient au même octet.
#[test]
fn un_fichier_revient_entier() {
    const BLOC: usize = 8192;
    for taille in [0, 1, BLOC - 1, BLOC, BLOC + 1, 40 * BLOC, 100 * BLOC + 7] {
        for lecture_max in [usize::MAX, 5000] {
            let serveur = Serveur::nouveau([("/f", Contenu::Fichier(contenu(taille)))]);
            serveur.etat().lecture_max = lecture_max;
            let mut s = session(&serveur);
            let (lus, fin) = lire(&mut s, "/f", None);
            assert_eq!(fin, Ok(taille as u64));
            assert!(lus == contenu(taille), "{taille} octets");
            for au_plus in [0, 1, BLOC, BLOC + 1, taille] {
                let attendus = au_plus.min(taille);
                let (lus, fin) = lire(&mut s, "/f", Some(au_plus as u64));
                assert_eq!(fin, Ok(attendus as u64));
                assert!(lus == contenu(taille)[..attendus]);
            }
            rejoindre(&mut s);
            assert!(serveur.etat().ouvertes.is_empty());
        }
    }
}

#[test]
fn les_reponses_en_desordre_rendent_le_fichier_dans_l_ordre() {
    for morceaux in [2, 9, EN_VOL_MAX] {
        for lecture_max in [usize::MAX, 3000] {
            let octets = contenu(morceaux * 8192);
            let serveur = Serveur::nouveau([("/f", Contenu::Fichier(octets.clone()))]);
            serveur.etat().a_l_envers = morceaux;
            serveur.etat().lecture_max = lecture_max;
            let (lus, fin) = lire(&mut session(&serveur), "/f", None);
            assert_eq!(fin, Ok(octets.len() as u64));
            assert!(lus == octets, "{morceaux} morceaux");
            assert_eq!(serveur.etat().a_l_envers, 0, "rien n'a été renversé");
        }
    }
}

/// Tout ce qui se demande en lecture ; chaque pas dit s'il a réussi, et rien n'arrive de travers.
fn tout_demander(s: &mut SessionSftp) -> Vec<Result<(), Panne>> {
    let j = jeton();
    let depart = s.depart(&j).map(|_| ());
    let (vues, liste) = lister(s, "/srv");
    let (lus, lecture) = lire(s, "/srv/vers-a", None);
    assert!(b"bonjour".starts_with(&lus[..]));
    assert!(liste.is_err() || vues.len() == 8);
    let etat = s.etat(&chemin("/srv/a.txt"), &j).map(|_| ());
    vec![depart, liste, lecture.map(|_| ()), etat]
}

#[test]
fn un_flux_coupe_a_chaque_octet_ne_panique_jamais() {
    let serveur = un_peu_de_tout();
    assert_eq!(tout_demander(&mut session(&serveur)), [Ok(()); 4]);
    let envoye = serveur.etat().envoye.clone();
    assert!(envoye.len() > 500);
    let mut reussis = 0;
    for coupe in 0..=envoye.len() {
        let faits = match deja_dit(&envoye[..coupe]) {
            // Avant la première réponse, c'est au flux de dire pourquoi.
            Err(panne) => {
                assert!(matches!(panne, Panne::Refuse | Panne::Coupee));
                continue;
            }
            Ok(mut s) => tout_demander(&mut s),
        };
        // Ce qui réussit vient avant la coupure ; elle vaut ensuite pour tout.
        let bons = faits.iter().take_while(|fait| fait.is_ok()).count();
        assert!(faits[bons..].iter().all(|fait| *fait == Err(Panne::Coupee)));
        assert!(bons >= reussis, "plus d'octets, moins de réponses");
        reussis = bons;
    }
    assert_eq!(reussis, 4);
}

/// Un paquet trop long, ou un `.bashrc` bavard : rien ne se lit au-delà des quatre octets qui l'annoncent.
#[test]
fn un_paquet_geant_n_est_jamais_lu() {
    struct Entete(&'static [u8]);
    impl Read for Entete {
        fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
            assert!(!self.0.is_empty(), "lu au-delà de l'en-tête");
            assert!(place.len() <= 4, "une place de {} octets", place.len());
            self.0.read(place)
        }
    }
    for debut in [
        &[0xFF; 4][..],
        &[0, 0x10, 0, 1],
        &[0; 4],
        b"Bien",
        b"\r\n\r\n",
    ] {
        let bouts = a_sens_unique(Entete(debut));
        let ouverte = SessionSftp::ouvrir(bouts, GARDE_FOU, &jeton());
        assert_eq!(ouverte.err(), Some(Panne::ReponseIllisible), "{debut:?}");
    }
}

#[test]
fn un_numero_jamais_demande_ferme_la_session() {
    let serveur = un_peu_de_tout();
    let mut s = session(&serveur);
    serveur.etat().se_trompe = true;
    let a = chemin("/srv/a.txt");
    assert_eq!(s.etat(&a, &jeton()), Err(Panne::ReponseIllisible));
    serveur.etat().se_trompe = false;
    assert_eq!(s.etat(&a, &jeton()), Err(Panne::Coupee));
}

/// Un serveur qui se tait : la patience finit, ou l'utilisateur arrête avant.
#[test]
fn un_serveur_muet_ne_retient_personne() {
    struct Muet(std::sync::mpsc::Receiver<()>);
    impl Read for Muet {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    let court = Duration::ZERO;
    for (patience, jeton, panne) in [
        // Pas encore joint : il n'a pas cessé de répondre.
        (court, jeton(), Panne::ConnexionEchouee),
        (GARDE_FOU, perime, Panne::Arretee),
    ] {
        let (_vivant, attente) = std::sync::mpsc::channel();
        let ouverte = SessionSftp::ouvrir(a_sens_unique(Muet(attente)), patience, &jeton);
        assert_eq!(ouverte.err(), Some(panne));
    }
}

/// Joint, puis bloqué : là, il ne répond plus, et la session finit.
#[test]
fn un_serveur_qui_se_fige_est_muet() {
    let serveur = un_peu_de_tout();
    let mut s = session(&serveur);
    serveur.etat().muet = true;
    s.conduite.patience = Duration::ZERO;
    assert_eq!(s.depart(&jeton()), Err(Panne::Muet));
    assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
}

/// L'heure est donnée : rien n'attend ici.
#[test]
fn une_ligne_lente_n_est_pas_un_silence() {
    let debut = Instant::now();
    let apres = |secondes| debut + Duration::from_secs(secondes);
    let mut attente = Attente::nouvelle(Duration::from_secs(30), debut, 0);
    assert_eq!(attente.tour(debut, 0), Ok(TOUR));
    // Un octet toutes les vingt secondes : il vit.
    for n in 1..10 {
        assert_eq!(attente.tour(apres(20 * n), n), Ok(TOUR));
    }
    assert_eq!(attente.tour(apres(180 + 29), 9), Ok(TOUR));
    assert_eq!(attente.tour(apres(180 + 30), 9), Err(Panne::Muet));
}

/// Arrêtée, une lecture laisse des réponses en route : la suite les jette, et la session sert encore.
#[test]
fn un_arret_laisse_la_session_utilisable() {
    let octets = contenu(30 * 8192);
    let serveur = un_peu_de_tout();
    let grand = (b"/srv/grand".to_vec(), Contenu::Fichier(octets.clone()));
    serveur.etat().arbre.extend([grand]);
    let mut s = session(&serveur);
    let j = jeton();
    let arret = s.lire(&chemin("/srv/grand"), None, &j, &mut |_| {
        ControlFlow::Break(())
    });
    assert_eq!(arret, Err(Panne::Arretee));
    let arret = s.lister(&chemin("/srv"), &j, &mut |_| ControlFlow::Break(()));
    assert_eq!(arret, Err(Panne::Arretee));
    assert!(lire(&mut s, "/srv/grand", None).0 == octets);
    rejoindre(&mut s);
    assert!(serveur.etat().ouvertes.is_empty());
}

/// Arrêtée pendant une ouverture, la poignée arrive quand même, plus tard : elle se referme.
#[test]
fn une_poignee_arrivee_trop_tard_se_referme() {
    let serveur = un_peu_de_tout();
    let mut s = session(&serveur);
    for liste in [true, false] {
        let courante = Arc::new(AtomicU64::new(0));
        serveur.etat().arreter_a_l_ouverture = Some(courante.clone());
        let j = Jeton::new(courante, 0);
        let arret = match liste {
            true => s.lister(&chemin("/srv"), &j, &mut |_| ControlFlow::Continue(())),
            false => {
                let a = chemin("/srv/a.txt");
                s.lire(&a, None, &j, &mut |_| ControlFlow::Continue(()))
                    .map(|_| ())
            }
        };
        assert_eq!(arret, Err(Panne::Arretee));
        assert_eq!(serveur.etat().ouvertes.len(), 1);
        // La première réponse apporte la poignée, la seconde vient après qu'elle s'est refermée.
        rejoindre(&mut s);
        rejoindre(&mut s);
        assert!(serveur.etat().ouvertes.is_empty());
    }
}

/// Un serveur sans aucune extension : des lectures de 32 Kio, et sa place reste inconnue.
#[test]
fn un_serveur_sans_extension_se_lit_aussi() {
    let octets = contenu(100_000);
    let serveur = Serveur::nouveau([("/f", Contenu::Fichier(octets.clone()))]);
    serveur.etat().extensions.clear();
    let mut s = session(&serveur);
    assert!(lire(&mut s, "/f", None).0 == octets);
    // Quatre blocs, et la fin du dernier.
    assert_eq!(serveur.etat().compte(5), 5);
    assert_eq!(s.place(&chemin("/f"), &jeton()), Ok(None));
    assert_eq!(serveur.etat().compte(200), 0);
}

/// La connexion tombe quand la lecture finit, juste avant de refermer le fichier : il est lu, et c'est tout ce qui compte.
#[test]
fn une_coupure_apres_la_fin_ne_perd_pas_le_fichier() {
    struct Rompue(Box<dyn Write + Send>);
    impl Write for Rompue {
        fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
            // Le genre du paquet : `CLOSE`.
            match octets[4] {
                4 => Err(io::ErrorKind::BrokenPipe.into()),
                _ => self.0.write(octets),
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut bouts = un_peu_de_tout().joindre();
    bouts.entree = Box::new(Rompue(bouts.entree));
    let mut s = SessionSftp::ouvrir(bouts, GARDE_FOU, &jeton()).unwrap();
    let lus = lire(&mut s, "/srv/a.txt", None);
    assert_eq!(lus, (b"bonjour".to_vec(), Ok(7)));
    assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
}
