use super::*;
use crate::entree::nom_seul;

fn nom(octets: impl Into<Vec<u8>>) -> NomDistant {
    NomDistant::new(octets).expect("un nom")
}

fn chemin(texte: &str) -> CheminDistant {
    CheminDistant::new(texte).expect("un chemin")
}

fn serveur(alias: &str, ou: &str) -> LieuDistant {
    LieuDistant {
        hote: Hote::Serveur(Alias::new(alias).expect("un alias")),
        chemin: chemin(ou),
    }
}

fn telephone(serie: &str, ou: &str) -> LieuDistant {
    LieuDistant {
        hote: Hote::Telephone(Serie::new(serie).expect("un numéro de série")),
        chemin: chemin(ou),
    }
}

#[test]
fn multimedia_se_retrouve_sans_citer_le_serveur_dans_le_journal() {
    let hote = Hote::Multimedia(Multimedia::new("Médiathèque maison").unwrap());
    assert!(hote.est_multimedia());
    let ici = LieuDistant {
        hote,
        chemin: chemin("/Données/Photos"),
    };
    assert_eq!(ici.affiche(), r"Ce PC\Médiathèque maison\Données\Photos");
    assert_eq!(ici.a_copier(), Some(ici.affiche()));
    assert_eq!(ici.avec(chemin("/")).affiche(), r"Ce PC\Médiathèque maison");
    assert!(!format!("{ici:?}").contains("maison"));
    let texte = serde_json::to_string(&ici).unwrap();
    assert_eq!(serde_json::from_str::<LieuDistant>(&texte).unwrap(), ici);
}

#[test]
fn multimedia_ne_prend_ni_adresse_ni_chemin_ambigu() {
    for nom in [
        "",
        " ",
        ".",
        "..",
        r"\\nom",
        "a/b",
        "http://ici",
        "a\nb",
        "a\u{202e}b",
        "a ",
    ] {
        assert!(Multimedia::new(nom).is_none());
    }
    for texte in [
        r#"{"serveur":"alpha","multimedia":"beta","chemin":"/"}"#,
        r#"{"multimedia":"https://nom","chemin":"/"}"#,
        r#"{"multimedia":"beta","chemin":"/a\\b"}"#,
        r#"{"multimedia":"beta","chemin":[47,255]}"#,
    ] {
        assert!(serde_json::from_str::<LieuDistant>(texte).is_err());
    }
}

#[test]
fn un_chemin_se_nettoie_se_joint_et_remonte() {
    let jeux = chemin("//srv///jeux/");
    assert_eq!(jeux.octets(), b"/srv/jeux");
    assert_eq!(jeux.parent(), Some(chemin("/srv")));
    assert_eq!(chemin("/srv").parent(), Some(CheminDistant::racine()));
    assert_eq!(chemin("/").parent(), None);
    assert_eq!(chemin("/").joindre(&nom("srv")), chemin("/srv"));
    assert_eq!(chemin("/srv").joindre(&nom("jeux")), jeux);
    let segments: Vec<_> = jeux.segments().map(|s| s.affiche()).collect();
    assert_eq!(segments, ["srv", "jeux"]);
    assert_eq!(chemin("/").segments().count(), 0);
    assert_eq!(jeux.nom(), Some(nom("jeux")));
    assert_eq!(chemin("/").nom(), None);
    for refuse in ["", "srv", "/srv/../etc", "/.", "/a/./b", "/a\0b"] {
        assert_eq!(CheminDistant::new(refuse), None, "{refuse:?}");
    }
}

#[test]
fn la_casse_compte_octet_par_octet() {
    assert_ne!(chemin("/srv/A"), chemin("/srv/a"));
    // Le même « é », composé et décomposé : deux noms sous Linux.
    assert_ne!(nom("\u{e9}"), nom("e\u{301}"));
    assert_ne!(serveur("alpha", "/x"), telephone("alpha", "/x"));
}

