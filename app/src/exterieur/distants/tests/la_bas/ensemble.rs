//! Les petits fichiers voisins, qui partent ensemble (R2741) : tout ce qui se promet d'un seul vaut pour chacun.

use recif_core::distant::Original;
use recif_distant::Sort;

use super::*;

const GARDER: SiPris = SiPris::GarderLesDeux;

/// Pose `combien` petits fichiers dans le dossier `d` de ce PC, et rend celui-ci.
fn des_petits(l: &Loin, combien: usize) -> PathBuf {
    for i in 0..combien {
        l.poser(&format!("d/{i:03}"), &format!("contenu {i}"));
    }
    l.ici.path().join("d")
}

/// Tout ce qui est arrivé est entier, et aucun provisoire ne reste.
fn juger_l_arrivee(l: &Loin) -> usize {
    let la = l.dans("/srv/app/d");
    for nom in &la {
        let i: usize = nom.parse().unwrap_or_else(|_| panic!("reste {nom}"));
        let contenu = l.contenu(&format!("/srv/app/d/{nom}"));
        assert_eq!(contenu, Some(format!("contenu {i}")));
    }
    la.len()
}

/// La raison dit à quoi se reconnaît la copie cachée, sans citer son nom (R2763).
#[track_caller]
fn se_reconnait(raison: &str, cachee: &str) {
    let marques = ["« .recif- »", "« .partiel »"];
    assert!(marques.iter().all(|m| raison.contains(m)), "{raison}");
    assert!(!raison.contains(cachee), "{raison}");
}

#[test]
fn les_petits_partent_ensemble() {
    let l = Loin::serveur();
    let d = des_petits(&l, 100);
    l.poser("d/sous/a", "a");
    let gros = "x".repeat(300 << 10);
    l.poser("d/050-gros", &gros);
    let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(l.contenu("/srv/app/d/050-gros"), Some(gros));
    assert_eq!(l.contenu("/srv/app/d/sous/a").as_deref(), Some("a"));
    assert_eq!(l.dans("/srv/app/d").len(), 103);
    assert_eq!(distant(&bilan).vus.len(), 102);
    // Soixante-quatre, puis trente-six.
    assert_eq!(l.faux.compte(Geste::EnvoyerEnsemble), 2);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 102);
}

/// Au premier niveau aussi ; et chaque réponse à la question vaut dans un ensemble comme seule.
#[test]
fn un_nom_pris_suit_la_reponse_dans_un_ensemble() {
    for (si_pris, cites, attendu, contenu) in [
        (GARDER, &["b"][..], &["a", "b", "b (2)", "c"][..], "ancien"),
        (SiPris::Ignorer, &["b"], &["a", "b", "c"], "ancien"),
        (SiPris::Remplacer, &["b"], &["a", "b", "c"], "neuf"),
        (SiPris::Remplacer, &[], &["a", "b", "b (2)", "c"], "ancien"),
    ] {
        let l = Loin::serveur();
        l.fichier("/srv/app/b", "ancien");
        let sources = ["a", "b", "c"].map(|nom| l.poser(nom, "neuf"));
        let bilan = l.envoyer(sources.into(), "/srv/app", si_pris, cites);
        assert_eq!(l.dans("/srv/app"), attendu, "{bilan:?}");
        assert_eq!(l.contenu("/srv/app/b").as_deref(), Some(contenu));
        assert_eq!(l.faux.compte(Geste::EnvoyerEnsemble), 1);
        assert_eq!(distant(&bilan).rates, 0);
    }
}

/// Un fichier que rien ne laisse lire ne retient pas ses voisins, et se dit.
#[test]
fn un_illisible_ne_retient_pas_ses_voisins() {
    use std::os::windows::fs::OpenOptionsExt;
    let l = Loin::serveur();
    let d = des_petits(&l, 10);
    let mut seul = fs::File::options();
    let tenu = seul.read(true).share_mode(0).open(d.join("004")).unwrap();
    let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
    drop(tenu);
    assert_eq!(juger_l_arrivee(&l), 9);
    assert_eq!(manques(&bilan)[0], ("d/004".to_owned(), Defaut::Rate));
}

/// Coupé après chaque octet : ce qui est arrivé est entier et compté, le reste se dit, et rien ne traîne.
#[test]
fn coupe_au_milieu_d_un_ensemble() {
    for octets in (0..80).step_by(7) {
        let l = Loin::serveur();
        l.faux.par_blocs_de(4);
        let d = des_petits(&l, 9);
        l.faux.couper_apres(&l.hote, octets);
        let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
        let arrives = juger_l_arrivee(&l);
        assert_eq!(arrives, octets as usize / 9, "{bilan:?}");
        let fait = distant(&bilan);
        assert_eq!((fait.vus.len(), fait.incertains), (arrives, 0));
        assert_eq!(fait.incomplets, 1);
        assert!(bilan.erreurs[0].contains("connexion"), "{bilan:?}");
    }
}

