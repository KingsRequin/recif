//! `mv` recopie puis efface dès que `rename` refuse, sans vérifier sa copie : ce qui s'y perdrait ne part jamais. Et un geste refusé
//! se relit comme un autre.

use super::ecrire::{envoyer, provisoire, session_notee, suivi};
use super::*;

const DATA: &str = "/storage/emulated/0/Android/data";

/// Un stockage partagé comme un vrai, et une carte mémoire. Partout le même numéro de disque, sauf sur la carte.
fn un_stockage() -> Telephone {
    let dossiers = [
        "/storage",
        "/storage/emulated",
        "/storage/emulated/0",
        "/storage/emulated/0/Android",
        DATA,
        "/storage/emulated/0/Android/data/a",
        "/storage/emulated/0/Android/data/a/files",
        "/storage/emulated/0/Android/data/a/cache",
        "/storage/emulated/0/Android/data/b",
        "/storage/emulated/0/Android/obb",
        "/storage/emulated/0/Android/media",
        "/storage/emulated/0/Android/media/a",
        "/storage/emulated/0/Android/media/a/photos",
        "/storage/emulated/0/Download",
        "/storage/emulated/0/Download/photos",
        "/storage/emulated/0/Download/Android",
        "/storage/emulated/0/Download/Android/data",
        "/storage/emulated/0/ailleurs",
        "/storage/1234-5678",
        "/storage/1234-5678/DCIM",
        "/storage/1234-5678/Android",
        "/storage/1234-5678/Android/data",
        "/storage/1234-5678/Android/data/a",
    ];
    let fichiers = [
        "/storage/emulated/0/Download/film",
        "/storage/emulated/0/Download/photos/1",
        "/storage/emulated/0/Download/photos/2",
        "/storage/emulated/0/Android/data/a/files/x",
        "/storage/emulated/0/Android/media/a/x",
        "/storage/1234-5678/DCIM/x",
    ];
    let dossiers = dossiers.map(|d| (d, Contenu::Dossier));
    let fichiers = fichiers.map(|f| (f, Contenu::Fichier(contenu(100))));
    let lien = ("/sdcard", Contenu::Lien("/storage/emulated/0"));
    let telephone = Telephone::nouveau(dossiers.into_iter().chain(fichiers).chain([lien]));
    let mut etat = telephone.etat();
    etat.ecriture.volumes = vec!["/storage/1234-5678"];
    etat.ecriture.projets = vec![
        "/storage/emulated/0/Android/data/a",
        "/storage/emulated/0/Android/data/b",
        DATA,
        "/storage/emulated/0/Android/obb",
        "/storage/emulated/0/Android/media/a",
        "/storage/emulated/0/ailleurs",
        "/storage/1234-5678/Android/data/a",
    ];
    etat.ecriture.types = vec!["/storage/emulated/0"];
    drop(etat);
    telephone
}

fn fichiers(telephone: &Telephone) -> Vec<(Vec<u8>, Option<Vec<u8>>)> {
    let etat = telephone.etat();
    let tous = etat.arbre.iter().map(|(chemin, contenu)| {
        let octets = match contenu {
            Contenu::Fichier(octets) => Some(octets.clone()),
            _ => None,
        };
        (chemin.clone(), octets)
    });
    tous.collect()
}

fn mv_lances(telephone: &Telephone) -> usize {
    let etat = telephone.etat();
    let lancees = etat.ecriture.lancees.iter();
    lancees.filter(|mots| mots[0].ends_with("/mv")).count()
}

