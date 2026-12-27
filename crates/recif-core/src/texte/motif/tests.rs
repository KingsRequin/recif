use super::*;

/// `texte` cherché parmi des noms du dossier montré : le chemin d'un élément y est son nom.
fn trouve(texte: &str, nom: &str) -> bool {
    Motif::new(texte).trouve_dans(nom, nom)
}

#[test]
fn un_mot_sans_casse_ni_accents() {
    assert!(trouve("TÉLÉCH", "Téléchargements"));
    assert!(trouve("telech", "Téléchargements"));
    assert!(trouve("RENARD", "PetitRenard-Logo"));
    assert!(trouve("coeur", "Cœur.png"));
    assert!(trouve("cœur", "coeur.png"));
    assert!(!trouve("abd", "abc"));
    // « é » écrit en deux caractères, comme sur un Mac, d'un côté ou de l'autre.
    assert!(trouve("été", "photos d'e\u{301}te\u{301}.jpg"));
    assert!(trouve("e\u{301}te\u{301}", "Été 2026"));
}

#[test]
fn un_motif_sans_mot_trouve_tout() {
    for texte in ["", "  ", "\"", " \" \" ", "\u{301}", "\0"] {
        let motif = Motif::new(texte);
        assert!(motif.est_vide(), "{texte:?}");
        assert!(motif.trouve_dans("tout", "tout"), "{texte:?}");
    }
    assert!(!Motif::new("a").est_vide());
    assert!(!Motif::new("*").est_vide());
}

#[test]
fn tous_les_mots_dans_n_importe_quel_ordre() {
    assert!(trouve("rapport 2026", "2026 rapport.pdf"));
    assert!(trouve("  pdf   RAPPORT ", "Rapport.pdf"));
    assert!(!trouve("rapport 2025", "2026 rapport.pdf"));
    // Les guillemets, qu'aucun nom ne contient, sont retirés.
    assert!(trouve("\"rapport 2026\"", "2026 rapport.pdf"));
    assert!(trouve("rap\"port", "rapport.pdf"));
}

#[test]
fn les_jokers_valent_pour_le_nom_entier() {
    assert!(trouve("*.PNG", "été.png"));
    assert!(!trouve("*.png", "x.png.bak"));
    assert!(trouve("rapport*", "Rapport 3.pdf"));
    assert!(!trouve("rapport*", "mon rapport.pdf"));
    assert!(trouve("r?pport*", "rapport.pdf"));
    assert!(!trouve("r?pport", "rpport"));
    assert!(trouve("*a*b*", "xaxbx"));
    assert!(trouve("*ab", "aab"));
    assert!(trouve("*", "n'importe quoi"));
    assert!(trouve("?", "é"));
    assert!(!trouve("?", "ab"));
    // Un joker ne change rien aux autres mots.
    assert!(trouve("*.pdf port", "rapport.pdf"));
}

#[test]
fn tout_autre_signe_est_litteral() {
    for signe in "!|<>()[]{};&#:%$.,'^+-=~@/".chars() {
        assert!(trouve(&format!("a{signe}b"), &format!("xa{signe}bx")));
        assert!(!trouve(&format!("a{signe}b"), "ab"), "{signe}");
    }
}

#[test]
fn un_mot_a_barre_se_compare_au_chemin() {
    let motif = Motif::new(r"photos\ete");
    assert!(motif.trouve_dans("plage.jpg", r"D:\Photos\Été\plage.jpg"));
    assert!(motif.trouve_dans("Été 2026", r"Mes photos\Été 2026"));
    assert!(!motif.trouve_dans("plage.jpg", r"photos\hiver\plage.jpg"));
    // Avec un joker, la fin du mot est celle du chemin ; son début est libre.
    let motif = Motif::new(r"photos\*.jpg");
    assert!(motif.trouve_dans("plage.jpg", r"D:\Photos\Été\plage.jpg"));
    assert!(!motif.trouve_dans("a.jpg.bak", r"D:\Photos\a.jpg.bak"));
    // Un mot sans « \ » ne regarde jamais le chemin.
    assert!(!Motif::new("photos").trouve_dans("plage.jpg", r"photos\plage.jpg"));
    let deux = Motif::new(r"photos\ plage");
    assert!(deux.trouve_dans("plage.jpg", r"photos\plage.jpg"));
    assert!(!deux.trouve_dans("foret.jpg", r"photos\foret.jpg"));
}

mod regles {
    use super::*;

    use essais_par_regles::prelude::*;

    /// Le modèle : essayer chaque longueur que `*` peut prendre.
    fn modele(motif: &[char], texte: &[char]) -> bool {
        match motif.split_first() {
            None => texte.is_empty(),
            Some(('*', suite)) => (0..=texte.len()).any(|n| modele(suite, &texte[n..])),
            Some((m, suite)) => texte
                .split_first()
                .is_some_and(|(t, reste)| (*m == '?' || m == t) && modele(suite, reste)),
        }
    }

    fn mot_trouve(mot: &str, nom: &str, chemin: &str) -> bool {
        let a_barre = mot.contains('\\');
        let sujet: Vec<char> = replie(if a_barre { chemin } else { nom }).chars().collect();
        let mot = replie(mot);
        let motif = match (mot.contains(['*', '?']), a_barre) {
            (true, false) => mot,
            (true, true) => format!("*{mot}"),
            (false, _) => format!("*{mot}*"),
        };
        modele(&motif.chars().collect::<Vec<_>>(), &sujet)
    }

    proptest! {
        #![proptest_config(reglages(4096))]

        #[test]
        fn le_motif_suit_le_modele(
            mots in vec("[abé*?.\\\\œ]{1,5}", 0..3),
            dossier in "([abéœ.]{1,3}\\\\){0,2}",
            nom in "[abéœ.]{1,6}",
        ) {
            let chemin = format!("{dossier}{nom}");
            let attendu = mots.iter().all(|mot| mot_trouve(mot, &nom, &chemin));
            prop_assert_eq!(Motif::new(&mots.join(" ")).trouve_dans(&nom, &chemin), attendu);
        }
    }
}
