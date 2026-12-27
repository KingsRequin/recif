//! Écrire chez un vrai hôte, à la main, et seulement avec l'accord de l'utilisateur : tout se fait dans un dossier neuf,
//! `recif-essai-…`, que l'essai efface en finissant, même raté. Le même déroulé passe sur un faux hôte à chaque essai du projet.
//!
//! Cet accord se dit par une variable propre à chacun, qui nomme l'hôte ; sans elle, l'essai ne joint personne.

use std::io::{self, Cursor, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use recif_core::distant::adb::DEPART;
use recif_core::distant::{NomDistant, Serie, Voulu, nom_provisoire};

use super::*;
use crate::faux::Geste;
use crate::vrais::essai::choisir;
use crate::{Faux, effacer, recenser};

pub(super) fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

/// Le dossier de l'essai, vidé puis effacé par une session neuve quand on le lâche.
pub(super) struct Chantier<'a> {
    annuaire: &'a dyn Annuaire,
    hote: &'a Hote,
    pub(super) dossier: CheminDistant,
}

impl<'a> Chantier<'a> {
    pub(super) fn ouvrir(annuaire: &'a dyn Annuaire, hote: &'a Hote, ou: &str) -> Self {
        let depuis = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let nom = format!("recif-essai-{}", depuis.as_nanos());
        let nom = NomDistant::new(nom).unwrap();
        let dossier = CheminDistant::new(ou).unwrap().joindre(&nom);
        let mut s = annuaire.ouvrir(hote, &jeton()).unwrap();
        // Avant de le créer : coupé là, on sait lequel effacer.
        println!("dossier de l'essai : {}", dossier.affiche());
        let cree = s.creer_dossier(&dossier, &jeton());
        // Refusé, il n'est pas à nous : rien ne s'efface.
        assert!(
            cree.map_or_else(Panne::ferme_la_session, |()| true),
            "le dossier ne s'est pas créé : {cree:?}"
        );
        let chantier = Self {
            annuaire,
            hote,
            dossier,
        };
        // Coupé, il est peut-être né : le chantier l'efface en se lâchant.
        cree.unwrap();
        chantier
    }

    pub(super) fn joindre(&self, nom: &str) -> CheminDistant {
        self.dossier.joindre(&NomDistant::new(nom).unwrap())
    }
}

impl Drop for Chantier<'_> {
    fn drop(&mut self) {
        let j = jeton();
        let fait = self.annuaire.ouvrir(self.hote, &j).and_then(|mut s| {
            let contenu = recenser(&mut *s, &self.dossier, &j, &mut |_| {})?;
            let fait = effacer(&mut *s, &contenu, &j, &mut |_| {});
            fait.panne.map_or(Ok(fait.effaces), Err)
        });
        match fait {
            Ok(effaces) => println!("effacé : {effaces} éléments"),
            Err(Panne::Introuvable) => println!("rien à effacer"),
            Err(panne) => {
                let reste = format!(
                    "À EFFACER À LA MAIN : {} ({panne:?})",
                    self.dossier.affiche()
                );
                println!("{reste}");
                assert!(std::thread::panicking(), "{reste}");
            }
        }
    }
}

fn combien(s: &mut dyn Lointain, dossier: &CheminDistant) -> usize {
    let mut combien = 0;
    s.lister(dossier, &jeton(), &mut |lot| {
        combien += lot.len();
        ControlFlow::Continue(())
    })
    .unwrap();
    combien
}

fn contenu(s: &mut dyn Lointain, fichier: &CheminDistant) -> Vec<u8> {
    let mut lus = Vec::new();
    s.lire(fichier, None, &jeton(), &mut |bloc| {
        lus.extend(bloc);
        ControlFlow::Continue(())
    })
    .unwrap();
    lus
}

