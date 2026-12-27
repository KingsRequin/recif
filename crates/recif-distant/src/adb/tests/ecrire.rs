//! Envoyer un fichier au téléphone, et le mettre à sa place.

use std::io::{self, Cursor, Read};
use std::path::Path;
use std::time::Instant;

use recif_core::distant::{Hote, nom_provisoire};

use super::telephone::ecriture::Fiche;
use super::*;
use crate::carnet::{Carnet, Suivi};

const BLOC: usize = 64 << 10;

pub fn provisoire(dossier: &str) -> CheminDistant {
    chemin(dossier).joindre(&nom_provisoire(7))
}

pub fn un_telephone() -> Telephone {
    let telephone = Telephone::nouveau([
        ("/", Contenu::Dossier),
        ("/sdcard", Contenu::Lien("/stockage/0")),
        ("/stockage", Contenu::Dossier),
        ("/stockage/0", Contenu::Dossier),
        ("/stockage/0/Photos", Contenu::Dossier),
        ("/stockage/0/Photos/a", Contenu::Fichier(b"a".to_vec())),
        ("/stockage/0/vide", Contenu::Dossier),
        ("/data", Contenu::Dossier),
        ("/data/d", Contenu::Dossier),
        ("/data/d/lien", Contenu::Lien("/data/d/cible")),
        ("/data/d/cible", Contenu::Fichier(b"cible".to_vec())),
        ("/data/d/casse", Contenu::Lien("/nulle/part")),
        ("/data/ferme", Contenu::Ferme),
    ]);
    telephone.etat().ecriture.volumes = vec!["/stockage/0"];
    telephone
}

pub fn envoyer(s: &mut SessionAdb, dossier: &str, octets: &[u8]) -> Result<Etat, Panne> {
    let taille = octets.len() as u64;
    let (p, source) = (provisoire(dossier), &mut Cursor::new(octets));
    s.ecrire_provisoire(&p, source, taille, &Voulu::default(), &jeton(), &mut |_| {})
}

pub fn session_notee(telephone: &Telephone, ici: &Path) -> SessionAdb {
    let mut s = session(telephone);
    s.noter_dans(suivi(ici));
    s
}

pub fn suivi(ici: &Path) -> Suivi {
    let carnet = Arc::new(Carnet::nouveau(ici.join("ailleurs.json")));
    Suivi::nouveau(carnet, Hote::Telephone(Serie::new(SERIE).unwrap()))
}

const F: &str = "/sdcard/Photos/f";
const VRAI_F: &str = "/stockage/0/Photos/f";

#[test]
fn un_fichier_arrive_entier() {
    for taille in [0, 1, BLOC - 1, BLOC, BLOC + 1, 30 * BLOC + 7] {
        let telephone = un_telephone();
        // Bien moins que celle d'un envoi, qui ne doit pas rester à la prise.
        telephone.etat().patience = Duration::from_secs(20);
        let mut s = session(&telephone);
        let octets = contenu(taille);
        let voulu = Voulu {
            modifie: Some(1_700_000_000),
            droits: Some(0o660),
        };
        let mut avances = Vec::new();
        let p = provisoire("/sdcard/Photos");
        let source = &mut Cursor::new(&octets);
        let etat = s.ecrire_provisoire(&p, source, taille as u64, &voulu, &jeton(), &mut |n| {
            avances.push(n);
        });
        let etat = etat.unwrap();
        assert_eq!((etat.genre, etat.taille), (Genre::Fichier, taille as u64));
        assert_eq!(
            s.prise.as_ref().unwrap().patience(),
            telephone.etat().patience
        );
        assert_eq!(
            (etat.modifie, etat.droits),
            (Some(1_700_000_000), Some(0o660))
        );
        assert!(avances.is_sorted());
        assert_eq!(avances.last().copied().unwrap_or(0), taille as u64);
        assert!(telephone.etat().fichier(VRAI_F).is_none());
        assert_eq!(s.mettre_en_place(&p, &chemin(F), &jeton()), Ok(()));
        assert!(telephone.etat().fichier(VRAI_F) == Some(&octets));
        assert_eq!(telephone.etat().provisoires(), 0);
        // Une seule prise pour les fichiers, et une par commande : le vrai dossier avant l'envoi, puis avant `mv`.
        assert_eq!(telephone.compte("sync:"), 1);
        assert_eq!(telephone.etat().ecriture.lancees.len(), 3);
    }
}

