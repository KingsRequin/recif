//! Une touche changée dans les réglages agit à la place de celles d'origine, avec les mêmes règles.

use recif_core::reglages::Reglages;

use super::*;
use crate::reglages;

const RIEN: [bool; 3] = [false; 3];
const CTRL: [bool; 3] = [true, false, false];
const CTRL_MAJ: [bool; 3] = [true, true, false];
const ALT: [bool; 3] = [false, false, true];
const ALT_MAJ: [bool; 3] = [false, true, true];

fn poser(ecrits: &[(&str, &str)]) {
    let ecrits = ecrits.iter().map(|(c, t)| ((*c).into(), (*t).into()));
    reglages::poser(Reglages {
        raccourcis: ecrits.collect(),
        ..Reglages::default()
    });
}

impl Essai {
    /// Ce qu'une touche change depuis `lieu`, tenue ou non ; avec les raccourcis d'origine pour y arriver.
    fn fait(
        &self,
        ecrits: &[(&str, &str)],
        lieu: Lieu,
        texte: impl Into<SharedString>,
        tenues: [bool; 3],
        repetitions: u32,
    ) -> String {
        poser(&[]);
        self.remettre(lieu);
        poser(ecrits);
        let avant = self.releve();
        self.frapper(texte, tenues, repetitions);
        self.change(&avant, &self.releve())
    }
}

#[test]
fn une_touche_changee_agit_et_l_ancienne_non() {
    let e = Essai::nouveau();
    let ecrits = [
        ("copier_en_face", "Ctrl+Maj+D"),
        ("nouvel_onglet", "Ctrl+E"),
    ];
    let copie = e.fait(&[], Lieu::Liste, Key::F7, RIEN, 0);
    assert!(copie.contains("Copier"), "{copie}");
    assert_eq!(e.fait(&ecrits, Lieu::Liste, "D", CTRL_MAJ, 0), copie);
    // Le verrouillage des majuscules rend « d » avec Maj, et ne la fait pas seul.
    assert_eq!(e.fait(&ecrits, Lieu::Liste, "d", CTRL_MAJ, 0), copie);
    assert_eq!(e.fait(&ecrits, Lieu::Liste, "D", CTRL, 0), "");
    assert_eq!(e.fait(&ecrits, Lieu::Liste, Key::F7, RIEN, 0), "");
    // Celle-ci n'est qu'à la liste ; l'autre vaut de partout.
    assert_eq!(e.fait(&ecrits, Lieu::Recherche, "D", CTRL_MAJ, 0), "");
    for lieu in [Lieu::Liste, Lieu::Recherche, Lieu::Chemin, Lieu::Menu] {
        let onglet = e.fait(&[], lieu, "t", CTRL, 2);
        assert!(onglet.contains("onglets"), "{onglet}");
        assert_eq!(e.fait(&ecrits, lieu, "e", CTRL, 2), onglet, "{lieu:?}");
        assert_eq!(e.fait(&ecrits, lieu, "E", CTRL, 2), onglet, "{lieu:?}");
        assert_eq!(e.fait(&ecrits, lieu, "t", CTRL, 0), "", "{lieu:?}");
    }
}

#[test]
fn une_commande_sans_touche_n_en_a_plus() {
    let e = Essai::nouveau();
    let ecrits = [
        ("supprimer", ""),
        ("rechercher", ""),
        ("barre_laterale", ""),
    ];
    assert_eq!(e.fait(&ecrits, Lieu::Liste, Key::Delete, RIEN, 0), "");
    assert_eq!(e.fait(&ecrits, Lieu::Liste, "f", CTRL, 0), "");
    assert_eq!(e.fait(&ecrits, Lieu::Liste, Key::F3, RIEN, 0), "");
    assert_eq!(e.fait(&ecrits, Lieu::Liste, "b", CTRL, 0), "");
}

/// Actualiser vaut depuis un champ, qui n'en écrit pas la lettre, jamais sous un menu ; le double panneau, même là, et
/// une seule fois.
#[test]
fn chacune_garde_ses_regles() {
    let e = Essai::nouveau();
    let ecrits = [("actualiser", "Ctrl+R"), ("double_panneau", "Alt+K")];
    for lieu in [
        Lieu::Liste,
        Lieu::Chemin,
        Lieu::Recherche,
        Lieu::Renommage,
        Lieu::Texte,
        Lieu::Menu,
        Lieu::MenuDuChemin,
    ] {
        let relu = e.fait(&[], lieu, Key::F5, RIEN, 0);
        let menu = matches!(lieu, Lieu::Menu | Lieu::MenuDuChemin);
        assert_eq!(relu.contains("disques"), !menu, "{relu}");
        assert_eq!(e.fait(&ecrits, lieu, "r", CTRL, 0), relu, "{lieu:?}");
        for (ecrite, texte, tenues) in [("Alt+R", "r", ALT), ("Alt+Maj+R", "R", ALT_MAJ)] {
            let ecrits = [("actualiser", ecrite)];
            let fait = e.fait(&ecrits, lieu, texte, tenues, 0);
            assert_eq!(fait, relu, "{lieu:?} {ecrite}");
        }
        let double = e.fait(&[], lieu, Key::F10, RIEN, 2);
        assert!(double.contains("double : false"), "{double}");
        assert_eq!(e.fait(&ecrits, lieu, "k", ALT, 2), double, "{lieu:?}");
    }
}

