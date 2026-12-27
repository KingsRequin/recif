//! Renommer en lot, par le chantier : une seule opération, un seul Ctrl+Z.

use recif_core::lot::Paire;

use super::*;

fn p(chemin: &str) -> PathBuf {
    PathBuf::from(chemin)
}

fn echange() -> Vec<(PathBuf, PathBuf)> {
    let [a, b] = [r"C:\d\a", r"C:\d\b"].map(p);
    vec![(a.clone(), b.clone()), (b, a)]
}

/// L'avis d'un lot fini par ce `bilan`, sans les marques invisibles des noms cités.
fn avis_apres(bilan: Bilan) -> Vec<String> {
    let mut b = simule();
    b.fictif.bilans.borrow_mut().push_back(bilan);
    let _ = b.chantier.renommer_en_lot(FENETRE, echange());
    let dits = avis(&b.au_repos()).into_iter();
    dits.map(|avis| avis.replace(['\u{2068}', '\u{2069}'], ""))
        .collect()
}

#[test]
fn un_echange_se_fait_et_se_defait_d_un_seul_geste() {
    let mut t = sur_disque();
    let a = t.fichier(r"d\a.txt", "a");
    let b = t.fichier(r"d\b.txt", "b");
    let lire = |chemin: &Path| fs::read_to_string(chemin).unwrap();
    let paires = vec![(a.clone(), b.clone()), (b.clone(), a.clone())];
    let _ = t.chantier().renommer_en_lot(FENETRE, paires.clone());
    let suites = t.banc.au_repos();
    assert_eq!([lire(&a), lire(&b)], ["b", "a"]);
    assert_eq!(deplaces(&suites), paires);
    assert_eq!(choix(&suites), [(chemins([&a, &b]), false)]);
    assert_eq!(avis(&suites), Vec::<String>::new());
    assert_eq!(
        t.chantier().annulable().as_deref(),
        Some("le renommage de 2 éléments")
    );
    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert_eq!([lire(&a), lire(&b)], ["a", "b"]);
    assert_eq!(avis(&suites), ["Annulé : le renommage de 2 éléments."]);
    assert_eq!(deplaces(&suites).len(), 2);
    assert_eq!(t.chantier().annulable(), None);
}

#[test]
fn rien_a_renommer_ne_lance_rien() {
    let mut b = simule();
    assert!(b.chantier.renommer_en_lot(FENETRE, Vec::new()).is_empty());
    assert!(!b.chantier.occupe());
}

#[test]
fn un_renommage_arrete_le_dit() {
    let bilan = Bilan {
        annulee: true,
        ..Bilan::default()
    };
    assert_eq!(avis_apres(bilan), ["Renommage arrêté."]);
}

/// Un refus d'avant le départ retient le lot entier.
#[test]
fn un_lot_retenu_dit_que_rien_n_a_change() {
    let bilan = |arrives: bool| Bilan {
        erreurs: vec!["raison.".to_owned()],
        restes: [r"C:\d\a", r"C:\d\b"].map(p).to_vec(),
        avance: arrives,
        ..Bilan::default()
    };
    assert_eq!(avis_apres(bilan(false)), ["Rien n'a été renommé : raison."]);
    assert_eq!(
        avis_apres(bilan(true)),
        ["1 élément n'a pas pu être renommé : raison."]
    );
}

/// Le vrai moteur retient tout le lot pour un nom que Windows changerait : l'avis le dit une fois.
#[test]
fn un_nom_que_windows_change_retient_le_lot_et_se_dit_bien() {
    let mut t = sur_disque();
    let [a, b] = ["a", "b"].map(|nom| t.fichier(&format!(r"d\{nom}"), nom));
    let paires = vec![
        (a.clone(), t.chemin(r"d\c")),
        (b.clone(), t.chemin(r"d\e.")),
    ];
    let _ = t.chantier().renommer_en_lot(FENETRE, paires);
    let dits = avis(&t.banc.au_repos());
    let dits: Vec<_> = (dits.iter())
        .map(|avis| avis.replace(['\u{2068}', '\u{2069}'], ""))
        .collect();
    assert_eq!(
        dits,
        ["Rien n'a été renommé : Windows ne sait pas nommer « e. »"]
    );
    assert!(a.exists() && b.exists());
}

#[test]
fn un_nom_provisoire_reste_se_dit_toujours() {
    let reste = |nom: &str| (p(r"C:\d").join(nom), p(r"C:\d").join(format!("~r1-{nom}")));
    let bilan = |noms: &[&str], erreurs: &[&str]| Bilan {
        annulee: erreurs.is_empty(),
        erreurs: erreurs.iter().map(|e| (*e).to_owned()).collect(),
        provisoires: noms.iter().map(|nom| reste(nom)).collect(),
        ..Bilan::default()
    };
    assert_eq!(
        avis_apres(bilan(&["a"], &["raison."])),
        ["1 élément n'a pas pu être renommé : raison. « a » s'appelle maintenant « ~r1-a »."]
    );
    assert_eq!(
        avis_apres(bilan(&["a", "b", "c", "d", "e"], &[])),
        [
            "Renommage arrêté. « a » s'appelle maintenant « ~r1-a », « b » s'appelle maintenant « ~r1-b », \
             « c » s'appelle maintenant « ~r1-c », et 2 autres ont aussi un nom provisoire."
        ]
    );
}

