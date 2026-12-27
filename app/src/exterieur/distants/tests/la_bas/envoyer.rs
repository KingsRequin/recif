//! Envoyer des fichiers et des dossiers de ce PC.

use super::*;

const GARDER: SiPris = SiPris::GarderLesDeux;

#[test]
fn un_dossier_part_entier_avec_ses_dates() {
    let l = Loin::serveur();
    l.poser("d/a.txt", "aaa");
    l.poser("d/e/b.txt", "bb");
    fs::create_dir(l.ici.path().join("d/vide")).unwrap();
    let d = l.ici.path().join("d");
    let c = l.poser("c.txt", "");
    let bilan = l.envoyer(vec![d.clone(), c], "/srv/app", GARDER, &[]);
    let attendu = ["c.txt", "d/", "d/a.txt", "d/e/", "d/e/b.txt", "d/vide/"];
    assert_eq!(l.dans("/srv/app"), attendu, "{bilan:?}");
    assert_eq!(l.contenu("/srv/app/d/e/b.txt").as_deref(), Some("bb"));
    let fait = distant(&bilan);
    assert!(fait.est_sans_defaut() && bilan.erreurs.is_empty() && !bilan.annulee);
    assert_eq!(affiches(&fait.crees), ["/srv/app/d", "/srv/app/c.txt"]);
    // Rien de ce qui est parti ne se défait par Ctrl+Z : il faudrait l'effacer là-bas.
    assert_eq!(bilan.faite, None);
    let etat = l.faux.voir(&l.hote, "/srv/app/d/a.txt").unwrap();
    let ici = fs::metadata(d.join("a.txt")).unwrap().modified().unwrap();
    let ici = ici
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!((etat.modifie, etat.droits), (Some(ici as i64), Some(0o644)));
    let vus: HashSet<_> = fait.vus.iter().map(|o| o.chemin.affiche()).collect();
    assert_eq!(vus.len(), 3);
    assert!(vus.contains("/srv/app/d/e/b.txt"));
    // Les sources ne bougent pas.
    assert!(d.join("a.txt").exists());
}

/// Un nom déjà pris : les trois réponses. « Remplacer » ne vaut que pour ce que la question a cité, et jamais pour un dossier.
#[test]
fn un_nom_pris_suit_la_reponse() {
    for (si_pris, cites, attendu, contenu) in [
        (GARDER, &["a.txt"][..], vec!["a (2).txt", "a.txt"], "ancien"),
        (SiPris::Ignorer, &["a.txt"], vec!["a.txt"], "ancien"),
        (SiPris::Remplacer, &["a.txt"], vec!["a.txt"], "neuf"),
        (SiPris::Remplacer, &[], vec!["a (2).txt", "a.txt"], "ancien"),
    ] {
        let l = Loin::serveur();
        l.fichier("/srv/app/a.txt", "ancien");
        l.faux
            .regler(&l.hote, "/srv/app/a.txt", |e| e.droits = Some(0o600));
        let a = l.poser("a.txt", "neuf");
        let bilan = l.envoyer(vec![a], "/srv/app", si_pris, cites);
        assert_eq!(l.dans("/srv/app"), attendu, "{si_pris:?}");
        assert_eq!(l.contenu("/srv/app/a.txt").as_deref(), Some(contenu));
        let fait = distant(&bilan);
        assert_eq!(fait.ignores, usize::from(si_pris == SiPris::Ignorer));
        assert_eq!(fait.remplaces, usize::from(contenu == "neuf"));
        assert_eq!(fait.prives, 0, "les droits de l'ancien");
    }
    let l = Loin::serveur();
    l.fichier("/srv/app/d/x", "x");
    let d = l.poser("d/y", "y");
    l.envoyer(vec![d], "/srv/app", SiPris::Remplacer, &["d"]);
    assert_eq!(l.dans("/srv/app"), ["d/", "d (2)/", "d (2)/y", "d/x"]);
}

