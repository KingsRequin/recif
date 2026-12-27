//! Renommer, créer, effacer, et suivre un lien : par une commande, puis une relecture.

use std::time::Instant;

use super::ecrire::un_telephone;
use super::*;

fn noms(telephone: &Telephone) -> Vec<Vec<u8>> {
    telephone.etat().arbre.keys().cloned().collect()
}

#[test]
fn renommer_un_fichier_un_dossier_un_lien() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    for (de, vers) in [
        ("/sdcard/Photos/a", "/sdcard/vide/l'été $(reboot)"),
        ("/sdcard/vide", "/sdcard/Photos/plein"),
        ("/data/d/casse", "/data/d/-rf"),
        ("/data/d/cible", "/data/d/a:b\n`reboot`"),
        ("/data/d", "/data/e"),
    ] {
        let fait = s.renommer(&chemin(de), &chemin(vers), &jeton());
        assert_eq!(fait, Ok(()), "{de}");
    }
    let etat = telephone.etat();
    let la = etat.fichier("/stockage/0/Photos/plein/l'été $(reboot)");
    assert_eq!(la, Some(&b"a"[..]));
    assert!(etat.arbre.contains_key(&b"/data/e/-rf"[..]));
    assert_eq!(etat.fichier("/data/e/a:b\n`reboot`"), Some(&b"cible"[..]));
}

#[test]
fn chaque_renommage_refuse_a_sa_panne() {
    let telephone = un_telephone();
    let avant = noms(&telephone);
    let mut s = session(&telephone);
    for (de, vers, panne) in [
        ("/sdcard/Photos/a", "/sdcard/vide", Panne::NomPris),
        ("/data/d/cible", "/data/d/casse", Panne::NomPris),
        ("/data/d/cible", "/data/d/cible", Panne::NomPris),
        ("/data/d/absent", "/data/d/b", Panne::Introuvable),
        ("/data/d/cible", "/data/absent/b", Panne::Introuvable),
        ("/data/d/cible", "/data/d/lien/b", Panne::PasUnDossier),
        // `mv` recopierait puis effacerait : ce n'est pas un renommage.
        ("/data/d/cible", "/sdcard/cible", Panne::AutreVolume),
        ("/sdcard/Photos", "/sdcard/Photos/b", Panne::NomRefuse),
        ("/sdcard/Photos", "/stockage/0/Photos/b", Panne::NomRefuse),
        ("/data", "/data2", Panne::PremierNiveau),
        ("/data/d", "/d", Panne::PremierNiveau),
        ("/sdcard", "/data/d/s", Panne::PremierNiveau),
        // Le vrai dossier de `/sdcard`, et celui qui le porte.
        ("/stockage/0", "/stockage/1", Panne::PremierNiveau),
        ("/stockage", "/data/d/s", Panne::PremierNiveau),
    ] {
        let fait = s.renommer(&chemin(de), &chemin(vers), &jeton());
        assert_eq!(fait, Err(panne), "{de} vers {vers}");
    }
    assert_eq!(noms(&telephone), avant);
    assert_eq!(telephone.etat().ecriture.recopies, 0);
}

#[test]
fn creer_un_dossier() {
    for droits_figes in [false, true] {
        let telephone = un_telephone();
        telephone.etat().ecriture.droits_figes = droits_figes;
        let mut s = session(&telephone);
        assert_eq!(s.creer_dossier(&chemin("/sdcard/neuf"), &jeton()), Ok(()));
        assert!(
            telephone
                .etat()
                .arbre
                .contains_key(&b"/stockage/0/neuf"[..])
        );
        for (ou, panne) in [
            ("/sdcard/neuf", Panne::NomPris),
            ("/data/d/casse", Panne::NomPris),
            ("/", Panne::NomPris),
            ("/data/absent/neuf", Panne::Introuvable),
        ] {
            assert_eq!(s.creer_dossier(&chemin(ou), &jeton()), Err(panne), "{ou}");
        }
        // Créé par un autre à l'instant : il n'est pas à nous.
        let poser = |etat: &mut telephone::Etat| etat.poser("/data/d/n", Contenu::Dossier);
        telephone.etat().ecriture.avant = Some(("mkdir", Box::new(poser)));
        let fait = s.creer_dossier(&chemin("/data/d/n"), &jeton());
        assert_eq!(fait, Err(Panne::NomPris));
    }
}

