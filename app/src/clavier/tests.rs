use recif_core::grille::Forme;

use super::*;

mod ecrire;

/// Les touches des chiffres en AZERTY : sans Maj, avec Maj.
const AZERTY: [&str; 2] = ["à&é\"'(-è_ç", "0123456789"];
/// Et en QWERTY américain.
const QWERTY: [&str; 2] = ["0123456789", ")!@#$%^&*("];

/// La touche qui écrit ce signe dans cette disposition, comme `recif_sys::clavier::touche_du_signe`.
/// Les autres signes sont ailleurs (0xBD), et une capitale accentuée sur aucune touche.
fn sur(disposition: [&str; 2]) -> impl Fn(char) -> Option<u8> {
    move |signe| {
        let rang = |rangee: &str| rangee.chars().position(|c| c == signe);
        let chiffre = disposition.into_iter().find_map(rang);
        match chiffre {
            Some(rang) => Some(b'0' + rang as u8),
            None => signe.is_ascii().then_some(0xBD),
        }
    }
}

/// [`super::touche`], les raccourcis d'origine, en AZERTY.
fn touche(texte: &str, ctrl: bool, maj: bool, alt: bool, dans_un_champ: bool) -> Option<Touche> {
    touche_en(AZERTY, texte, [ctrl, maj, alt], dans_un_champ)
}

fn touche_en(
    disposition: [&str; 2],
    texte: &str,
    [ctrl, maj, alt]: [bool; 3],
    dans_un_champ: bool,
) -> Option<Touche> {
    let frappe = Frappe {
        texte,
        ctrl,
        maj,
        alt,
    };
    super::touche(
        frappe,
        dans_un_champ,
        &Raccourcis::default(),
        sur(disposition),
    )
}

fn texte(k: Key) -> String {
    char::from(k).to_string()
}

fn liste(n: usize) -> Vec<Entree> {
    (0..n)
        .map(|i| Entree {
            nom: format!("f{i:03}").into(),
            ..Entree::default()
        })
        .collect()
}

/// Vingt lignes des Détails.
const VUE: f32 = 600.0;

fn lignes(n: usize) -> Grille {
    Grille::nouvelle(Forme::details(784.0), n, &[])
}

#[test]
fn touches_prises_par_la_liste() {
    let t = |k: Key, ctrl, maj| touche(&texte(k), ctrl, maj, false, false);
    assert_eq!(
        t(Key::DownArrow, false, true),
        Some(Touche::Fleche {
            sens: Sens::Bas,
            maj: true
        })
    );
    assert_eq!(
        t(Key::PageUp, false, false),
        Some(Touche::Page {
            vers_le_bas: false,
            maj: false
        })
    );
    assert_eq!(t(Key::End, false, true), Some(Touche::Fin { maj: true }));
    assert_eq!(t(Key::Return, false, false), Some(Touche::Ouvrir));
    assert_eq!(t(Key::F5, false, false), Some(Touche::Actualiser));
    assert_eq!(touche("a", true, false, false, false), Some(Touche::Tout));
    assert_eq!(touche("A", true, false, false, false), Some(Touche::Tout));
}

#[test]
fn touches_laissees_aux_autres_raccourcis() {
    // Ctrl+Page change d'onglet, Alt+flèches navigue, Retour arrière recule.
    assert_eq!(
        touche(&texte(Key::PageDown), true, false, false, false),
        None
    );
    assert_eq!(
        touche(&texte(Key::UpArrow), false, false, true, false),
        None
    );
    assert_eq!(
        touche(&texte(Key::Backspace), false, false, false, false),
        None
    );
    assert_eq!(touche("", false, false, false, false), None);
    assert_eq!(touche("ab", true, false, false, false), None);
}

#[test]
fn un_champ_qui_a_le_focus_garde_les_touches_de_la_liste() {
    // La saisie du chemin ou la recherche a le focus : Page préc./suiv. et les flèches qu'il
    // laisse passer ne déplacent pas la sélection de la liste en dessous. F5 actualise.
    let t = |k: Key, ctrl, maj| touche(&texte(k), ctrl, maj, false, true);
    for k in [
        Key::PageUp,
        Key::PageDown,
        Key::UpArrow,
        Key::DownArrow,
        Key::Home,
        Key::End,
        Key::Return,
    ] {
        assert_eq!(t(k, false, false), None, "{k:?}");
        assert_eq!(t(k, false, true), None, "Maj+{k:?}");
    }
    assert_eq!(touche("a", true, false, false, true), None);
    assert_eq!(t(Key::F5, false, false), Some(Touche::Actualiser));
}