/// Deux éléments du même nom, venus de deux dossiers : le second ne remplace jamais le premier.
#[test]
fn deux_homonymes_du_lot_arrivent_tous_les_deux() {
    let l = Loin::telephone();
    l.fichier("/sdcard/DCIM/a.txt", "ancien");
    l.poser("un/a.txt", "un");
    l.poser("deux/A.TXT", "deux");
    let sources = ["un/a.txt", "deux/A.TXT"].map(|nom| l.ici.path().join(nom));
    let cites = &["a.txt", "A.TXT"];
    let bilan = l.envoyer(sources.into(), "/sdcard/DCIM", SiPris::Remplacer, cites);
    assert_eq!(l.dans("/sdcard/DCIM"), ["A (2).TXT", "a.txt"], "{bilan:?}");
    assert_eq!(l.contenu("/sdcard/DCIM/a.txt").as_deref(), Some("un"));
}

/// Un nom pris pendant l'envoi, après la question : rien ne s'écrase.
#[test]
fn un_nom_pris_en_route_ne_s_ecrase_pas() {
    let l = Loin::serveur();
    let a = l.poser("a.txt", "neuf");
    l.faux.pendant(&l.hote, Geste::MettreEnPlace, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.fichier(&hote, "/srv/app/a.txt", "autre");
    });
    let bilan = l.envoyer(vec![a], "/srv/app", GARDER, &[]);
    assert_eq!(l.dans("/srv/app"), ["a (2).txt", "a.txt"]);
    assert_eq!(l.contenu("/srv/app/a.txt").as_deref(), Some("autre"));
    assert_eq!(affiches(&distant(&bilan).crees), ["/srv/app/a (2).txt"]);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 1);
}

/// a. « Remplacer » un lien change sa cible, depuis le dossier de celle-ci, en un seul envoi.
#[test]
fn remplacer_un_lien_change_sa_cible() {
    let l = Loin::serveur();
    l.fichier("/srv/donnees/vrai.txt", "ancien");
    l.faux
        .lien(&l.hote, "/srv/app/a.txt", "../donnees/vrai.txt");
    let a = l.poser("a.txt", "neuf");
    let bilan = l.envoyer(vec![a], "/srv/app", SiPris::Remplacer, &["a.txt"]);
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(l.contenu("/srv/donnees/vrai.txt").as_deref(), Some("neuf"));
    assert_eq!(l.dans("/srv/app"), ["a.txt"]);
    assert_eq!(l.dans("/srv/donnees"), ["vrai.txt"]);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 1);
    let lien = l.faux.voir(&l.hote, "/srv/app/a.txt").unwrap();
    assert_eq!(lien.genre, recif_core::distant::Genre::Lien);
}

/// b. Le fichier de ce PC change pendant l'envoi, sans changer de taille : il repart une fois, et rien d'ancien n'est placé.
#[test]
fn une_source_qui_change_se_renvoie_une_fois() {
    let l = Loin::serveur();
    let a = l.poser("a.txt", "un");
    let la = a.clone();
    let changer = move |contenu: &str, an: u64| {
        fs::write(&la, contenu).unwrap();
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(an * 31_536_000);
        let fichier = fs::File::options().write(true).open(&la).unwrap();
        fichier.set_modified(date).unwrap();
    };
    let encore = changer.clone();
    (l.faux).pendant(&l.hote, Geste::EcrireProvisoire, move |_| changer("de", 40));
    let bilan = l.envoyer(vec![a.clone()], "/srv/app", GARDER, &[]);
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(l.contenu("/srv/app/a.txt").as_deref(), Some("de"));

    // Il change encore : rien n'arrive, et cela se dit.
    let suite = encore.clone();
    (l.faux).pendant(&l.hote, Geste::EcrireProvisoire, move |_| encore("tr", 41));
    (l.faux).pendant(&l.hote, Geste::EcrireProvisoire, move |_| suite("qu", 42));
    let bilan = l.envoyer(vec![a], "/srv/app", GARDER, &[]);
    assert_eq!(manques(&bilan), [("a.txt".to_owned(), Defaut::Rate)]);
    assert_eq!(l.dans("/srv/app"), ["a.txt"]);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 4);
}

