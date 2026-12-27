use super::*;

mod regles;

fn lue(texte: &str) -> Touche {
    Touche::lire(texte).unwrap_or_else(|| panic!("{texte}"))
}

fn ecrits(paires: &[(&str, &str)]) -> Raccourcis {
    let paires = paires.iter().map(|(c, t)| ((*c).into(), (*t).into()));
    Raccourcis::de(&paires.collect())
}

#[test]
fn aucune_touche_d_origine_ne_sert_deux_fois() {
    let origine = Raccourcis::default();
    assert_eq!(origine.fausses(), []);
    let mut vues = Vec::new();
    for commande in Commande::TOUTES {
        let touches: Vec<_> = commande.d_origine().collect();
        assert_eq!(touches.len(), commande.origines().len(), "{commande:?}");
        for (touche, ecrite) in touches.iter().zip(commande.origines()) {
            assert_eq!(touche.texte(), *ecrite);
            assert_eq!(Raccourcis::permise(*touche), Ok(()), "{ecrite}");
            assert!(!vues.contains(touche), "{ecrite}");
            vues.push(*touche);
        }
    }
}

#[test]
fn les_cles_et_les_noms_ne_servent_qu_une_fois() {
    for dit in [Commande::cle, Commande::nom] {
        let mut tous = Commande::TOUTES.map(dit);
        tous.sort_unstable();
        assert!(tous.windows(2).all(|deux| deux[0] != deux[1]), "{tous:?}");
    }
}

#[test]
fn le_fichier_ne_change_que_ce_qu_il_dit() {
    let r = ecrits(&[("copier_en_face", "Ctrl+Maj+D"), ("fermer_onglet", "")]);
    assert_eq!(r.texte(Commande::CopierEnFace).unwrap(), "Ctrl+Maj+D");
    assert_eq!(r.commande(lue("F7"), Portee::Liste), None);
    assert_eq!(r.texte(Commande::FermerOnglet), None);
    for touche in ["Ctrl+W", "Ctrl+Maj+W"] {
        assert_eq!(r.commande(lue(touche), Portee::Liste), None);
    }
    assert_eq!(r.texte(Commande::DeplacerEnFace).unwrap(), "F8");
    assert_eq!(r.fausses(), []);
}

/// R2822.
#[test]
fn changee_une_commande_n_a_plus_qu_une_touche() {
    let touches = |r: &Raccourcis| r.touches(Commande::Rechercher).count();
    assert_eq!(touches(&Raccourcis::default()), 3);
    let r = ecrits(&[("rechercher", "Ctrl+E")]);
    assert_eq!(touches(&r), 1);
    assert_eq!(r.commande(lue("F3"), Portee::Liste), None);
}

#[test]
fn une_touche_fausse_dans_le_fichier_rend_l_origine() {
    for fausse in [
        "Ctrl+",
        "Hyper+K",
        "k",
        "Ctrl+Alt+K",
        "Alt+F4",
        "Échap",
        "Ctrl+C",
        "F25",
    ] {
        let r = ecrits(&[("copier_en_face", fausse), ("nouvel_onglet", "Ctrl+E")]);
        assert_eq!(r.texte(Commande::CopierEnFace).unwrap(), "F7", "{fausse}");
        let [(Commande::CopierEnFace, faute)] = r.fausses() else {
            panic!("{fausse}");
        };
        let illisible = matches!(fausse, "Ctrl+" | "Hyper+K" | "F25");
        assert_eq!(
            *faute == Faute::Illisible,
            illisible,
            "{fausse} : {faute:?}"
        );
        assert_eq!(r.texte(Commande::NouvelOnglet).unwrap(), "Ctrl+E");
    }
    // Une clé d'un autre Récif, ou mal écrite.
    assert_eq!(ecrits(&[("danser", "F7")]), Raccourcis::default());
    let ecrits = [("danser", "F7"), ("copier_enface", "F6"), ("renommer", "")];
    let ecrits = ecrits.map(|(c, t)| (c.to_owned(), t.to_owned()));
    assert_eq!(Raccourcis::inconnues(&ecrits.into()), 2);
}

/// Prendre une touche d'origine n'accuse pas la commande qui la perd.
#[test]
fn une_commande_jamais_ecrite_n_est_pas_fausse() {
    let r = ecrits(&[("copier_en_face", "F2"), ("nouvel_onglet", "F3")]);
    assert_eq!(r.fausses(), []);
    assert_eq!(r.texte(Commande::Renommer), None);
    assert_eq!(r.texte(Commande::Rechercher).unwrap(), "Ctrl+F");
}

