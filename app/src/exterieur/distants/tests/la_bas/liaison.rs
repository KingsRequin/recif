//! La liaison perdue ou l'arrêt en plein envoi : rien ne se dit fait, ni refusé, avant d'avoir été relu.

use super::*;

/// L'envoi se coupe après chaque octet, tour à tour : aucun fichier incomplet sous un nom final, aucun provisoire laissé.
#[test]
fn coupe_a_chaque_octet_rien_d_incomplet() {
    let mut coupees = 0;
    for octets in 0..100 {
        let l = Loin::serveur();
        l.faux.par_blocs_de(3);
        let sources = vec![l.poser("a", "12345"), l.poser("b", "1234567")];
        l.faux.couper_apres(&l.hote, octets);
        let bilan = l.envoyer(sources, "/srv/app", SiPris::default(), &[]);
        if octets >= 12 {
            assert_eq!(l.dans("/srv/app"), ["a", "b"], "{octets}");
            break;
        }
        coupees += 1;
        let arrives: &[&str] = if octets < 5 { &[] } else { &["a"] };
        assert_eq!(l.dans("/srv/app"), arrives, "{octets}");
        assert_eq!(distant(&bilan).crees.len(), arrives.len());
        assert_eq!(distant(&bilan).incertains, 0);
        assert!(
            bilan.erreurs[0].contains("connexion"),
            "{:?}",
            bilan.erreurs
        );
    }
    assert_eq!(coupees, 12);
}

/// La mise en place se perd : ce qui est là-bas décide, dans les trois cas.
#[test]
fn une_mise_en_place_perdue_se_relit() {
    for panne in [Panne::Incertaine, Panne::Coupee, Panne::Muet] {
        // Pas faite : le provisoire est encore là.
        let l = Loin::serveur();
        let a = l.poser("a", "abc");
        l.faux.rater(&l.hote, Geste::MettreEnPlace, panne);
        let bilan = l.envoyer(vec![a], "/srv/app", SiPris::default(), &[]);
        let fait = distant(&bilan);
        if panne == Panne::Muet {
            // La demande court peut-être encore : le provisoire entier reste, et l'avis dit à quoi il se reconnaît.
            let restent = l.dans("/srv/app");
            assert_eq!((fait.rates, fait.incertains), (0, 1), "{panne:?}");
            assert!(
                restent.len() == 1 && distant(&bilan).manquants[0].raison.contains("« .recif- »")
            );
        } else {
            assert_eq!(l.dans("/srv/app"), [""; 0], "{panne:?}");
            assert_eq!((fait.rates, fait.incertains), (1, 0), "{panne:?}");
        }

        // Faite quand même : le provisoire a pris son nom.
        let l = Loin::serveur();
        let sources = vec![l.poser("a", "abc"), l.poser("b", "de")];
        l.faux.pendant(&l.hote, Geste::MettreEnPlace, |faux| {
            let hote = faux.gestes()[0].0.clone();
            let tout = faux.tout(&hote);
            let provisoire = tout.iter().find(|c| c.contains(".partiel")).unwrap();
            let etat = faux.voir(&hote, provisoire).unwrap();
            faux.oter(&hote, provisoire);
            faux.fichier(&hote, "/srv/app/a", "abc");
            faux.regler(&hote, "/srv/app/a", |e| e.modifie = etat.modifie);
        });
        l.faux.rater(&l.hote, Geste::MettreEnPlace, panne);
        let bilan = l.envoyer(sources, "/srv/app", SiPris::default(), &[]);
        assert_eq!(l.dans("/srv/app"), ["a", "b"], "{panne:?}");
        assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");

        // Rien ne le prouve : le provisoire a disparu, et un autre fichier est là.
        let l = Loin::serveur();
        let a = l.poser("a", "abc");
        l.faux.pendant(&l.hote, Geste::MettreEnPlace, |faux| {
            let hote = faux.gestes()[0].0.clone();
            let tout = faux.tout(&hote);
            let provisoire = tout.iter().find(|c| c.contains(".partiel")).unwrap();
            faux.oter(&hote, provisoire);
            faux.fichier(&hote, "/srv/app/a", "autre chose");
        });
        l.faux.rater(&l.hote, Geste::MettreEnPlace, panne);
        let bilan = l.envoyer(vec![a], "/srv/app", SiPris::default(), &[]);
        let fait = distant(&bilan);
        assert_eq!((fait.rates, fait.incertains), (0, 1), "{panne:?}");
        assert!(fait.crees.is_empty() && !fait.est_complet());
        assert_eq!(manques(&bilan), [("a".to_owned(), Defaut::Incertain)]);
    }
}

/// L'hôte ne revient pas : le geste perdu reste incertain.
#[test]
fn sans_relecture_rien_n_est_affirme() {
    let l = Loin::serveur();
    let a = l.poser("a", "abc");
    l.faux.pendant(&l.hote, Geste::MettreEnPlace, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.fermer(&hote, Some(Panne::Injoignable));
    });
    l.faux.rater(&l.hote, Geste::MettreEnPlace, Panne::Coupee);
    let bilan = l.envoyer(vec![a], "/srv/app", SiPris::default(), &[]);
    let fait = distant(&bilan);
    assert_eq!((fait.rates, fait.incertains), (0, 1));
}