#[test]
fn le_premier_niveau_se_reconnait() {
    for haut in ["/", "/etc", "/sdcard/"] {
        assert!(chemin(haut).est_de_premier_niveau(), "{haut}");
    }
    assert!(!chemin("/srv/jeux").est_de_premier_niveau());
}

#[test]
fn etre_dans_un_dossier_ne_se_juge_pas_au_debut_du_nom() {
    let srv = chemin("/srv");
    assert!(chemin("/srv/a/b").est_dans(&srv) && srv.est_dans(&srv));
    assert!(srv.est_dans(&CheminDistant::racine()));
    assert!(!chemin("/srv2/a").est_dans(&srv));
    assert!(!CheminDistant::racine().est_dans(&srv));
}

#[test]
fn un_nom_impossible_n_en_est_pas_un() {
    for refuse in ["", ".", "..", "a/b", "/", "a\0"] {
        assert_eq!(NomDistant::new(refuse), None, "{refuse:?}");
    }
    for bon in ["...", ".a", "a\nb", "a\\b", " ", "CON", "a:b."] {
        assert!(NomDistant::new(bon).is_some(), "{bon:?}");
    }
}

#[test]
fn un_alias_ne_devient_jamais_une_option_ni_un_motif() {
    let long = "a".repeat(LONGUEUR_D_UN_HOTE + 1);
    for refuse in [
        "",
        "-oProxyCommand=x",
        "*",
        "web*",
        "!a",
        "a?",
        "a b",
        "a;b",
        "$(a)",
        "a/b",
        "moi@a",
        "a\n",
        "a\u{202E}b",
        "[d]",
        "a[1]",
        &long,
    ] {
        assert_eq!(Alias::new(refuse), None, "{refuse:?}");
    }
    for bon in ["alpha", "serveur-2", "a.exemple", "10.0.0.1", "été"] {
        assert_eq!(Alias::new(bon).expect(bon).texte(), bon);
    }
    assert!(Serie::new("adb-essai (2)._adb._tcp").is_some());
    assert!(Serie::new("a\nb").is_none() && Serie::new(" ").is_none());
}

#[test]
fn un_provisoire_se_reconnait_a_son_nom_exact() {
    let provisoire = nom_provisoire(0x1f);
    assert_eq!(provisoire.octets(), b".recif-000000000000001f.partiel");
    assert!(chemin("/srv").joindre(&provisoire).est_provisoire());
    for autre in [
        ".recif-1f.partiel",
        ".recif-000000000000001F.partiel",
        ".recif-000000000000001f.partiel2",
        "recif-000000000000001f.partiel",
    ] {
        assert!(!est_un_nom_provisoire(&nom(autre)), "{autre}");
    }
    assert!(!CheminDistant::racine().est_provisoire());
}

#[test]
fn l_adresse_nomme_le_serveur_pas_le_telephone() {
    assert_eq!(serveur("alpha", "/srv/x").affiche(), "alpha:/srv/x");
    assert_eq!(telephone("ABC123", "/sdcard/x").affiche(), "/sdcard/x");
}