#[test]
fn ce_que_le_clavier_n_ecrit_pas_rend_l_origine_et_dit_pourquoi() {
    let ecrits = [("renommer", "Ctrl+É"), ("supprimer", "Ctrl+E")];
    let ecrits = ecrits.map(|(c, t)| (c.to_owned(), t.to_owned())).into();
    let sans_accent = |t: Touche| match t.code {
        Code::Lettre('é') => Vec::new(),
        _ => vec![t],
    };
    let r = Raccourcis::sur_un_clavier(&ecrits, sans_accent);
    assert_eq!(r.texte(Commande::Renommer).unwrap(), "F2");
    assert_eq!(r.texte(Commande::Supprimer).unwrap(), "Ctrl+E");
    let pourquoi = Faute::Refusee(Refus::PasSurCeClavier);
    assert_eq!(r.fausses(), [(Commande::Renommer, pourquoi)]);
}

/// En QWERTY, Maj fait de la virgule un autre signe : la variante reste celle de la touche écrite, et ne se montre pas en plus.
#[test]
fn une_variante_que_le_clavier_nomme_autrement_ne_se_montre_pas() {
    let ecrits = [("reglages", "Ctrl+virgule, Ctrl+Maj+virgule, F9")];
    let ecrits = ecrits.map(|(c, t)| (c.to_owned(), t.to_owned())).into();
    let qwerty = |t: Touche| match t.code {
        Code::Signe(',') if t.maj => vec![Touche {
            code: Code::Signe('<'),
            ..t
        }],
        _ => vec![t],
    };
    let r = Raccourcis::sur_un_clavier(&ecrits, qwerty);
    assert_eq!(r.textes(Commande::Reglages), ["Ctrl+virgule", "F9"]);
}

#[test]
fn deux_commandes_sur_la_meme_touche_la_premiere_la_garde() {
    let r = ecrits(&[("copier_en_face", "Ctrl+E"), ("deplacer_en_face", "Ctrl+E")]);
    assert_eq!(r.texte(Commande::CopierEnFace).unwrap(), "Ctrl+E");
    assert_eq!(r.texte(Commande::DeplacerEnFace), None);
    let a_l_autre = Faute::DejaA(Commande::CopierEnFace);
    assert_eq!(r.fausses(), [(Commande::DeplacerEnFace, a_l_autre)]);
    // Contre une touche d'origine, de même.
    let r = ecrits(&[("copier_en_face", "Ctrl+T")]);
    assert_eq!(r.texte(Commande::CopierEnFace), None);
    assert_eq!(
        r.commande(lue("Ctrl+T"), Portee::Liste),
        Some(Commande::NouvelOnglet)
    );
    let a_l_autre = Faute::DejaA(Commande::NouvelOnglet);
    assert_eq!(r.fausses(), [(Commande::CopierEnFace, a_l_autre)]);
}

#[test]
fn hors_de_la_liste_ses_commandes_se_taisent() {
    let r = Raccourcis::default();
    for commande in Commande::TOUTES {
        for touche in commande.d_origine() {
            assert_eq!(r.commande(touche, Portee::Liste), Some(commande));
            let partout = (commande.portee() == Portee::Partout).then_some(commande);
            assert_eq!(r.commande(touche, Portee::Partout), partout, "{commande:?}");
        }
    }
}

#[test]
fn un_champ_garde_les_touches_qui_editent_son_texte() {
    for touche in ["Suppr", "Maj+Suppr", "Ctrl+Suppr", "Ctrl+Y"] {
        let r = ecrits(&[
            ("rechercher", touche),
            ("supprimer", "F6"),
            ("supprimer_definitivement", ""),
        ]);
        assert_eq!(
            r.commande(lue(touche), Portee::Liste),
            Some(Commande::Rechercher)
        );
        assert_eq!(r.commande(lue(touche), Portee::Partout), None, "{touche}");
    }
}

#[test]
fn une_touche_deja_prise_se_dit() {
    let r = Raccourcis::default();
    let pour = Commande::NouvelOnglet;
    assert_eq!(r.prise_par(lue("F7"), pour), Some(Commande::CopierEnFace));
    assert_eq!(r.prise_par(lue("Ctrl+T"), pour), None);
    assert_eq!(r.prise_par(lue("Ctrl+E"), pour), None);
}