/// Le numéro de disque est le même des deux côtés, et `rename` refuserait : rien ne se lance.
#[test]
fn rien_ne_passe_par_les_dossiers_d_android() {
    let telephone = un_stockage();
    let avant = fichiers(&telephone);
    let mut s = session(&telephone);
    for (de, vers, panne) in [
        (
            "/sdcard/Download/film",
            "/sdcard/Android/data/a/files/film",
            Panne::AutreVolume,
        ),
        (
            "/sdcard/Download/photos",
            "/sdcard/Android/data/a/photos",
            Panne::AutreVolume,
        ),
        (
            "/sdcard/Download/photos",
            "/sdcard/Android/obb/photos",
            Panne::AutreVolume,
        ),
        (
            "/sdcard/Download/photos",
            "/sdcard/Android/media/photos",
            Panne::AutreVolume,
        ),
        (
            "/sdcard/Android/data/a/files/x",
            "/sdcard/Download/x",
            Panne::AutreVolume,
        ),
        (
            "/sdcard/Android/data/a/files",
            "/sdcard/Android/data/b/files",
            Panne::AutreVolume,
        ),
        // Du même projet, mais rien ne le dit.
        (
            "/sdcard/Android/data/a/files/x",
            "/sdcard/Android/data/a/cache/x",
            Panne::AutreVolume,
        ),
        ("/sdcard/Android", "/sdcard/Download/A", Panne::AutreVolume),
        (
            "/sdcard/Android/data/a",
            "/sdcard/Android/data/c",
            Panne::NonPrisEnCharge,
        ),
        (
            "/sdcard/Android/obb",
            "/sdcard/Android/obb2",
            Panne::NonPrisEnCharge,
        ),
        (
            "/sdcard/Android",
            "/sdcard/Android2",
            Panne::NonPrisEnCharge,
        ),
        (
            "/storage/1234-5678/DCIM/x",
            "/storage/1234-5678/Android/data/a/x",
            Panne::AutreVolume,
        ),
        (
            "/storage/1234-5678/DCIM/x",
            "/sdcard/Download/x",
            Panne::AutreVolume,
        ),
        // Une carte mémoire ne se renomme pas, ni ce qui la porte.
        ("/storage/1234-5678", "/storage/carte", Panne::PremierNiveau),
        (
            "/storage/emulated",
            "/storage/1234-5678/e",
            Panne::PremierNiveau,
        ),
    ] {
        let fait = s.renommer(&chemin(de), &chemin(vers), &jeton());
        assert_eq!(fait, Err(panne), "{de} vers {vers}");
    }
    assert_eq!(mv_lances(&telephone), 0);
    assert_eq!(fichiers(&telephone), avant);
}

/// Un fichier neuf y reçoit le projet de son type : même sans changer de dossier, `mv` viderait l'arrivée. Rien n'y part donc, pas même
/// l'envoi.
#[test]
fn rien_ne_s_ecrit_chez_une_appli() {
    for (vrai, ici) in [
        (
            "/storage/emulated/0/Android/media/a",
            "/sdcard/Android/media/a",
        ),
        (
            "/storage/emulated/0/Android/data/a/files",
            "/sdcard/Android/data/a/files",
        ),
        ("/storage/emulated/0/android/OBB", "/sdcard/android/OBB"),
        (
            "/storage/1234-5678/Android/data/a",
            "/storage/1234-5678/Android/data/a",
        ),
    ] {
        let telephone = un_stockage();
        let mut etat = telephone.etat();
        // La casse ne compte pas chez un vrai.
        etat.poser("/storage/emulated/0/android", Contenu::Dossier);
        etat.poser(vrai, Contenu::Dossier);
        let p = provisoire(vrai).affiche();
        etat.poser(&p, Contenu::Fichier(b"laisse".to_vec()));
        etat.poser(&format!("{vrai}/x"), Contenu::Fichier(contenu(100)));
        etat.poser(&format!("{vrai}/d"), Contenu::Dossier);
        drop(etat);
        let avant = fichiers(&telephone);
        let mut s = session(&telephone);
        let (j, refus) = (jeton(), Err(Panne::NonPrisEnCharge));
        let dans = |nom: &str| chemin(format!("{ici}/{nom}"));
        let source = &mut std::io::Cursor::new(b"nouveau");
        let autre = chemin(ici).joindre(&recif_core::distant::nom_provisoire(8));
        let voulu = Voulu::default();
        let envoye = s.ecrire_provisoire(&autre, source, 7, &voulu, &j, &mut |_| {});
        assert_eq!(envoye.err(), Some(Panne::NonPrisEnCharge), "{ici}");
        assert!(telephone.etat().ecriture.vises.is_empty());
        let p = provisoire(ici);
        assert_eq!(s.mettre_en_place(&p, &dans("n"), &j), refus, "{ici}");
        assert_eq!(s.remplacer(&p, &dans("x"), &j), refus, "{ici}");
        assert_eq!(s.renommer(&dans("x"), &dans("y"), &j), refus, "{ici}");
        assert_eq!(s.renommer(&dans("d"), &dans("e"), &j), refus, "{ici}");
        assert_eq!(mv_lances(&telephone), 0);
        assert_eq!(fichiers(&telephone), avant);
        // Ce qui ne passe pas par `mv` y reste permis.
        assert_eq!(s.creer_dossier(&dans("neuf"), &j), Ok(()));
        assert_eq!(s.supprimer_fichier(&dans("x"), &j), Ok(()));
    }
}