/// Sans date voulue, ou avec une que le protocole ne sait pas dire : maintenant, jamais 1970.
#[test]
fn sans_date_c_est_maintenant() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    for modifie in [None, Some(-5), Some(1 << 40)] {
        let voulu = Voulu {
            modifie,
            droits: None,
        };
        let p = provisoire("/data/d");
        let source = &mut Cursor::new(b"x");
        let etat = s.ecrire_provisoire(&p, source, 1, &voulu, &jeton(), &mut |_| {});
        assert!(etat.unwrap().modifie.unwrap() > 1_700_000_000);
        assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
    }
}

/// `SEND` efface ce qu'il vise : il ne vise donc jamais rien d'autre qu'un provisoire, et absent (R2210).
#[test]
fn send_ne_vise_jamais_un_nom_existant() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let source = || Cursor::new(b"x".to_vec());
    let voulu = Voulu::default();
    for vise in ["/data/d/cible", "/data/d/neuf", "/sdcard/Photos/a", "/"] {
        let vise = chemin(vise);
        let fait = s.ecrire_provisoire(&vise, &mut source(), 1, &voulu, &jeton(), &mut |_| {});
        assert_eq!(fait, Err(Panne::Interne));
    }
    // Un provisoire déjà là n'est pas à nous, quoi qu'il soit.
    for contenu in [Contenu::Fichier(b"autre".to_vec()), Contenu::Lien("/nulle")] {
        let p = provisoire("/data/d").affiche();
        telephone.etat().poser(&p, contenu);
        assert_eq!(envoyer(&mut s, "/data/d", b"x"), Err(Panne::NomPris));
        assert!(telephone.etat().arbre.contains_key(p.as_bytes()));
    }
    // `SEND` créerait un dossier absent.
    assert_eq!(
        envoyer(&mut s, "/data/absent", b"x"),
        Err(Panne::Introuvable)
    );
    assert_eq!(
        envoyer(&mut s, "/data/d/cible", b"x"),
        Err(Panne::PasUnDossier)
    );
    assert!(telephone.etat().ecriture.vises.is_empty());

    assert!(envoyer(&mut s, "/sdcard/Photos", b"x").is_ok());
    s.mettre_en_place(&provisoire("/sdcard/Photos"), &chemin(F), &jeton())
        .unwrap();
    assert!(envoyer(&mut s, "/sdcard/Photos", b"y").is_ok());
    let vises = telephone.etat().ecriture.vises.clone();
    let vrai = provisoire("/stockage/0/Photos").affiche();
    assert_eq!(vises, [(vrai.clone(), false), (vrai, false)]);
}

/// Coupé après tous les `pas` octets reçus, puis envoyés, par le téléphone : `faire`, puis `juger`. Un `pas` impair essaie un
/// téléphone sur deux qui n'efface rien en mourant.
pub fn a_chaque_coupure(
    pas: usize,
    preparer: impl Fn(&Telephone),
    faire: impl Fn(&mut SessionAdb) -> Result<(), Panne>,
    juger: impl Fn(&Telephone, &Path, Result<(), Panne>),
) {
    for recoit in [true, false] {
        for coupe in (0..).step_by(pas) {
            assert!(coupe < 10_000, "il ne réussit jamais");
            let ici = tempfile::tempdir().unwrap();
            let telephone = un_telephone();
            preparer(&telephone);
            let mut s = session_notee(&telephone, ici.path());
            {
                let mut etat = telephone.etat();
                etat.ecriture.meurt = coupe % 2 == 0;
                match recoit {
                    true => etat.ecriture.recoit = Some(coupe),
                    false => etat.avant_la_coupure = coupe,
                }
            }
            let fait = faire(&mut s);
            drop(s);
            let reussi = fait.is_ok();
            let mut etat = telephone.etat();
            let reste = match recoit {
                true => etat.ecriture.recoit.take(),
                false => Some(std::mem::replace(&mut etat.avant_la_coupure, usize::MAX)),
            };
            drop(etat);
            juger(&telephone, ici.path(), fait);
            if reussi && reste > Some(0) {
                assert!(coupe > 300, "{coupe} coupures seulement");
                break;
            }
        }
    }
}