#[test]
fn pendant_un_renommage_les_touches_des_actions_restent_au_champ() {
    // Le champ de renommage a le focus : ce qu'il laisse passer ne lance aucune action sur
    // les fichiers. Ctrl+X, C, V et Z vont au texte ; Suppr efface une lettre ; Entrée
    // valide le nom (le champ la prend avant la fenêtre), sans ouvrir l'élément.
    let champ = |texte: &str, ctrl, maj, alt| touche(texte, ctrl, maj, alt, true);
    for lettre in ["x", "c", "v", "z", "a", "X", "C", "V", "Z"] {
        assert_eq!(champ(lettre, true, false, false), None, "Ctrl+{lettre}");
    }
    assert_eq!(champ("N", true, true, false), None, "Ctrl+Maj+N");
    assert_eq!(champ("C", true, true, false), None, "Ctrl+Maj+C");
    for k in [Key::Delete, Key::F2, Key::Return, Key::Menu] {
        assert_eq!(champ(&texte(k), false, false, false), None, "{k:?}");
        assert_eq!(champ(&texte(k), false, true, false), None, "Maj+{k:?}");
    }
    assert_eq!(
        champ(&texte(Key::Return), false, false, true),
        None,
        "Alt+Entrée"
    );
    assert_eq!(champ(&texte(Key::F10), false, true, false), None);
}

#[test]
fn touches_des_actions() {
    assert_eq!(
        touche("x", true, false, false, false),
        Some(Touche::Action(Action::Couper))
    );
    assert_eq!(
        touche("\u{7f}", false, true, false, false),
        Some(Touche::Action(Action::SupprimerDefinitivement))
    );
    assert_eq!(
        touche("N", true, true, false, false),
        Some(Touche::Action(Action::NouveauDossier))
    );
    assert_eq!(touche("c", true, false, false, true), None); // dans un champ : au texte
    assert_eq!(
        touche("\u{F735}", false, false, false, false),
        Some(Touche::MenuContextuel)
    ); // Key.Menu
    assert_eq!(
        touche("\n", false, false, true, false),
        Some(Touche::Action(Action::Proprietes))
    ); // Alt+Entrée
    assert_eq!(
        touche("\n", true, false, false, false),
        Some(Touche::Action(Action::OuvrirEmplacement))
    ); // Ctrl+Entrée
    assert_eq!(touche("x", false, false, true, false), None); // Alt reste à Windows
}

#[test]
fn chaque_raccourci_des_actions() {
    let action = |texte: &str, ctrl, maj| touche(texte, ctrl, maj, false, false);
    let attendus = [
        ("x", true, false, Action::Couper),
        ("X", true, false, Action::Couper),
        ("c", true, false, Action::Copier),
        ("v", true, false, Action::Coller),
        ("z", true, false, Action::Annuler),
        ("Z", true, false, Action::Annuler),
        ("\u{7f}", false, false, Action::Supprimer),
        ("n", true, true, Action::NouveauDossier),
        ("C", true, true, Action::CopierChemin),
        ("c", true, true, Action::CopierChemin),
    ];
    for (texte, ctrl, maj, attendue) in attendus {
        assert_eq!(
            action(texte, ctrl, maj),
            Some(Touche::Action(attendue)),
            "{texte:?} ctrl {ctrl} maj {maj}"
        );
    }
    assert_eq!(
        action(&texte(Key::F2), false, false),
        Some(Touche::Action(Action::Renommer))
    );
    for (touche, attendue) in [
        (Key::F7, Action::CopierEnFace),
        (Key::F8, Action::DeplacerEnFace),
    ] {
        let attendue = Some(Touche::Action(attendue));
        assert_eq!(action(&texte(touche), false, false), attendue);
        assert_eq!(action(&texte(touche), true, false), None);
    }
    assert_eq!(
        action(&texte(Key::F10), false, true),
        Some(Touche::MenuContextuel)
    );
    // Ctrl+Maj+X et Ctrl+Suppr ne font rien.
    for (texte, ctrl, maj) in [("x", true, true), ("\u{7f}", true, false)] {
        assert_eq!(
            action(texte, ctrl, maj),
            None,
            "{texte:?} ctrl {ctrl} maj {maj}"
        );
    }
    // Dans un champ : Suppr, F2 et Ctrl+Z restent au texte ; Alt+Entrée aussi.
    for (texte, ctrl, maj, alt) in [
        ("\u{7f}", false, false, false),
        ("z", true, false, false),
        ("v", true, false, false),
        ("\n", false, false, true),
    ] {
        assert_eq!(touche(texte, ctrl, maj, alt, true), None, "{texte:?}");
    }
    for k in [Key::F2, Key::F7, Key::F8] {
        assert_eq!(touche(&texte(k), false, false, false, true), None);
    }
    // Alt+Entrée seule : ni avec Ctrl ni avec Maj.
    assert_eq!(touche("\n", true, false, true, false), None);
    assert_eq!(touche("\n", false, true, true, false), None);
}