/// c. Un serveur qui ne sait pas remplacer d'un coup, ou pas rendre le fichier à son propriétaire : les deux se gardent, sans renvoi.
#[test]
fn un_remplacement_refuse_garde_les_deux_sans_renvoyer() {
    for refus in [Faux::sans_remplacement, Faux::refuser_le_proprietaire] {
        let l = Loin::serveur();
        refus(&l.faux, &l.hote);
        l.fichier("/srv/app/a.txt", "ancien");
        let a = l.poser("a.txt", "neuf");
        let bilan = l.envoyer(vec![a], "/srv/app", SiPris::Remplacer, &["a.txt"]);
        assert_eq!(l.contenu("/srv/app/a.txt").as_deref(), Some("ancien"));
        assert_eq!(l.contenu("/srv/app/a (2).txt").as_deref(), Some("neuf"));
        assert_eq!(l.dans("/srv/app").len(), 2);
        assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 1);
        let fait = distant(&bilan);
        assert_eq!((fait.non_remplaces, fait.remplaces), (1, 0));
        assert_eq!(manques(&bilan), [("a.txt".to_owned(), Defaut::NonRemplace)]);
    }
}

/// d. Les dossiers d'applis d'un téléphone : le refus tombe avant le premier dossier.
#[test]
fn les_dossiers_d_applis_se_jugent_avant_tout() {
    for garde in ["data", "obb", "media"] {
        let l = Loin::telephone();
        let vers = format!("/sdcard/Android/{garde}/appli");
        l.faux.dossier(&l.hote, &vers);
        let d = l.poser("d/e/a.txt", "a");
        let bilan = l.envoyer(vec![d], &vers, GARDER, &[]);
        assert_eq!(l.dans(&vers), [""; 0], "{garde}");
        assert_eq!(l.faux.compte(Geste::CreerDossier), 0);
        assert!(bilan.erreurs[0].contains("applis"), "{:?}", bilan.erreurs);
        assert!(bilan.distant.is_none_or(|fait| fait.crees.is_empty()));
    }
}

/// Un nom que le téléphone refuse se juge avant le premier octet.
#[test]
fn un_nom_interdit_du_telephone_ne_s_envoie_pas() {
    let l = Loin::telephone();
    let mauvais = l.poser("a\u{7f}b.txt", "x");
    let bon = l.poser("bon.txt", "y");
    let bilan = l.envoyer(vec![mauvais, bon], "/sdcard/DCIM", GARDER, &[]);
    assert_eq!(l.dans("/sdcard/DCIM"), ["bon.txt"]);
    assert_eq!(distant(&bilan).rates, 1);
    // Celui qui juge le dossier, et le bon.
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 2);
}

#[test]
fn sans_place_la_bas_rien_ne_part() {
    use recif_core::distant::Place;
    let l = Loin::serveur();
    let place = Place {
        libre: 5,
        total: 10,
    };
    l.faux.poser_la_place(&l.hote, Some(place));
    let sources = vec![l.poser("a", "abc"), l.poser("b", "def")];
    let bilan = l.envoyer(sources, "/srv/app", GARDER, &[]);
    assert_eq!(bilan.erreurs, ["Il n'y a pas assez de place là-bas."]);
    assert_eq!(l.dans("/srv/app"), [""; 0]);
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 0);
}

/// Un lien de ce PC ne se suit pas, et se dit.
#[test]
fn une_jonction_de_ce_pc_ne_part_pas() {
    let l = Loin::serveur();
    let d = l.poser("d/a", "a");
    l.poser("dehors/secret", "s");
    let (lien, cible) = (d.join("lien"), l.ici.path().join("dehors"));
    let fait = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&lien, &cible])
        .output();
    assert!(fait.unwrap().status.success());
    let bilan = l.envoyer(vec![d], "/srv/app", GARDER, &[]);
    assert_eq!(l.dans("/srv/app"), ["d/", "d/a"]);
    assert_eq!(distant(&bilan).liens, 1);
}

