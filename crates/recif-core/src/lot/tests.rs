use super::*;

fn fichiers(noms: &[&str]) -> Vec<AVoir> {
    let element = |nom: &&str| AVoir {
        nom: nom.into(),
        est_dossier: false,
    };
    noms.iter().map(element).collect()
}

fn noms(noms: &[&str]) -> Vec<OsString> {
    noms.iter().map(OsString::from).collect()
}

fn modele(texte: &str, depart: u64, chiffres: u8) -> Regle {
    Regle {
        base: Base::Modele {
            texte: texte.into(),
            depart,
            chiffres,
        },
        ..Regle::default()
    }
}

fn remplacer(cherche: &str, par: &str) -> Regle {
    Regle {
        remplacer: Some(Remplacement {
            cherche: cherche.into(),
            par: par.into(),
        }),
        ..Regle::default()
    }
}

fn casse(casse: Casse) -> Regle {
    Regle {
        casse,
        ..Regle::default()
    }
}

/// Les noms prévus, tous bons ou pareils.
fn apres(elements: &[AVoir], regle: &Regle) -> Vec<OsString> {
    let prevus = prevoir(elements, regle, &[]).into_iter();
    let bons = prevus.inspect(|p| assert!(matches!(p.etat, Etat::Bon | Etat::Pareil), "{p:?}"));
    bons.map(|p| p.apres).collect()
}

fn etats(elements: &[&str], regle: &Regle, pris: &[&str]) -> Vec<Etat> {
    let prevus = prevoir(&fichiers(elements), regle, &noms(pris)).into_iter();
    prevus.map(|p| p.etat).collect()
}

#[test]
fn sans_regle_rien_ne_change() {
    let elements = fichiers(&["a.txt", "B.JPG"]);
    let prevus = prevoir(&elements, &Regle::default(), &noms(&["a.txt", "B.JPG"]));
    let pareil = |nom: &str| Prevu {
        avant: nom.into(),
        apres: nom.into(),
        etat: Etat::Pareil,
    };
    assert_eq!(prevus, [pareil("a.txt"), pareil("B.JPG")]);
}

#[test]
fn le_modele_numerote_dans_l_ordre_et_garde_l_extension() {
    let elements = fichiers(&["z.JPG", "a.tar.gz", "sans"]);
    assert_eq!(
        apres(&elements, &modele("Photo #", 9, 3)),
        ["Photo 009.JPG", "Photo 010.gz", "Photo 011"]
    );
    // Plus de chiffres qu'il n'en faut n'en retire aucun, et chaque # est le numéro.
    assert_eq!(
        apres(&elements, &modele("#-#", 1000, 1)),
        ["1000-1000.JPG", "1001-1001.gz", "1002-1002"]
    );
}

#[test]
fn un_point_ne_fait_pas_toujours_une_extension() {
    let dossier = AVoir {
        nom: "Photos.2024".into(),
        est_dossier: true,
    };
    let elements = [fichiers(&[".gitignore"]), vec![dossier]].concat();
    assert_eq!(apres(&elements, &modele("n#", 1, 1)), ["n1", "n2"]);
    assert_eq!(
        apres(&elements, &casse(Casse::Majuscules)),
        [".GITIGNORE", "PHOTOS.2024"]
    );
}

#[test]
fn remplacer_touche_chaque_endroit_du_nom_seul() {
    let elements = fichiers(&["jpg de jpg.jpg", "JPG.jpg", "aaa.txt"]);
    assert_eq!(
        apres(&elements, &remplacer("jpg", "été")),
        ["été de été.jpg", "été.jpg", "aaa.txt"],
        "sans la casse"
    );
    assert_eq!(
        apres(&elements[2..], &remplacer("aa", "b")),
        ["ba.txt"],
        "de gauche à droite, sans se chevaucher"
    );
    assert_eq!(apres(&elements[2..], &remplacer("", "b")), ["aaa.txt"]);
}

#[test]
fn remplacer_ignore_la_casse_des_accents_aussi() {
    let elements = fichiers(&["IMG_ÉTÉ été.jpg", "Œuf ete.jpg"]);
    let change = |cherche| apres(&elements, &remplacer(cherche, "x"));
    assert_eq!(change("img"), ["x_ÉTÉ été.jpg", "Œuf ete.jpg"]);
    assert_eq!(change("Été"), ["IMG_x x.jpg", "Œuf ete.jpg"]);
    assert_eq!(change("œUF"), ["IMG_ÉTÉ été.jpg", "x ete.jpg"]);
}