#[test]
fn une_action_ou_le_menu_ne_touchent_pas_a_la_selection() {
    let l = liste(3);
    let mut s = Selection::new();
    choisir(
        Touche::Debut { maj: false },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE,
    );
    for t in [
        Touche::Action(Action::Couper),
        Touche::MenuContextuel,
        Touche::EnGrand,
    ] {
        assert!(!choisir(t, &mut s, &l, &lignes(l.len()), VUE), "{t:?}");
        assert_eq!(s.curseur(&l), Some(0));
        assert_eq!(s.bilan().0, 1);
    }
}

#[test]
fn une_touche_tenue_ne_repete_que_les_deplacements() {
    // Tenir une flèche fait défiler ; tenir Ctrl+V ne colle qu'une fois, tenir Suppr ne
    // relance pas la corbeille sur les mêmes chemins.
    let deplacements = [
        Touche::Fleche {
            sens: Sens::Bas,
            maj: true,
        },
        Touche::Page {
            vers_le_bas: false,
            maj: false,
        },
        Touche::Debut { maj: false },
        Touche::Fin { maj: true },
        Touche::Tout,
    ];
    for t in deplacements {
        assert!(t.se_repete(), "{t:?}");
    }
    let une_fois = [
        Touche::Ouvrir,
        Touche::Actualiser,
        Touche::MenuContextuel,
        Touche::EnGrand,
    ]
    .into_iter()
    .chain(crate::actions::TOUTES.map(Touche::Action));
    for t in une_fois {
        assert!(!t.se_repete(), "{t:?}");
    }
}

#[test]
fn deplacements_et_pages_bornes() {
    let l = liste(50);
    let mut s = Selection::new();
    // Sans curseur, la flèche du bas part du début.
    assert!(choisir(
        Touche::Fleche {
            sens: Sens::Bas,
            maj: false
        },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE
    ));
    assert_eq!(s.curseur(&l), Some(0));
    // Une page de 20 lignes avance de 19 : la dernière ligne vue reste en vue.
    choisir(
        Touche::Page {
            vers_le_bas: true,
            maj: false,
        },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE,
    );
    assert_eq!(s.curseur(&l), Some(19));
    choisir(
        Touche::Fin { maj: false },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE,
    );
    assert_eq!(s.curseur(&l), Some(49));
    choisir(
        Touche::Page {
            vers_le_bas: true,
            maj: false,
        },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE,
    );
    assert_eq!(s.curseur(&l), Some(49));
    // Maj+Origine étend jusqu'en haut.
    choisir(
        Touche::Debut { maj: true },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE,
    );
    assert_eq!(s.curseur(&l), Some(0));
    assert_eq!(s.bilan().0, 50);
    assert!(!choisir(Touche::Ouvrir, &mut s, &l, &lignes(l.len()), VUE));
}

#[test]
fn tout_choisir_puis_une_fleche_revient_a_un_seul() {
    let l = liste(5);
    let mut s = Selection::new();
    choisir(Touche::Tout, &mut s, &l, &lignes(l.len()), VUE);
    assert_eq!(s.bilan().0, 5);
    choisir(
        Touche::Fleche {
            sens: Sens::Haut,
            maj: false,
        },
        &mut s,
        &l,
        &lignes(l.len()),
        VUE,
    );
    assert_eq!(s.bilan().0, 1);
    assert_eq!(s.curseur(&l), Some(3));
}