/// Les droits refusés par le serveur se disent : le fichier ne se lit que de ce compte.
#[test]
fn des_droits_refuses_se_disent() {
    let l = Loin::serveur();
    let a = l.poser("a", "a");
    l.faux.pendant(&l.hote, Geste::EtatSuivi, |_| {});
    l.faux.pendant(&l.hote, Geste::EtatSuivi, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.regler(&hote, "/srv/app/a", |e| e.droits = Some(0o600));
    });
    let bilan = l.envoyer(vec![a], "/srv/app", GARDER, &[]);
    assert_eq!(distant(&bilan).prives, 1);
}

/// Un refus d'un élément n'arrête pas les autres, et un dossier incomplet se dit.
#[test]
fn un_refus_n_arrete_pas_les_autres() {
    let l = Loin::serveur();
    let d = l.poser("d/a", "a");
    l.poser("d/b", "b");
    let c = l.poser("c", "c");
    l.faux.interdire(&l.hote, "/srv/app/d/a");
    let bilan = l.envoyer(vec![d, c], "/srv/app", GARDER, &[]);
    assert_eq!(l.dans("/srv/app"), ["c", "d/", "d/b"]);
    let fait = distant(&bilan);
    assert_eq!((fait.rates, fait.incomplets), (1, 1));
    assert_eq!(manques(&bilan)[0], ("d/a".to_owned(), Defaut::Rate));
}

/// `mv -n` a pu laisser un fichier vide sous le nom final : rien ne dit « pas copié », et le provisoire entier reste. La raison dit à
/// quoi il se reconnaît : son nom, seize chiffres et lettres, ne se cite pas.
#[test]
fn une_mise_en_place_perdue_garde_son_provisoire() {
    let l = Loin::telephone();
    let a = l.poser("a.jpg", "entier");
    l.faux.pendant(&l.hote, Geste::MettreEnPlace, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.fichier(&hote, "/sdcard/DCIM/a.jpg", "");
    });
    (l.faux).rater(&l.hote, Geste::MettreEnPlace, Panne::Incertaine);
    let bilan = l.envoyer(vec![a], "/sdcard/DCIM", GARDER, &[]);
    let la = l.dans("/sdcard/DCIM");
    let provisoire = la.iter().find(|n| n.starts_with(".recif-"));
    let provisoire = provisoire.unwrap_or_else(|| panic!("{la:?}"));
    let entier = l.contenu(&format!("/sdcard/DCIM/{provisoire}"));
    assert_eq!(entier.as_deref(), Some("entier"));
    let fait = distant(&bilan);
    assert_eq!((fait.incertains, fait.rates), (1, 0), "{bilan:?}");
    assert!(fait.ancien_en_doute, "le prochain envoi l'effacerait");
    let raison = &fait.manquants[0].raison;
    assert!(
        raison.contains("« .recif- »") && raison.contains("« .partiel »"),
        "{raison}"
    );
    assert!(!raison.contains(&**provisoire), "{raison}");
}

/// Un fichier que le nuage a repris depuis la question ne se télécharge pas sans qu'on l'ait accepté : rien ne part.
#[test]
fn un_fichier_du_nuage_arrete_l_envoi() {
    let l = Loin::serveur();
    let b = l.poser("b.txt", "b");
    let d = l.poser("d/a.txt", "a");
    let loin = l.ici.path().join("d/a.txt");
    recif_sys::attributs::poser(&loin, recif_core::entree::attr::HORS_LIGNE).unwrap();
    let bilan = l.envoyer(vec![b, d], "/srv/app", GARDER, &[]);
    assert_eq!(l.dans("/srv/app"), [""; 0]);
    assert!(bilan.erreurs[0].contains("en ligne"), "{bilan:?}");
    assert_eq!(l.faux.compte(Geste::EcrireProvisoire), 0);
}