/// Pendant qu'il se fait, un dossier du lot porte un nom provisoire, puis peut-être celui d'un autre.
#[test]
fn le_chantier_sait_ce_qu_un_lot_deplace() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let deplace = |b: &Banc, chemin: &str| b.chantier.un_lot_deplace(&p(chemin));
    assert!(!deplace(&b, r"C:\d\a"));
    let _ = b.chantier.renommer_en_lot(FENETRE, echange());
    assert!(deplace(&b, r"C:\D\A") && deplace(&b, r"C:\d\b\dedans"));
    assert!(!deplace(&b, r"C:\d") && !deplace(&b, r"C:\d\c"));
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    assert!(!deplace(&b, r"C:\d\a"));
}

/// « a » n'a eu ni son nouveau nom, ni l'ancien, que « b » a pris : ce qui le suit va à son nom provisoire, et Ctrl+Z
/// le reprend de là, autant de fois qu'il faut.
#[test]
fn un_element_reste_en_route_se_suit_et_se_defait() {
    let [a, b, reste, encore] = [r"C:\d\a", r"C:\d\b", r"C:\d\~r1-0", r"C:\d\~r1-5"].map(p);
    let mut t = simule();
    let finir =
        |t: &mut Banc, faites: &[(&PathBuf, &PathBuf)], provisoires: &[(&PathBuf, &PathBuf)]| {
            let paires = |liste: &[(&PathBuf, &PathBuf)]| -> Vec<(PathBuf, PathBuf)> {
                liste.iter().map(|&(x, y)| (x.clone(), y.clone())).collect()
            };
            let faites = paires(faites);
            t.fictif.bilans.borrow_mut().push_back(Bilan {
                crees: faites.iter().map(|(_, apres)| apres.clone()).collect(),
                faite: (!faites.is_empty()).then_some(Faite::RenommageEnLot { paires: faites }),
                erreurs: vec!["raison.".to_owned()],
                provisoires: paires(provisoires),
                avance: true,
                ..Bilan::default()
            });
        };
    let demandee = |t: &Banc| t.fictif.demandes.borrow().last().cloned().unwrap();
    let retour = |paires: &[(&PathBuf, &PathBuf)]| {
        Demande::Inverse(Inverse::RenommerEnLot {
            paires: paires
                .iter()
                .map(|&(x, y)| (x.clone(), y.clone()))
                .collect(),
        })
    };

    finir(&mut t, &[(&b, &a)], &[(&a, &reste)]);
    let _ = t.chantier.renommer_en_lot(FENETRE, echange());
    let suites = t.au_repos();
    assert_eq!(
        deplaces(&suites),
        [(b.clone(), a.clone()), (a.clone(), reste.clone())]
    );

    // Au premier Ctrl+Z, il est encore tenu en route : « b », lui, est revenu.
    finir(&mut t, &[(&a, &b)], &[(&reste, &encore)]);
    let _ = t.chantier.annuler(FENETRE);
    let suites = t.au_repos();
    assert_eq!(demandee(&t), retour(&[(&a, &b), (&reste, &a)]));
    assert_eq!(
        deplaces(&suites),
        [(a.clone(), b.clone()), (reste.clone(), encore.clone())]
    );
    let _ = t.chantier.annuler(FENETRE);
    let _ = t.au_repos();
    assert_eq!(demandee(&t), retour(&[(&encore, &a)]));
    assert_eq!(t.chantier.annulable(), None);

    // Même si rien d'autre ne s'est fait.
    finir(&mut t, &[], &[(&a, &reste)]);
    let _ = t.chantier.renommer_en_lot(FENETRE, echange());
    assert_eq!(deplaces(&t.au_repos()), [(a.clone(), reste.clone())]);
    let _ = t.chantier.annuler(FENETRE);
    let _ = t.au_repos();
    assert_eq!(demandee(&t), retour(&[(&reste, &a)]));
}

/// Au second échec, « ~r1-0 » n'est qu'une étape : l'utilisateur ne connaît que « a ».
#[test]
fn un_ctrl_z_rate_dit_le_nom_qu_il_voulait_rendre() {
    let [a, b, reste, encore] = [r"C:\d\a", r"C:\d\b", r"C:\d\~r1-0", r"C:\d\~r1-5"].map(p);
    let mut t = simule();
    let mut rate = |faites: Vec<Paire>, provisoire: (&PathBuf, &PathBuf)| {
        t.fictif.bilans.borrow_mut().push_back(Bilan {
            faite: (!faites.is_empty()).then_some(Faite::RenommageEnLot { paires: faites }),
            erreurs: vec!["raison.".to_owned()],
            provisoires: vec![(provisoire.0.clone(), provisoire.1.clone())],
            avance: true,
            ..Bilan::default()
        });
        let suites = match t.chantier.annulable() {
            None => t.chantier.renommer_en_lot(FENETRE, echange()),
            Some(_) => t.chantier.annuler(FENETRE),
        };
        drop(suites);
        let avis = avis(&t.au_repos()).join(" ");
        avis.replace(['\u{2068}', '\u{2069}'], "")
    };
    rate(vec![(b.clone(), a.clone())], (&a, &reste));
    let avis = rate(vec![(a.clone(), b)], (&reste, &encore));
    assert!(
        avis.contains("« a » s'appelle maintenant « ~r1-5 »."),
        "{avis}"
    );
}
