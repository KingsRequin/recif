//! Les actions des outils : où elles se montrent, et ce qu'elles répondent partout.

use super::essais::DES_OUTILS;
use super::*;
use crate::actions::{
    CibleMenu, LigneMenu, Montre, TOUTES, disponible, ligne, lignes_de_la_barre, lignes_du_menu,
    lignes_du_plus,
};

const MONTRES: [Montre; 7] = [
    Montre::Dossier,
    Montre::Partout,
    Montre::Page,
    Montre::Corbeille,
    Montre::Recents,
    Montre::Ailleurs,
    Montre::Docker,
];

/// Tout ce qui peut être choisi, partout, à plat ou non, en face d'un dossier ou non.
fn contextes() -> Vec<Contexte> {
    let choix = [(0, 0), (1, 0), (1, 1), (3, 0), (3, 1)];
    let mut contextes = Vec::new();
    for montre in MONTRES {
        for (choisis, dossiers_choisis) in choix {
            for n in 0..8 {
                contextes.push(Contexte {
                    choisis,
                    dossiers_choisis,
                    montre,
                    a_plat: montre == Montre::Dossier && n & 1 != 0,
                    en_face: n & 2 != 0,
                    archives: n & 4 != 0 && choisis > 0 && dossiers_choisis == 0,
                    ..Contexte::default()
                });
            }
        }
    }
    contextes
}

/// Les lignes de la barre, de « Plus » et du clic droit.
fn menus(c: &Contexte) -> [Vec<Option<LigneMenu>>; 4] {
    [
        lignes_de_la_barre(c),
        lignes_du_plus(c),
        lignes_du_menu(CibleMenu::Lignes, c),
        lignes_du_menu(CibleMenu::Fond, c),
    ]
}

fn actions(lignes: &[Option<LigneMenu>]) -> Vec<Action> {
    lignes.iter().flatten().map(|l| l.action).collect()
}

#[test]
fn les_outils_se_montrent_dans_les_menus() {
    let c = Contexte {
        choisis: 3,
        archives: true,
        ..Contexte::default()
    };
    let [barre, plus, lignes, fond] = menus(&c).map(|m| actions(&m));
    assert!(DES_OUTILS.iter().all(|a| plus.contains(a)), "{plus:?}");
    // Renommer laisse sa place, sur plusieurs éléments.
    for menu in [&barre, &lignes] {
        assert!(menu.contains(&Action::RenommerEnLot) && !menu.contains(&Action::Renommer));
    }
    for action in [Action::Etiqueter, Action::Compresser, Action::ExtraireIci] {
        assert!(lignes.contains(&action), "{lignes:?}");
    }
    assert!(fond.contains(&Action::TrouverLesDoublons));
    let un = Contexte { choisis: 1, ..c };
    assert!(actions(&lignes_de_la_barre(&un)).contains(&Action::Renommer));
}

/// F2 se lit à côté de l'action qu'il fera, et d'elle seule.
#[test]
fn f2_ne_se_montre_que_la_ou_il_agit() {
    for (choisis, celle_de_f2) in [
        (0, Action::Renommer),
        (1, Action::Renommer),
        (2, Action::RenommerEnLot),
    ] {
        let c = Contexte {
            choisis,
            ..Contexte::default()
        };
        for action in [Action::Renommer, Action::RenommerEnLot] {
            let attendu = if action == celle_de_f2 { "F2" } else { "" };
            assert_eq!(
                ligne(action, &c).raccourci.texte(),
                attendu,
                "{action:?} {choisis}"
            );
        }
    }
    let lot = ligne(Action::RenommerEnLot, &Contexte::default());
    assert_eq!(lot.libelle, "Renommer plusieurs éléments");
}

/// Pour chaque action et chaque liste : active, elle a un libellé et rien à excuser ; celle d'un outil qui ne l'est
/// pas dit pourquoi.
#[test]
fn chaque_outil_a_sa_reponse_partout() {
    for c in contextes() {
        for action in TOUTES {
            let ligne = ligne(action, &c);
            assert!(!ligne.libelle.is_empty(), "{action:?}");
            assert!(
                !ligne.active || ligne.pourquoi.is_empty(),
                "{action:?} {c:?}"
            );
            if DES_OUTILS.contains(&action) {
                assert_eq!(ligne.active, ligne.pourquoi.is_empty(), "{action:?} {c:?}");
            }
        }
    }
    // Trois fichiers, des archives, un dossier en face.
    let actives = |montre| {
        let c = Contexte {
            choisis: 3,
            archives: true,
            en_face: true,
            montre,
            ..Contexte::default()
        };
        DES_OUTILS.map(|a| disponible(a, &c))
    };
    assert_eq!(actives(Montre::Dossier), [true; 7]);
    assert_eq!(actives(Montre::Corbeille), [false; 7]);
    for montre in [Montre::Partout, Montre::Page, Montre::Recents] {
        let ici = [false, true, true, true, false, false, false];
        assert_eq!(actives(montre), ici, "{montre:?}");
    }
}

/// Ni au bord, ni deux de suite.
#[test]
fn aucun_separateur_ne_reste_seul() {
    for c in contextes() {
        for lignes in menus(&c) {
            assert!(lignes.first().is_none_or(Option::is_some), "{c:?}");
            assert!(lignes.last().is_none_or(Option::is_some), "{c:?}");
            assert!(
                !lignes.windows(2).any(|l| l[0].is_none() && l[1].is_none()),
                "{c:?}"
            );
        }
    }
}