/// Chaque geste, et chaque refus qui protège un fichier. `octets` : la taille de l'envoi que l'on mesure.
fn tout_essayer(annuaire: &dyn Annuaire, hote: &Hote, ou: &str, noms: &[&str], octets: usize) {
    let chantier = Chantier::ouvrir(annuaire, hote, ou);
    let j = jeton();
    let mut s = annuaire.ouvrir(hote, &j).unwrap();
    let s = &mut *s;
    let p = chantier.joindre(&nom_provisoire(1).affiche());
    let voulu = Voulu {
        modifie: Some(1_700_000_000),
        droits: Some(0o640),
    };
    let envoyer = |s: &mut dyn Lointain, octets: &[u8]| {
        let source = &mut Cursor::new(octets);
        s.ecrire_provisoire(&p, source, octets.len() as u64, &voulu, &j, &mut |_| {})
    };

    let gros: Vec<u8> = (0..octets).map(|n| ((n * 31) >> 8) as u8).collect();
    let debut = Instant::now();
    let etat = envoyer(s, &gros).unwrap();
    let duree = debut.elapsed().as_secs_f64();
    println!(
        "envoi : {octets} octets, {:.1} Mo/s, date gardée : {}, droits {:o} en attendant",
        octets as f64 / duree / 1e6,
        etat.modifie == voulu.modifie,
        etat.droits.unwrap_or(0)
    );
    let f = chantier.joindre("f");
    s.mettre_en_place(&p, &f, &j).unwrap();
    let droits = s.etat(&f, &j).unwrap().droits;
    println!("à sa place : droits {:o}", droits.unwrap_or(0));
    assert!(contenu(s, &f) == gros, "le contenu n'est pas le même");

    // Un nom pris ne s'écrase pas, et ne se remplace que si on le demande.
    envoyer(s, b"nouveau").unwrap();
    assert_eq!(s.mettre_en_place(&p, &f, &j), Err(Panne::NomPris));
    assert!(contenu(s, &f) == gros);
    let remplace = s.remplacer(&p, &f, &j);
    println!("remplacer : {remplace:?}");
    match remplace {
        Ok(()) => assert_eq!(contenu(s, &f), b"nouveau"),
        Err(_) => s.supprimer_fichier(&p, &j).unwrap(),
    }

    let d = chantier.joindre("d");
    s.creer_dossier(&d, &j).unwrap();
    assert_eq!(s.creer_dossier(&d, &j), Err(Panne::NomPris));
    assert_eq!(s.renommer(&f, &d, &j), Err(Panne::NomPris));
    let mut ici = f;
    for nom in noms {
        let vers = d.joindre(&NomDistant::new(*nom).unwrap());
        s.renommer(&ici, &vers, &j).unwrap();
        ici = vers;
    }
    assert_eq!(s.supprimer_dossier_vide(&d, &j), Err(Panne::PasVide));
    assert_eq!(s.supprimer_fichier(&d, &j), Err(Panne::PasUnFichier));
    s.supprimer_fichier(&ici, &j).unwrap();
    s.supprimer_dossier_vide(&d, &j).unwrap();

    // Arrêté en route, il ne reste rien.
    let courante = Arc::new(AtomicU64::new(0));
    let arret = Jeton::new(courante.clone(), 0);
    let (taille, debut) = (1 << 30, Instant::now());
    let source = &mut io::repeat(7).take(taille);
    let fait = s.ecrire_provisoire(&p, source, taille, &voulu, &arret, &mut |_| {
        courante.store(1, Ordering::Release);
    });
    println!("arrêt : {:?}", debut.elapsed());
    assert_eq!(fait, Err(Panne::Arretee));
    assert_eq!(combien(s, &chantier.dossier), 0);
}

const NOMS: [&str; 4] = ["l'été", "-rf", " $(id) & `id` ; #", "ordinaire"];

/// Un serveur prend aussi ceux-là, que `/sdcard` refuse.
fn noms_d_un_serveur() -> Vec<&'static str> {
    [&NOMS[..], &["deux\nlignes", "a\\b\"*"]].concat()
}

#[test]
fn le_deroule_passe_sur_un_faux_hote() {
    let faux = Faux::default();
    let telephone = faux.telephone("SERIE-1", "Téléphone d'essai");
    for (hote, ou, noms) in [
        (faux.serveur("alpha"), "/tmp", noms_d_un_serveur()),
        (telephone, "/sdcard/Download", NOMS.to_vec()),
    ] {
        faux.dossier(&hote, ou);
        let avant = faux.tout(&hote);
        tout_essayer(&faux, &hote, ou, &noms, 100_000);
        assert_eq!(faux.tout(&hote), avant);
    }
}

/// L'accord de l'utilisateur, et pour quel hôte ; sans lui, l'essai le dit et ne fait rien.
pub(super) fn accord(variable: &str) -> Option<String> {
    let hote = std::env::var(variable).ok().filter(|hote| !hote.is_empty());
    if hote.is_none() {
        println!("sans {variable}, cet essai ne joint personne et n'écrit rien");
    }
    hote
}

