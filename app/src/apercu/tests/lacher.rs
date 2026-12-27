//! L'aperçu lâche ce qu'il montre avant une opération de Récif, puis le reprend (R477). Une vidéo est dans
//! `video/dossier.rs`, un document dans `office.rs`.

use std::fs::{self, File};
use std::os::windows::fs::OpenOptionsExt;
use std::rc::Rc;

use recif_core::annulation::{ALaCorbeille, Inverse};
use recif_sys::operations::Demande;

use super::*;
use crate::actions::chantier::{Chantier, Nouvelle, Suite};
use crate::apercu::touches_par;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::noms_jetes;

const DELETE: u32 = 0x0001_0000;

fn chemins(noms: &[&str]) -> Vec<PathBuf> {
    noms.iter().map(PathBuf::from).collect()
}

#[test]
fn une_lecture_s_arrete_avant_l_operation_et_reprend_apres() {
    let mut b = Banc::new(|_| Conduite::JusquAuJeton);
    let a = photo("a.jpg");
    b.montrer(&a);
    b.debut();
    assert!(b.apercu.tient(&chemins(&[r"d:\photos\A.jpg"])));
    assert!(b.apercu.tient(&chemins(&[r"D:\Photos"])), "au-dessus");
    assert!(!b.apercu.tient(&chemins(&[r"D:\Photos\a.jp", r"D:\Pho"])));

    let touches = chemins(&[r"D:\Photos\a.jpg"]);
    b.apercu.lacher(1, touches.clone());
    assert!(b.fin().1, "elle a vu son jeton périmé");
    assert!(b.apercu.tient(&touches), "sa réponse n'est pas là");
    let reponse = b.reponse();
    b.apercu.recevoir(reponse);
    assert!(!b.apercu.tient(&touches));
    assert!(b.apercu.travaux.au_repos(), "rien ne se relit pendant");

    b.apercu.reprendre(1);
    assert_eq!(b.debut().demande.chemin, chemin(&a));
}

#[test]
fn un_changement_pendant_l_operation_se_relit_a_sa_fin() {
    let mut b = Banc::retenu();
    b.montrer(&photo("a.jpg"));
    b.finir_une_lecture();
    b.apercu.lacher(1, chemins(&[r"D:\Photos\a.jpg"]));
    let mut change = element("a.jpg", false);
    change.taille += 1;
    b.montrer(&Sujet::Fichier {
        element: change,
        genre: Genre::Image,
    });
    assert!(b.apercu.travaux.au_repos());
    assert!(b.apercu.etat().lu.is_some(), "ce qui est montré reste");
    b.apercu.reprendre(1);
    assert_eq!(b.finir_une_lecture().revision, 1);
}

#[test]
fn un_autre_choix_se_lit_pendant_l_operation() {
    let mut b = Banc::retenu();
    b.montrer(&photo("a.jpg"));
    b.finir_une_lecture();
    b.apercu.lacher(1, chemins(&[r"D:\Photos\a.jpg"]));
    b.montrer(&photo("b.jpg"));
    b.finir_une_lecture();
    // Revenu sur ce qu'elle touche, il attend sa fin.
    b.montrer(&photo("a.jpg"));
    assert!(b.apercu.travaux.au_repos());
    b.apercu.reprendre(1);
    b.finir_une_lecture();
}

#[test]
fn ce_qu_une_operation_touche() {
    let sources = chemins(&[r"D:\a\x.txt"]);
    let dossier = PathBuf::from(r"D:\b");
    let copier = Demande::Copier {
        sources: sources.clone(),
        dossier: dossier.clone(),
    };
    // Lire à deux ne gêne pas ; remplacer, si.
    assert_eq!(touches_par(&copier), chemins(&[r"D:\b\x.txt"]));
    let deplacer = Demande::Deplacer { sources, dossier };
    let attendus = chemins(&[r"D:\b\x.txt", r"D:\a\x.txt"]);
    assert_eq!(touches_par(&deplacer), attendus);
    let retour = Inverse::Deplacer(vec![(r"D:\b\y".into(), r"D:\a\y".into())]);
    assert_eq!(
        touches_par(&Demande::Inverse(retour)),
        chemins(&[r"D:\b\y"])
    );
}

