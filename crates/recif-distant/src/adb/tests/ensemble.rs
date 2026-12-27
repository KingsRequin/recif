//! Envoyer plusieurs petits fichiers à la fois au téléphone : les promesses d'un seul, pour chacun.

use std::cell::RefCell;

use recif_core::distant::nom_provisoire;

use super::ecrire::{a_chaque_coupure, session_notee, suivi, un_telephone};
use super::*;
use crate::ensemble::Petit;
use crate::ensemble::Sort::{self, *};

const MODIFIE: i64 = 1_700_000_000;
const VRAI: &str = "/stockage/0/Photos";

fn petit(dossier: &str, rang: u64, octets: Vec<u8>) -> Petit {
    Petit {
        provisoire: chemin(dossier).joindre(&nom_provisoire(100 + rang)),
        // De quoi tromper un shell.
        arrivee: chemin(format!("{dossier}/f{rang} l'été; echo $!")),
        octets,
        voulu: Voulu {
            modifie: Some(MODIFIE),
            droits: None,
        },
    }
}

fn petits(combien: u64) -> Vec<Petit> {
    let petit = |rang| petit("/sdcard/Photos", rang, contenu(rang as usize * 7));
    (0..combien).map(petit).collect()
}

/// Là où arrive vraiment celui-ci.
fn vrai(rang: usize) -> String {
    format!("{VRAI}/f{rang} l'été; echo $!")
}

fn est_la(sort: &Sort) -> bool {
    matches!(sort, La { .. })
}

/// Rien ne dit « là » d'un fichier absent ou incomplet, ni « refusé » ou « pas parti » d'un fichier arrivé.
fn juger_les_sorts(telephone: &Telephone, petits: &[Petit], sorts: &[Sort]) {
    let etat = telephone.etat();
    for (rang, (petit, sort)) in petits.iter().zip(sorts).enumerate() {
        let la = etat.fichier(&vrai(rang));
        assert!(la.is_none_or(|la| la == petit.octets), "à moitié écrit");
        match sort {
            La { .. } => assert!(la.is_some()),
            Refuse(_) | PasParti => assert!(la.is_none(), "{rang} : {sort:?}"),
            Incertain(_) => {}
        }
    }
    assert_eq!(etat.ecriture.recopies, 0);
    assert!(etat.ecriture.vises.iter().all(|(_, existait)| !existait));
}

#[test]
fn ils_arrivent_tous_en_peu_de_commandes() {
    let telephone = un_telephone();
    telephone.etat().patience = Duration::from_secs(20);
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&telephone, ici.path());
    let mut envoyes = petits(50);
    envoyes[7].octets = contenu(200_003);
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert_eq!(fait, Ok(()));
    for (petit, sort) in envoyes.iter().zip(&sorts) {
        let La { ecrit, droits } = sort else {
            panic!("{sort:?}");
        };
        assert_eq!(ecrit.taille, petit.octets.len() as u64);
        assert_eq!((ecrit.modifie, *droits), (Some(MODIFIE), Some(0o660)));
    }
    juger_les_sorts(&telephone, &envoyes, &sorts);
    // Celle d'un envoi ne reste pas à la prise.
    let patience = s.prise.as_ref().unwrap().patience();
    let etat = telephone.etat();
    assert_eq!(patience, etat.patience);
    assert_eq!(etat.provisoires(), 0);
    assert!(!ici.path().join("ailleurs.json").exists());
    // Le vrai dossier, puis quatre lignes de `mv` ; et une seule prise pour les fichiers.
    assert_eq!(etat.ecriture.lignes, 5);
    drop(etat);
    assert_eq!(telephone.compte("sync:"), 1);
    assert_eq!(s.envoyer_ensemble(&[], &jeton()), (Vec::new(), Ok(())));
}

