//! Ce qu'un serveur peut faire de travers sans couper : mentir, ne rien lire, ou ne pas tout dire.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, channel};

use super::*;

/// Une liste faite de `.` et `..` ne rappelle jamais l'appelant : c'est à la session de s'arrêter.
#[test]
fn des_lots_de_points_ne_tournent_pas_sans_fin() {
    let serveur = un_peu_de_tout();
    serveur.etat().que_des_points = true;
    let (vues, fin) = lister(&mut session(&serveur), "/srv");
    assert_eq!((vues.len(), fin), (0, Err(Panne::ReponseIllisible)));
}

/// Un nom de la taille d'un paquet n'en est pas un : le retenir, ou le montrer, coûterait trop.
#[test]
fn un_nom_geant_n_est_pas_un_nom() {
    for (longueur, attendu) in [(4096, Ok(())), (4097, Err(Panne::NomImpossible))] {
        let serveur = Serveur::nouveau([("/srv", Contenu::Dossier)]);
        serveur.etat().mensonges = vec![vec![b'x'; longueur].leak()];
        let (vues, fin) = lister(&mut session(&serveur), "/srv");
        assert_eq!((vues.len(), fin), (usize::from(attendu.is_ok()), attendu));
    }
}

/// Des noms sans fin ne remplissent pas la mémoire, même permis un par un.
#[test]
fn un_dossier_ne_retient_pas_des_noms_sans_fin() {
    let serveur = Serveur::nouveau([("/srv", Contenu::Dossier)]);
    serveur.etat().mensonges = vec![b"dix-octets"; 5];
    let mut s = session(&serveur);
    s.noms_max = 50;
    assert_eq!(lister(&mut s, "/srv").1, Ok(()));
    let mut s = session(&serveur);
    s.noms_max = 49;
    assert_eq!(lister(&mut s, "/srv").1, Err(Panne::ReponseIllisible));
}

/// Un lien au chemin démesuré se montre, sans que sa cible se demande.
#[test]
fn un_lien_trop_profond_ne_se_demande_pas() {
    let dossier = "/".to_owned() + &["d"; CHEMIN_MAX / 2 - 100].join("/");
    let serveur = Serveur::nouveau([]);
    let lien = dossier.clone() + "/" + &"x".repeat(1000);
    serveur.etat().arbre.extend([
        (dossier.clone().into_bytes(), Contenu::Dossier),
        (lien.into_bytes(), Contenu::Lien("/srv")),
    ]);
    let (vues, fin) = lister(&mut session(&serveur), &dossier);
    assert_eq!((vues.len(), fin), (1, Ok(())));
    assert_eq!(vues[0].cible, None);
    assert_eq!(serveur.etat().compte(17), 0);
}

/// Des octets venus d'après la fin annoncée : le fichier a un trou, il n'est pas entier.
#[test]
fn une_fin_avant_d_autres_octets_n_est_pas_une_fin() {
    let serveur = Serveur::nouveau([("/f", Contenu::Fichier(contenu(5 * 8192)))]);
    serveur.etat().a_l_envers = 5;
    serveur.etat().fin_menteuse = Some(2 * 8192);
    let mut s = session(&serveur);
    let (lus, fin) = lire(&mut s, "/f", None);
    assert_eq!((lus.len(), fin), (2 * 8192, Err(Panne::AChange)));
    assert_eq!(s.depart(&jeton()), Ok(chemin("/home/essai")));
}

#[test]
fn la_place_refusee_ou_introuvable() {
    let serveur = un_peu_de_tout();
    let mut s = session(&serveur);
    let j = jeton();
    assert_eq!(s.place(&chemin("/srv/casse"), &j), Err(Panne::LienSansFin));
    assert_eq!(s.place(&chemin("/srv/rien"), &j), Err(Panne::Introuvable));
    serveur.etat().refuse_la_place = true;
    assert_eq!(s.place(&chemin("/srv"), &j), Ok(None));
}

