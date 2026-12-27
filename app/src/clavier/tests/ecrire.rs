//! Les caractères tapés dans la liste (R836, R837), et les raccourcis qu'ils ne prennent pas.

use super::*;

#[test]
fn une_lettre_ecrit() {
    for c in ['a', 'É', 'ê', '7', '_', '%', '漢'] {
        let texte = c.to_string();
        for maj in [false, true] {
            let prise = touche(&texte, false, maj, false, false);
            assert_eq!(prise, Some(Touche::Ecrire(c)), "{c} maj {maj}");
        }
        assert_eq!(touche(&texte, false, false, false, true), None, "un champ");
    }
    assert!(Touche::Ecrire('a').se_repete());
}

#[test]
fn espace_retour_et_altgr_n_ecrivent_pas() {
    let ecrit = |texte: &str, ctrl, maj, alt| {
        let prise = touche(texte, ctrl, maj, alt, false);
        matches!(prise, Some(Touche::Ecrire(_)))
    };
    // Espace, Maj+Espace et l'insécable d'AZERTY.
    for espace in [" ", "\u{a0}", "\u{202f}"] {
        assert!(!ecrit(espace, false, false, false), "{espace:?}");
        assert!(!ecrit(espace, false, true, false), "Maj+{espace:?}");
    }
    // Les touches sans caractère : des codes de contrôle, ou la plage privée.
    for k in [
        Key::Backspace,
        Key::Delete,
        Key::Escape,
        Key::Tab,
        Key::Backtab,
        Key::Return,
        Key::Insert,
        Key::UpArrow,
        Key::F1,
        Key::F24,
        Key::Menu,
        Key::Shift,
        Key::ControlR,
        Key::AltGr,
        Key::Meta,
        Key::CapsLock,
        Key::Pause,
    ] {
        for maj in [false, true] {
            assert!(!ecrit(&texte(k), false, maj, false), "{k:?} maj {maj}");
        }
    }
    for c in ["\u{e000}", "\u{f8ff}"] {
        assert!(!ecrit(c, false, false, false), "{c:?}");
    }
    // AltGr, que Windows dit Ctrl+Alt ; Ctrl ou Alt seule.
    for (ctrl, alt) in [(true, true), (true, false), (false, true)] {
        assert!(!ecrit("é", ctrl, false, alt), "ctrl {ctrl} alt {alt}");
        assert!(!ecrit("k", ctrl, false, alt), "ctrl {ctrl} alt {alt}");
    }
    // Deux caractères d'un coup ne sont pas une touche.
    assert!(!ecrit("ab", false, false, false));
}

#[test]
fn echap_ferme_la_recherche() {
    let echap = texte(Key::Escape);
    let t = |ctrl, maj, alt, champ| touche(&echap, ctrl, maj, alt, champ);
    assert_eq!(t(false, false, false, false), Some(Touche::FermerRecherche));
    for (ctrl, maj, alt, champ) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        assert_eq!(t(ctrl, maj, alt, champ), None);
    }
    assert!(!Touche::FermerRecherche.se_repete());
}

#[test]
fn aucun_raccourci_ne_change() {
    let (non, oui) = (false, true);
    let fleche = |sens, maj| Touche::Fleche { sens, maj };
    let page = |vers_le_bas| Touche::Page {
        vers_le_bas,
        maj: false,
    };
    let attendus = [
        (texte(Key::UpArrow), non, non, non, fleche(Sens::Haut, non)),
        (texte(Key::DownArrow), non, oui, non, fleche(Sens::Bas, oui)),
        (
            texte(Key::LeftArrow),
            non,
            non,
            non,
            fleche(Sens::Gauche, non),
        ),
        (
            texte(Key::RightArrow),
            non,
            non,
            non,
            fleche(Sens::Droite, non),
        ),
        (texte(Key::PageUp), non, non, non, page(non)),
        (texte(Key::PageDown), non, non, non, page(oui)),
        (
            texte(Key::Home),
            non,
            non,
            non,
            Touche::Debut { maj: false },
        ),
        (texte(Key::End), non, oui, non, Touche::Fin { maj: true }),
        ("a".into(), oui, non, non, Touche::Tout),
        (texte(Key::Return), non, non, non, Touche::Ouvrir),
        (texte(Key::F5), non, non, non, Touche::Actualiser),
        (texte(Key::Space), non, non, non, Touche::EnGrand),
        (texte(Key::Tab), non, non, non, Touche::AutrePanneau),
        (texte(Key::F10), non, non, non, Touche::Double),
        (texte(Key::F10), oui, non, non, Touche::Disposition),
        (texte(Key::F10), non, oui, non, Touche::MenuContextuel),
        (texte(Key::Menu), non, non, non, Touche::MenuContextuel),
        ("-".into(), oui, oui, non, Touche::Vue(GenreVue::Details)),
        ("2".into(), oui, oui, non, Touche::Vue(GenreVue::Miniatures)),
        ("(".into(), oui, oui, non, Touche::Vue(GenreVue::Compacte)),
        ("x".into(), oui, non, non, Touche::Action(Action::Couper)),
        ("c".into(), oui, non, non, Touche::Action(Action::Copier)),
        ("v".into(), oui, non, non, Touche::Action(Action::Coller)),
        ("z".into(), oui, non, non, Touche::Action(Action::Annuler)),
        (
            "N".into(),
            oui,
            oui,
            non,
            Touche::Action(Action::NouveauDossier),
        ),
        (
            "C".into(),
            oui,
            oui,
            non,
            Touche::Action(Action::CopierChemin),
        ),
        (
            texte(Key::F2),
            non,
            non,
            non,
            Touche::Action(Action::Renommer),
        ),
        (
            texte(Key::F7),
            non,
            non,
            non,
            Touche::Action(Action::CopierEnFace),
        ),
        (
            texte(Key::F8),
            non,
            non,
            non,
            Touche::Action(Action::DeplacerEnFace),
        ),
        (
            texte(Key::Delete),
            non,
            non,
            non,
            Touche::Action(Action::Supprimer),
        ),
        (
            texte(Key::Delete),
            non,
            oui,
            non,
            Touche::Action(Action::SupprimerDefinitivement),
        ),
        (
            texte(Key::Return),
            non,
            non,
            oui,
            Touche::Action(Action::Proprietes),
        ),
    ];
    for (t, ctrl, maj, alt, attendue) in attendus {
        let prise = touche(&t, ctrl, maj, alt, false);
        assert_eq!(prise, Some(attendue), "{t:?} ctrl {ctrl} maj {maj}");
    }
    // Ceux de la fenêtre restent à elle : onglets, recherche, chemin, barre latérale, Précédent.
    for lettre in ["t", "w", "l", "f", "b", "T"] {
        assert_eq!(touche(lettre, true, false, false, false), None, "{lettre}");
    }
    for lettre in ["d", "p"] {
        assert_eq!(touche(lettre, false, false, true, false), None, "{lettre}");
    }
    for k in [Key::Backspace, Key::F3, Key::F12] {
        assert_eq!(touche(&texte(k), false, false, false, false), None, "{k:?}");
    }
}