#[test]
fn le_nom_final_n_apparait_qu_entier() {
    let octets = contenu(40);
    a_chaque_coupure(
        1,
        |_| {},
        |s| {
            envoyer(s, "/sdcard/Photos", &octets)?;
            s.mettre_en_place(&provisoire("/sdcard/Photos"), &chemin(F), &jeton())
        },
        |telephone, ici, fait| {
            let etat = telephone.etat();
            let arrive = etat.fichier(VRAI_F);
            assert!(arrive.is_none_or(|la| la == octets), "à moitié écrit");
            match fait {
                Ok(()) => assert!(arrive.is_some()),
                Err(panne) => assert!(panne.ferme_la_session(), "{panne:?}"),
            }
            assert_eq!(etat.ecriture.recopies, 0);
            assert!(etat.ecriture.vises.iter().all(|(_, existait)| !existait));
            if etat.provisoires() > 0 {
                let laisses = suivi(ici).laisses(&chemin("/sdcard/Photos"));
                assert_eq!(laisses, [provisoire("/sdcard/Photos")]);
            }
        },
    );
}

#[test]
fn un_remplacement_coupe_laisse_l_ancien_ou_le_nouveau() {
    let octets = contenu(40);
    // Bien plus de commandes qu'une mise en place : un octet sur cinq suffit à couper dans chacune.
    a_chaque_coupure(
        5,
        |telephone| {
            let mut etat = telephone.etat();
            etat.poser(VRAI_F, Contenu::Fichier(b"ancien".to_vec()));
        },
        |s| {
            envoyer(s, "/sdcard/Photos", &octets)?;
            s.remplacer(&provisoire("/sdcard/Photos"), &chemin(F), &jeton())
        },
        |telephone, ici, fait| {
            let etat = telephone.etat();
            let la = etat.fichier(VRAI_F).expect("il a disparu");
            assert!(la == octets || la == b"ancien");
            assert!(fait.is_err() || la == octets);
            // Sous un nom ou sous l'autre, ce qui reste là-bas est au carnet.
            let laisses = suivi(ici).laisses(&chemin("/sdcard/Photos"));
            for reste in etat.arbre.keys().filter(|c| c.ends_with(b".partiel")) {
                let nom = CheminDistant::new(reste.clone()).unwrap().nom();
                assert!(laisses.iter().any(|note| note.nom() == nom));
            }
        },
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
    let grand = contenu(20 * BLOC);
    for (source, taille, panne) in [
        (
            &mut Cursor::new(&grand[..]) as &mut dyn Read,
            20 * BLOC + 1,
            Panne::AChange,
        ),
        (&mut Cursor::new(&grand[..]), 20 * BLOC - 1, Panne::AChange),
        (&mut Cursor::new(&b"x"[..]), 0, Panne::AChange),
        (&mut Illisible, 10, Panne::SourceIllisible),
    ] {
        let telephone = un_telephone();
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&telephone, ici.path());
        let (p, voulu) = (provisoire("/data/d"), Voulu::default());
        let fait = s.ecrire_provisoire(&p, source, taille as u64, &voulu, &jeton(), &mut |_| {});
        assert_eq!(fait, Err(panne));
        assert!(!ici.path().join("ailleurs.json").exists());
        attendre_qu_il_n_en_reste_rien(&telephone);
        assert!(envoyer(&mut s, "/data/d", b"x").is_ok());
    }
}

/// Le téléphone vide encore ce qu'il avait reçu : son fichier part avec la connexion.
fn attendre_qu_il_n_en_reste_rien(telephone: &Telephone) {
    let debut = Instant::now();
    while telephone.etat().provisoires() > 0 {
        assert!(debut.elapsed() < GARDE_FOU, "un provisoire reste");
        thread::yield_now();
    }
}

/// Le refus arrive en plein envoi : le reste ne part pas, et la cause se dit.
#[test]
fn un_disque_plein_arrete_l_envoi() {
    struct Compte<'a>(&'a mut u64);
    impl Read for Compte<'_> {
        fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
            *self.0 += place.len() as u64;
            Ok(place.len())
        }
    }
    const GRAND: u64 = 1 << 30;
    let telephone = un_telephone();
    telephone.etat().ecriture.place = Some(3 * BLOC);
    let mut s = session(&telephone);
    let mut lus = 0;
    let (p, voulu) = (provisoire("/data/d"), Voulu::default());
    let source = &mut Compte(&mut lus);
    let fait = s.ecrire_provisoire(&p, source, GRAND, &voulu, &jeton(), &mut |_| {});
    assert_eq!(fait, Err(Panne::PlacePleine));
    assert!(lus < GRAND / 2, "{lus} octets envoyés pour rien");
    attendre_qu_il_n_en_reste_rien(&telephone);
    assert_eq!(
        envoyer(&mut s, "/data/ferme", b"x"),
        Err(Panne::DroitRefuse)
    );
}

