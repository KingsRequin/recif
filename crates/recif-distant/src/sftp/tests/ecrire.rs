//! Envoyer un fichier, et le mettre à sa place.

use std::path::Path;

use recif_core::distant::{Alias, Hote, nom_provisoire};

use super::*;
use crate::carnet::{Carnet, Suivi};

/// Ce que porte une écriture du faux serveur.
pub const BLOC: usize = 8192;

pub fn provisoire(dossier: &str) -> CheminDistant {
    chemin(dossier).joindre(&nom_provisoire(7))
}

pub fn un_dossier() -> Serveur {
    Serveur::nouveau([
        ("/", Contenu::Dossier),
        ("/srv", Contenu::Dossier),
        ("/srv/d", Contenu::Dossier),
        ("/srv/d/voisin", Contenu::Fichier(b"voisin".to_vec())),
    ])
}

pub fn envoyer(s: &mut SessionSftp, dossier: &str, octets: &[u8]) -> Result<Etat, Panne> {
    envoyer_avec(s, dossier, octets, &Voulu::default(), &jeton())
}

pub fn envoyer_avec(
    s: &mut SessionSftp,
    dossier: &str,
    octets: &[u8],
    voulu: &Voulu,
    j: &Jeton,
) -> Result<Etat, Panne> {
    let taille = octets.len() as u64;
    let source = &mut Cursor::new(octets);
    s.ecrire_provisoire(&provisoire(dossier), source, taille, voulu, j, &mut |_| {})
}

/// Une session qui note au carnet de ce dossier.
pub fn session_notee(serveur: &Serveur, ici: &Path) -> SessionSftp {
    let carnet = Arc::new(Carnet::nouveau(ici.join("ailleurs.json")));
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    let mut s = session(serveur);
    s.noter_dans(Suivi::nouveau(carnet, hote));
    s
}

pub fn laisses(ici: &Path, dossier: &str) -> Vec<CheminDistant> {
    let carnet = Arc::new(Carnet::nouveau(ici.join("ailleurs.json")));
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    Suivi::nouveau(carnet, hote).laisses(&chemin(dossier))
}

#[test]
fn un_fichier_arrive_entier() {
    let toutes = un_dossier().etat().extensions.clone();
    for extensions in [toutes, Vec::new()] {
        for taille in [0, 1, BLOC - 1, BLOC, BLOC + 1, 100 * BLOC + 7] {
            let serveur = un_dossier();
            serveur.etat().extensions = extensions.clone();
            let mut s = session(&serveur);
            let octets = contenu(taille);
            let voulu = Voulu {
                modifie: Some(1_700_000_000),
                droits: None,
            };
            let mut avances = Vec::new();
            let etat = s.ecrire_provisoire(
                &provisoire("/srv/d"),
                &mut Cursor::new(&octets),
                taille as u64,
                &voulu,
                &jeton(),
                &mut |n| avances.push(n),
            );
            let etat = etat.unwrap();
            assert_eq!((etat.genre, etat.taille), (Genre::Fichier, taille as u64));
            assert_eq!(etat.modifie, Some(1_700_000_000));
            assert_eq!(etat.droits, Some(0o600));
            assert!(avances.is_sorted());
            assert_eq!(avances.last().copied().unwrap_or(0), taille as u64);
            // Personne d'autre n'a pu le lire pendant qu'il s'écrivait.
            assert_eq!(serveur.etat().ecriture.naissances, [0o600]);
            let vidages = usize::from(!extensions.is_empty());
            assert_eq!(serveur.etat().ecriture.vidages, vidages);
            assert!(serveur.etat().fichier("/srv/d/f").is_none());

            s.mettre_en_place(&provisoire("/srv/d"), &chemin("/srv/d/f"), &jeton())
                .unwrap();
            assert!(serveur.etat().fichier("/srv/d/f") == Some(&octets));
            assert_eq!(serveur.etat().fiche("/srv/d/f").droits, Some(0o644));
            assert!(serveur.etat().provisoires().is_empty());
            assert!(serveur.etat().ouvertes.is_empty());
        }
    }
}

#[test]
fn les_droits_voulus_et_une_date_impossible() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    let voulu = Voulu {
        modifie: Some(-5),
        droits: Some(0o640),
    };
    let etat = envoyer_avec(&mut s, "/srv/d", b"x", &voulu, &jeton()).unwrap();
    // Avant 1970, le protocole ne sait pas le dire : la date reste celle de l'hôte.
    assert_eq!(etat.modifie, Some(2_400_000_000));
    let (p, f) = (provisoire("/srv/d"), chemin("/srv/d/f"));
    assert_eq!(s.mettre_en_place(&p, &f, &jeton()), Ok(()));
    assert_eq!(serveur.etat().fiche("/srv/d/f").droits, Some(0o640));

    // Un hôte qui refuse de les poser n'empêche rien : le fichier garde ceux de son compte seul.
    let serveur = un_dossier();
    serveur.etat().ecriture.sans_reglage = true;
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"x").unwrap();
    assert_eq!(s.mettre_en_place(&p, &f, &jeton()), Ok(()));
    assert_eq!(serveur.etat().fiche("/srv/d/f").droits, Some(0o600));
}