#[test]
fn un_champ_garde_les_touches_de_son_texte() {
    let e = Essai::nouveau();
    let ecrits = [
        ("supprimer", ""),
        ("nouvel_onglet", "Suppr"),
        ("barre_laterale", "Ctrl+Y"),
    ];
    assert!(
        e.fait(&ecrits, Lieu::Liste, Key::Delete, RIEN, 0)
            .contains("onglets")
    );
    assert!(e.fait(&ecrits, Lieu::Liste, "y", CTRL, 0).contains("barre"));
    for lieu in [Lieu::Chemin, Lieu::Recherche, Lieu::Renommage] {
        for (texte, tenues) in [(Key::Delete.into(), RIEN), (SharedString::from("y"), CTRL)] {
            let au_texte = e.fait(&[], lieu, texte.clone(), tenues, 0);
            assert!(!au_texte.contains("onglets") && !au_texte.contains("barre"));
            assert_eq!(
                e.fait(&ecrits, lieu, texte, tenues, 0),
                au_texte,
                "{lieu:?}"
            );
        }
    }
}

#[test]
fn une_lettre_seule_filtre_toujours() {
    let e = Essai::nouveau();
    // Écrites à la main : ni l'une ni l'autre ne se permet.
    let ecrits = [("supprimer", "k"), ("copier_en_face", "Maj+K")];
    for (lettre, tenues) in [("k", RIEN), ("K", [false, true, false]), ("K", RIEN)] {
        let filtre = e.fait(&ecrits, Lieu::Liste, lettre, tenues, 0);
        let cherche = format!("recherche : true {lettre:?} false");
        assert!(filtre.contains(&cherche), "{filtre}");
        assert!(!filtre.contains("opérations"), "{filtre}");
    }
}

/// AltGr, ou Ctrl+Alt quand il vaut AltGr, arrive de Slint sans Ctrl ni Alt : ce qu'il écrit n'est jamais un raccourci,
/// et une touche morte n'a pas de texte.
#[test]
fn altgr_et_une_touche_morte_ne_font_rien() {
    let e = Essai::nouveau();
    let ecrits = [("nouvel_onglet", "Ctrl+E"), ("barre_laterale", "Alt+E")];
    for tenues in [&[Key::AltGr][..], &[Key::Control, Key::Alt]] {
        for (texte, seule) in [("€", "e"), ("e", "e"), ("@", "à")] {
            poser(&[]);
            e.remettre(Lieu::Liste);
            poser(&ecrits);
            let avant = e.releve();
            e.frapper_sous(tenues, texte.into(), seule, 0);
            assert_eq!(e.change(&avant, &e.releve()), "", "{tenues:?} {texte}");
        }
    }
    assert_eq!(e.fait(&ecrits, Lieu::Liste, "", CTRL, 0), "");
}

/// Le texte choisi de l'aperçu arrête la touche qui agirait sur le fichier, quelle qu'elle soit.
#[test]
fn dans_le_texte_choisi_la_nouvelle_touche_ne_touche_pas_au_fichier() {
    let e = Essai::nouveau();
    let ecrits = [("supprimer", "Ctrl+Maj+D"), ("copier_en_face", "F6")];
    assert_eq!(e.fait(&ecrits, Lieu::Texte, "d", CTRL_MAJ, 0), "");
    assert_eq!(e.fait(&ecrits, Lieu::Texte, Key::F6, RIEN, 0), "");
    // En dernier : le fichier supprimé n'a plus d'aperçu.
    let supprime = e.fait(&ecrits, Lieu::Liste, "d", CTRL_MAJ, 0);
    assert!(supprime.contains("Corbeille"), "{supprime}");
}

/// Rien ne se supprime quand le clavier est ailleurs que dans la liste, quelle que soit la touche.
#[test]
fn hors_de_la_liste_rien_ne_se_supprime() {
    let e = Essai::nouveau();
    let touches = [
        ("Suppr", SharedString::from(Key::Delete), RIEN),
        ("Alt+Maj+S", "S".into(), ALT_MAJ),
        ("Alt+K", "k".into(), ALT),
        ("Ctrl+Maj+D", "d".into(), CTRL_MAJ),
        ("F6", Key::F6.into(), RIEN),
    ];
    // Le texte de l'aperçu d'abord : le fichier renommé ou vu en grand ne le rend pas aussitôt.
    for lieu in [
        Lieu::Texte,
        Lieu::TexteSansChoix,
        Lieu::Chemin,
        Lieu::Recherche,
        Lieu::Renommage,
        Lieu::Menu,
        Lieu::MenuDuChemin,
        Lieu::Boite,
        Lieu::EnGrand,
    ] {
        for commande in ["supprimer", "supprimer_definitivement"] {
            for (ecrite, texte, tenues) in &touches {
                let fait = e.fait(&[(commande, *ecrite)], lieu, texte.clone(), *tenues, 0);
                let intact = !fait.contains("opérations") && !fait.contains("boîte");
                assert!(intact, "{commande} {ecrite} {lieu:?} : {fait}");
            }
        }
    }
}

/// Tenue, une touche ne relance ni assistant ni onglet ; passer d'un onglet à l'autre se répète.
#[test]
fn une_touche_tenue_n_ouvre_qu_une_fois() {
    let e = Essai::nouveau();
    let maj = [false, true, false];
    for lieu in [Lieu::Liste, Lieu::Recherche, Lieu::Chemin, Lieu::Menu] {
        for (texte, tenues) in [
            (Key::F12.into(), RIEN),
            (Key::F12.into(), maj),
            (SharedString::from("t"), CTRL),
            (SharedString::from("t"), CTRL_MAJ),
        ] {
            let une_fois = e.fait(&[], lieu, texte.clone(), tenues, 0);
            assert!(!une_fois.is_empty());
            let tenue = e.fait(&[], lieu, texte, tenues, 3);
            assert_eq!(tenue, une_fois, "{lieu:?}");
        }
    }
    let suivant = |fois| e.fait(&[], Lieu::Liste, Key::PageDown, CTRL, fois);
    assert_ne!(suivant(1), suivant(0));
}