#[test]
fn un_lien_efface_garde_sa_cible() {
    let telephone = un_telephone();
    telephone
        .etat()
        .poser("/data/d/vers", Contenu::Lien("/data/ferme"));
    let mut s = session(&telephone);
    for lien in ["/data/d/lien", "/data/d/casse", "/data/d/vers"] {
        assert_eq!(s.supprimer_fichier(&chemin(lien), &jeton()), Ok(()));
        assert!(!telephone.etat().arbre.contains_key(lien.as_bytes()));
    }
    let etat = telephone.etat();
    assert_eq!(etat.fichier("/data/d/cible"), Some(&b"cible"[..]));
    assert!(etat.arbre.contains_key(&b"/data/ferme"[..]));
}

#[test]
fn chaque_suppression_refusee_a_sa_panne() {
    let telephone = un_telephone();
    telephone
        .etat()
        .poser("/data/racine", Contenu::Lien("/stockage"));
    let avant = noms(&telephone);
    let mut s = session(&telephone);
    for (ou, panne) in [
        ("/sdcard/Photos", Panne::PasUnFichier),
        ("/data/d/absent", Panne::Introuvable),
        ("/sdcard", Panne::PremierNiveau),
    ] {
        assert_eq!(
            s.supprimer_fichier(&chemin(ou), &jeton()),
            Err(panne),
            "{ou}"
        );
    }
    for (ou, panne) in [
        ("/sdcard/Photos", Panne::PasVide),
        ("/data/d/cible", Panne::PasUnDossier),
        ("/data/d/lien", Panne::PasUnDossier),
        ("/data/d/absent", Panne::Introuvable),
        ("/data", Panne::PremierNiveau),
        ("/stockage/0", Panne::PremierNiveau),
        ("/data/racine/0", Panne::PremierNiveau),
    ] {
        let fait = s.supprimer_dossier_vide(&chemin(ou), &jeton());
        assert_eq!(fait, Err(panne), "{ou}");
    }
    assert_eq!(noms(&telephone), avant);
    let vide = chemin("/sdcard/vide");
    assert_eq!(s.supprimer_dossier_vide(&vide, &jeton()), Ok(()));
}

#[test]
fn les_liens_se_suivent_par_une_commande() {
    let telephone = un_telephone();
    let mut s = session(&telephone);
    let j = jeton();
    for (de, vrai) in [
        ("/sdcard/Photos/a", "/stockage/0/Photos/a"),
        ("/data/d/lien", "/data/d/cible"),
        ("/data", "/data"),
        ("/sdcard", "/stockage/0"),
    ] {
        assert_eq!(s.chemin_reel(&chemin(de), &j), Ok(chemin(vrai)));
    }
    for (de, panne) in [
        ("/data/absent", Panne::Introuvable),
        ("/data/d/casse", Panne::LienSansFin),
    ] {
        assert_eq!(s.chemin_reel(&chemin(de), &j), Err(panne));
    }
    let cible = |s: &mut SessionAdb, de: &str| s.cible(&chemin(de), &jeton());
    assert_eq!(cible(&mut s, "/data/d/casse"), Ok(b"/nulle/part".to_vec()));
    assert_eq!(cible(&mut s, "/data/d/cible"), Err(Panne::Autre));
    assert_eq!(cible(&mut s, "/data/absent"), Err(Panne::Introuvable));
}

type Demande = fn(&mut SessionAdb, &Jeton) -> Result<(), Panne>;