const ICI: &str = "/sdcard/Download/sorti";
const VRAI_X: &str = "/storage/emulated/0/Download/sorti/x";

/// Un dossier sorti d'`Android/media` par une autre appli : ailleurs, mais toujours marqué.
fn un_dossier_sorti() -> Telephone {
    let telephone = un_stockage();
    let sorti = "/storage/emulated/0/Download/sorti";
    let mut etat = telephone.etat();
    etat.sortir_de_chez_une_appli("/storage/emulated/0/Android/media/a", sorti);
    assert_eq!(etat.fichier(VRAI_X), Some(&contenu(100)[..]));
    drop(etat);
    telephone
}

/// Ce que font deux `mv` de suite : `f` se fait juste avant le second.
fn avant_le_second(telephone: &Telephone, f: impl FnOnce(&mut telephone::Etat) + Send + 'static) {
    let premier = move |etat: &mut telephone::Etat| etat.ecriture.avant = Some(("mv", Box::new(f)));
    telephone.etat().ecriture.avant = Some(("mv", Box::new(premier)));
}

/// `rename` y refuserait le nouveau : cela se voit sur lui seul, avant que `mv` n'approche de l'ancien.
#[test]
fn un_dossier_sorti_de_chez_une_appli_garde_ses_fichiers() {
    let (telephone, ici) = (un_dossier_sorti(), tempfile::tempdir().unwrap());
    let mut s = session_notee(&telephone, ici.path());
    let (p, x, j) = (provisoire(ICI), chemin(format!("{ICI}/x")), jeton());
    envoyer(&mut s, ICI, b"nouveau").unwrap();
    let avant = fichiers(&telephone);
    assert_eq!(s.remplacer(&p, &x, &j), Err(Panne::NonPrisEnCharge));
    assert_eq!(fichiers(&telephone), avant);
    // Il reste sous son nom, et s'efface.
    assert_eq!(s.supprimer_fichier(&p, &j), Ok(()));
    drop(s);
    assert_eq!(telephone.etat().provisoires(), 0);
    assert_eq!(suivi(ici.path()).laisses(&chemin(ICI)), []);
}

/// Le double vide ne s'efface pas : c'est toujours un refus, et l'envoi suivant s'en charge.
#[test]
fn un_double_qui_resiste_reste_au_carnet() {
    let (telephone, ici) = (un_dossier_sorti(), tempfile::tempdir().unwrap());
    let mut s = session_notee(&telephone, ici.path());
    let (p, x, j) = (provisoire(ICI), chemin(format!("{ICI}/x")), jeton());
    envoyer(&mut s, ICI, b"nouveau").unwrap();
    telephone.etat().ecriture.rate = Some(("rm", false, "Permission denied"));
    assert_eq!(s.remplacer(&p, &x, &j), Err(Panne::NonPrisEnCharge));
    assert_eq!(telephone.etat().fichier(VRAI_X), Some(&contenu(100)[..]));
    assert_eq!(telephone.etat().provisoires(), 2);
    assert_eq!(s.supprimer_fichier(&p, &j), Ok(()));
    drop(s);
    let mut s = session_notee(&telephone, ici.path());
    envoyer(&mut s, ICI, b"encore").unwrap();
    assert_eq!(telephone.etat().provisoires(), 1);
}

