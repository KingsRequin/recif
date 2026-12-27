//! Effacer plusieurs fichiers à la fois chez le téléphone : les promesses d'un seul, pour chacun.

use std::cell::RefCell;

use super::ecrire::{a_chaque_coupure, un_telephone};
use super::*;
use crate::effacement::Efface::{self, *};
use crate::effacement::{Effaces, Juger};

const VRAI: &str = "/stockage/0/Photos";

/// De quoi tromper un shell.
fn nom(rang: usize) -> String {
    format!("f{rang} l'été; echo $! -rf")
}

fn poser(telephone: &Telephone, combien: usize) -> Vec<CheminDistant> {
    let mut etat = telephone.etat();
    for rang in 0..combien {
        let fichier = Contenu::Fichier(contenu(rang));
        etat.poser(&format!("{VRAI}/{}", nom(rang)), fichier);
    }
    let chemins = (0..combien).map(|rang| chemin(format!("/sdcard/Photos/{}", nom(rang))));
    chemins.collect()
}

fn est_la(telephone: &Telephone, rang: usize) -> bool {
    let vrai = format!("{VRAI}/{}", nom(rang));
    telephone.etat().arbre.contains_key(vrai.as_bytes())
}

fn effacer(
    s: &mut SessionAdb,
    chemins: &[CheminDistant],
    juger: Option<&mut Juger>,
    jeton: &Jeton,
) -> Effaces {
    s.supprimer_fichiers(&chemins.iter().collect::<Vec<_>>(), juger, jeton)
}

#[test]
fn ils_partent_tous_en_une_commande() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    assert_eq!(s.suppressions_a_la_fois(), 16);
    let chemins = poser(&telephone, 16);
    let (sorts, fait) = effacer(&mut s, &chemins, None, &jeton());
    assert_eq!((sorts, fait), (vec![Parti; 16], Ok(())));
    assert!((0..16).all(|rang| !est_la(&telephone, rang)));
    // Le voisin reste.
    assert!(telephone.etat().fichier(&format!("{VRAI}/a")).is_some());
    assert_eq!(telephone.etat().ecriture.lignes, 1);
    let (sorts, fait) = effacer(&mut s, &chemins[..2], None, &jeton());
    assert_eq!((sorts, fait), (vec![Absent; 2], Ok(())));
    assert_eq!(effacer(&mut s, &[], None, &jeton()), (Vec::new(), Ok(())));
    assert_eq!(telephone.etat().ecriture.lignes, 1);
}

/// Chacun a son sort : gardé par l'appelant, un dossier, un lien sans sa cible, un lien de premier niveau.
#[test]
fn chacun_a_son_sort() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let mut chemins = poser(&telephone, 6);
    let vrai = format!("{VRAI}/{}", nom(2));
    telephone.etat().poser(&vrai, Contenu::Dossier);
    let vrai = format!("{VRAI}/{}", nom(4));
    telephone
        .etat()
        .poser(&vrai, Contenu::Lien("/data/d/cible"));
    chemins.push(chemin("/sdcard"));
    let mut vus = Vec::new();
    let mut juger = |rang, etat: &Etat| {
        vus.push((rang, etat.genre));
        rang != 1
    };
    let (sorts, fait) = effacer(&mut s, &chemins, Some(&mut juger), &jeton());
    let (dossier, premier) = (Refuse(Panne::PasUnFichier), Refuse(Panne::PremierNiveau));
    let attendus = [Parti, Garde, dossier, Parti, Parti, Parti, premier];
    assert_eq!((sorts, fait), (attendus.to_vec(), Ok(())));
    assert_eq!((vus.len(), vus[4]), (7, (4, Genre::Lien)));
    assert!(est_la(&telephone, 1) && est_la(&telephone, 2));
    let etat = telephone.etat();
    assert_eq!(etat.fichier("/data/d/cible"), Some(&b"cible"[..]));
}

/// Devenu un dossier entre la lecture et `rm` : lui seul reste, et un refus dit pourquoi.
#[test]
fn un_refus_n_arrete_pas_les_autres() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let chemins = poser(&telephone, 5);
    let vrai = format!("{VRAI}/{}", nom(2));
    let changer = move |etat: &mut telephone::Etat| etat.poser(&vrai, Contenu::Dossier);
    telephone.etat().ecriture.avant = Some(("rm", Box::new(changer)));
    let (sorts, fait) = effacer(&mut s, &chemins, None, &jeton());
    let refuse = Refuse(Panne::PasUnFichier);
    assert_eq!(sorts, [Parti, Parti, refuse, Parti, Parti]);
    assert_eq!(fait, Ok(()));

    let chemins = poser(&telephone, 2);
    telephone.etat().ecriture.rate = Some(("rm", false, "Permission denied"));
    let (sorts, fait) = effacer(&mut s, &chemins, None, &jeton());
    assert_eq!(sorts, [Refuse(Panne::DroitRefuse); 2]);
    assert_eq!(fait, Ok(()));
}

/// Une réponse perdue se relit : tous partis, rien n'a échoué.
#[test]
fn une_reponse_perdue_n_est_pas_un_echec() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let chemins = poser(&telephone, 5);
    telephone.etat().ecriture.perdre = Some("rm");
    let (sorts, fait) = effacer(&mut s, &chemins, None, &jeton());
    assert_eq!((sorts, fait), (vec![Parti; 5], Ok(())));
}

