use recif_core::reglages::Reglages;
use recif_core::reglages::fichier::Constat;

use super::*;

mod en_dur;

/// Les touches des chiffres : sans Maj, avec Maj.
const AZERTY: [&str; 2] = ["à&é\"'(-è_ç", "0123456789"];
const QWERTY: [&str; 2] = ["0123456789", ")!@#$%^&*("];

/// Comme `recif_sys::clavier::touche_du_signe` dans cette disposition ; les autres signes sont ailleurs (0xBD).
fn sur(disposition: [&'static str; 2]) -> impl Fn(char) -> Option<u8> + Copy {
    move |signe| {
        let rang = |rangee: &str| rangee.chars().position(|c| c == signe);
        match disposition.into_iter().find_map(rang) {
            Some(rang) => Some(b'0' + rang as u8),
            None => signe.is_ascii().then_some(0xBD),
        }
    }
}

fn texte(
    texte: &str,
    [ctrl, maj, alt]: [bool; 3],
    disposition: [&'static str; 2],
) -> Option<String> {
    let frappe = Frappe {
        texte,
        ctrl,
        maj,
        alt,
    };
    frappe.touche(sur(disposition)).map(|t| t.texte())
}

const CTRL: [bool; 3] = [true, false, false];
const CTRL_MAJ: [bool; 3] = [true, true, false];

/// Quelques touches de chaque disposition, sans Maj et avec : (code virtuel, les deux signes).
pub(super) fn place(azerty: bool) -> impl Fn(char) -> Option<(u8, bool)> + Copy {
    let touches: &[(u8, [char; 2])] = match azerty {
        true => &[(b'2', ['é', '2']), (0xBB, ['=', '+']), (0xBC, [',', '?'])],
        false => &[
            (b'1', ['1', '!']),
            (b'8', ['8', '*']),
            (0xBB, ['=', '+']),
            (0xBC, [',', '<']),
        ],
    };
    move |signe| {
        let (touche, signes) = touches.iter().find(|(_, signes)| signes.contains(&signe))?;
        Some((*touche, signes[1] == signe))
    }
}

/// Écrite à la main, une touche est celle que dira la frappe, ou n'est pas de ce clavier.
#[test]
fn un_signe_ecrit_a_la_main_est_celui_de_ce_clavier() {
    for (azerty, ecrite, attendues) in [
        (false, "Ctrl++", &["Ctrl+plus", "Ctrl+Maj+plus"][..]),
        (false, "Ctrl+Maj+=", &["Ctrl+Maj+plus"]),
        (false, "Ctrl+=", &["Ctrl+="]),
        (false, "Ctrl+!", &["Ctrl+Maj+1"]),
        (false, "Ctrl+*", &["Ctrl+*", "Ctrl+Maj+8"]),
        (false, "Ctrl+Maj+virgule", &["Ctrl+Maj+<"]),
        (false, "Ctrl+é", &[]),
        (true, "Ctrl+é", &["Ctrl+2"]),
        (true, "Ctrl+Maj+é", &["Ctrl+Maj+2"]),
        (true, "Ctrl+virgule", &["Ctrl+virgule"]),
        (true, "Ctrl+@", &[]),
        (true, "Ctrl+T", &["Ctrl+T"]),
        (true, "Ctrl+2", &["Ctrl+2"]),
    ] {
        let lue = Touche::lire(ecrite).unwrap();
        let nommees = nommees(lue, place(azerty)).into_iter();
        let nommees: Vec<_> = nommees.map(|t| t.texte()).collect();
        assert_eq!(nommees, attendues, "{ecrite}");
    }
}

/// Un signe que la disposition du PC n'écrit pas, et une clé d'aucune commande : le journal le dit, sans les citer.
#[test]
fn le_journal_dit_ce_qui_ne_sert_pas() {
    let ecrits = [("renommer", "Ctrl+漢"), ("copier_enface", "F6")];
    let ecrits = ecrits.map(|(c, t)| (c.to_owned(), t.to_owned()));
    reglages::poser(Reglages {
        raccourcis: ecrits.into(),
        ..Reglages::default()
    });
    assert_eq!(en_cours().texte(Commande::Renommer).unwrap(), "F2");
    let dites = journal::essai::lignes_avec("Réglage « raccourcis");
    let dit = |quoi| dites.iter().any(|ligne| ligne.contains(quoi));
    assert!(dit("déjà prise : renommer"), "{dites:?}");
    assert!(dit("1 écrit pour aucune commande"), "{dites:?}");
    assert!(!dit("漢") && !dit("copier_enface"), "{dites:?}");
}

/// Ce que le code et l'interface disent d'une touche reste juste sans elle.
#[test]
fn sans_raccourci_une_phrase_dit_quoi_faire() {
    use crate::actions::{ailleurs, corbeille, ne_repond_plus};
    use crate::ailleurs::ouverts::disque::conseil;

    let phrases = || {
        [
            ne_repond_plus(),
            corbeille::pas_de_depot(),
            ailleurs::rien_ne_quitte_ce_pc(),
            ailleurs::deplacer_au_clavier(),
            phrase_de_docker(PanneDocker::Incertaine),
            phrase_de_docker(PanneDocker::Refuse),
        ]
    };
    assert_eq!(
        phrases(),
        [
            "Ce partage ne répond plus. F5 pour réessayer",
            "Rien ne se dépose dans la corbeille : pour jeter, Suppr",
            "Rien ne quitte ce PC pour un lieu sans corbeille. Copie-le plutôt (F7)",
            "Pour déplacer dans ce lieu : F8",
            "Récif ne sait pas si c'est fait. F5 pour voir.",
            "Docker refuse ce compte.",
        ]
    );
    assert_eq!(conseil(), "Rapporte-le d'abord sur le PC (F7).");
    reglages::poser(Reglages {
        raccourcis: (Commande::TOUTES.iter())
            .map(|c| (c.cle().to_owned(), String::new()))
            .collect(),
        ..Reglages::default()
    });
    assert_eq!(
        phrases(),
        [
            "Ce partage ne répond plus. Actualise pour réessayer",
            "Rien ne se dépose dans la corbeille : pour jeter, « Supprimer »",
            "Rien ne quitte ce PC pour un lieu sans corbeille. Copie-le plutôt",
            "Pour déplacer dans ce lieu : « Déplacer », entre les panneaux",
            "Récif ne sait pas si c'est fait. Actualise pour voir.",
            "Docker refuse ce compte.",
        ]
    );
    assert_eq!(conseil(), "Rapporte-le d'abord sur le PC.");
    let apres_deux_points = pour_actualiser("Récif ne sait pas si c'est fini :", "voir");
    assert_eq!(
        apres_deux_points,
        "Récif ne sait pas si c'est fini : actualise pour voir"
    );
}

/// Une touche qui ne se lit pas, que ce clavier n'a pas, ou que deux commandes ont : le constat des réglages la dit
/// (R2906), même écrite de deux façons.
#[test]
fn un_raccourci_faux_se_dit() {
    // Le signe que la touche du 1 écrit avec l'autre état de Maj que le chiffre, quel que soit ce clavier.
    let maj_du_un = place_du_signe('1').unwrap().1;
    let signe = ('!'..='ÿ').find(|c| place_du_signe(*c) == Some((b'1', !maj_du_un)));
    let signe = signe.unwrap();
    let maj = if maj_du_un { "" } else { "Maj+" };
    let deux_fois = format!("copier_en_face = 'Ctrl+{signe}'\nrenommer = 'Ctrl+{maj}1'");
    let renommer = || Constat::Fausses(vec!["raccourcis.renommer".to_owned()]);
    for (texte, constat) in [
        ("renommer = 'Ctrl+E'", Constat::Bon),
        ("renommer = ''", Constat::Bon),
        ("danser = 'quoi'", Constat::Bon),
        // Personne n'a rien écrit de faux : « Renommer » a perdu la sienne.
        ("copier_en_face = 'F2'", Constat::Bon),
        ("renommer = 'Hyper+E'", renommer()),
        ("renommer = 'Ctrl+C'", renommer()),
        ("renommer = 'Ctrl+\u{416}'", renommer()),
        ("renommer = 'F7'", renommer()),
        (&*deux_fois, renommer()),
    ] {
        reglages::lire_un_texte(&format!("[raccourcis]\n{texte}\n"));
        dire_les_faux();
        assert_eq!(reglages::constat(), constat, "{texte}");
    }
}

#[test]
fn verrouillage_des_majuscules() {
    for disposition in [AZERTY, QWERTY] {
        for c in ["t", "T"] {
            assert_eq!(texte(c, CTRL, disposition).unwrap(), "Ctrl+T");
            assert_eq!(texte(c, CTRL_MAJ, disposition).unwrap(), "Ctrl+Maj+T");
        }
    }
    for c in ["ñ", "Ñ"] {
        assert_eq!(texte(c, CTRL, QWERTY).unwrap(), "Ctrl+Ñ");
    }
}

#[test]
fn un_chiffre_en_azerty_et_en_qwerty() {
    for (disposition, signes) in [(AZERTY, "2éÉ"), (QWERTY, "2@")] {
        for signe in signes.chars() {
            let dite = texte(&signe.to_string(), CTRL_MAJ, disposition);
            assert_eq!(dite.unwrap(), "Ctrl+Maj+2", "{signe}");
        }
    }
    // Le pavé numérique donne le chiffre même, sans Maj.
    for disposition in [AZERTY, QWERTY] {
        for chiffre in '0'..='9' {
            let dite = texte(&chiffre.to_string(), CTRL, disposition);
            assert_eq!(dite.unwrap(), format!("Ctrl+{chiffre}"));
        }
    }
    // Un signe d'ailleurs reste ce signe.
    assert_eq!(texte(",", CTRL, AZERTY).unwrap(), "Ctrl+virgule");
    assert_eq!(texte("<", CTRL_MAJ, QWERTY).unwrap(), "Ctrl+Maj+<");
}

#[test]
fn les_touches_sans_caractere() {
    let nommee = |k: Key| texte(&char::from(k).to_string(), [false; 3], QWERTY);
    for (k, attendue) in [
        (Key::F1, "F1"),
        (Key::F12, "F12"),
        (Key::F24, "F24"),
        (Key::Delete, "Suppr"),
        (Key::PageDown, "Page suiv."),
        (Key::Backtab, "Tab"),
        (Key::Space, "Espace"),
        (Key::Menu, "Menu"),
    ] {
        assert_eq!(nommee(k).as_deref(), Some(attendue), "{k:?}");
    }
    // Aucun raccourci ne les nomme ; une touche morte n'a pas de texte.
    for k in [
        Key::Control,
        Key::Shift,
        Key::Alt,
        Key::AltGr,
        Key::CapsLock,
        Key::Pause,
    ] {
        assert_eq!(nommee(k), None, "{k:?}");
    }
    for rien in ["", "ab"] {
        assert_eq!(texte(rien, CTRL, QWERTY), None);
    }
}

#[test]
fn les_raccourcis_suivent_les_reglages() {
    let copier = || en_cours().texte(Commande::CopierEnFace);
    assert_eq!(copier().unwrap(), "F7");
    assert!(Rc::ptr_eq(&en_cours(), &en_cours()));
    let mut reglages = Reglages::default();
    let ecrite = ("copier_en_face".to_owned(), "Ctrl+Maj+D".to_owned());
    reglages.raccourcis.extend([ecrite]);
    crate::reglages::poser(reglages);
    assert_eq!(copier().unwrap(), "Ctrl+Maj+D");
    crate::reglages::poser(Reglages::default());
    assert_eq!(copier().unwrap(), "F7");
}
