//! Créer, renommer, déplacer, et ce que Ctrl+Z en défait.

use super::*;

fn creer(l: &Loin, ou: &str, nom: &str, dossier: bool) -> Bilan {
    l.distante(DemandeDistante::Creer {
        dans: l.lieu(ou),
        nom: NomDistant::new(nom).unwrap(),
        dossier,
    })
}

fn renommer(l: &Loin, ou: &str, nom: &str, nouveau: &str) -> Bilan {
    l.distante(DemandeDistante::Renommer {
        dans: l.lieu(ou),
        nom: NomDistant::new(nom).unwrap(),
        nouveau: NomDistant::new(nouveau).unwrap(),
    })
}

fn deplacer(l: &Loin, de: &str, quoi: &[&str], vers: &str) -> Bilan {
    l.distante(DemandeDistante::Deplacer {
        de: l.lieu(de),
        noms: noms(quoi),
        vers: chemin(vers),
    })
}

fn defaire(l: &Loin, bilan: &Bilan) -> Bilan {
    let faite = bilan.faite.as_ref().expect("de quoi défaire");
    l.mener(Demande::Inverse(recif_core::annulation::inverse(faite)))
}

#[test]
fn creer_prend_un_nom_libre() {
    let l = Loin::serveur();
    creer(&l, "/srv/app", "Neuf", true);
    let bilan = creer(&l, "/srv/app", "Neuf", true);
    creer(&l, "/srv/app", "Texte.txt", false);
    let bilan_2 = creer(&l, "/srv/app", "Texte.txt", false);
    let attendu = ["Neuf/", "Neuf (2)/", "Texte (2).txt", "Texte.txt"];
    assert_eq!(l.dans("/srv/app"), attendu);
    assert_eq!(affiches(&distant(&bilan).crees), ["/srv/app/Neuf (2)"]);
    assert_eq!(
        affiches(&distant(&bilan_2).crees),
        ["/srv/app/Texte (2).txt"]
    );
    // Défaire l'effacerait là-bas.
    assert_eq!((bilan.faite, bilan_2.faite), (None, None));
}

/// Un dossier né à la racine y resterait : ni F2, ni Suppr ne l'en ôterait. Un fichier, si.
#[test]
fn aucun_dossier_ne_se_cree_a_la_racine() {
    let l = Loin::serveur();
    let avant = l.tout();
    let bilan = creer(&l, "/", "Neuf", true);
    assert_eq!(l.tout(), avant);
    assert!(bilan.erreurs[0].contains("racine"), "{bilan:?}");
    creer(&l, "/", "neuf.txt", false);
    assert!(l.contenu("/neuf.txt").is_some());
}

#[test]
fn renommer_se_defait() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a", "a");
    let bilan = renommer(&l, "/srv/app", "a", "b:c");
    assert_eq!(l.dans("/srv/app"), ["b:c"], "{bilan:?}");
    assert_eq!(affiches(&distant(&bilan).crees), ["/srv/app/b:c"]);
    let bilan = defaire(&l, &bilan);
    assert_eq!(l.dans("/srv/app"), ["a"], "{bilan:?}");
    assert!(distant(&bilan).est_sans_defaut());
}

/// Le bilan dit les vrais lieux, même arrivé là par un lien : c'est ainsi qu'un fichier ouvert se retient. Défaire les dit à l'envers.
#[test]
fn un_renommage_dit_les_vrais_lieux() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a", "a");
    l.faux.lien(&l.hote, "/srv/lien", "/srv/app");
    let bilan = renommer(&l, "/srv/lien", "a", "b");
    let vrais = |bilan: &Bilan| distant(bilan).renommes.clone();
    let [ancien, nouveau] = ["/srv/app/a", "/srv/app/b"].map(|ou| l.lieu(ou));
    assert_eq!(vrais(&bilan), [(ancien.clone(), nouveau.clone())]);
    assert_eq!(vrais(&defaire(&l, &bilan)), [(nouveau, ancien)]);
    let rate = renommer(&l, "/srv/app", "absent", "b");
    assert_eq!(vrais(&rate), []);
}

#[test]
fn renommer_n_ecrase_rien() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a", "a");
    l.fichier("/srv/app/b", "b");
    let bilan = renommer(&l, "/srv/app", "a", "b");
    assert_eq!(bilan.faite, None);
    assert_eq!(bilan.erreurs.len(), 1);
    assert!(bilan.erreurs[0].contains("porte déjà ce nom"));
    assert_eq!(l.contenu("/srv/app/b").as_deref(), Some("b"));
    assert_eq!(affiches(&distant(&bilan).restes), ["/srv/app/a"]);
}