/// Aucun dossier ne gagne la racine ; un fichier seul, si.
#[test]
fn aucun_dossier_ne_s_envoie_a_la_racine() {
    let l = Loin::serveur();
    let avant = l.tout();
    let d = l.poser("d/a.txt", "a");
    let b = l.poser("b.txt", "b");
    let bilan = l.envoyer(vec![b.clone(), d], "/", GARDER, &[]);
    assert_eq!(l.tout(), avant);
    assert!(bilan.erreurs[0].contains("racine"), "{bilan:?}");
    l.envoyer(vec![b], "/", GARDER, &[]);
    assert_eq!(l.contenu("/b.txt").as_deref(), Some("b"));
}

/// « Ignorer » vaut aussi pour un dossier dont le nom se prend en route.
#[test]
fn un_dossier_pris_en_route_s_ignore() {
    let l = Loin::serveur();
    let a = l.poser("a.txt", "a");
    let d = l.poser("d/x", "x");
    l.faux.pendant(&l.hote, Geste::EcrireProvisoire, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.dossier(&hote, "/srv/app/d");
    });
    let bilan = l.envoyer(vec![a, d], "/srv/app", SiPris::Ignorer, &[]);
    assert_eq!(l.dans("/srv/app"), ["a.txt", "d/"], "{bilan:?}");
    assert_eq!(distant(&bilan).ignores, 1);
}

/// L'ancien part pendant l'envoi, et un autre prend son nom : l'arrivée en prend un voisin, et le dit.
#[test]
fn un_ancien_parti_puis_repris_se_dit() {
    let l = Loin::serveur();
    l.fichier("/srv/app/a.txt", "ancien");
    let a = l.poser("a.txt", "neuf");
    l.faux.pendant(&l.hote, Geste::Remplacer, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.oter(&hote, "/srv/app/a.txt");
    });
    l.faux.pendant(&l.hote, Geste::MettreEnPlace, |faux| {
        let hote = faux.gestes()[0].0.clone();
        faux.fichier(&hote, "/srv/app/a.txt", "un autre");
    });
    let bilan = l.envoyer(vec![a], "/srv/app", SiPris::Remplacer, &["a.txt"]);
    assert_eq!(l.contenu("/srv/app/a.txt").as_deref(), Some("un autre"));
    assert_eq!(l.contenu("/srv/app/a (2).txt").as_deref(), Some("neuf"));
    let fait = distant(&bilan);
    assert_eq!((fait.remplaces, fait.non_remplaces), (0, 1), "{bilan:?}");
}

/// Un lien dont la cible, sur un autre volume, ne se remplace pas : les deux se gardent, à côté du lien.
#[test]
fn un_lien_vers_un_autre_volume_garde_les_deux() {
    let l = Loin::serveur();
    l.fichier("/mnt/disque/vrai.txt", "ancien");
    l.faux.monter(&l.hote, "/mnt/disque");
    l.faux
        .lien(&l.hote, "/srv/app/a.txt", "/mnt/disque/vrai.txt");
    l.faux.sans_remplacement(&l.hote);
    let a = l.poser("a.txt", "neuf");
    let bilan = l.envoyer(vec![a], "/srv/app", SiPris::Remplacer, &["a.txt"]);
    assert_eq!(
        l.contenu("/srv/app/a (2).txt").as_deref(),
        Some("neuf"),
        "{bilan:?}"
    );
    assert_eq!(l.contenu("/mnt/disque/vrai.txt").as_deref(), Some("ancien"));
    assert_eq!(l.dans("/mnt"), ["disque/", "disque/vrai.txt"]);
    assert_eq!(distant(&bilan).non_remplaces, 1);
}