/// Un élément jeté arrive sous le nom qu'il avait : c'est là qu'un fichier peut être remplacé.
#[test]
fn ce_que_touche_une_sortie_de_la_corbeille() {
    let jete = r"C:\$Recycle.Bin\S-1-5-21-1\$RAAAAAA.txt";
    let origine = r"D:\a\lettre.txt";
    let restaurer = Demande::Inverse(Inverse::Restaurer(vec![ALaCorbeille {
        origine: origine.into(),
        dans_la_corbeille: jete.into(),
    }]));
    assert_eq!(touches_par(&restaurer), chemins(&[jete, origine]));

    let sources = chemins(&[jete]);
    noms_jetes::retenir(&sources, &["lettre.txt".into()]);
    let dossier = PathBuf::from(r"D:\b");
    let deplacer = Demande::Deplacer { sources, dossier };
    assert_eq!(touches_par(&deplacer), chemins(&[r"D:\b\lettre.txt", jete]));
}

/// Un vrai RAR de 300 000 éléments : UnRAR met environ 2 s à en lire les en-têtes (PC libre, exe de
/// debug), l'archive ouverte sans partager la suppression (R407).
fn long_rar() -> Vec<u8> {
    let donnees =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/recif-apercu/tests/donnees");
    let modele = fs::read(donnees.join("version.rar")).unwrap();
    // La signature et l'en-tête de l'archive, un fichier, la fin.
    let (debut, reste) = modele.split_at(20);
    let (fichier, fin) = reste.split_at(60);
    [debut, &fichier.repeat(300_000), fin].concat()
}

#[test]
fn un_rar_retenu_se_lache_avant_sa_suppression() {
    let dossier = tempfile::tempdir().unwrap();
    let racine = recif_sys::liste::vraie_casse(dossier.path()).unwrap();
    let rar = racine.join("long.rar");
    fs::write(&rar, long_rar()).unwrap();
    exterieur::poser(Exterieur::Fictif(Rc::new(Fictif::dans(racine))));
    let (envoi, nouvelles) = mpsc::channel();
    let retour = Arc::new(move |nouvelle| {
        let _ = envoi.send(nouvelle);
    });
    let mut chantier = Chantier::avec_apercus(retour, Box::new(|_, _| true));

    let mut b = Banc::new(|_| Conduite::Vraie);
    let mut element = Element {
        chemin: rar.clone(),
        ..element("long.rar", false)
    };
    let mut lire = |b: &mut Banc| {
        element.taille += 1;
        b.montrer(&Sujet::Fichier {
            element: element.clone(),
            genre: Genre::Archive,
        });
        b.debut().lacher();
    };
    // Regarder si le RAR est tenu demande le droit de le supprimer, qu'UnRAR ne partage pas : s'il
    // l'ouvre pendant un regard, il échoue, et ne le tiendra plus. La première fois, exprès.
    let supprimable = || File::options().access_mode(DELETE).share_mode(7).open(&rar);
    let regard = supprimable().unwrap();
    lire(&mut b);
    let manquee = b.reponse();
    drop(regard);
    assert!(matches!(manquee.lu, Err(Echec::Illisible)));
    b.apercu.recevoir(manquee);
    lire(&mut b);
    let debut = Instant::now();
    while supprimable().is_ok() {
        assert!(debut.elapsed() < GARDE_FOU, "UnRAR ne l'ouvre pas");
        // Finie sans avoir été vue : gênée par un regard, ou plus rapide que lui.
        if let Ok(manquee) = b.reponses.try_recv() {
            b.apercu.recevoir(manquee);
            lire(&mut b);
        }
        thread::yield_now();
    }

    let _ = chantier.supprimer(1, vec![rar.clone()], true);
    let touches = vec![rar.clone()];
    b.apercu.lacher(1, touches.clone());
    let reponse = b.reponse();
    assert!(matches!(reponse.lu, Err(Echec::Annule)), "{:?}", reponse.lu);
    b.apercu.recevoir(reponse);
    assert!(!b.apercu.tient(&touches));
    assert!(rar.exists(), "l'opération attendait");
    chantier.partir(1);
    let mut suites = Vec::new();
    while chantier.occupe() {
        let nouvelle = nouvelles.recv_timeout(GARDE_FOU).unwrap();
        if let Nouvelle::Finie { fin, .. } = &nouvelle {
            assert!(fin.bilan.erreurs.is_empty(), "{fin:?}");
        }
        suites.extend(chantier.recevoir(nouvelle));
    }
    assert!(!rar.exists());
    assert!(suites.contains(&Suite::Reprise { operation: 1 }));
}