/// R2256 : la seule casse change par un nom provisoire, et revient de même.
#[test]
fn la_seule_casse_change_sur_un_telephone() {
    let l = Loin::telephone();
    l.fichier("/sdcard/DCIM/Été.jpg", "x");
    let bilan = renommer(&l, "/sdcard/DCIM", "Été.jpg", "été.JPG");
    assert_eq!(l.dans("/sdcard/DCIM"), ["été.JPG"], "{bilan:?}");
    let bilan = defaire(&l, &bilan);
    assert_eq!(l.dans("/sdcard/DCIM"), ["Été.jpg"], "{bilan:?}");

    // L'accent écrit autrement, de même.
    let en_deux = "E\u{301}t\u{e9}.jpg";
    let bilan = renommer(&l, "/sdcard/DCIM", "Été.jpg", en_deux);
    assert_eq!(l.dans("/sdcard/DCIM"), [en_deux], "{bilan:?}");
    let bilan = defaire(&l, &bilan);
    assert_eq!(l.dans("/sdcard/DCIM"), ["Été.jpg"], "{bilan:?}");

    // Le second pas échoue : l'ancien nom revient. Le premier pas passe, et prépare la panne du suivant.
    l.faux.pendant(&l.hote, Geste::Renommer, |_| {});
    l.faux.pendant(&l.hote, Geste::Renommer, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.rater(&hote, Geste::Renommer, Panne::DroitRefuse);
    });
    let bilan = renommer(&l, "/sdcard/DCIM", "Été.jpg", "ÉTÉ.jpg");
    assert_eq!(l.dans("/sdcard/DCIM"), ["Été.jpg"], "{bilan:?}");
    assert_eq!((bilan.erreurs.len(), bilan.faite), (1, None));
}

#[test]
fn deplacer_dit_ce_qui_reste() {
    let l = Loin::serveur();
    for nom in ["a", "b", "c"] {
        l.fichier(&format!("/srv/app/{nom}"), nom);
    }
    l.fichier("/srv/autre/b", "ancien");
    let bilan = deplacer(&l, "/srv/app", &["a", "b", "c"], "/srv/autre");
    assert_eq!(l.dans("/srv/app"), ["b"]);
    assert_eq!(l.contenu("/srv/autre/b").as_deref(), Some("ancien"));
    assert_eq!(affiches(&distant(&bilan).restes), ["/srv/app/b"]);
    assert_eq!(
        affiches(&distant(&bilan).crees),
        ["/srv/autre/a", "/srv/autre/c"]
    );
    let bilan = defaire(&l, &bilan);
    assert_eq!(l.dans("/srv/app"), ["a", "b", "c"], "{bilan:?}");
}

/// D'un volume à l'autre, le serveur refuse : cela se dit, et rien ne se copie à la place.
#[test]
fn deplacer_vers_un_autre_volume_se_refuse() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a", "a");
    l.faux.monter(&l.hote, "/mnt/disque");
    let bilan = deplacer(&l, "/srv/app", &["a"], "/mnt/disque");
    assert!(bilan.erreurs[0].contains("volumes différents"), "{bilan:?}");
    assert_eq!(l.dans("/srv/app"), ["a"]);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 0);
}

#[test]
fn un_dossier_de_premier_niveau_ne_se_renomme_pas() {
    let l = Loin::serveur();
    let bilan = renommer(&l, "/", "srv", "autre");
    assert!(bilan.erreurs[0].contains("premier niveau"));
    assert_eq!(l.tout(), ["/root/", "/srv/", "/srv/app/"]);
}

/// L'inverse relit les deux noms d'abord : l'ancien repris par un autre, ou le nouveau parti, il ne fait rien.
#[test]
fn ctrl_z_refuse_un_nom_repris() {
    for casse in [false, true] {
        let l = Loin::serveur();
        l.fichier("/srv/app/a", "a");
        let bilan = renommer(&l, "/srv/app", "a", "b");
        match casse {
            false => l.fichier("/srv/app/a", "repris"),
            true => l.faux.oter(&l.hote, "/srv/app/b"),
        }
        let avant = l.tout();
        let gestes = l.faux.compte(Geste::Renommer);
        let bilan = defaire(&l, &bilan);
        assert_eq!(l.tout(), avant);
        assert_eq!(l.faux.compte(Geste::Renommer), gestes);
        assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
        assert_eq!(affiches(&distant(&bilan).restes), ["/srv/app/b"]);
    }
}

