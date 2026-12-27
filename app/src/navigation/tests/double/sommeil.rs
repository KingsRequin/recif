//! Les onglets d'un second panneau refermé : endormis, puis relus un par un.

use super::*;

#[test]
fn referme_le_second_endort_ses_onglets() {
    let mut b = banc(&[("a", &[]), ("b", &["1.txt", "2.txt"]), ("c", &["c.txt"])]);
    b.en_double_sur("b");
    b.nav.cliquer(1, Modificateurs::default());
    b.panneau(Cote::Second).partage().borrow_mut().defilement = DEFILE;
    b.nav.nouvel_onglet_sur(&b.racine.join("c"));
    b.finir();
    b.nav.activer_onglet(0);
    assert!(b.panneau(Cote::Second).surveille());
    b.nav.activer_cote(Cote::Premier);

    b.nav.fermer_le_second();
    assert!(!b.nav.double());
    assert!(b.nav.rangee(Cote::Second).is_none());
    assert!(b.nav.en_face().is_none());
    let endormis: Vec<&Panneau> = b.nav.seconde.as_ref().unwrap().panneaux().collect();
    assert_eq!(endormis.len(), 2);
    for p in endormis {
        assert!(p.dort());
        assert!(p.contenu().entrees().is_empty(), "aucune entrée gardée");
        assert!(!p.surveille(), "le disque reste éjectable");
        assert!(!p.lit_encore());
    }
    // Rien ne les réveille : ni un disque parti ou revenu, ni le retour de la fenêtre.
    b.nav.volumes_changes(|_| false, &['C']);
    b.nav.verifier_chemins();
    assert!(
        !(b.nav.seconde.as_ref().unwrap())
            .panneaux()
            .any(Panneau::lit_encore)
    );
    b.finir();

    // Rouvert : relu, avec son choix et son défilement.
    fs::write(b.t(r"b\0.txt"), b"x").unwrap();
    b.nav.ouvrir_le_second();
    b.finir();
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(b.noms(Cote::Second), ["0.txt", "1.txt", "2.txt"]);
    assert!(b.est_choisi(Cote::Second, "2.txt"));
    let contenu = b.panneau(Cote::Second).partage();
    assert_eq!(contenu.borrow().defilement, DEFILE);
    assert!(b.panneau(Cote::Second).surveille());
}

#[test]
fn rendormi_avant_sa_relecture_un_onglet_garde_son_choix() {
    let mut b = banc(&[("a", &[]), ("b", &["1.txt", "2.txt"])]);
    b.en_double_sur("b");
    b.nav.cliquer(1, Modificateurs::default());
    b.nav.fermer_le_second();
    // F10 deux fois de suite : la relecture n'a pas eu le temps de finir.
    b.nav.ouvrir_le_second();
    b.nav.fermer_le_second();
    b.nav.ouvrir_le_second();
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["1.txt", "2.txt"]);
    assert!(b.est_choisi(Cote::Second, "2.txt"));
    // Aller ailleurs oublie ce qu'il gardait.
    b.nav.fermer_le_second();
    b.nav.ouvrir_le_second();
    b.nav.activer_cote(Cote::Second);
    b.nav.aller(&b.racine.join("a"));
    b.nav.aller(&b.racine.join("b"));
    b.finir();
    assert!(!b.est_choisi(Cote::Second, "2.txt"));
}

#[test]
fn un_deplacement_rebase_un_onglet_endormi_sans_le_lire() {
    let mut b = banc(&[("a", &[]), (r"b\c", &["f.txt"])]);
    b.en_double_sur("b");
    b.nav.aller(&b.racine.join(r"b\c"));
    b.finir();
    b.nav.fermer_le_second();
    fs::rename(b.t("b"), b.t("z")).unwrap();
    b.nav
        .chemins_deplaces(&Deplacements::de(&[(b.t("b"), b.t("z"))]));
    {
        let endormi = b.nav.seconde.as_ref().unwrap().panneau();
        assert_eq!(endormi.emplacement(), b.t(r"z\c"));
        assert!(!endormi.lit_encore(), "pas lu");
    }
    b.nav.ouvrir_le_second();
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["f.txt"]);
    b.nav.activer_cote(Cote::Second);
    assert_eq!(b.nav.segments().last().unwrap().lieu.chemin, b.t(r"z\c"));
    b.nav.precedent();
    assert_eq!(b.nav.panneau().emplacement(), b.t("z"));
}