/// Un nom venu d'un Mac écrit « é » en deux signes : c'est la même lettre, et elle ne se coupe pas.
#[test]
fn remplacer_ne_coupe_pas_une_lettre() {
    let change = |nom: &str, cherche: &str| {
        let [apres] = apres(&fichiers(&[nom]), &remplacer(cherche, "x"))
            .try_into()
            .unwrap();
        apres.into_string().unwrap()
    };
    let ete = "e\u{301}te\u{301} e.jpg";
    assert_eq!(change(ete, "e"), "e\u{301}te\u{301} x.jpg");
    assert_eq!(change(ete, "é"), "xtx e.jpg");
    assert_eq!(change(ete, "É"), "xtx e.jpg");
    assert_eq!(change("ÉTÉ.jpg", "e\u{301}"), "xTx.jpg");
    // Une famille ne perd pas un parent.
    let famille = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let nom = format!("{famille} \u{1F468}.jpg");
    assert_eq!(change(&nom, "\u{1F468}"), format!("{famille} x.jpg"));
    assert_eq!(change(&nom, famille), "x \u{1F468}.jpg");
    assert_eq!(change("Straße STRAẞE.jpg", "ß"), "Straxe STRAxE.jpg");
    assert_eq!(change("Straße.jpg", "s"), "xtraße.jpg");
    assert_eq!(change("İi.jpg", "i"), "İx.jpg");
    assert_eq!(change("İi.jpg", "İ"), "xi.jpg");
    assert_eq!(change("I\u{307}i.jpg", "i\u{307}"), "xi.jpg");
}

/// Une moitié de caractère isolée reste, et n'est pas le signe qui la montre.
#[test]
fn remplacer_garde_une_moitie_isolee() {
    let nom = |unites: &[u16]| OsString::from_wide(unites);
    let elements = [AVoir {
        nom: nom(&[0xD800, 0x301, 0x61, 0xDC00]),
        est_dossier: true,
    }];
    let change = |cherche| prevoir(&elements, &remplacer(cherche, "x"), &[]).remove(0);
    assert_eq!(change("a").apres, nom(&[0xD800, 0x301, 0x78, 0xDC00]));
    assert_eq!(change("\u{FFFD}").etat, Etat::Pareil);
    assert_eq!(change("\u{FFFD}\u{301}").etat, Etat::Pareil);
}

/// Comme le renommage d'un seul élément ; un nom que la règle ne touche pas garde les siennes.
#[test]
fn les_espaces_du_bord_partent_avant_l_extension() {
    let elements = fichiers(&["Photo 1.jpg", " 1 .jpg", " b .jpg"]);
    let regle = remplacer("1", "");
    assert_eq!(apres(&elements[..1], &regle), ["Photo.jpg"]);
    assert_eq!(apres(&elements[2..], &regle), [" b .jpg"]);
    let vide = Etat::Refuse(ErreurNom::Vide);
    assert_eq!(etats(&[" 1 .jpg"], &regle, &[]), [vide]);
}

#[test]
fn la_casse_change_sans_toucher_l_extension() {
    let elements = fichiers(&["01 MON Été.TXT"]);
    for (voulue, attendu) in [
        (Casse::Minuscules, "01 mon été.TXT"),
        (Casse::Majuscules, "01 MON ÉTÉ.TXT"),
        (Casse::Phrase, "01 Mon été.TXT"),
    ] {
        assert_eq!(apres(&elements, &casse(voulue)), [attendu]);
    }
}

#[test]
fn les_trois_changements_se_suivent() {
    let regle = Regle {
        base: Base::Modele {
            texte: "IMG #".into(),
            depart: 1,
            chiffres: 2,
        },
        ..remplacer("IMG", "Vue")
    };
    let regle = Regle {
        casse: Casse::Majuscules,
        ..regle
    };
    assert_eq!(apres(&fichiers(&["x.jpg"]), &regle), ["VUE 01.jpg"]);
}