/// La marque du nouveau change entre l'essai et le remplacement : `mv` a vidé l'ancien avant de mourir. Ce n'est pas un refus.
#[test]
fn un_ancien_vide_ne_se_dit_pas_intact() {
    let (telephone, ici) = (un_dossier_sorti(), tempfile::tempdir().unwrap());
    telephone.etat().ecriture.types = Vec::new();
    let mut s = session_notee(&telephone, ici.path());
    envoyer(&mut s, ICI, b"nouveau").unwrap();
    avant_le_second(&telephone, |etat| {
        let neufs = etat.arbre.keys().filter(|c| c.ends_with(b".partiel"));
        etat.ecriture.types_recus = neufs.cloned().collect();
    });
    let fait = s.remplacer(&provisoire(ICI), &chemin(format!("{ICI}/x")), &jeton());
    assert_eq!(telephone.etat().fichier(VRAI_X), Some(&b""[..]));
    assert_eq!(fait, Err(Panne::Incertaine));
    // Le nouveau, lui, est entier, et au carnet sous son second nom.
    drop(s);
    let etat = telephone.etat();
    let neuf = etat
        .arbre
        .keys()
        .find(|c| c.ends_with(b".partiel"))
        .unwrap();
    let neuf = CheminDistant::new(neuf.clone()).unwrap();
    assert_eq!(etat.fichier(&neuf.affiche()), Some(&b"nouveau"[..]));
    let laisses = suivi(ici.path()).laisses(&chemin(ICI));
    assert!(laisses.contains(&chemin(ICI).joindre(&neuf.nom().unwrap())));
}

/// Le même refus à une mise en place : il n'y a pas d'ancien à perdre, mais un fichier vide porte le nom.
#[test]
fn une_place_prise_par_un_fichier_vide_n_est_pas_un_refus() {
    let telephone = un_dossier_sorti();
    let mut s = session(&telephone);
    envoyer(&mut s, ICI, b"nouveau").unwrap();
    let n = chemin(format!("{ICI}/n"));
    let fait = s.mettre_en_place(&provisoire(ICI), &n, &jeton());
    assert_eq!(fait, Err(Panne::Incertaine));
}

const VRAI_FILM: &str = "/storage/emulated/0/Download/film";

/// Un remplacement qui échoue : refusé si l'ancien est intact, fait si le nouveau y est, incertain sinon. Refusé, le nouveau retrouve
/// son nom.
#[test]
fn un_remplacement_rate_se_juge_sur_l_ancien() {
    let refus = Err(Panne::DroitRefuse);
    for (fait_quand_meme, change, attendu) in [
        (false, None, refus),
        (true, None, Ok(())),
        (
            false,
            Some(Contenu::Fichier(b"autre".to_vec())),
            Err(Panne::Incertaine),
        ),
        (false, Some(Contenu::Dossier), Err(Panne::Incertaine)),
    ] {
        let telephone = un_stockage();
        let mut s = session(&telephone);
        envoyer(&mut s, "/sdcard/Download", b"nouveau").unwrap();
        avant_le_second(&telephone, move |etat| {
            etat.ecriture.rate = Some(("mv", fait_quand_meme, "Permission denied"));
            if let Some(contenu) = change {
                etat.poser(VRAI_FILM, contenu);
            }
        });
        let p = provisoire("/sdcard/Download");
        let fait = s.remplacer(&p, &chemin("/sdcard/Download/film"), &jeton());
        assert_eq!(fait, attendu, "{fait_quand_meme}");
        if fait == refus {
            assert_eq!(s.etat(&p, &jeton()).unwrap().taille, 7);
        }
    }
}