/// Un second panneau de trois onglets, sur `b`, `c` et `d` (le premier montré), refermé.
fn trois_onglets_endormis() -> Banc {
    let mut b = banc(&[
        ("a", &[]),
        ("b", &["b.txt"]),
        ("c", &["c.txt"]),
        ("d", &["d.txt"]),
    ]);
    b.en_double_sur("b");
    for dossier in ["c", "d"] {
        b.nav.nouvel_onglet_sur(&b.racine.join(dossier));
    }
    b.nav.activer_onglet(0);
    b.finir();
    b.nav.fermer_le_second();
    b
}

/// Quels onglets du second panneau dorment.
fn dorment(b: &Banc) -> Vec<bool> {
    let seconde = b.nav.seconde.as_ref().unwrap();
    seconde.panneaux().map(Panneau::dort).collect()
}

#[test]
fn au_retour_du_second_seul_l_onglet_montre_se_relit() {
    let mut b = trois_onglets_endormis();
    b.nav.ouvrir_le_second();
    assert_eq!(dorment(&b), [false, true, true]);
    b.finir();
    let surveilles: Vec<bool> = (b.nav.rangee(Cote::Second).unwrap().panneaux())
        .map(Panneau::surveille)
        .collect();
    assert_eq!(
        surveilles,
        [true, false, false],
        "un disque reste en veille"
    );
    // Chacun se relit quand il se montre : choisi, au clavier, ou découvert par une fermeture.
    b.nav.activer_cote(Cote::Second);
    b.nav.activer_onglet(1);
    assert_eq!(dorment(&b), [false, false, true]);
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["c.txt"]);
    b.nav.fermer_onglet_de(Cote::Second, 1);
    assert_eq!(dorment(&b), [false, false], "le suivant se montre");
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["d.txt"]);
}

#[test]
fn un_onglet_reste_endormi_suit_les_deplacements_et_les_volumes() {
    let mut b = trois_onglets_endormis();
    b.nav.ouvrir_le_second();
    b.finir();
    // Déplacé par Récif pendant qu'il dort : son chemin suit, sans lecture.
    fs::rename(b.t("c"), b.t("z")).unwrap();
    b.nav
        .chemins_deplaces(&Deplacements::de(&[(b.t("c"), b.t("z"))]));
    assert_eq!(dorment(&b), [false, true, true]);
    b.finir();
    // Son disque part puis revient : rien ne le lit, il dira l'état du moment.
    b.nav.volumes_changes(|_| false, &[]);
    b.nav.volumes_changes(|_| true, &['C', 'D', 'E', 'F']);
    b.nav.verifier_chemins();
    assert_eq!(dorment(&b), [false, true, true]);
    b.finir();
    fs::remove_dir_all(b.t("d")).unwrap();
    b.nav.activer_cote(Cote::Second);
    b.nav.activer_onglet(1);
    b.finir();
    assert_eq!(b.panneau(Cote::Second).emplacement(), b.t("z"));
    assert_eq!(b.noms(Cote::Second), ["c.txt"]);
    b.nav.onglet_suivant();
    b.finir();
    let montre = b.panneau(Cote::Second);
    assert_eq!(montre.erreur, Some(ErreurListe::Introuvable));
}

#[test]
fn devenu_l_unique_un_panneau_reveille_ses_onglets_un_par_un() {
    let mut b = trois_onglets_endormis();
    b.nav.ouvrir_le_second();
    b.finir();
    b.nav.fermer_onglet_de(Cote::Premier, 0);
    b.nav.onglet_precedent();
    b.finir();
    assert_eq!(b.noms(Cote::Premier), ["d.txt"]);
    let dorment = b.nav.premiere.panneaux().map(Panneau::dort);
    assert_eq!(dorment.collect::<Vec<_>>(), [false, true, false]);
}