/// Sans le mode, rien ne dit si c'est un fichier ou un tube : ne pas l'ouvrir, et ne pas prétendre le savoir.
#[test]
fn sans_mode_rien_ne_s_affirme() {
    let serveur = un_peu_de_tout();
    serveur.etat().sans_mode = true;
    let mut s = session(&serveur);
    assert_eq!(
        lire(&mut s, "/srv/a.txt", None).1,
        Err(Panne::NonPrisEnCharge)
    );
    assert_eq!(serveur.etat().compte(3), 0);
}

/// L'appelant panique au milieu d'une lecture : les réponses en route ne passent pas pour celles d'après.
#[test]
fn une_panique_ne_melange_pas_les_reponses() {
    let serveur = un_peu_de_tout();
    let grand = (b"/srv/grand".to_vec(), Contenu::Fichier(contenu(20 * 8192)));
    serveur.etat().arbre.extend([grand]);
    let mut s = session(&serveur);
    let panique = catch_unwind(AssertUnwindSafe(|| {
        s.lire(&chemin("/srv/grand"), None, &jeton(), &mut |_| {
            panic!("exprès")
        })
    }));
    assert!(panique.is_err());
    assert_eq!(s.depart(&jeton()), Ok(chemin("/home/essai")));
}

/// Un tube que plus personne ne vide : y écrire attend, jusqu'à ce que la connexion se ferme.
struct Bouche(Receiver<()>);

impl Write for Bouche {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        let _ = self.0.recv();
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Rien ne part, et personne ne parle : l'arrêt demandé rend la main.
#[test]
fn une_ecriture_qui_attend_se_laisse_arreter() {
    let (_ouvert, bouche) = channel();
    let (_vivant, silence) = channel();
    let mut bouts = a_sens_unique(Silence(silence));
    bouts.entree = Box::new(Bouche(bouche));
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    let ouverte = SessionSftp::ouvrir(bouts, GARDE_FOU, &perime);
    assert_eq!(ouverte.err(), Some(Panne::Arretee));
}

struct Silence(Receiver<()>);

impl Read for Silence {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        let _ = self.0.recv();
        Ok(0)
    }
}

/// Un serveur qui répond d'avance, sans jamais rien lire : nos demandes s'entassent, puis la patience finit.
#[test]
fn repondre_sans_lire_ne_retient_personne() {
    let mut dites = Accueil {
        version: VERSION,
        extensions: Vec::new(),
    }
    .ecrire();
    dites.extend(Reponse::Poignee(b"p").ecrire(0));
    let numeros = 1_u32..;
    let lots = numeros.flat_map(|numero| {
        let nom = Nomme {
            nom: b"x",
            attributs: Attributs::default(),
        };
        Reponse::Noms(vec![nom]).ecrire(numero)
    });
    let (_ouvert, bouche) = channel();
    let mut bouts = a_sens_unique(SansFin(dites.into_iter().chain(lots)));
    bouts.entree = Box::new(Bouche(bouche));
    let mut s = SessionSftp::ouvrir(bouts, GARDE_FOU, &jeton()).unwrap();
    s.conduite.patience = Duration::from_millis(200);
    let mut lots = 0;
    let fin = s.lister(&chemin("/srv"), &jeton(), &mut |_| {
        lots += 1;
        assert!(lots < 10_000, "les demandes s'entassent sans fin");
        ControlFlow::Continue(())
    });
    assert_eq!(fin, Err(Panne::Muet));
}

struct SansFin<I>(I);

impl<I: Iterator<Item = u8>> Read for SansFin<I> {
    fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
        let octets = place.iter_mut().zip(&mut self.0);
        Ok(octets.map(|(place, octet)| *place = octet).count())
    }
}

/// La réponse d'une autre demande ne passe pas pour celle que l'on vient de poser.
#[test]
fn chaque_reponse_va_a_sa_demande() {
    let mut s = session(&un_peu_de_tout());
    let autre = Demande::CheminReel(b"/srv");
    s.conduite.demander(&autre, &jeton()).unwrap();
    let rendu = s.conduite.poser(&autre, &jeton(), |_| Some(()));
    assert_eq!(rendu, Err(Panne::ReponseIllisible));
}