#[test]
fn chaque_nom_refuse_dit_pourquoi() {
    for (texte, raison) in [
        ("", ErreurNom::Vide),
        ("a:b", ErreurNom::CaracteresInterdits),
        ("nul", ErreurNom::Reserve("NUL".into())),
    ] {
        let etat = Etat::Refuse(raison);
        assert_eq!(etats(&["x.txt"], &modele(texte, 1, 1), &[]), [etat]);
    }
    // Sans extension, la fin du modèle est celle du nom.
    let fin = Etat::Refuse(ErreurNom::FinInvalide);
    assert_eq!(etats(&["x"], &modele("a.", 1, 1), &[]), [fin]);
    assert_eq!(etats(&["x.txt"], &modele("a ", 1, 1), &[]), [Etat::Bon]);
}

#[test]
fn un_nom_de_255_signes_passe_pas_un_de_256() {
    let long = "x".repeat(251);
    assert_eq!(etats(&["a.txt"], &modele(&long, 1, 1), &[]), [Etat::Bon]);
    let trop = Etat::Refuse(ErreurNom::TropLong);
    let plus_long = "x".repeat(252);
    assert_eq!(etats(&["a.txt"], &modele(&plus_long, 1, 1), &[]), [trop]);
}

#[test]
fn un_nom_pris_hors_du_lot_se_voit_un_nom_du_lot_se_libere() {
    use Etat::{Bon, DejaPris, Double, Pareil};
    let dossier = ["a.txt", "b.txt", "C.TXT"];
    // La casse ne distingue pas : C.TXT tient c.txt.
    assert_eq!(
        etats(&["a.txt"], &remplacer("a", "c"), &dossier),
        [DejaPris]
    );
    // Deux du lot qui décalent leurs numéros : 1 prend le nom que 2 quitte.
    let elements = ["1.txt", "2.txt"];
    assert_eq!(
        etats(&elements, &modele("#", 2, 1), &elements),
        [Bon, Bon],
        "chaîne"
    );
    assert_eq!(
        etats(&["2.txt", "1.txt"], &modele("#", 1, 1), &elements),
        [Bon, Bon],
        "échange"
    );
    // Deux vers le même nom, et un nom qu'un autre du lot garde.
    assert_eq!(
        etats(&elements, &modele("n", 1, 1), &elements),
        [Double, Double]
    );
    assert_eq!(
        etats(&["a.txt", "b.txt"], &remplacer("a", "b"), &dossier),
        [Double, Pareil]
    );
}

#[test]
fn la_casse_seule_est_un_vrai_changement() {
    let etat = etats(&["Photo.jpg"], &casse(Casse::Minuscules), &["Photo.jpg"]);
    assert_eq!(etat, [Etat::Bon]);
}

/// Une moitié de caractère, que rien ne sait écrire, reste à sa place.
#[test]
fn un_nom_qui_n_est_pas_de_l_unicode_garde_ses_unites() {
    let unites = |debut: &str, fin: &str| {
        let mut nom: Vec<u16> = debut.encode_utf16().collect();
        nom.push(0xD800);
        nom.extend(fin.encode_utf16());
        OsString::from_wide(&nom)
    };
    let elements = [AVoir {
        nom: unites("Ab", "c.txt"),
        est_dossier: false,
    }];
    assert_eq!(
        apres(&elements, &casse(Casse::Majuscules)),
        [unites("AB", "C.txt")]
    );
    assert_eq!(
        apres(&elements, &remplacer("c", "dé")),
        [unites("Ab", "dé.txt")]
    );
    let extension = [AVoir {
        nom: unites("a.", "t"),
        est_dossier: false,
    }];
    assert_eq!(apres(&extension, &modele("n", 1, 1)), [unites("n.", "t")]);
}

fn paires(couples: &[(&str, &str)]) -> Vec<Paire> {
    couples.iter().map(|(a, b)| (a.into(), b.into())).collect()
}

fn en_etages(couples: &[(&str, &str)]) -> [Vec<Paire>; 2] {
    etages(&paires(couples), |avant, rang| {
        avant.with_file_name(format!("~{rang}"))
    })
}

#[test]
fn un_echange_passe_par_deux_noms_provisoires() {
    let [un, deux] = en_etages(&[(r"C:\d\a", r"C:\d\b"), (r"C:\d\b", r"C:\d\A")]);
    assert_eq!(
        un,
        paires(&[(r"C:\d\a", r"C:\d\~0"), (r"C:\d\b", r"C:\d\~1")])
    );
    assert_eq!(
        deux,
        paires(&[(r"C:\d\~0", r"C:\d\b"), (r"C:\d\~1", r"C:\d\A")])
    );
}