const GESTES: [(&str, Demande); 4] = [
    ("mv", |s, j| {
        s.renommer(&chemin("/data/d/cible"), &chemin("/data/d/c"), j)
    }),
    ("mkdir", |s, j| s.creer_dossier(&chemin("/data/d/c"), j)),
    ("rm", |s, j| {
        s.supprimer_fichier(&chemin("/data/d/cible"), j)
    }),
    ("rmdir", |s, j| {
        s.supprimer_dossier_vide(&chemin("/sdcard/vide"), j)
    }),
];

/// Seule la connexion de la commande s'est perdue : le téléphone est là, et la relecture dit que c'est fait.
#[test]
fn une_reponse_perdue_se_relit() {
    for (programme, geste) in GESTES {
        let telephone = un_telephone();
        telephone.etat().ecriture.perdre = Some(programme);
        let mut s = session(&telephone);
        assert_eq!(geste(&mut s, &jeton()), Ok(()), "{programme}");
    }
    // Coupé avant d'avoir rien fait : on ne le prétend pas.
    for (programme, geste) in GESTES {
        let telephone = un_telephone();
        let avant = noms(&telephone);
        let mut s = session(&telephone);
        let couper = |etat: &mut telephone::Etat| etat.avant_la_coupure = 0;
        telephone.etat().ecriture.avant = Some((programme, Box::new(couper)));
        telephone.etat().ecriture.rien = true;
        assert_eq!(geste(&mut s, &jeton()), Err(Panne::Coupee), "{programme}");
        assert_eq!(noms(&telephone), avant);
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
    }
}

/// Un arrêt laisse à une commande partie le temps de finir ; un téléphone muet, lui, ne retient personne.
#[test]
fn un_arret_pendant_une_commande() {
    for (programme, geste) in GESTES {
        for muet in [false, true] {
            let telephone = un_telephone();
            let mut s = session(&telephone);
            let courante = Arc::new(AtomicU64::new(0));
            let j = Jeton::new(courante.clone(), 0);
            let arreter = move |_: &mut telephone::Etat| courante.store(1, Ordering::Release);
            telephone.etat().ecriture.avant = Some((programme, Box::new(arreter)));
            telephone.etat().ecriture.taire = muet.then_some(programme);
            let debut = Instant::now();
            // Muet, il l'a fait quand même, et le reste du téléphone répond : la relecture suffit.
            assert_eq!(geste(&mut s, &j), Ok(()), "{programme}");
            assert!(debut.elapsed() < GARDE_FOU / 2);
            let lancees = telephone.etat().ecriture.lancees.len();
            assert_eq!(geste(&mut s, &j), Err(Panne::Arretee));
            assert_eq!(telephone.etat().ecriture.lancees.len(), lancees);
        }
    }
}

/// Un téléphone qui ne dit pas comment finit une commande se lit, et ne se change pas.
#[test]
fn sans_code_de_fin_rien_ne_se_change() {
    let telephone = un_telephone();
    telephone.etat().fonctions = "cmd,stat_v2,ls_v2";
    let avant = noms(&telephone);
    let mut s = session(&telephone);
    for (programme, geste) in GESTES {
        let fait = geste(&mut s, &jeton());
        assert_eq!(fait, Err(Panne::NonPrisEnCharge), "{programme}");
    }
    let j = jeton();
    let lien = chemin("/data/d/lien");
    assert_eq!(s.chemin_reel(&lien, &j), Err(Panne::NonPrisEnCharge));
    assert_eq!(s.cible(&lien, &j), Err(Panne::NonPrisEnCharge));
    let envoi = super::ecrire::envoyer(&mut s, "/data/d", b"x");
    assert_eq!(envoi, Err(Panne::NonPrisEnCharge));
    assert_eq!(noms(&telephone), avant);
    assert_eq!(lister(&mut s, "/data").1, Ok(()));
}