/// Tout ce que l'envoi demande, coupé après chaque octet reçu, puis envoyé, par le serveur.
pub fn a_chaque_octet(
    faire: impl Fn(&mut SessionSftp) -> Result<(), Panne>,
    juger: impl Fn(&Serveur, &Path, Result<(), Panne>),
    preparer: impl Fn(&Serveur),
) {
    for sens in [true, false] {
        let regler = |serveur: &Serveur, coupe: usize| {
            let mut etat = serveur.etat();
            match sens {
                true => etat.ecriture.recoit = Some(coupe),
                false => etat.ecriture.envoie = Some(coupe),
            }
        };
        let mut coupe = 0;
        loop {
            let ici = tempfile::tempdir().unwrap();
            let serveur = un_dossier();
            preparer(&serveur);
            let mut s = session_notee(&serveur, ici.path());
            regler(&serveur, coupe);
            let fait = faire(&mut s);
            drop(s);
            let reussi = fait.is_ok();
            juger(&serveur, ici.path(), fait);
            // Il restait de quoi passer : plus loin, plus rien ne se coupe.
            let mut etat = serveur.etat();
            let reste = match sens {
                true => etat.ecriture.recoit.take(),
                false => etat.ecriture.envoie.take(),
            };
            if reussi && reste > Some(0) {
                break;
            }
            coupe += 1;
            assert!(coupe < 10_000, "il ne réussit jamais");
        }
        assert!(coupe > 200, "{coupe} coupures seulement");
    }
}

/// Coupé n'importe où, le nom final n'existe pas, ou bien il porte tout ; et le provisoire laissé est au carnet.
#[test]
fn le_nom_final_n_apparait_qu_entier() {
    let octets = contenu(40);
    a_chaque_octet(
        |s| {
            envoyer(s, "/srv/d", &octets)?;
            s.mettre_en_place(&provisoire("/srv/d"), &chemin("/srv/d/f"), &jeton())
        },
        |serveur, ici, fait| {
            let etat = serveur.etat();
            let arrive = etat.fichier("/srv/d/f");
            assert!(arrive.is_none_or(|la| la == octets), "à moitié écrit");
            match fait {
                Ok(()) => assert!(arrive.is_some()),
                // Jamais « c'est pris » ni « c'est refusé » : on ne sait pas.
                Err(panne) => assert_eq!(panne, Panne::Coupee),
            }
            assert_eq!(etat.fichier("/srv/d/voisin"), Some(&b"voisin"[..]));
            if !etat.provisoires().is_empty() {
                assert_eq!(laisses(ici, "/srv/d"), [provisoire("/srv/d")]);
            }
        },
        |_| {},
    );
}

#[test]
fn une_source_qui_change_n_arrive_pas() {
    struct Illisible;
    impl Read for Illisible {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    let grand = contenu(50 * BLOC);
    for (source, taille, panne) in [
        (
            &mut Cursor::new(&grand[..]) as &mut dyn Read,
            50 * BLOC + 1,
            Panne::AChange,
        ),
        (&mut Cursor::new(&grand[..]), 50 * BLOC - 1, Panne::AChange),
        (&mut Cursor::new(&b""[..]), 1, Panne::AChange),
        (&mut Cursor::new(&b"x"[..]), 0, Panne::AChange),
        (&mut Illisible, 10, Panne::SourceIllisible),
        (
            &mut Cursor::new(&grand[..]).chain(Illisible),
            60 * BLOC,
            Panne::SourceIllisible,
        ),
    ] {
        let serveur = un_dossier();
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&serveur, ici.path());
        let (p, voulu) = (provisoire("/srv/d"), Voulu::default());
        let fait = s.ecrire_provisoire(&p, source, taille as u64, &voulu, &jeton(), &mut |_| {});
        assert_eq!(fait, Err(panne));
        // Effacé, rayé, et la session sert encore.
        assert!(serveur.etat().provisoires().is_empty());
        assert!(!ici.path().join("ailleurs.json").exists());
        assert!(serveur.etat().ouvertes.is_empty());
        assert!(envoyer(&mut s, "/srv/d", b"x").is_ok());
    }
}

#[test]
fn un_disque_plein_se_dit() {
    let serveur = un_dossier();
    serveur.etat().ecriture.place = Some(3 * BLOC as u64);
    let mut s = session(&serveur);
    let fait = envoyer(&mut s, "/srv/d", &contenu(40 * BLOC));
    assert_eq!(fait, Err(Panne::PlacePleine));
    assert!(serveur.etat().provisoires().is_empty());
}