/// Pris avant l'envoi, ou juste avant `mv` : ceux-là seuls sont refusés, et rien n'est écrasé.
#[test]
fn un_nom_pris_n_arrete_que_le_sien() {
    for dossier in [false, true] {
        let autre = move || match dossier {
            true => Contenu::Dossier,
            false => Contenu::Fichier(b"autre".to_vec()),
        };
        let telephone = un_telephone();
        telephone.etat().poser(&vrai(3), autre());
        let casse = Contenu::Lien("/nulle/part");
        telephone.etat().poser(&vrai(4), casse);
        let poser = move |etat: &mut telephone::Etat| etat.poser(&vrai(5), autre());
        telephone.etat().ecriture.avant = Some(("mv", Box::new(poser)));
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&telephone, ici.path());
        let (sorts, fait) = s.envoyer_ensemble(&petits(20), &jeton());
        assert_eq!(fait, Ok(()));
        for (rang, sort) in sorts.iter().enumerate() {
            match rang {
                3..=5 => assert_eq!(*sort, Refuse(Panne::NomPris)),
                _ => assert!(est_la(sort), "{rang} : {sort:?}"),
            }
        }
        let etat = telephone.etat();
        for pris in [3, 5] {
            assert!(match &etat.arbre[vrai(pris).as_bytes()] {
                Contenu::Dossier => dossier,
                Contenu::Fichier(la) => !dossier && la == b"autre",
                _ => false,
            });
        }
        // Les deux premiers n'ont même pas été envoyés.
        assert_eq!(etat.ecriture.vises.len(), 18);
        assert_eq!(etat.provisoires(), 0);
        assert!(!ici.path().join("ailleurs.json").exists());
    }
}

/// Ce qui ne peut pas naître se refuse sans rien changer : ni dossier créé, ni nom repris (R2210), ni dossier gardé d'Android.
#[test]
fn ce_qui_ne_peut_pas_naitre_se_refuse() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let envoyes = petits(3);
    let deja = envoyes[1].provisoire.nom().unwrap().affiche();
    let deja = format!("{VRAI}/{deja}");
    let autre = Contenu::Fichier(b"autre".to_vec());
    telephone.etat().poser(&deja, autre);
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert_eq!(fait, Ok(()));
    assert!(est_la(&sorts[0]) && est_la(&sorts[2]));
    assert_eq!(sorts[1], Refuse(Panne::NomPris));
    assert_eq!(telephone.etat().fichier(&deja), Some(&b"autre"[..]));

    let mut etat = telephone.etat();
    etat.poser("/storage", Contenu::Dossier);
    for garde in ["/storage/emulated", "/storage/emulated/0"] {
        etat.poser(garde, Contenu::Dossier);
    }
    for garde in ["Android", "Android/data", "Android/data/a"] {
        etat.poser(&format!("/storage/emulated/0/{garde}"), Contenu::Dossier);
    }
    let vises = etat.ecriture.vises.len();
    drop(etat);
    for (dossier, panne) in [
        ("/data/absent", Panne::Introuvable),
        ("/data/d/cible", Panne::PasUnDossier),
        ("/storage/emulated/0/Android/data/a", Panne::NonPrisEnCharge),
    ] {
        let envoyes = [0, 1].map(|rang| petit(dossier, rang, b"x".to_vec()));
        let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
        assert_eq!((sorts, fait), (vec![Refuse(panne); 2], Ok(())), "{dossier}");
    }
    let mut faux = petits(3);
    for (petit, vise) in faux.iter_mut().zip(["/data/d/cible", "/data/d/f1"]) {
        petit.provisoire = chemin(vise);
    }
    faux[2].arrivee = chemin("/sdcard/Photos/a:b");
    let (sorts, fait) = s.envoyer_ensemble(&faux, &jeton());
    assert_eq!(fait, Ok(()));
    let (interne, refuse) = (Refuse(Panne::Interne), Refuse(Panne::NomRefuse));
    assert_eq!(sorts, [interne, interne, refuse]);
    assert_eq!(telephone.etat().ecriture.vises.len(), vises);
}