/// « été.jpg » répond encore, mais ne mène plus qu'à « vacances.jpg » : ce qu'un téléphone garde d'un nom déjà regardé.
fn laisser_un_fantome(l: &Loin) {
    l.fichier("/sdcard/DCIM/Été.jpg", "ancien");
    let mut session = (l.faux).ouvrir(&l.hote, &l.annulation.jeton()).unwrap();
    let jeton = l.annulation.jeton();
    let (de, vu) = ("/sdcard/DCIM/Été.jpg", "/sdcard/DCIM/été.jpg");
    session.etat(&chemin(vu), &jeton).unwrap();
    let vers = chemin("/sdcard/DCIM/vacances.jpg");
    session.renommer(&chemin(de), &vers, &jeton).unwrap();
    assert!(session.etat(&chemin(vu), &jeton).is_ok());
}

/// R2600 : le nom cité par la question n'est plus porté par rien ; ce qu'il désigne encore ne se remplace pas.
#[test]
fn un_nom_fantome_ne_se_remplace_pas() {
    let l = Loin::telephone();
    laisser_un_fantome(&l);
    let a = l.poser("été.jpg", "neuf");
    let bilan = l.envoyer(vec![a], "/sdcard/DCIM", SiPris::Remplacer, &["été.jpg"]);
    assert_eq!(l.dans("/sdcard/DCIM"), ["vacances.jpg", "été (2).jpg"]);
    let ancien = l.contenu("/sdcard/DCIM/vacances.jpg");
    assert_eq!(ancien.as_deref(), Some("ancien"));
    assert_eq!(l.faux.compte(Geste::Remplacer), 0);
    let fait = distant(&bilan);
    assert_eq!((fait.remplaces, fait.non_remplaces), (0, 1), "{bilan:?}");
    let raison = &fait.manquants[0].raison;
    assert!(
        raison.contains("le téléphone garde encore son nom"),
        "{raison}"
    );
    assert!(fait.entames.is_empty());
}

/// R2600 : la question ne l'a pas montré ; « Ignorer », dit pour d'autres, ne le retient pas.
#[test]
fn un_nom_fantome_ne_s_ignore_pas() {
    let l = Loin::telephone();
    laisser_un_fantome(&l);
    l.fichier("/sdcard/DCIM/a.jpg", "ancien");
    let sources = ["été.jpg", "a.jpg"].map(|nom| l.poser(nom, "neuf"));
    let bilan = l.envoyer(sources.into(), "/sdcard/DCIM", SiPris::Ignorer, &["a.jpg"]);
    let attendu = ["a.jpg", "vacances.jpg", "été (2).jpg"];
    assert_eq!(l.dans("/sdcard/DCIM"), attendu, "{bilan:?}");
    assert_eq!(l.contenu("/sdcard/DCIM/a.jpg").as_deref(), Some("ancien"));
    assert_eq!(distant(&bilan).ignores, 1);
    assert_eq!(l.faux.compte(Geste::Lister), 1);
}

/// R2600 : une liste au plus par envoi, et aucune quand rien n'est à remplacer, ni chez un serveur.
#[test]
fn les_noms_portes_se_lisent_une_fois_par_envoi() {
    let nom = |i: usize| format!("É{i}.jpg");
    for (l, dossier, pris, listes) in [
        (Loin::telephone(), "/sdcard/DCIM", true, 1),
        (Loin::telephone(), "/sdcard/DCIM", false, 0),
        (Loin::serveur(), "/srv/app", true, 0),
    ] {
        let mut sources = Vec::new();
        for i in 0..20 {
            // Chez un téléphone, l'ancien porte ce nom à la casse près.
            let ancien = match l.hote.est_un_telephone() {
                true => nom(i).to_lowercase(),
                false => nom(i),
            };
            if pris {
                l.fichier(&format!("{dossier}/{ancien}"), "ancien");
            }
            sources.push(l.poser(&nom(i), "neuf"));
        }
        let cites: Vec<_> = (0..20).map(nom).collect();
        let cites: Vec<_> = cites.iter().map(String::as_str).collect();
        let bilan = l.envoyer(sources, dossier, SiPris::Remplacer, &cites);
        let fait = distant(&bilan);
        assert_eq!(fait.remplaces, if pris { 20 } else { 0 }, "{bilan:?}");
        assert_eq!((fait.crees.len(), l.dans(dossier).len()), (20, 20));
        assert_eq!(l.faux.compte(Geste::Lister), listes);
    }
}