#[test]
fn un_envoi_arrete_ne_laisse_rien() {
    let telephone = un_telephone();
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&telephone, ici.path());
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let octets = contenu(100 * BLOC);
    let (p, source) = (provisoire("/data/d"), &mut Cursor::new(&octets));
    let taille = octets.len() as u64;
    let fait = s.ecrire_provisoire(&p, source, taille, &Voulu::default(), &j, &mut |_| {
        courante.store(1, Ordering::Release);
    });
    assert_eq!(fait, Err(Panne::Arretee));
    attendre_qu_il_n_en_reste_rien(&telephone);
    // Tout était peut-être déjà parti : le téléphone finit alors l'envoi après notre `rm`. La note reste, le temps d'y revenir.
    drop(s);
    assert_eq!(suivi(ici.path()).laisses(&chemin("/data/d")), [p]);
    let mut s = session_notee(&telephone, ici.path());
    assert!(envoyer(&mut s, "/data/d", b"x").is_ok());
    s.mettre_en_place(&provisoire("/data/d"), &chemin("/data/d/f"), &jeton())
        .unwrap();
    drop(s);
    assert!(!ici.path().join("ailleurs.json").exists());
}

/// Un téléphone qui ne lit plus ne retient pas l'envoi pour toujours, et « Arrêter » le libère aussitôt.
#[test]
fn un_telephone_qui_ne_lit_plus_ne_retient_personne() {
    use super::super::prise::{Cable, Prise};
    use std::sync::mpsc::{Receiver, channel};
    struct Bouche(Receiver<()>);
    impl io::Write for Bouche {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Read for Bouche {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    for (patience, j, panne) in [
        (Duration::ZERO, jeton(), Panne::Muet),
        (GARDE_FOU, perime, Panne::Arretee),
    ] {
        let ((a, vers), (b, de)) = (channel(), channel());
        let cable = Cable {
            vers: Box::new(Bouche(vers)),
            de: Box::new(Bouche(de)),
            fermeture: Box::new((a, b)),
        };
        let mut prise = Prise::nouvelle(cable, patience).unwrap();
        let fin = (0..100).find_map(|_| prise.pousser(vec![0; 10], &j).err());
        assert_eq!(fin, Some(panne));
    }
}

/// Pris par un autre entre la vérification et le renommage : devant un fichier, `mv` finit bien sans rien faire ; devant un dossier, il
/// échoue. La relecture voit la même chose.
#[test]
fn un_nom_pris_entre_la_verification_et_le_renommage() {
    for contenu in [Contenu::Fichier(b"autre".to_vec()), Contenu::Dossier] {
        let telephone = un_telephone();
        let mut s = session(&telephone);
        envoyer(&mut s, "/data/d", b"nouveau").unwrap();
        let attendu = contenu.clone();
        let poser = |etat: &mut telephone::Etat| etat.poser("/data/d/f", contenu);
        telephone.etat().ecriture.avant = Some(("mv", Box::new(poser)));
        let p = provisoire("/data/d");
        let fait = s.mettre_en_place(&p, &chemin("/data/d/f"), &jeton());
        assert_eq!(fait, Err(Panne::NomPris));
        let etat = telephone.etat();
        let (la, provisoires) = (&etat.arbre[&b"/data/d/f"[..]], etat.provisoires());
        assert!(match (la, &attendu) {
            (Contenu::Fichier(la), Contenu::Fichier(attendu)) => la == attendu,
            (Contenu::Dossier, Contenu::Dossier) => true,
            _ => false,
        });
        assert_eq!(provisoires, 1);
        drop(etat);
        assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
    }
}

fn un_ancien(telephone: &Telephone) -> Fiche {
    let fiche = Fiche {
        droits: Some(0o600),
        proprietaires: Some((33, 34)),
        modifie: Some(5),
    };
    let mut etat = telephone.etat();
    let cible = b"/data/d/cible".to_vec();
    etat.ecriture.fiches.insert(cible, fiche);
    fiche
}

/// `shell` ne peut rien donner à un autre compte : un fichier d'un autre propriétaire ne se remplace pas.
#[test]
fn proprietaire_refuse_rien_n_est_remplace() {
    let telephone = un_telephone();
    let fiche = un_ancien(&telephone);
    let mut s = session(&telephone);
    envoyer(&mut s, "/data/d", b"nouveau").unwrap();
    let (p, cible) = (provisoire("/data/d"), chemin("/data/d/cible"));
    let fait = s.remplacer(&p, &cible, &jeton());
    assert_eq!(fait, Err(Panne::ProprietaireRefuse));
    // Les mêmes propriétaires, mais des droits que le téléphone ne change pas.
    let mut etat = telephone.etat();
    etat.ecriture.droits_figes = true;
    let siens = etat.ecriture.fiches.get_mut(p.octets()).unwrap();
    siens.proprietaires = Some((33, 34));
    drop(etat);
    let fait = s.remplacer(&p, &cible, &jeton());
    assert_eq!(fait, Err(Panne::ProprietaireRefuse));
    let etat = telephone.etat();
    assert_eq!(etat.fichier("/data/d/cible"), Some(&b"cible"[..]));
    assert_eq!(etat.ecriture.fiches[&b"/data/d/cible"[..]], fiche);
    assert_eq!(etat.provisoires(), 1);
}

#[test]
fn un_lien_se_remplace_a_sa_cible() {
    let telephone = un_telephone();
    let fiche = un_ancien(&telephone);
    telephone.etat().ecriture.receveur = Some((33, 34));
    let mut s = session(&telephone);
    envoyer(&mut s, "/data/d", b"nouveau").unwrap();
    let p = provisoire("/data/d");
    for (arrivee, panne) in [
        ("/data/d", Panne::PasUnFichier),
        ("/data/d/absent", Panne::Introuvable),
        ("/data/d/casse", Panne::LienSansFin),
        ("/sdcard/Photos/a", Panne::Interne),
    ] {
        let fait = s.remplacer(&p, &chemin(arrivee), &jeton());
        assert_eq!(fait, Err(panne), "{arrivee}");
    }
    assert_eq!(s.remplacer(&p, &chemin("/data/d/lien"), &jeton()), Ok(()));
    let etat = telephone.etat();
    assert_eq!(etat.fichier("/data/d/cible"), Some(&b"nouveau"[..]));
    let droits = etat.ecriture.fiches[&b"/data/d/cible"[..]].droits;
    assert_eq!(droits, fiche.droits);
    assert!(matches!(etat.arbre[&b"/data/d/lien"[..]], Contenu::Lien(_)));
}

/// Coupé avec le téléphone, le provisoire reste ; l'écriture suivante l'efface, et lui seul.
#[test]
fn un_provisoire_qui_n_est_pas_au_carnet_reste() {
    let telephone = un_telephone();
    let ici = tempfile::tempdir().unwrap();
    let note = chemin("/data/d").joindre(&nom_provisoire(1));
    let mut s = session_notee(&telephone, ici.path());
    telephone.etat().ecriture.meurt = true;
    telephone.etat().ecriture.recoit = Some(5 * BLOC);
    let (octets, voulu) = (contenu(20 * BLOC), Voulu::default());
    let (source, taille) = (&mut Cursor::new(&octets), octets.len() as u64);
    let fait = s.ecrire_provisoire(&note, source, taille, &voulu, &jeton(), &mut |_| {});
    assert_eq!(fait, Err(Panne::Coupee));
    drop(s);
    telephone.etat().ecriture.recoit = None;
    assert!(telephone.etat().fichier(&note.affiche()).is_some());

    let inconnu = chemin("/data/d").joindre(&nom_provisoire(2)).affiche();
    telephone
        .etat()
        .poser(&inconnu, Contenu::Fichier(b"x".to_vec()));
    let mut s = session_notee(&telephone, ici.path());
    envoyer(&mut s, "/data/d", b"z").unwrap();
    assert!(telephone.etat().fichier(&note.affiche()).is_none());
    assert!(telephone.etat().fichier(&inconnu).is_some());
}