#[test]
fn ce_qui_ne_se_permet_pas_et_pourquoi() {
    use Refus::{AltGr, DeWindows, Fixe, SansCtrlNiAlt};
    for (refus, touches) in [
        (
            Fixe,
            &[
                "←",
                "Alt+↑",
                "Ctrl+→",
                "Entrée",
                "Ctrl+Entrée",
                "Échap",
                "Tab",
                "Ctrl+Tab",
                "Espace",
                "Retour arrière",
                "Origine",
                "Ctrl+Fin",
                "Page préc.",
                "Maj+Page suiv.",
                "Menu",
                "Ctrl+C",
                "Ctrl+X",
                "Ctrl+V",
                "Ctrl+A",
                "Ctrl+Z",
            ][..],
        ),
        (SansCtrlNiAlt, &["k", "Maj+K", "5", "é", "?", "Maj+virgule"]),
        (AltGr, &["Ctrl+Alt+K", "Ctrl+Alt+Maj+F6", "Ctrl+Alt+Suppr"]),
        (
            DeWindows,
            &["Alt+F4", "Alt+Maj+F4", "Alt+Espace", "Maj+F10"],
        ),
    ] {
        for touche in touches {
            assert_eq!(Raccourcis::permise(lue(touche)), Err(refus), "{touche}");
        }
    }
    for touche in [
        "F1",
        "Maj+F6",
        "Suppr",
        "Inser",
        "Ctrl+Maj+Z",
        "Alt+K",
        "Ctrl+5",
        "Ctrl+Page préc.",
        "Alt+Page suiv.",
    ] {
        assert_eq!(Raccourcis::permise(lue(touche)), Ok(()), "{touche}");
    }
}

#[test]
fn une_touche_ecrite_a_la_main_se_lit() {
    for (ecrite, attendue) in [
        (" ctrl + maj + t ", "Ctrl+Maj+T"),
        ("Maj+Ctrl+t", "Ctrl+Maj+T"),
        ("CTRL+PAGE PREC", "Ctrl+Page préc."),
        ("ctrl+,", "Ctrl+virgule"),
        ("Ctrl++", "Ctrl+plus"),
        ("ctrl+é", "Ctrl+É"),
        ("f05", "F5"),
    ] {
        let lue = Touche::lire(ecrite).map(|t| t.texte());
        assert_eq!(lue.as_deref(), Some(attendue), "{ecrite}");
    }
    for fausse in [
        "",
        "+",
        "Ctrl",
        "Ctrl+Ctrl+T",
        "Win+E",
        "Ctrl+TT",
        "F0",
        "F",
        "Ctrl+F+5",
    ] {
        let lue = Touche::lire(fausse);
        // « + » et « F » seuls sont un signe et une lettre.
        assert_eq!(lue.is_some(), matches!(fausse, "+" | "F"), "{fausse}");
    }
}

/// Plusieurs touches s'écrivent à la suite ; une seule, comme avant, reste seule.
#[test]
fn une_commande_ecrite_peut_avoir_plusieurs_touches() {
    let toutes = |ecrite: &str| -> Vec<String> {
        let r = ecrits(&[("rechercher", ecrite)]);
        assert_eq!(r.fausses(), [], "{ecrite}");
        r.touches(Commande::Rechercher).map(|t| t.texte()).collect()
    };
    assert_eq!(toutes("Ctrl+E"), ["Ctrl+E"]);
    assert_eq!(toutes("Ctrl+E, F3,maj+f3"), ["Ctrl+E", "F3", "Maj+F3"]);
    // La virgule est aussi une touche.
    assert_eq!(toutes("F3, Alt+,"), ["F3", "Alt+virgule"]);
    assert_eq!(toutes("Alt+,, F3"), ["Alt+virgule", "F3"]);
    // Le plus aussi.
    assert_eq!(toutes("Ctrl++, F3"), ["Ctrl+plus", "F3"]);
    assert_eq!(
        toutes("Ctrl + + , Alt + , , F3"),
        ["Ctrl+plus", "Alt+virgule", "F3"]
    );
    for fausse in [
        "Ctrl+E, F25",
        "Ctrl+E,",
        ", F3",
        "Ctrl+E, Échap",
        "Ctrl++,",
        "Ctrl+, F3",
    ] {
        let r = ecrits(&[("rechercher", fausse)]);
        assert_eq!(r.fausses().len(), 1, "{fausse}");
        assert_eq!(r.texte(Commande::Rechercher).unwrap(), "Ctrl+F");
    }
}