/// L'essai lui-même échoue, ou l'on arrête juste après : l'ancien est intact, et le nouveau attend sous son nom, seul au carnet.
#[test]
fn un_essai_rate_ou_arrete_ne_change_rien() {
    for arrete in [false, true] {
        let (telephone, ici) = (un_stockage(), tempfile::tempdir().unwrap());
        let mut s = session_notee(&telephone, ici.path());
        envoyer(&mut s, "/sdcard/Download", b"nouveau").unwrap();
        let avant = fichiers(&telephone);
        let courante = Arc::new(AtomicU64::new(0));
        let j = Jeton::new(courante.clone(), 0);
        let mut etat = telephone.etat();
        let attendu = match arrete {
            true => {
                let arreter = move |_: &mut telephone::Etat| courante.store(1, Ordering::Release);
                etat.ecriture.avant = Some(("mv", Box::new(arreter)));
                Panne::Arretee
            }
            false => {
                etat.ecriture.rate = Some(("mv", false, "Permission denied"));
                Panne::DroitRefuse
            }
        };
        drop(etat);
        let p = provisoire("/sdcard/Download");
        let fait = s.remplacer(&p, &chemin("/sdcard/Download/film"), &j);
        assert_eq!(fait, Err(attendu));
        assert_eq!(fichiers(&telephone), avant);
        // Un aller, et un retour s'il le faut.
        assert_eq!(mv_lances(&telephone), 1 + usize::from(arrete));
        drop(s);
        let laisses = suivi(ici.path()).laisses(&chemin("/sdcard/Download"));
        assert_eq!(laisses, [p]);
    }
}

/// Refusé, puis il ne retrouve pas son nom : l'appelant ne le trouverait plus, donc ce n'est pas un simple refus.
#[test]
fn un_retour_manque_se_dit() {
    let (telephone, ici) = (un_stockage(), tempfile::tempdir().unwrap());
    let mut s = session_notee(&telephone, ici.path());
    envoyer(&mut s, "/sdcard/Download", b"nouveau").unwrap();
    avant_le_second(&telephone, |etat| {
        etat.ecriture.rate = Some(("mv", false, "Permission denied"));
        let encore = |etat: &mut telephone::Etat| {
            etat.ecriture.rate = Some(("mv", false, "Permission denied"));
        };
        etat.ecriture.avant = Some(("mv", Box::new(encore)));
    });
    let p = provisoire("/sdcard/Download");
    let fait = s.remplacer(&p, &chemin("/sdcard/Download/film"), &jeton());
    assert_eq!(fait, Err(Panne::Incertaine));
    assert_eq!(telephone.etat().fichier(VRAI_FILM), Some(&contenu(100)[..]));
    drop(s);
    // L'envoi suivant dans ce dossier l'efface.
    let mut s = session_notee(&telephone, ici.path());
    envoyer(&mut s, "/sdcard/Download", b"encore").unwrap();
    assert_eq!(telephone.etat().provisoires(), 1);
}

/// Un nom qui n'est pas à nous ne se prend ni ne s'efface.
#[test]
fn un_second_nom_deja_pris_se_laisse() {
    let telephone = un_stockage();
    let mut s = session(&telephone);
    envoyer(&mut s, "/sdcard/Download", b"nouveau").unwrap();
    let second = crate::provisoire::jumeau(&provisoire("/storage/emulated/0/Download")).unwrap();
    let autre = Contenu::Fichier(b"autre".to_vec());
    telephone.etat().poser(&second.affiche(), autre);
    let avant = fichiers(&telephone);
    let p = provisoire("/sdcard/Download");
    let fait = s.remplacer(&p, &chemin("/sdcard/Download/film"), &jeton());
    assert_eq!(fait, Err(Panne::Autre));
    assert_eq!(fichiers(&telephone), avant);
    assert_eq!(mv_lances(&telephone), 0);
}

/// Le nouveau est parti, mais c'est un autre qui l'a effacé : l'ancien, de même taille, n'est pas le nouveau.
#[test]
fn un_provisoire_efface_par_un_autre_ne_fait_pas_un_remplacement() {
    let telephone = un_stockage();
    let mut s = session(&telephone);
    envoyer(&mut s, "/sdcard/Download", &[7; 100]).unwrap();
    avant_le_second(&telephone, |etat| {
        etat.arbre.retain(|c, _| !c.ends_with(b".partiel"));
    });
    let p = provisoire("/sdcard/Download");
    let fait = s.remplacer(&p, &chemin("/sdcard/Download/film"), &jeton());
    assert_eq!(fait, Err(Panne::Introuvable));
}