#[test]
fn espace_ouvre_en_grand_hors_d_un_champ() {
    assert_eq!(
        touche(" ", false, false, false, false),
        Some(Touche::EnGrand)
    );
    assert_eq!(touche(" ", false, false, false, true), None, "au texte");
    for (ctrl, maj, alt) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        assert_eq!(touche(" ", ctrl, maj, alt, false), None);
    }
}

#[test]
fn alt_maj_et_une_fleche_rangent() {
    let fleches = [
        (Key::LeftArrow, Sens::Gauche),
        (Key::RightArrow, Sens::Droite),
        (Key::UpArrow, Sens::Haut),
        (Key::DownArrow, Sens::Bas),
    ];
    for (k, sens) in fleches {
        let t = |ctrl, maj, champ| touche(&texte(k), ctrl, maj, true, champ);
        let ranger = |tenue| Touche::Ranger { sens, tenue };
        assert_eq!(t(false, true, false), Some(ranger(false)));
        assert!(ranger(false).se_repete());
        assert_eq!(ranger(false).repetee(true), ranger(true));
        // Alt+flèche navigue ; un champ garde ses touches.
        assert_eq!(t(false, false, false), None);
        assert_eq!(t(true, true, false), None);
        assert_eq!(t(false, true, true), None);
    }
}

#[test]
fn touches_de_la_vue_en_grand() {
    let t = |texte: &str| touche_en_grand(texte, false, false, false);
    assert_eq!(t(&texte(Key::Escape)), Some(ToucheGrand::Fermer));
    assert_eq!(t(" "), Some(ToucheGrand::Fermer));
    assert_eq!(t(&texte(Key::LeftArrow)), Some(ToucheGrand::Voisin(-1)));
    assert_eq!(t(&texte(Key::RightArrow)), Some(ToucheGrand::Voisin(1)));
    assert_eq!(t(&texte(Key::Return)), Some(ToucheGrand::Ouvrir));
    for autre in ["a", "", "ab", &texte(Key::UpArrow), &texte(Key::Delete)] {
        assert_eq!(t(autre), None, "{autre:?}");
    }
    // Ctrl+C copie le fichier ; ni sans Ctrl, ni avec Maj ou Alt, et Ctrl+X ne coupe rien.
    for c in ["c", "C"] {
        assert_eq!(
            touche_en_grand(c, true, false, false),
            Some(ToucheGrand::Copier)
        );
        for (ctrl, maj, alt) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            assert_eq!(touche_en_grand(c, ctrl, maj, alt), None);
        }
    }
    assert_eq!(touche_en_grand("x", true, false, false), None);
    // Alt+← recule dans l'historique, Alt+Entrée ouvre les propriétés : rien de tel ici.
    for (ctrl, maj, alt) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        assert_eq!(touche_en_grand(" ", ctrl, maj, alt), None);
        assert_eq!(
            touche_en_grand(&texte(Key::LeftArrow), ctrl, maj, alt),
            None
        );
    }
}

#[test]
fn les_touches_des_deux_panneaux() {
    let t = |k: Key, ctrl, maj, champ| touche(&texte(k), ctrl, maj, false, champ);
    // F10 ouvre et referme le second panneau, Ctrl+F10 change leur disposition, d'un champ aussi.
    for champ in [false, true] {
        assert_eq!(t(Key::F10, false, false, champ), Some(Touche::Double));
        assert_eq!(t(Key::F10, true, false, champ), Some(Touche::Disposition));
        assert_eq!(t(Key::F10, true, true, champ), None);
        assert_eq!(touche(&texte(Key::F10), false, false, true, champ), None);
    }
    // Maj+F10 reste le menu.
    assert_eq!(
        t(Key::F10, false, true, false),
        Some(Touche::MenuContextuel)
    );
    assert_eq!(t(Key::F10, false, true, true), None);
    // Tab passe à l'autre panneau, sauf d'un champ, où il garde son rôle.
    assert_eq!(t(Key::Tab, false, false, false), Some(Touche::AutrePanneau));
    assert_eq!(t(Key::Tab, false, false, true), None);
    assert_eq!(t(Key::Tab, true, false, false), None);
    // Tenues, elles n'agissent qu'une fois.
    for touche in [Touche::Double, Touche::Disposition, Touche::AutrePanneau] {
        assert!(!touche.se_repete());
    }
}