#[test]
fn seul_le_telephone_nomme_se_choisit() {
    let appareil = |serie: &str, panne| Appareil {
        serie: Serie::new(serie).unwrap(),
        nom: "Téléphone d'essai".into(),
        panne,
    };
    let joints = || vec![appareil("A-1", None), appareil("B-2", None)];
    assert_eq!(choisir(joints(), "B-2"), Ok(Serie::new("B-2").unwrap()));
    // Seul ou non, un autre ne prend pas sa place.
    for voulu in ["", "A", "a-1", "C-3"] {
        assert!(choisir(joints(), voulu).is_err(), "{voulu}");
        assert!(choisir(vec![appareil("A-1", None)], voulu).is_err());
    }
    let endormi = vec![
        appareil("A-1", Some(Panne::HorsLigne)),
        appareil("B-2", None),
    ];
    assert!(choisir(endormi, "A-1").is_err());
    let doubles = vec![appareil("A-1", None), appareil("A-1", None)];
    assert!(choisir(doubles, "A-1").is_err());
}

/// Un dossier qui reste fait échouer l'essai ; un dossier qu'on n'a pas créé ne s'efface pas.
#[test]
fn un_nettoyage_rate_se_voit() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.dossier(&hote, "/tmp");
    let avant = faux.tout(&hote);
    let ouvrir = || Chantier::ouvrir(&faux, &hote, "/tmp");
    let rate = |f: &dyn Fn()| catch_unwind(AssertUnwindSafe(f)).is_err();
    for panne in [Panne::NomPris, Panne::Coupee] {
        faux.rater(&hote, Geste::CreerDossier, panne);
        assert!(rate(&|| drop(ouvrir())), "{panne:?}");
        assert_eq!(faux.tout(&hote), avant);
    }
    assert!(!rate(&|| drop(ouvrir())));
    faux.rater(&hote, Geste::SupprimerDossierVide, Panne::DroitRefuse);
    assert!(rate(&|| drop(ouvrir())));
    assert_eq!(faux.tout(&hote).len(), avant.len() + 1);
}

/// `RECIF_ESSAI_ECRIRE_SERVEUR` : un alias de `~/.ssh/config`. Tout se passe dans `/tmp/recif-essai-…`.
#[test]
#[ignore = "ÉCRIT chez un vrai serveur : à lancer à la main, avec l'accord de l'utilisateur"]
fn un_vrai_serveur_s_ecrit() {
    let Some(alias) = accord("RECIF_ESSAI_ECRIRE_SERVEUR") else {
        return;
    };
    let ici = tempfile::tempdir().unwrap();
    let essai = HoteDEssai::serveur(&alias, ici.path()).unwrap();
    tout_essayer(&essai, essai.hote(), "/tmp", &noms_d_un_serveur(), 50 << 20);
}

/// `RECIF_ESSAI_ECRIRE_TELEPHONE` : le numéro de série que dit `adb devices`, tel quel. Tout se passe dans
/// `/sdcard/Download/recif-essai-…`. `RECIF_ESSAI_PHOTO` : une photo de ce PC à y envoyer
/// ensuite ; elle y reste jusqu'à la touche Entrée, le temps de regarder dans la galerie.
#[test]
#[ignore = "ÉCRIT chez un vrai téléphone : à lancer à la main, avec l'accord de l'utilisateur"]
fn un_vrai_telephone_s_ecrit() {
    let Some(voulu) = accord("RECIF_ESSAI_ECRIRE_TELEPHONE") else {
        return;
    };
    let j = jeton();
    let ici = tempfile::tempdir().unwrap();
    let essai = HoteDEssai::telephone(&voulu, ici.path()).unwrap();
    let hote = essai.hote();
    let ou = format!("{DEPART}/Download");
    tout_essayer(&essai, hote, &ou, &NOMS, 50 << 20);

    let Ok(photo) = std::env::var("RECIF_ESSAI_PHOTO") else {
        return;
    };
    let photo = std::fs::read(photo).expect("la photo");
    let chantier = Chantier::ouvrir(&essai, hote, &ou);
    let mut s = essai.ouvrir(hote, &j).unwrap();
    let p = chantier.joindre(&nom_provisoire(1).affiche());
    let (taille, voulu) = (photo.len() as u64, Voulu::default());
    let source = &mut Cursor::new(photo);
    s.ecrire_provisoire(&p, source, taille, &voulu, &j, &mut |_| {})
        .unwrap();
    s.mettre_en_place(&p, &chantier.joindre("recif-essai.jpg"), &j)
        .unwrap();
    println!("La photo est là. La galerie la montre-t-elle ? Entrée pour l'effacer.");
    let _ = io::stdin().read_line(&mut String::new());
}