/// Un dossier qui s'appelle seulement `Android` n'est pas gardé.
#[test]
fn un_autre_dossier_android_n_est_pas_garde() {
    let telephone = un_stockage();
    let mut s = session(&telephone);
    let j = jeton();
    let (de, vers) = ("/sdcard/Download/film", "/sdcard/Download/Android/data/f");
    assert_eq!(s.renommer(&chemin(de), &chemin(vers), &j), Ok(()));
    assert_eq!(telephone.etat().ecriture.recopies, 0);
}

/// Un refus de `rename` que rien n'annonçait : `mv` recopie, mais meurt à son premier octet, avant d'effacer l'original.
#[test]
fn une_recopie_imprevue_ne_perd_rien() {
    for (nom, place) in [("film", Some(10)), ("film", None), ("photos", Some(150))] {
        let telephone = un_stockage();
        telephone.etat().ecriture.place = place;
        let de = format!("/sdcard/Download/{nom}");
        let vers = format!("/sdcard/ailleurs/{nom}");
        let mut s = session(&telephone);
        let fait = s.renommer(&chemin(de), &chemin(vers), &jeton());
        // Quelque chose est né là-bas : ce n'est ni fait, ni sans effet.
        assert_eq!(fait, Err(Panne::Incertaine), "{nom}");
        let etat = telephone.etat();
        assert_eq!(etat.ecriture.recopies, 1);
        for ancien in ["film", "photos/1", "photos/2"] {
            let la = etat.fichier(&format!("/storage/emulated/0/Download/{ancien}"));
            assert_eq!(la, Some(&contenu(100)[..]), "{ancien}");
        }
    }
}

type Geste = fn(&mut SessionAdb, &Jeton) -> Result<(), Panne>;

const GESTES: [(&str, Geste); 4] = [
    ("mv", |s, j| {
        s.renommer(
            &chemin("/sdcard/Download/film"),
            &chemin("/sdcard/Download/f"),
            j,
        )
    }),
    ("mkdir", |s, j| {
        s.creer_dossier(&chemin("/sdcard/Download/n"), j)
    }),
    ("rm", |s, j| {
        s.supprimer_fichier(&chemin("/sdcard/Download/film"), j)
    }),
    ("rmdir", |s, j| {
        s.supprimer_dossier_vide(&chemin("/sdcard/ailleurs"), j)
    }),
];

/// Un échec se relit : refusé si rien n'a bougé, fait si tout y est, et rien d'autre ne se prétend.
#[test]
fn un_echec_se_relit() {
    for (programme, geste) in GESTES {
        for fait_quand_meme in [false, true] {
            let telephone = un_stockage();
            let avant = fichiers(&telephone);
            let phrase = (programme, fait_quand_meme, "Permission denied");
            telephone.etat().ecriture.rate = Some(phrase);
            let mut s = session(&telephone);
            let fait = geste(&mut s, &jeton());
            match fait_quand_meme {
                true => assert_eq!(fait, Ok(()), "{programme}"),
                false => {
                    assert_eq!(fait, Err(Panne::DroitRefuse), "{programme}");
                    assert_eq!(fichiers(&telephone), avant);
                    assert_eq!(s.depart(&jeton()), Ok(chemin("/sdcard")));
                }
            }
        }
    }
}

/// Fait, mais le téléphone s'en va avant la relecture : ce n'est pas un refus.
#[test]
fn un_geste_fait_que_rien_ne_relit_n_est_pas_un_refus() {
    for (programme, geste) in GESTES {
        let telephone = un_stockage();
        let mut s = session(&telephone);
        let courante = Arc::new(AtomicU64::new(0));
        let j = Jeton::new(courante.clone(), 0);
        let partir = move |etat: &mut telephone::Etat| {
            courante.store(1, Ordering::Release);
            etat.appareils.clear();
        };
        telephone.etat().ecriture.avant = Some((programme, Box::new(partir)));
        assert_eq!(geste(&mut s, &j), Err(Panne::Incertaine), "{programme}");
        assert_eq!(s.depart(&jeton()), Err(Panne::Coupee));
    }
}