/// R2600 : sans la liste, rien ne prouve que l'ancien porte ce nom.
#[test]
fn une_liste_refusee_ne_remplace_rien() {
    let l = Loin::telephone();
    l.fichier("/sdcard/DCIM/a.jpg", "ancien");
    l.faux.rater(&l.hote, Geste::Lister, Panne::DroitRefuse);
    let a = l.poser("a.jpg", "neuf");
    let bilan = l.envoyer(vec![a], "/sdcard/DCIM", SiPris::Remplacer, &["a.jpg"]);
    assert_eq!(l.dans("/sdcard/DCIM"), ["a.jpg"], "{bilan:?}");
    assert_eq!(l.contenu("/sdcard/DCIM/a.jpg").as_deref(), Some("ancien"));
    assert_eq!(distant(&bilan).rates, 1);
}

/// R2600 : « é » d'un seul tenant, ou « e » suivi de son accent : un téléphone y voit le même nom, la garde aussi.
#[test]
fn un_accent_ecrit_autrement_reste_le_meme_nom() {
    let (d_un_tenant, en_deux) = ("\u{e9}te.jpg", "E\u{301}te.jpg");
    for (ancien, neuf) in [(d_un_tenant, en_deux), (en_deux, d_un_tenant)] {
        for (si_pris, contenu) in [(SiPris::Remplacer, "neuf"), (SiPris::Ignorer, "ancien")] {
            let l = Loin::telephone();
            let la = format!("/sdcard/DCIM/{ancien}");
            l.fichier(&la, "ancien");
            let a = l.poser(neuf, "neuf");
            let bilan = l.envoyer(vec![a], "/sdcard/DCIM", si_pris, &[neuf]);
            assert_eq!(l.dans("/sdcard/DCIM"), [ancien], "{bilan:?}");
            assert_eq!(l.contenu(&la).as_deref(), Some(contenu));
        }
    }
}

/// Deux fichiers de ce PC que seule l'écriture de l'accent sépare : le second n'écrase pas le premier.
#[test]
fn deux_ecritures_d_un_accent_ne_s_ecrasent_pas() {
    let l = Loin::telephone();
    let noms = ["\u{e9}te.jpg", "e\u{301}te.jpg"];
    l.fichier("/sdcard/DCIM/\u{e9}te.jpg", "ancien");
    let sources = noms.map(|nom| l.poser(nom, nom));
    let bilan = l.envoyer(sources.into(), "/sdcard/DCIM", SiPris::Remplacer, &noms);
    assert_eq!(l.dans("/sdcard/DCIM").len(), 2, "{bilan:?}");
    let premier = l.contenu("/sdcard/DCIM/\u{e9}te.jpg");
    assert_eq!(premier.as_deref(), Some(noms[0]));
}

/// Renvoyé après la découverte du fantôme, le fichier garde la vraie raison de son nouveau nom.
#[test]
fn un_renvoi_n_oublie_pas_le_nom_fantome() {
    let l = Loin::telephone();
    laisser_un_fantome(&l);
    l.faux.rater(&l.hote, Geste::MettreEnPlace, Panne::AChange);
    let a = l.poser("été.jpg", "neuf");
    let bilan = l.envoyer(vec![a], "/sdcard/DCIM", SiPris::Remplacer, &["été.jpg"]);
    assert_eq!(l.dans("/sdcard/DCIM"), ["vacances.jpg", "été (2).jpg"]);
    let raison = &distant(&bilan).manquants[0].raison;
    assert!(
        raison.contains("le téléphone garde encore son nom"),
        "{raison}"
    );
}