/// L'arrêt tombe à chaque bloc : le fichier en cours s'efface, ce qui est arrivé reste et se dit.
#[test]
fn arreter_efface_le_fichier_en_cours() {
    let l = Loin::serveur();
    l.faux.par_blocs_de(2);
    let sources = vec![l.poser("a", "123"), l.poser("b", "45678")];
    l.faux.pendant(&l.hote, Geste::EcrireProvisoire, |_| {});
    let annulation = l.annulation.clone();
    (l.faux).pendant(&l.hote, Geste::EcrireProvisoire, move |_| {
        annulation.annuler()
    });
    let bilan = l.envoyer(sources, "/srv/app", SiPris::default(), &[]);
    assert!(bilan.annulee && bilan.erreurs.is_empty(), "{bilan:?}");
    assert_eq!(l.dans("/srv/app"), ["a"]);
    assert_eq!(affiches(&distant(&bilan).crees), ["/srv/app/a"]);
}

/// Après « Arrêter », un hôte trop lent à répondre n'est pas un lieu en panne : le dernier geste est à vérifier.
#[test]
fn muet_apres_un_arret_n_est_pas_une_panne() {
    let l = Loin::serveur();
    let a = l.poser("a", "abc");
    let annulation = l.annulation.clone();
    (l.faux).pendant(&l.hote, Geste::MettreEnPlace, move |_| annulation.annuler());
    l.faux.rater(&l.hote, Geste::MettreEnPlace, Panne::Muet);
    let bilan = l.envoyer(vec![a], "/srv/app", SiPris::default(), &[]);
    assert!(
        bilan.annulee && bilan.erreurs.is_empty(),
        "{:?}",
        bilan.erreurs
    );
    assert_eq!(distant(&bilan).incertains, 1);
    let dits = &distant(&bilan).manquants;
    assert!(
        !dits[0].raison.contains("ne répond plus"),
        "{}",
        dits[0].raison
    );
}

/// Un remplacement manqué rend le provisoire inutilisable : il se renvoie une fois, pas en boucle.
#[test]
fn un_provisoire_perdu_se_renvoie_une_seule_fois() {
    for (geste, panne) in [
        (Geste::Remplacer, Panne::AChange),
        (Geste::MettreEnPlace, Panne::AChange),
        (Geste::MettreEnPlace, Panne::Interne),
    ] {
        for ratages in 1..=2 {
            let l = Loin::serveur();
            let remplacer = geste == Geste::Remplacer;
            if remplacer {
                l.fichier("/srv/app/a", "ancien");
            }
            let a = l.poser("a", "neuf");
            for _ in 0..ratages {
                l.faux.rater(&l.hote, geste, panne);
            }
            let bilan = l.envoyer(vec![a], "/srv/app", SiPris::Remplacer, &["a"]);
            assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 2);
            let attendu = match (ratages, remplacer) {
                (1, _) => Some("neuf"),
                (_, true) => Some("ancien"),
                _ => None,
            };
            assert_eq!(l.contenu("/srv/app/a").as_deref(), attendu, "{geste:?}");
            assert_eq!(distant(&bilan).rates, ratages - 1);
            assert!(l.dans("/srv/app").len() <= 1, "aucun provisoire");
        }
    }
}

/// Sur un téléphone, un remplacement perdu a pu vider l'ancien : la copie provisoire reste, la source aussi, l'avis dit quoi faire
/// et rien d'autre ne part.
#[test]
fn un_ancien_peut_etre_vide_garde_le_provisoire() {
    for panne in [Panne::Incertaine, Panne::Coupee] {
        for vide in [true, false] {
            let l = Loin::telephone();
            l.fichier("/sdcard/DCIM/a", "ancien");
            let sources = vec![l.poser("a", "le neuf"), l.poser("d/b", "de")];
            l.faux.pendant(&l.hote, Geste::Remplacer, move |faux| {
                let hote = faux.gestes()[0].0.clone();
                if vide {
                    faux.fichier(&hote, "/sdcard/DCIM/a", "");
                }
            });
            l.faux.rater(&l.hote, Geste::Remplacer, panne);
            let bilan = l.envoyer(sources, "/sdcard/DCIM", SiPris::Remplacer, &["a"]);
            let fait = distant(&bilan);
            assert_eq!(fait.ancien_en_doute, vide, "{panne:?}");
            assert_eq!(
                fs::read_to_string(l.ici.path().join("a")).unwrap(),
                "le neuf"
            );
            assert!(!l.dans("/sdcard/DCIM").contains(&"d/".to_owned()));
            let provisoires = l.dans("/sdcard/DCIM").into_iter();
            let provisoires: Vec<_> = provisoires.filter(|n| n.contains(".partiel")).collect();
            if !vide {
                // L'ancien est tel qu'avant : rien à sauver.
                assert_eq!((fait.incertains, provisoires.len()), (0, 0), "{panne:?}");
                assert_eq!(l.contenu("/sdcard/DCIM/a").as_deref(), Some("ancien"));
                continue;
            }
            assert_eq!((fait.incertains, provisoires.len()), (1, 1), "{panne:?}");
            let bonne = l.contenu(&format!("/sdcard/DCIM/{}", provisoires[0]));
            assert_eq!(bonne.as_deref(), Some("le neuf"));
            let raison = &fait.manquants[0].raison;
            assert!(
                raison.contains("vérifie") && raison.contains("renvoie"),
                "{raison}"
            );
        }
    }
}
