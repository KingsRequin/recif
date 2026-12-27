use super::*;

fn lot(noms: &[&str], autres: &[&str]) -> Arc<Lot> {
    let a_voir = |nom: &&str| AVoir {
        nom: nom.trim_end_matches('/').into(),
        est_dossier: nom.ends_with('/'),
    };
    let elements: Vec<AVoir> = noms.iter().map(a_voir).collect();
    let pris = elements.iter().map(|e| e.nom.clone());
    let pris = pris.chain(autres.iter().map(OsString::from)).collect();
    let dossier = Dossier {
        pris,
        place: 255,
        ..Dossier::default()
    };
    Arc::new(Lot { elements, dossier })
}

fn modele(modele: &str, depart: &str) -> Saisie {
    Saisie {
        modele: modele.into(),
        depart: depart.into(),
        ..Saisie::default()
    }
}

fn prevision(noms: &[&str], autres: &[&str], saisie: &Saisie) -> Prevision {
    Prevision::de(lot(noms, autres), saisie.regle())
}

/// Les noms d'après, tels que les lignes les montrent ; ceux qui ne changent pas entre parenthèses.
fn montres(p: &Prevision) -> Vec<String> {
    let lignes = (0..p.combien()).map(|i| p.ligne(i).unwrap());
    let nom = |l: LigneDuLot| match l.change {
        true => format!("{}{}{}", l.nom, l.fin_nom, l.extension),
        false => format!("({}{})", l.avant, l.fin_avant),
    };
    lignes.map(nom).collect()
}

#[test]
fn les_champs_disent_la_regle() {
    assert_eq!(Saisie::default().regle(), Regle::default());
    // « par » seul ne remplace rien.
    let par = Saisie {
        par: "x".into(),
        depart: "7".into(),
        ..Saisie::default()
    };
    assert_eq!(par.regle(), Regle::default());
    let base = |saisie: Saisie| match saisie.regle().base {
        Base::Modele {
            depart, chiffres, ..
        } => (depart, chiffres),
        Base::Garder => panic!("un modèle"),
    };
    assert_eq!(base(modele("a#", "007")), (7, 3));
    assert_eq!(base(modele("a#", "95")), (95, 2));
    assert_eq!(base(modele("a#", "")), (1, 0));
    assert_eq!(base(modele("a#", &"9".repeat(300))), (u64::MAX, 255));
    let casses = [0, 1, 2, 3].map(|casse| {
        let saisie = Saisie {
            casse,
            ..Saisie::default()
        };
        saisie.regle().casse
    });
    let attendues = [
        Casse::Garder,
        Casse::Minuscules,
        Casse::Majuscules,
        Casse::Phrase,
    ];
    assert_eq!(casses, attendues);
}

#[test]
fn le_depart_propose_aligne_les_numeros() {
    let departs = [2, 9, 10, 120, 10_000].map(depart_pour);
    assert_eq!(departs, ["1", "1", "01", "001", "00001"]);
}

#[test]
fn les_extensions_se_montrent_une_fois_chacune() {
    let extensions = |noms: &[&str]| lot(noms, &[]).extensions();
    assert_eq!(extensions(&["a.jpg", "b.jpg"]), ".jpg");
    assert_eq!(extensions(&["a.jpg", "b.JPG"]), ".jpg", "sans la casse");
    assert_eq!(extensions(&["a.jpg", "b.png", "c.jpg"]), ".jpg .png");
    assert_eq!(extensions(&["a.jpg", "b.png", "c.gif"]), ".jpg .png …");
    assert_eq!(extensions(&["v1.2/", "sans", ".cache"]), "", "aucune");
}

/// Au départ, la liste montre les noms d'aujourd'hui, et le bouton n'a rien à faire.
#[test]
fn au_depart_rien_ne_change() {
    let p = prevision(&["a.jpg", "b.jpg"], &["c.jpg"], &Saisie::default());
    assert_eq!(montres(&p), ["(a.jpg)", "(b.jpg)"]);
    assert!(!p.peut_partir() && p.paires(Path::new(r"C:\x")).is_empty());
    assert_eq!(p.bouton(), "Renommer");
    assert_eq!(p.phrase(), "Aucun nom ne change.");
}

/// Le bouton ne compte que ce qui change, et dit ce que c'est.
#[test]
fn le_bouton_compte_ce_qui_change_vraiment() {
    let saisie = modele("Plage #", "1");
    let p = prevision(&["Plage 1.jpg", "b.jpg", "c.png"], &[], &saisie);
    assert_eq!(montres(&p), ["(Plage 1.jpg)", "Plage 2.jpg", "Plage 3.png"]);
    assert!(p.peut_partir());
    assert_eq!(
        (p.bouton().as_str(), p.phrase().as_str()),
        ("Renommer 2 fichiers", "")
    );
    let paires = [("b.jpg", "Plage 2.jpg"), ("c.png", "Plage 3.png")];
    let dossier = Path::new(r"C:\x");
    assert_eq!(
        p.paires(dossier),
        paires.map(|(a, b)| (dossier.join(a), dossier.join(b)))
    );
    let bouton = |noms: &[&str]| prevision(noms, &[], &modele("n#", "1")).bouton();
    assert_eq!(bouton(&["n1", "b"]), "Renommer 1 fichier");
    assert_eq!(bouton(&["a/", "b/"]), "Renommer 2 dossiers");
    assert_eq!(bouton(&["a/", "b"]), "Renommer 2 éléments");
    // Le dossier déjà bien nommé ne compte pas dans ce qui change.
    assert_eq!(bouton(&["n1/", "b"]), "Renommer 1 fichier");
    let noms: Vec<String> = (0..1_200).map(|n| format!("x{n}")).collect();
    let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
    let attendu = format!("Renommer {} fichiers", nombre(1_200));
    assert_eq!(bouton(&noms), attendu);
}