#[test]
fn le_bout_d_une_chaine_va_tout_droit() {
    let [un, deux] = en_etages(&[(r"C:\d\a", r"C:\d\b"), (r"C:\d\b", r"C:\d\c")]);
    assert_eq!(
        un,
        paires(&[(r"C:\d\a", r"C:\d\~0"), (r"C:\d\b", r"C:\d\c")])
    );
    assert_eq!(deux, paires(&[(r"C:\d\~0", r"C:\d\b")]));
}

#[test]
fn sans_croisement_un_seul_etage() {
    // La casse seule : l'élément tient lui-même le nom qu'il veut.
    let couples = [
        (r"C:\d\photo.JPG", r"C:\d\photo.jpg"),
        (r"C:\d\x", r"C:\d\y"),
    ];
    assert_eq!(en_etages(&couples), [paires(&couples), vec![]]);
}

fn places_de(couples: &[(&str, &str)], finir: bool, pris: &[&str]) -> Vec<Place> {
    let pris: Vec<&Path> = pris.iter().map(Path::new).collect();
    places(&paires(couples), finir, |chemin| pris.contains(&chemin))
}

#[test]
fn un_nom_pris_rend_l_ancien_a_toute_la_chaine() {
    use Place::{Ancien, Ici, Voulu};
    let chaine = [("z", "a"), ("a", "b"), ("m", "n")];
    assert_eq!(places_de(&chaine, true, &[]), [Voulu; 3]);
    assert_eq!(places_de(&chaine, false, &[]), [Ancien; 3]);
    // « b » n'est plus libre : « a » revient, et « z », qui comptait sur son nom, aussi.
    assert_eq!(places_de(&chaine, true, &["b"]), [Ancien, Ancien, Voulu]);
    // Rien ne va plus pour « a » : ses deux noms sont pris.
    assert_eq!(places_de(&chaine[1..2], true, &["a", "b"]), [Ici]);
}

#[test]
fn un_ancien_nom_deja_repris_mene_au_nom_voulu() {
    use Place::{Ancien, Voulu};
    // Arrêté au milieu du second étage : « z » a déjà pris « a ».
    let restent = [("a", "b"), ("b", "c"), ("m", "n")];
    assert_eq!(places_de(&restent, false, &["a"]), [Voulu, Voulu, Ancien]);
}

#[test]
fn un_nom_provisoire_est_court_et_se_reconnait() {
    let nom = nom_provisoire(41_520, 9_999);
    assert_eq!(nom, "~rw1c-7pr");
    assert!(nom_provisoire(u32::MAX, 0).len() <= 11);
    for (nom, attendu) in [
        (nom.as_str(), true),
        ("~r1-0", true),
        ("~r1-", false),
        ("~r-1", false),
        ("~r1", false),
        ("~r1-2.txt", false),
        ("~R1-2", false),
        ("~$rapport.docx", false),
        ("r1-2", false),
        // Celui d'une archive (`est_un_provisoire`).
        ("~recif-0123456789abcdef0123456789abcdef", false),
    ] {
        assert_eq!(est_provisoire(OsStr::new(nom)), attendu, "{nom}");
    }
}

/// À lancer à la main, en `--release` : prévoir 10 000 noms se fait à chaque frappe.
#[test]
#[ignore = "mesure : cargo test --release -p recif-core -- --ignored --nocapture mesure_de_dix_mille_noms"]
fn mesure_de_dix_mille_noms() {
    let noms: Vec<String> = (0..10_000).map(|i| format!("Été IMG_{i}.JPG")).collect();
    let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
    let (elements, pris) = (fichiers(&noms), self::noms(&noms));
    let regle = Regle {
        casse: Casse::Phrase,
        ..modele("Vacances d'été #", 1, 5)
    };
    let autres = (0..10_000).map(|i| OsString::from(format!("Été autre_{i}.JPG")));
    let melange: Vec<OsString> = pris.iter().cloned().chain(autres).collect();
    for pris in [pris, melange] {
        let durees = (0..40).map(|_| {
            let debut = std::time::Instant::now();
            assert_eq!(prevoir(&elements, &regle, &pris).len(), 10_000);
            debut.elapsed()
        });
        let (nombre, duree) = (pris.len(), durees.min().unwrap());
        println!("10 000 noms parmi {nombre}, au mieux : {duree:?}");
    }
}