/// Un arrêt efface ce qui était écrit, sans attendre : la session sert encore.
#[test]
fn un_envoi_arrete_ne_laisse_rien() {
    let serveur = un_dossier();
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&serveur, ici.path());
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let octets = contenu(200 * BLOC);
    let fait = s.ecrire_provisoire(
        &provisoire("/srv/d"),
        &mut Cursor::new(&octets),
        octets.len() as u64,
        &Voulu::default(),
        &j,
        &mut |_| courante.store(1, Ordering::Release),
    );
    assert_eq!(fait, Err(Panne::Arretee));
    rejoindre(&mut s);
    assert!(serveur.etat().provisoires().is_empty());
    assert!(serveur.etat().ouvertes.is_empty());
    assert!(!ici.path().join("ailleurs.json").exists());
}

/// Un nom provisoire déjà porté n'est pas à nous : il ne s'écrase ni ne s'efface.
#[test]
fn un_provisoire_deja_la_reste() {
    let serveur = un_dossier();
    let p = provisoire("/srv/d").affiche();
    serveur
        .etat()
        .poser(&p, Contenu::Fichier(b"autre".to_vec()));
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&serveur, ici.path());
    assert_eq!(envoyer(&mut s, "/srv/d", b"x"), Err(Panne::NomPris));
    assert_eq!(serveur.etat().fichier(&p), Some(&b"autre"[..]));
    assert!(!ici.path().join("ailleurs.json").exists());
}

#[test]
fn seul_un_provisoire_s_ecrit() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    let demandes = serveur.etat().demandes.len();
    let source = &mut Cursor::new(b"x");
    let vise = chemin("/srv/d/voisin");
    let fait = s.ecrire_provisoire(&vise, source, 1, &Voulu::default(), &jeton(), &mut |_| {});
    assert_eq!(fait, Err(Panne::Interne));
    let autre = chemin("/srv/d/autre");
    assert_eq!(
        s.mettre_en_place(&vise, &autre, &jeton()),
        Err(Panne::Interne)
    );
    assert_eq!(s.remplacer(&vise, &autre, &jeton()), Err(Panne::Interne));
    assert_eq!(serveur.etat().demandes.len(), demandes);
    for (dossier, panne) in [
        ("/srv/absent", Panne::Introuvable),
        ("/srv/d/voisin", Panne::PasUnDossier),
    ] {
        assert_eq!(envoyer(&mut s, dossier, b"x"), Err(panne), "{dossier}");
    }
}

/// Pris par un autre entre la vérification et le renommage : c'est l'hôte qui refuse, et rien n'est écrasé.
#[test]
fn un_nom_pris_entre_la_verification_et_le_renommage() {
    let serveur = un_dossier();
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let poser = |etat: &mut serveur::Etat| {
        etat.poser("/srv/d/f", Contenu::Fichier(b"autre".to_vec()));
    };
    serveur.etat().ecriture.avant = Some((18, Box::new(poser)));
    let p = provisoire("/srv/d");
    let fait = s.mettre_en_place(&p, &chemin("/srv/d/f"), &jeton());
    assert_eq!(fait, Err(Panne::NomPris));
    assert_eq!(serveur.etat().fichier("/srv/d/f"), Some(&b"autre"[..]));
    // Le provisoire reste, à l'appelant de l'effacer.
    assert_eq!(serveur.etat().provisoires().len(), 1);
    assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
}

/// Déjà là, même sous la forme d'un lien cassé que `RENAME` ne verrait pas.
#[test]
fn un_nom_deja_pris_ne_se_demande_pas() {
    let serveur = un_dossier();
    serveur
        .etat()
        .poser("/srv/d/f", Contenu::Lien("/nulle/part"));
    let mut s = session(&serveur);
    envoyer(&mut s, "/srv/d", b"nouveau").unwrap();
    let fait = s.mettre_en_place(&provisoire("/srv/d"), &chemin("/srv/d/f"), &jeton());
    assert_eq!(fait, Err(Panne::NomPris));
    assert_eq!(serveur.etat().compte(18), 0);
}

/// Un disque qui ne sait pas se vider n'empêche rien ; un disque qui n'y arrive pas a peut-être perdu des octets.
#[test]
fn un_vidage_rate_n_est_pas_un_vidage_absent() {
    use recif_core::distant::sftp::statut;
    for (statut, fait) in [
        (statut::MAUVAIS, None),
        (statut::INCONNU, None),
        (statut::ECHEC, Some(Panne::Autre)),
    ] {
        let serveur = un_dossier();
        serveur.etat().ecriture.vidage = Some(statut);
        let envoye = envoyer(&mut session(&serveur), "/srv/d", b"x");
        assert_eq!(envoye.err(), fait);
        assert_eq!(serveur.etat().provisoires().is_empty(), fait.is_some());
    }
}