/// Un nom parti se perd : ce qui est là-bas décide pour lui, et les suivants arrivent s'il y est.
#[test]
fn un_nom_perdu_dans_un_ensemble_se_relit() {
    for faite in [true, false] {
        let l = Loin::serveur();
        let d = des_petits(&l, 9);
        for _ in 0..3 {
            l.faux.pendant(&l.hote, Geste::MettreEnPlace, |_| {});
        }
        l.faux.pendant(&l.hote, Geste::MettreEnPlace, move |faux| {
            let hote = faux.gestes()[0].0.clone();
            faux.rater(&hote, Geste::MettreEnPlace, Panne::Coupee);
            if !faite {
                return;
            }
            let tout = faux.tout(&hote);
            let provisoire = tout.iter().find(|c| c.contains(".partiel")).unwrap();
            let etat = faux.voir(&hote, provisoire).unwrap();
            faux.oter(&hote, provisoire);
            faux.fichier(&hote, "/srv/app/d/003", "contenu 3");
            faux.regler(&hote, "/srv/app/d/003", |e| e.modifie = etat.modifie);
        });
        let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
        let fait = distant(&bilan);
        assert_eq!(juger_l_arrivee(&l), if faite { 9 } else { 3 }, "{bilan:?}");
        assert_eq!(fait.vus.len(), if faite { 9 } else { 3 });
        assert_eq!((fait.est_sans_defaut(), fait.incertains), (faite, 0));
    }
}

/// Muet pendant la mise en place : elle court peut-être encore. Ce fichier est incertain, et sa copie cachée se dit.
#[test]
fn un_muet_dans_un_ensemble_garde_la_copie() {
    let l = Loin::serveur();
    let d = des_petits(&l, 5);
    l.faux.rater(&l.hote, Geste::MettreEnPlace, Panne::Muet);
    let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
    let la = l.dans("/srv/app/d");
    let fait = distant(&bilan);
    assert_eq!((fait.incertains, fait.vus.len(), la.len()), (1, 0, 1));
    assert!(fait.ancien_en_doute, "le prochain envoi l'effacerait");
    let raison = &fait.manquants[0].raison;
    se_reconnait(raison, &la[0]);
}

/// L'arrêt tombe au milieu : ce qui est arrivé reste et se compte, rien d'autre ne part.
#[test]
fn arreter_au_milieu_d_un_ensemble() {
    let l = Loin::serveur();
    let d = des_petits(&l, 9);
    for _ in 0..4 {
        l.faux.pendant(&l.hote, Geste::EcrireProvisoire, |_| {});
    }
    let annulation = l.annulation.clone();
    (l.faux).pendant(&l.hote, Geste::EcrireProvisoire, move |_| {
        annulation.annuler()
    });
    let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
    assert!(bilan.annulee && bilan.erreurs.is_empty(), "{bilan:?}");
    assert_eq!(juger_l_arrivee(&l), 4);
    let fait = distant(&bilan);
    assert_eq!((fait.vus.len(), fait.incomplets, fait.rates), (4, 1, 1));
}

/// Seize noms se donnent d'un coup : la même coupure laisse un fichier fait, un autre pas, un troisième dont rien ne se sait.
#[test]
fn trois_doutes_dans_un_ensemble_se_jugent_chacun() {
    let l = Loin::serveur();
    let d = des_petits(&l, 6);
    let hote = l.hote.clone();
    l.faux.mener_l_ensemble(&l.hote, move |faux, petits| {
        let mut sorts = Vec::new();
        for (rang, petit) in petits.iter().enumerate() {
            // Placés : les deux premiers.
            let ou = match rang {
                0 | 1 => &petit.arrivee,
                _ => &petit.provisoire,
            };
            faux.fichier(&hote, ou.octets(), petit.octets.clone());
            faux.regler(&hote, ou.octets(), |e| e.modifie = petit.voulu.modifie);
            let ecrit = faux.voir(&hote, ou.octets()).unwrap();
            sorts.push(match rang {
                0 => Sort::La {
                    ecrit,
                    droits: None,
                },
                1..=3 => Sort::Incertain(ecrit),
                _ => Sort::PasParti,
            });
        }
        // Un autre a pris ce nom : rien ne dit ce qu'est devenu le nôtre.
        faux.fichier(&hote, petits[3].arrivee.octets(), "autre");
        (sorts, Err(Panne::Coupee))
    });
    let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
    let fait = distant(&bilan);
    assert_eq!((fait.vus.len(), fait.incertains), (2, 1), "{bilan:?}");
    let dits = manques(&bilan);
    assert!(
        dits.contains(&("d/002".to_owned(), Defaut::Rate)),
        "{dits:?}"
    );
    assert!(dits.contains(&("d/003".to_owned(), Defaut::Incertain)));
    // Seule reste la copie du doute, dite ; et rien d'autre n'est parti.
    let la = l.dans("/srv/app/d");
    assert_eq!(la.len(), 4, "{la:?}");
    let cachee = la.iter().find(|nom| nom.contains(".partiel")).unwrap();
    let doute = fait.manquants.iter().find(|m| m.chemin == "d/003").unwrap();
    assert!(fait.ancien_en_doute);
    se_reconnait(&doute.raison, cachee);
    assert_eq!(l.faux.compte(Geste::EnvoyerEnsemble), 1);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 0);
}