/// Le vrai chemin est plus long que celui de `/sdcard` : il se juge avant de remplacer, pas après.
#[test]
fn un_chemin_trop_long_ne_se_remplace_pas() {
    let telephone = un_stockage();
    let dessous = format!("/{}", "d".repeat(940));
    let vrai = format!("/storage/emulated/0{dessous}");
    let ancien = format!("{vrai}/{}", "f".repeat(70));
    let mut etat = telephone.etat();
    etat.poser(&vrai, Contenu::Dossier);
    etat.poser(&ancien, Contenu::Fichier(b"ancien".to_vec()));
    drop(etat);
    let mut s = session(&telephone);
    let p = provisoire(&format!("/sdcard{dessous}"));
    let vrai_p = provisoire(&vrai).affiche();
    telephone
        .etat()
        .poser(&vrai_p, Contenu::Fichier(b"nouveau".to_vec()));
    let f = chemin(format!("/sdcard{dessous}/{}", "f".repeat(70)));
    assert_eq!(s.remplacer(&p, &f, &jeton()), Err(Panne::CheminTropLong));
    assert_eq!(telephone.etat().fichier(&ancien), Some(&b"ancien"[..]));
    assert_eq!(mv_lances(&telephone), 0);
}

/// Le téléphone dirait « accès refusé » d'un nom qu'il ne sait pas porter : il ne se demande pas.
#[test]
fn un_nom_interdit_se_dit_avant() {
    let telephone = un_stockage();
    let mut s = session(&telephone);
    let j = jeton();
    let film = chemin("/sdcard/Download/film");
    envoyer(&mut s, "/sdcard/Download", b"x").unwrap();
    let p = provisoire("/sdcard/Download");
    for signe in "\"*/:<>?\\|\n\x7f".chars().filter(|signe| *signe != '/') {
        for ou in ["/sdcard/Download", "/storage/1234-5678/DCIM"] {
            let vers = chemin(format!("{ou}/a{signe}b"));
            assert_eq!(s.renommer(&film, &vers, &j), Err(Panne::NomRefuse));
            assert_eq!(s.creer_dossier(&vers, &j), Err(Panne::NomRefuse));
            assert_eq!(s.mettre_en_place(&p, &vers, &j), Err(Panne::NomRefuse));
        }
    }
    assert_eq!(mv_lances(&telephone), 0);
    assert_eq!(s.creer_dossier(&chemin("/sdcard/été, l'an #2"), &j), Ok(()));
}

/// Vider une carte mémoire entière n'est pas supprimer un dossier.
#[test]
fn une_carte_memoire_ne_se_vide_pas() {
    let telephone = un_stockage();
    let mut s = session(&telephone);
    let mut compter = |ou: &str| {
        let compte = crate::recenser(&mut s, &chemin(ou), &jeton(), &mut |_| {});
        compte.map(|contenu| contenu.nombre())
    };
    for ou in [
        "/storage/1234-5678",
        "/storage/emulated",
        "/storage/emulated/0",
    ] {
        assert_eq!(compter(ou), Err(Panne::PremierNiveau), "{ou}");
    }
    assert_eq!(compter("/storage/1234-5678/DCIM"), Ok(2));
    telephone.etat().ecriture.volumes = vec!["/storage/emulated/0/Download/photos"];
    assert_eq!(compter("/sdcard/Download"), Err(Panne::VolumeMonte));
}

/// `adbd` donne à tous les droits du propriétaire : l'état rendu ne le cache pas.
#[test]
fn les_droits_demandes_s_elargissent() {
    let telephone = un_stockage();
    telephone.etat().poser("/data", Contenu::Dossier);
    telephone.etat().poser("/data/d", Contenu::Dossier);
    let mut s = session(&telephone);
    for (ou, voulus, donnes) in [
        ("/data/d", 0o600, 0o666),
        ("/data/d", 0o640, 0o666),
        ("/sdcard/Download", 0o600, 0o660),
    ] {
        let voulu = Voulu {
            modifie: None,
            droits: Some(voulus),
        };
        let p = provisoire(ou);
        let source = &mut std::io::Cursor::new(b"x");
        let etat = s.ecrire_provisoire(&p, source, 1, &voulu, &jeton(), &mut |_| {});
        assert_eq!(etat.unwrap().droits, Some(donnes));
        assert_eq!(s.supprimer_fichier(&p, &jeton()), Ok(()));
    }
}