#[test]
fn ctrl_maj_6_2_5_sont_des_touches_pas_des_signes() {
    // Avec le verrouillage majuscule, l'AZERTY peut rendre « É », qu'aucune touche n'écrit seule.
    for (disposition, details, miniatures, compacte, autres) in [
        (AZERTY, "6-", "2éÉ", "5(", "1&3\"4'7è8_9çe)%^@"),
        (QWERTY, "6^", "2@", "5%", "1!3#4$7&8*9(e)-_éÉ"),
    ] {
        let vue = |signe: char| {
            let texte = signe.to_string();
            touche_en(disposition, &texte, [true, true, false], false)
        };
        for (genre, signes) in [
            (GenreVue::Details, details),
            (GenreVue::Miniatures, miniatures),
            (GenreVue::Compacte, compacte),
        ] {
            for signe in signes.chars() {
                assert_eq!(vue(signe), Some(Touche::Vue(genre)), "Ctrl+Maj+{signe}");
            }
            assert!(!Touche::Vue(genre).se_repete());
        }
        for autre in autres.chars() {
            assert_eq!(vue(autre), None, "Ctrl+Maj+{autre}");
        }
    }
    // Dans un champ, avec Alt : rien.
    assert_eq!(touche("5", true, true, false, true), None);
    assert_eq!(touche("5", true, true, true, false), None);
}

#[test]
fn ctrl_moins_sans_maj_ne_change_pas_la_vue() {
    for signe in ["-", "6", "é", "2", "(", "5"] {
        assert_eq!(
            touche(signe, true, false, false, false),
            None,
            "Ctrl+{signe}"
        );
        // Sans Ctrl, il s'écrit dans la recherche.
        let ecrit = signe.chars().next().map(Touche::Ecrire);
        for maj in [true, false] {
            let prise = touche(signe, false, maj, false, false);
            assert_eq!(prise, ecrit, "{signe} maj {maj}");
        }
    }
}

#[test]
fn les_fleches_de_cote() {
    for (touche_, sens) in [
        (Key::LeftArrow, Sens::Gauche),
        (Key::RightArrow, Sens::Droite),
    ] {
        for maj in [false, true] {
            let prise = touche(&texte(touche_), false, maj, false, false);
            assert_eq!(prise, Some(Touche::Fleche { sens, maj }));
            assert!(prise.unwrap().se_repete());
        }
        // Alt navigue, un champ les garde.
        assert_eq!(touche(&texte(touche_), false, false, true, false), None);
        assert_eq!(touche(&texte(touche_), false, false, false, true), None);
    }
    // Quatre colonnes de la liste compacte.
    let (l, grille) = (liste(10), Grille::nouvelle(Forme::compacte(944.0), 10, &[]));
    let mut s = Selection::new();
    let mut fleche = |sens, maj| {
        let touche = Touche::Fleche { sens, maj };
        assert!(!sans_effet(touche, &grille));
        assert!(choisir(touche, &mut s, &l, &grille, VUE));
        (s.curseur(&l), s.bilan().0)
    };
    assert_eq!(fleche(Sens::Droite, false), (Some(0), 1), "sans curseur");
    assert_eq!(fleche(Sens::Droite, false), (Some(1), 1));
    assert_eq!(
        fleche(Sens::Bas, true),
        (Some(5), 5),
        "Maj : d'un rang à l'autre"
    );
    assert_eq!(fleche(Sens::Gauche, false), (Some(4), 1));
    assert_eq!(
        fleche(Sens::Gauche, false),
        (Some(3), 1),
        "la rangée d'avant"
    );
    assert_eq!(fleche(Sens::Haut, false), (Some(3), 1), "au bord");
    // En Détails, elles ne font rien ; ↑ et ↓, si.
    let sans = |sens| sans_effet(Touche::Fleche { sens, maj: false }, &lignes(10));
    assert!(sans(Sens::Gauche) && sans(Sens::Droite));
    assert!(!sans(Sens::Haut) && !sans(Sens::Bas));
    assert!(!sans_effet(Touche::Tout, &lignes(10)));
}