/// Un serveur peut confondre deux noms que la casse seule distingue : le second doit voir le premier.
#[test]
fn deux_noms_de_meme_casse_repliee_ne_partent_pas_ensemble() {
    let l = Loin::serveur();
    let sources = ["x/Été", "y/été", "z/autre"].map(|nom| {
        l.poser(nom, nom);
        l.ici.path().join(nom)
    });
    let vus = Arc::new(std::sync::Mutex::new(0));
    let combien = Arc::clone(&vus);
    l.faux.mener_l_ensemble(&l.hote, move |_, petits| {
        *combien.lock().unwrap() = petits.len();
        (vec![Sort::Refuse(Panne::Autre); petits.len()], Ok(()))
    });
    let bilan = l.envoyer(sources.into(), "/srv/app", GARDER, &[]);
    assert_eq!(*vus.lock().unwrap(), 2);
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(l.dans("/srv/app").len(), 3);
}

/// Un service récrit le premier dès qu'il est à sa place : le bilan dit l'état que l'envoi a posé, pour chacun, jamais ce qui se relit
/// ensuite. Un renvoi prendrait sinon la version du service pour la sienne, et l'écraserait. De même après un doute.
#[test]
fn le_bilan_dit_ce_que_l_ensemble_a_pose() {
    for coupe in [false, true] {
        let l = Loin::serveur();
        let d = des_petits(&l, 3);
        let hote = l.hote.clone();
        l.faux.mener_l_ensemble(&l.hote, move |faux, petits| {
            let mut sorts = Vec::new();
            for (rang, petit) in petits.iter().enumerate() {
                let ou = petit.arrivee.octets();
                faux.fichier(&hote, ou, petit.octets.clone());
                faux.regler(&hote, ou, |e| e.modifie = petit.voulu.modifie);
                let ecrit = faux.voir(&hote, ou).unwrap();
                sorts.push(match rang {
                    2 if coupe => Sort::Incertain(ecrit),
                    _ => Sort::La {
                        ecrit,
                        droits: None,
                    },
                });
            }
            faux.fichier(&hote, petits[0].arrivee.octets(), "du service");
            let fait = if coupe { Err(Panne::Coupee) } else { Ok(()) };
            (sorts, fait)
        });
        let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
        let vus = &distant(&bilan).vus;
        let poses: Vec<_> = vus
            .iter()
            .map(|vu| (vu.chemin.affiche(), vu.taille))
            .collect();
        let attendus = ["000", "001", "002"].map(|nom| (format!("/srv/app/d/{nom}"), 9));
        assert_eq!(poses, attendus, "{bilan:?}");
        assert_eq!(l.contenu("/srv/app/d/000").as_deref(), Some("du service"));
    }
}

/// Des copies ouvertes, petites et du même dossier : chacune suit son original. Le disparu ne revient pas avec les autres, et celui
/// qui a changé là-bas reste.
#[test]
fn des_renvois_ne_partent_pas_ensemble() {
    let l = Loin::serveur();
    let notes = ["a", "b", "c"].map(|nom| format!("/srv/app/{nom}"));
    let attendus = notes.each_ref().map(|la| {
        l.fichier(la, "avant");
        Original::de(chemin(la), &l.faux.voir(&l.hote, la).unwrap())
    });
    l.faux.oter(&l.hote, &notes[0]);
    l.fichier(&notes[1], "de là-bas");
    let bilan = l.distante(DemandeDistante::Envoyer {
        sources: ["a", "b", "c"].map(|nom| l.poser(nom, "d'ici")).into(),
        vers: l.lieu("/srv/app"),
        si_pris: SiPris::Remplacer,
        cites: noms(&["a", "b", "c"]),
        attendus: attendus.into(),
        recreer: false,
        nuage_accepte: false,
    });
    assert_eq!(l.dans("/srv/app"), ["b", "b (2)", "c"], "{bilan:?}");
    assert_eq!(l.contenu(&notes[1]).as_deref(), Some("de là-bas"));
    assert_eq!(l.contenu(&notes[2]).as_deref(), Some("d'ici"));
    let fait = distant(&bilan);
    assert!(fait.original_disparu);
    assert_eq!(
        (fait.remplaces, fait.non_remplaces, fait.vus.len()),
        (1, 1, 2)
    );
    assert_eq!(l.faux.compte(Geste::EnvoyerEnsemble), 0);
}

/// Le dossier d'arrivée d'un téléphone s'éprouve avant l'ensemble : refusé, aucun octet ne part.
#[test]
fn un_dossier_refuse_l_est_avant_l_ensemble() {
    let l = Loin::telephone();
    let vers = "/sdcard/Android/data/appli";
    l.faux.dossier(&l.hote, vers);
    let sources = ["a", "b", "c"].map(|nom| l.poser(nom, nom));
    let bilan = l.envoyer(sources.into(), vers, GARDER, &[]);
    assert!(bilan.erreurs[0].contains("applis"), "{:?}", bilan.erreurs);
    assert_eq!(l.faux.compte(Geste::EnvoyerEnsemble), 0);
    assert_eq!(l.dans(vers), [""; 0]);
}