/// L'extension reste à part, même quand le nom part tout entier.
#[test]
fn chaque_ligne_montre_son_extension_a_part() {
    let saisie = Saisie {
        cherche: "photo".into(),
        ..Saisie::default()
    };
    let p = prevision(&["photo.tar.gz", "photo.jpg", "photos.d/"], &[], &saisie);
    let ligne = |i| {
        let l = p.ligne(i).unwrap();
        (
            l.nom.to_string(),
            l.extension.to_string(),
            l.refus.to_string(),
        )
    };
    assert_eq!(ligne(0), (".tar".into(), ".gz".into(), "".into()));
    assert_eq!(ligne(1), ("".into(), ".jpg".into(), "Vide".into()));
    assert_eq!(ligne(2), ("s.d".into(), "".into(), "".into()));
    assert!(p.ligne(3).is_none());
}

/// D'un nom long, la fin est à part, et ne s'abrège pas : tous ces noms ne diffèrent que par elle.
#[test]
fn un_nom_long_garde_sa_fin() {
    let saisie = modele("Vacances en famille #", "10");
    let p = prevision(&["Marché du dimanche.jpg", "b.jpg"], &[], &saisie);
    let ligne = p.ligne(0).unwrap();
    assert_eq!(
        (ligne.avant.as_str(), ligne.fin_avant.as_str()),
        ("Marché du di", "manche.jpg")
    );
    assert_eq!(
        (ligne.nom.as_str(), ligne.fin_nom.as_str()),
        ("Vacances en fami", "lle 10")
    );
    assert_eq!(p.ligne(1).unwrap().fin_avant, "");
}

/// Un seul refus retient tout ; la phrase dit lequel, et combien d'autres.
#[test]
fn un_refus_eteint_tout_et_dit_lequel() {
    let phrase = |noms: &[&str], autres: &[&str], saisie: &Saisie| {
        let p = prevision(noms, autres, saisie);
        assert!(!p.peut_partir() && !p.refuses.is_empty(), "{saisie:?}");
        assert!(p.paires(Path::new("C:")).is_empty(), "rien ne part");
        assert_eq!(p.bouton(), "Renommer");
        let refus = p.ligne(p.refuses[0]).unwrap().refus;
        (p.phrase(), refus.to_string(), p.refuses)
    };
    let cas = |saisie: Saisie, attendue: &str, court: &str, rangs: &[usize]| {
        let (dite, refus, refuses) = phrase(&["a.jpg", "b.jpg"], &["Plage 2.JPG"], &saisie);
        assert_eq!((dite.as_str(), refus.as_str()), (attendue, court));
        assert_eq!(refuses, rangs);
    };
    cas(
        modele("Plage #", "1"),
        "Déjà dans le dossier : Plage 2.jpg",
        "Déjà pris",
        &[1],
    );
    let sans_numero = "2 noms à corriger. En double : ajoute # au nouveau nom.";
    cas(modele("Plage", "1"), sans_numero, "En double", &[0, 1]);
    let interdit = "2 noms à corriger. Signe interdit ( \\ / : * ? \" < > | ) : 1?.jpg";
    cas(modele("#?", "1"), interdit, "Signe interdit", &[0, 1]);
    let vide = Saisie {
        cherche: "b".into(),
        ..Saisie::default()
    };
    cas(vide, "Il ne reste rien du nom : b.jpg", "Vide", &[1]);
    let reserve = Saisie {
        cherche: "b".into(),
        par: "con".into(),
        ..Saisie::default()
    };
    cas(
        reserve,
        "Nom réservé par Windows : con.jpg",
        "Réservé",
        &[1],
    );
    let long = Saisie {
        cherche: "b".into(),
        par: "l".repeat(260),
        ..Saisie::default()
    };
    let dite = format!("Trop long pour Windows : {}.jpg", "l".repeat(260));
    cas(long, &dite, "Trop long", &[1]);

    // En double sans modèle : # n'y ferait rien.
    let doubles = Saisie {
        cherche: "b".into(),
        par: "a".into(),
        ..Saisie::default()
    };
    let (dite, ..) = phrase(&["b.jpg", "a.jpg"], &[], &doubles);
    assert_eq!(dite, "En double : a.jpg");
    let (dite, refus, _) = phrase(&["a", "b/"], &[], &modele("x #.", "1"));
    assert_eq!(
        dite,
        "2 noms à corriger. Finit par un point ou une espace : x 1."
    );
    assert_eq!(refus, "Fin interdite");
}

/// C'est l'ancien chemin que Windows ne prend pas : le nouveau nom, court, n'y est pour rien.
#[test]
fn un_ancien_nom_trop_long_se_cite() {
    let long = format!("{}.jpg", "a".repeat(20));
    let elements = vec![AVoir {
        nom: long.clone().into(),
        est_dossier: false,
    }];
    let dossier = Dossier {
        pris: vec![long.clone().into()],
        place: 10,
        ..Dossier::default()
    };
    let lot = Arc::new(Lot { elements, dossier });
    let p = Prevision::de(lot, modele("b", "1").regle());
    assert_eq!(p.phrase(), format!("Trop long pour Windows : {long}"));
}