/// Un renommage perdu se relit ; ce qui est là-bas décide.
#[test]
fn un_renommage_perdu_se_relit() {
    for fait in [false, true] {
        let l = Loin::serveur();
        l.fichier("/srv/app/a", "a");
        l.fichier("/srv/app/c", "c");
        l.faux.pendant(&l.hote, Geste::Renommer, move |faux| {
            if fait {
                let hote = faux.gestes()[0].0.clone();
                faux.oter(&hote, "/srv/app/a");
                faux.fichier(&hote, "/srv/autre/a", "a");
            }
        });
        l.faux.dossier(&l.hote, "/srv/autre");
        l.faux.rater(&l.hote, Geste::Renommer, Panne::Incertaine);
        let bilan = deplacer(&l, "/srv/app", &["a", "c"], "/srv/autre");
        let arrives: &[&str] = if fait { &["a", "c"] } else { &[] };
        assert_eq!(l.dans("/srv/autre"), arrives);
        assert_eq!(distant(&bilan).crees.len(), arrives.len(), "{bilan:?}");
        assert_eq!(distant(&bilan).incertains, 0);
        assert_eq!(distant(&bilan).restes.len(), 2 - arrives.len());
    }
}

/// Aucune relecture possible : ni fait, ni refusé.
#[test]
fn un_renommage_sans_relecture_reste_incertain() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a", "a");
    l.faux.pendant(&l.hote, Geste::Renommer, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.fermer(&hote, Some(Panne::Injoignable));
    });
    l.faux.rater(&l.hote, Geste::Renommer, Panne::Coupee);
    let bilan = renommer(&l, "/srv/app", "a", "b");
    assert_eq!(distant(&bilan).incertains, 1);
    assert!(bilan.faite.is_none() && distant(&bilan).crees.is_empty());
}

/// Arrêté entre les deux pas d'un changement de casse, l'élément retrouve son nom : il ne reste pas sous un nom caché.
#[test]
fn arreter_entre_les_deux_pas_rend_l_ancien_nom() {
    for dossier in [false, true] {
        let l = Loin::telephone();
        match dossier {
            false => l.fichier("/sdcard/DCIM/Été", "x"),
            true => l.faux.dossier(&l.hote, "/sdcard/DCIM/Été"),
        }
        let avant = l.dans("/sdcard/DCIM");
        let annulation = l.annulation.clone();
        (l.faux).pendant(&l.hote, Geste::Renommer, move |_| annulation.annuler());
        let bilan = renommer(&l, "/sdcard/DCIM", "Été", "été");
        assert_eq!(l.dans("/sdcard/DCIM"), avant, "{bilan:?}");
        assert!(bilan.annulee && bilan.faite.is_none(), "{bilan:?}");
        assert_eq!(distant(&bilan).incertains, 0);
    }
}

/// Le retour échoue aussi : l'avis cite le nom provisoire exact, et dit qu'il est caché.
#[test]
fn un_nom_reste_provisoire_se_cite() {
    for perdu in [Panne::DroitRefuse, Panne::Coupee] {
        let l = Loin::telephone();
        l.fichier("/sdcard/DCIM/Été.jpg", "x");
        l.faux.pendant(&l.hote, Geste::Renommer, |_| {});
        l.faux.pendant(&l.hote, Geste::Renommer, move |faux| {
            let hote = faux.gestes()[0].0.clone();
            faux.rater(&hote, Geste::Renommer, perdu);
            faux.proteger(&hote, "/sdcard/DCIM");
            if perdu == Panne::Coupee {
                faux.fermer(&hote, Some(Panne::Injoignable));
            }
        });
        let bilan = renommer(&l, "/sdcard/DCIM", "Été.jpg", "été.jpg");
        let reste = l.dans("/sdcard/DCIM");
        let [provisoire] = &reste[..] else {
            panic!("{reste:?}");
        };
        assert!(provisoire.starts_with(".recif-"), "{provisoire}");
        assert_eq!(distant(&bilan).incertains, 1);
        let raison = &distant(&bilan).manquants[0].raison;
        assert!(
            raison.contains(provisoire) && raison.contains("caché"),
            "{raison}"
        );
    }
}

/// Un hôte qui s'est tu finira peut-être le geste après coup : relu « pas fait », il reste à vérifier.
#[test]
fn un_hote_qui_s_est_tu_reste_a_verifier() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a", "a");
    l.faux.rater(&l.hote, Geste::Renommer, Panne::Muet);
    let bilan = renommer(&l, "/srv/app", "a", "b");
    let fait = distant(&bilan);
    assert_eq!((fait.incertains, fait.rates), (1, 0), "{bilan:?}");
}