/// Un disque plein ferme la prise en plein envoi : ce qui était pris avant arrive, le reste est refusé et effacé.
#[test]
fn un_disque_plein_ne_laisse_rien() {
    let telephone = un_telephone();
    telephone.etat().ecriture.place = Some(100);
    let mut s = session(&telephone);
    let envoyes = petits(40);
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert_eq!(fait, Ok(()));
    // 0, 7, 14, 21, 28 : le sixième n'y tient plus.
    assert!(sorts[..5].iter().all(est_la));
    assert_eq!(sorts[5], Refuse(Panne::PlacePleine));
    assert!(sorts[6..].iter().all(|sort| *sort == Refuse(Panne::Autre)));
    juger_les_sorts(&telephone, &envoyes, &sorts);
    assert_eq!(telephone.etat().provisoires(), 0);
    telephone.etat().ecriture.place = None;
    let (sorts, fait) = s.envoyer_ensemble(&petits(40)[5..], &jeton());
    assert!(fait.is_ok() && sorts.iter().all(est_la));
}

/// `rename` refuse : `mv` voudrait recopier, et meurt à la première écriture. Rien ne dit que c'est arrivé.
#[test]
fn un_mv_qui_recopierait_ne_fait_pas_dire_que_c_est_la() {
    let telephone = un_telephone();
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&telephone, ici.path());
    telephone.etat().ecriture.types = vec![VRAI];
    telephone.etat().ecriture.projets = vec![VRAI];
    let (sorts, fait) = s.envoyer_ensemble(&petits(5), &jeton());
    assert_eq!(fait, Err(Panne::Incertaine));
    // Le vide, lui, se recopie sans rien écrire.
    assert!(sorts[1..].iter().all(|sort| matches!(sort, Incertain(_))));
    let laisses = suivi(ici.path()).laisses(&chemin("/sdcard/Photos"));
    drop(s);
    assert!(laisses.len() >= 4);
}

/// Coupé n'importe où, chaque nom final est entier ou absent, et chaque provisoire laissé est au carnet.
#[test]
fn coupe_n_importe_ou_rien_n_est_a_moitie() {
    let sorts = RefCell::new(Vec::new());
    a_chaque_coupure(
        19,
        |_| {},
        |s| {
            let (rendus, fait) = s.envoyer_ensemble(&petits(3), &jeton());
            *sorts.borrow_mut() = rendus;
            fait
        },
        |telephone, ici, fait| {
            let sorts = sorts.borrow();
            juger_les_sorts(telephone, &petits(3), &sorts);
            match fait {
                Ok(()) => assert!(sorts.iter().all(est_la)),
                Err(panne) => {
                    assert!(panne.ferme_la_session(), "{panne:?}");
                    assert!(!sorts.iter().all(est_la), "tous là : rien n'a échoué");
                }
            }
            let laisses = suivi(ici).laisses(&chemin("/sdcard/Photos"));
            let etat = telephone.etat();
            for reste in etat.arbre.keys().filter(|c| c.ends_with(b".partiel")) {
                let nom = CheminDistant::new(reste.clone()).unwrap().nom();
                assert!(laisses.iter().any(|note| note.nom() == nom), "oublié");
            }
        },
    );
}