/// Coupé n'importe où : rien ne se dit parti sans l'être, ni resté sans en être sûr.
#[test]
fn coupe_n_importe_ou_rien_n_est_suppose() {
    let sorts = RefCell::new(Vec::<Efface>::new());
    a_chaque_coupure(
        7,
        |telephone| drop(poser(telephone, 4)),
        |s| {
            let chemins: Vec<_> = (0..4)
                .map(|rang| chemin(format!("/sdcard/Photos/{}", nom(rang))))
                .collect();
            let (rendus, fait) = effacer(s, &chemins, None, &jeton());
            *sorts.borrow_mut() = rendus;
            fait
        },
        |telephone, _, fait| {
            for (rang, sort) in sorts.borrow().iter().enumerate() {
                match sort {
                    Parti => assert!(!est_la(telephone, rang)),
                    PasTente => assert!(est_la(telephone, rang)),
                    Incertain => assert!(fait.is_err()),
                    sort => panic!("{sort:?}"),
                }
            }
            assert!(fait.is_ok() || fait.unwrap_err().ferme_la_session());
        },
    );
}

/// L'arrêt tombe avant `rm` : rien n'est parti. Pendant : la commande finit, et se relit.
#[test]
fn un_arret_dit_ce_qui_est_parti() {
    for pendant in [false, true] {
        let telephone = un_telephone();
        let mut s = session(&telephone);
        let chemins = poser(&telephone, 5);
        let courante = Arc::new(AtomicU64::new(0));
        let j = Jeton::new(courante.clone(), 0);
        let arreter = move || courante.store(1, Ordering::Release);
        let (sorts, fait) = match pendant {
            true => {
                let arreter = move |_: &mut telephone::Etat| arreter();
                telephone.etat().ecriture.avant = Some(("rm", Box::new(arreter)));
                effacer(&mut s, &chemins, None, &j)
            }
            false => {
                let mut juger = |_, _: &Etat| {
                    arreter();
                    true
                };
                effacer(&mut s, &chemins, Some(&mut juger), &j)
            }
        };
        let attendu = match pendant {
            true => (Parti, Ok(())),
            false => (PasTente, Err(Panne::Arretee)),
        };
        assert_eq!((sorts, fait), (vec![attendu.0; 5], attendu.1));
        assert_eq!(est_la(&telephone, 0), !pendant);
        // Elle sert encore.
        assert!(s.etat(&chemin("/data/d"), &jeton()).is_ok());
    }
}

/// `rm` a tout fait, puis le téléphone s'en va avant la relecture : aucun n'est refusé, et la session finit là-dessus.
#[test]
fn partis_sans_relecture_ils_sont_tous_en_doute() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let chemins = poser(&telephone, 16);
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let partir = move |etat: &mut telephone::Etat| {
        courante.store(1, Ordering::Release);
        etat.appareils.clear();
    };
    telephone.etat().ecriture.avant = Some(("rm", Box::new(partir)));
    let (sorts, fait) = effacer(&mut s, &chemins, None, &j);
    assert!((0..16).all(|rang| !est_la(&telephone, rang)));
    assert_eq!((sorts, fait), (vec![Incertain; 16], Err(Panne::Incertaine)));
    assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
}

/// Un seul ne se relit pas, ou est toujours là alors que `rm` dit avoir tout fait : le doute est pour lui, pas pour ses voisins.
#[test]
fn un_seul_qui_ne_se_relit_pas_est_en_doute() {
    for laisse in [Contenu::SansEtat, Contenu::Fichier(b"refait".to_vec())] {
        let telephone = un_telephone();
        let mut s = session(&telephone);
        let chemins = poser(&telephone, 4);
        let vrai = format!("{VRAI}/{}", nom(2));
        let changer = move |etat: &mut telephone::Etat| etat.poser(&vrai, laisse);
        telephone.etat().ecriture.apres = Some(("rm", Box::new(changer)));
        let (sorts, fait) = effacer(&mut s, &chemins, None, &jeton());
        assert_eq!(sorts, [Parti, Parti, Incertain, Parti]);
        assert_eq!(fait, Err(Panne::Incertaine));
    }
}

/// Juger peut attendre un partage qui ne répond plus : après l'arrêt, plus personne n'est jugé.
#[test]
fn apres_un_arret_plus_rien_ne_se_juge() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let chemins = poser(&telephone, 16);
    let courante = Arc::new(AtomicU64::new(0));
    let j = Jeton::new(courante.clone(), 0);
    let mut juges = Vec::new();
    let mut juger = |rang, _: &Etat| {
        juges.push(rang);
        if rang == 2 {
            courante.store(1, Ordering::Release);
        }
        rang != 1
    };
    let (sorts, fait) = effacer(&mut s, &chemins, Some(&mut juger), &j);
    assert_eq!(juges, [0, 1, 2]);
    assert_eq!((sorts[1], fait), (Garde, Err(Panne::Arretee)));
    assert_eq!(sorts.iter().filter(|sort| **sort == PasTente).count(), 15);
    assert!((0..16).all(|rang| est_la(&telephone, rang)));
}