#[test]
fn debug_ne_dit_ni_hote_ni_chemin() {
    let ici = serveur("alpha-secret", "/dossier-secret/sous-secret");
    let la = telephone("SERIE-SECRET", "/secret");
    let fichier = nom("fichier-secret");
    let original = Original {
        chemin: ici.chemin.clone(),
        taille: 3,
        modifie: None,
    };
    let rapporte = Rapporte {
        original: original.clone(),
        copie: r"C:\secret\a".into(),
    };
    let entree = EntreeDistante {
        nom: fichier.clone(),
        etat: Etat::default(),
        cible: None,
    };
    let demandes = [
        DemandeDistante::Rapporter {
            de: ici.clone(),
            noms: vec![fichier.clone()],
            dossier: r"C:\secret".into(),
            si_pris: SiPris::default(),
            cites: Vec::new(),
            liste_incomplete: false,
            pour_deplacer: false,
        },
        DemandeDistante::Envoyer {
            sources: vec![r"C:\secret\a".into()],
            vers: la.clone(),
            si_pris: SiPris::Remplacer,
            cites: Vec::new(),
            attendus: vec![original.clone()],
            recreer: false,
            nuage_accepte: false,
        },
        DemandeDistante::Creer {
            dans: ici.clone(),
            nom: fichier.clone(),
            dossier: true,
        },
        DemandeDistante::Renommer {
            dans: ici.clone(),
            nom: fichier.clone(),
            nouveau: nom("autre-secret"),
        },
        DemandeDistante::Deplacer {
            de: ici.clone(),
            noms: vec![fichier.clone()],
            vers: la.chemin.clone(),
        },
        DemandeDistante::Supprimer {
            de: ici.clone(),
            noms: vec![fichier.clone()],
            quoi: AEffacer::Originaux {
                fichiers: vec![rapporte.clone()],
                dossiers: vec![ici.chemin.clone()],
            },
        },
    ];
    let bilan = BilanDistant {
        originaux: vec![rapporte],
        dossiers: vec![ici.chemin.clone()],
        venus: vec![Venu {
            de: ici.clone(),
            copie: r"C:\secret".into(),
        }],
        entames: vec![ici.clone()],
        changes_ailleurs: vec![ici.clone()],
        vus: vec![original.clone()],
        restes: vec![ici.clone()],
        crees: vec![la.clone()],
        ..BilanDistant::default()
    };
    let faite = crate::annulation::Faite::RenommageDistant {
        paires: vec![(ici.clone(), la.clone())],
    };
    let montre = entree.clone().en_liste(|_| Default::default());
    let lieu = crate::historique::Lieu {
        choix: vec![montre.nom.clone()],
        recherche: Some(crate::requete::Recherche {
            texte: "secret".into(),
            ..Default::default()
        }),
        ..crate::historique::Lieu::ailleurs(ici.clone())
    };
    let depart = Ailleurs::Depart(la.hote.clone());
    let docker = Ailleurs::Docker(Alias::new("secret").unwrap());
    let liste = [montre];
    let mut choix = crate::selection::Selection::new();
    choix.choisir_ces(&liste, &[0]);
    let sujet = crate::apercu::sujet_de(std::path::Path::new(""), &liste, &choix);
    let dit = format!(
        "{ici:?} {la:?} {fichier:?} {:?} {original:?} {entree:?} {demandes:?} {bilan:?} {faite:?} {:?} {lieu:?} {depart:?} {docker:?} {liste:?} {sujet:?}",
        ici.chemin,
        crate::annulation::inverse(&faite),
    );
    assert!(!dit.to_lowercase().contains("secret"), "{dit}");
    let refus = serde_json::from_str::<LieuDistant>(r#"{"serveur":"-secret","chemin":"/secret"}"#);
    assert!(!refus.unwrap_err().to_string().contains("secret"));
}

#[test]
fn un_lieu_s_ecrit_et_se_relit() {
    let octets = LieuDistant {
        chemin: CheminDistant::new(b"/srv/\xff").unwrap(),
        ..serveur("alpha", "/")
    };
    for (lieu, attendu) in [
        (
            serveur("alpha", "/srv/été"),
            r#"{"serveur":"alpha","chemin":"/srv/été"}"#,
        ),
        (
            telephone("S 1", "/sdcard"),
            r#"{"telephone":"S 1","chemin":"/sdcard"}"#,
        ),
        (
            octets,
            r#"{"serveur":"alpha","chemin":[47,115,114,118,47,255]}"#,
        ),
    ] {
        let texte = serde_json::to_string(&lieu).unwrap();
        assert_eq!(texte, attendu);
        assert!(serde_json::from_str::<LieuDistant>(&texte).unwrap() == lieu);
    }
    for refuse in [
        r#"{"serveur":"-o","chemin":"/"}"#,
        r#"{"serveur":"alpha","chemin":"srv"}"#,
        r#"{"serveur":"alpha","telephone":"S","chemin":"/"}"#,
        r#"{"chemin":"/"}"#,
        r#"{"serveur":"alpha","chemin":"/a/../b"}"#,
    ] {
        assert!(
            serde_json::from_str::<LieuDistant>(refuse).is_err(),
            "{refuse}"
        );
    }
}

/// Une liste coupe un nom au dernier `\` : celui d'un nom distant n'en est plus un.
#[test]
fn une_barre_inverse_ne_coupe_pas_le_nom() {
    let ecrit = noms::en_liste(&nom(r"a\b"));
    assert_eq!(nom_seul(&ecrit), ecrit);
    assert_eq!(noms::lisible(ecrit.to_str().unwrap()), r"a\b");
    assert_eq!(noms::en_liste(&nom("été 🐚")), "été 🐚");
    assert_eq!(
        noms::lisible(noms::en_liste(&nom(b"a\xff")).to_str().unwrap()),
        "a\u{FFFD}"
    );
}

#[test]
fn une_saisie_garde_ce_qu_elle_n_a_pas_change() {
    let avant = nom(b"a\\\xff.txt");
    let champ = noms::en_liste(&avant).into_string().unwrap();
    assert_eq!(noms::depuis_la_saisie(&champ), Some(avant));
    let change = champ.replace(".txt", r"\.md");
    assert_eq!(noms::depuis_la_saisie(&change), Some(nom(b"a\\\xff\\.md")));
    assert_eq!(noms::depuis_la_saisie("a/b"), None);
    // Un texte qu'aucun nom ne donne ne vient pas d'une liste.
    assert_eq!(noms::depuis_la_liste(r"a\b".as_ref()), None);
    assert_eq!(noms::depuis_la_liste("\u{F041}".as_ref()), None);
}

#[test]
fn chaque_panne_a_sa_phrase() {
    let phrases: std::collections::HashSet<_> = Panne::TOUTES.iter().map(|p| p.phrase()).collect();
    assert_eq!(phrases.len(), Panne::TOUTES.len());
    assert!(phrases.iter().all(|phrase| phrase.ends_with('.')));
}

#[test]
fn une_entree_de_liste_dit_ce_qu_on_sait() {
    let entree = |octets: &str, genre, cible| EntreeDistante {
        nom: nom(octets),
        etat: Etat {
            genre,
            taille: 4096,
            modifie: Some(2),
            ..Etat::default()
        },
        cible,
    };
    let date = |ms| crate::entree::DateLocale {
        annee: u16::try_from(ms).unwrap(),
        ..Default::default()
    };
    let fichier = entree("a.txt", Genre::Fichier, None).en_liste(date);
    assert_eq!(
        (fichier.taille, fichier.modifie_ms, fichier.modifie.annee),
        (4096, 2000, 2000)
    );
    assert!(!fichier.est_dossier && fichier.ailleurs.is_some());
    let dossier = entree(".git", Genre::Dossier, None).en_liste(date);
    assert!(dossier.est_dossier && crate::entree::attr::est_cache(dossier.attributs));
    assert_eq!(
        dossier.taille_connue(),
        None,
        "4 096 est la taille du dossier, pas de son contenu"
    );
    assert!(
        entree("l", Genre::Lien, Some(Genre::Dossier))
            .en_liste(date)
            .est_dossier
    );
    assert!(!entree("l", Genre::Lien, None).en_liste(date).est_dossier);
}

/// Un nom qui se lirait autrement, tiendrait sur deux lignes ou cacherait un signe se voit partout, comme celui d'une
/// archive ; il reste exact pour agir.
#[test]
fn un_nom_hostile_se_montre_sans_tromper() {
    let r = '\u{FFFD}';
    for (hostile, montre) in [
        ("facture\u{202E}fdp.exe", format!("facture{r}fdp.exe")),
        ("a\nb\u{7}", format!("a{r}b{r}")),
        ("a\u{200B}", format!("a{r}")),
        ("\u{1F468}\u{200D}.txt", format!("\u{1F468}{r}.txt")),
        (
            "\u{1F468}\u{200D}\u{1F469}.txt",
            "\u{1F468}\u{200D}\u{1F469}.txt".into(),
        ),
    ] {
        let nom = nom(hostile);
        let lieu = serveur("alpha", "/srv").joindre(&nom);
        assert_eq!(nom.affiche(), montre);
        assert_eq!(lieu.chemin.affiche(), format!("/srv/{montre}"));
        assert_eq!(lieu.affiche(), format!("alpha:/srv/{montre}"));
        let ecrit = noms::en_liste(&nom);
        assert_eq!(noms::depuis_la_liste(&ecrit), Some(nom.clone()));
        let entree = EntreeDistante {
            nom,
            etat: Etat::default(),
            cible: None,
        }
        .en_liste(|_| Default::default());
        assert_eq!(entree.nom_affiche(), montre);
    }
}

#[test]
fn un_chemin_se_copie_exact_ou_pas_du_tout() {
    let copie = |octets: &[u8]| {
        LieuDistant {
            chemin: CheminDistant::new(octets).unwrap(),
            ..serveur("alpha", "/")
        }
        .a_copier()
    };
    let exact = "/srv/a\u{202E}b\\c";
    assert_eq!(copie(exact.as_bytes()), Some(format!("alpha:{exact}")));
    assert_eq!(copie(b"/srv/a\nrm -r x"), None);
    assert_eq!(copie(b"/srv/\xff"), None);
}

/// « d:/srv » serait un chemin de Windows, et « a:b:/srv » se lirait de deux façons.
#[test]
fn un_alias_ne_se_lit_pas_comme_un_disque() {
    for (alias, attendu) in [("d", "[d]:/srv"), ("a:b", "[a:b]:/srv"), ("é", "é:/srv")] {
        let lieu = serveur(alias, "/srv");
        assert_eq!(lieu.affiche(), attendu);
        assert_eq!(lieu.a_copier().as_deref(), Some(attendu));
    }
}

/// Un nom de ce PC part tel quel : ses caractères réservés ne sont pas ceux d'une liste.
#[test]
fn un_nom_du_pc_garde_ses_caracteres() {
    let du_pc = "a\u{F041}.txt";
    let nom = noms::d_un_nom_du_pc(du_pc.as_ref()).unwrap();
    assert_eq!(nom.octets(), du_pc.as_bytes());
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let casse = std::ffi::OsString::from_wide(&[0x61, 0xD800]);
        assert_eq!(noms::d_un_nom_du_pc(&casse), None);
    }
}

/// Un hôte qui ment mentira encore ; un hôte coupé ou muet, peut-être pas.
#[test]
fn seule_une_coupure_se_retente() {
    let retentees: Vec<_> = (Panne::TOUTES.iter().copied())
        .filter(|panne| panne.se_retente())
        .collect();
    assert_eq!(retentees, [Panne::Coupee, Panne::Muet]);
    assert!(retentees.iter().all(|panne| panne.ferme_la_session()));
    // Refaire un geste qui est peut-être fait le ferait deux fois.
    assert!(Panne::Incertaine.ferme_la_session() && !Panne::Incertaine.se_retente());
}

#[test]
fn un_fichier_renvoye_se_reconnait_a_son_nouvel_etat() {
    let etat = |taille, modifie| Etat {
        taille,
        modifie: Some(modifie),
        ..Etat::default()
    };
    let (lu, renvoye) = (etat(3, 10), etat(5, 20));
    let vu = Original::de(chemin("/srv/f"), &renvoye);
    assert!(vu.est_encore(&renvoye) && !vu.est_encore(&lu));
}