/// Arrêté à chaque étape : plus rien ne part vers sa place, et ce qui n'y est pas s'efface.
#[test]
fn un_arret_ne_laisse_rien() {
    for geste in ["readlink", "SEND", "DONE", "mv"] {
        let telephone = un_telephone();
        let ici = tempfile::tempdir().unwrap();
        let mut s = session_notee(&telephone, ici.path());
        let courante = Arc::new(AtomicU64::new(0));
        let j = Jeton::new(courante.clone(), 0);
        let arreter = move |_: &mut telephone::Etat| courante.store(1, Ordering::Release);
        telephone.etat().ecriture.avant = Some((geste, Box::new(arreter)));
        let envoyes = petits(40);
        let (sorts, fait) = s.envoyer_ensemble(&envoyes, &j);
        assert_eq!(fait, Err(Panne::Arretee), "{geste}");
        juger_les_sorts(&telephone, &envoyes, &sorts);
        // La ligne partie va au bout, et se relit ; les suivantes ne partent pas.
        let places = sorts.iter().filter(|sort| est_la(sort)).count();
        assert_eq!(places, if geste == "mv" { 16 } else { 0 }, "{geste}");
        let debut = std::time::Instant::now();
        while telephone.etat().provisoires() > 0 {
            assert!(debut.elapsed() < GARDE_FOU, "un provisoire reste");
            thread::yield_now();
        }
        assert!(s.etat(&chemin("/sdcard/Photos"), &jeton()).is_ok());
    }
}

/// Un fichier jamais parti ne laisse pas de note : l'envoi suivant n'a pas à le chercher.
#[test]
fn ce_qui_n_est_pas_parti_ne_reste_pas_au_carnet() {
    let telephone = un_telephone();
    telephone.etat().ecriture.place = Some(100);
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&telephone, ici.path());
    let mut envoyes = petits(64);
    for petit in &mut envoyes[1..] {
        petit.octets = contenu(200_000);
    }
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert!(fait.is_ok() && !est_la(&sorts[63]), "{fait:?}");
    drop(s);
    let laisses = suivi(ici.path()).laisses(&chemin("/sdcard/Photos"));
    assert!(!laisses.contains(&envoyes[63].provisoire), "jamais né");
}

/// Ce qu'une session a laissé s'efface en quelques commandes, et seulement si c'est bien un fichier.
#[test]
fn les_restes_s_effacent_ensemble() {
    let telephone = un_telephone();
    let ici = tempfile::tempdir().unwrap();
    let laisses: Vec<_> = (0..40)
        .map(|rang| chemin("/sdcard/Photos").joindre(&nom_provisoire(500 + rang)))
        .collect();
    suivi(ici.path()).noter_tous(&laisses);
    let vrai = |rang: usize| format!("{VRAI}/{}", laisses[rang].nom().unwrap().affiche());
    for rang in 0..39 {
        telephone
            .etat()
            .poser(&vrai(rang), Contenu::Fichier(b"x".to_vec()));
    }
    telephone.etat().poser(&vrai(7), Contenu::Dossier);
    let mut s = session_notee(&telephone, ici.path());
    let (sorts, fait) = s.envoyer_ensemble(&petits(2), &jeton());
    assert!(fait.is_ok() && sorts.iter().all(est_la));
    // Le dossier de ce nom n'est pas à nous.
    assert_eq!(telephone.etat().provisoires(), 1);
    assert!(
        suivi(ici.path())
            .laisses(&chemin("/sdcard/Photos"))
            .is_empty()
    );
    // Le vrai dossier, `rm`, `mv`.
    assert_eq!(telephone.etat().ecriture.lignes, 3);
}

/// La réponse d'une ligne de `mv` se perd, et la liaison revient : tous relus à leur place, rien n'a échoué, et les suivants partent.
#[test]
fn une_reponse_perdue_n_arrete_pas_ce_qui_est_arrive() {
    let telephone = un_telephone();
    telephone.etat().ecriture.perdre = Some("mv");
    let ici = tempfile::tempdir().unwrap();
    let mut s = session_notee(&telephone, ici.path());
    let envoyes = petits(40);
    let (sorts, fait) = s.envoyer_ensemble(&envoyes, &jeton());
    assert_eq!(fait, Ok(()));
    assert!(sorts.iter().all(est_la));
    juger_les_sorts(&telephone, &envoyes, &sorts);
    assert!(!ici.path().join("ailleurs.json").exists());
}
