//! Ranger les fiches au clavier : Alt+Maj et une flèche, par de vraies touches. Dans la fenêtre de l'essai,
//! la page a deux colonnes.

use super::*;

const TENUES: [Key; 2] = [Key::Alt, Key::Shift];

impl Essai {
    /// Alt et Maj tenues, cette flèche pressée `fois` fois : la touche tenue répète.
    pub(super) fn ranger(&self, fleche: Key, fois: usize) {
        let window = self.ui.window();
        let texte = |touche: Key| slint::SharedString::from(touche);
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        for text in TENUES.map(texte) {
            window.dispatch_event(WindowEvent::KeyPressed { text });
        }
        for n in 0..fois {
            let text = texte(fleche);
            window.dispatch_event(match n {
                0 => WindowEvent::KeyPressed { text },
                _ => WindowEvent::KeyPressRepeated { text },
            });
        }
        for text in [fleche, TENUES[0], TENUES[1]].map(texte) {
            window.dispatch_event(WindowEvent::KeyReleased { text });
        }
        self.tourner();
    }

    fn choisies(&self) -> Vec<PathBuf> {
        chemins_choisis(self.numero)
    }
}

#[test]
fn alt_maj_et_une_fleche_rangent_la_fiche_que_le_choix_suit() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    e.choisir(&[DOSSIER]);
    for (fleche, attendu) in [
        (Key::RightArrow, [b, a, c, d]),
        (Key::DownArrow, [b, c, d, a]),
        (Key::DownArrow, [b, c, d, a]),
        (Key::UpArrow, [b, a, c, d]),
        (Key::LeftArrow, FICHES),
        (Key::LeftArrow, FICHES),
        (Key::UpArrow, FICHES),
    ] {
        e.ranger(fleche, 1);
        assert_eq!(e.fiches(), attendu, "{fleche:?}");
        assert_eq!(e.choisies(), [e.banc.chemin(a)]);
    }
    // Un choix de plusieurs se regroupe, et avance ensemble.
    e.choisir(&[DOSSIER, FICHIER]);
    e.ranger(Key::RightArrow, 1);
    assert_eq!(e.fiches(), [b, d, a, c]);
    assert_eq!(e.choisies(), [a, c].map(|nom| e.banc.chemin(nom)));
    assert!(e.demandes().is_empty());
    assert!(e.sur_la_page(), "Alt+↑ n'a pas remonté");
}

/// Tenue, la flèche fait plusieurs pas, que Ctrl+Z défait d'un coup ; deux appuis se défont l'un après l'autre.
#[test]
fn une_fleche_tenue_se_defait_d_un_coup() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    e.choisir(&[DOSSIER]);
    e.ranger(Key::RightArrow, 5);
    assert_eq!(e.fiches(), [b, c, d, a], "elle s'arrête à la fin");
    e.texte("z", true, false);
    assert_eq!(e.fiches(), FICHES);
    e.ranger(Key::RightArrow, 1);
    e.ranger(Key::RightArrow, 5);
    assert_eq!(e.fiches(), [b, c, d, a]);
    e.texte("z", true, false);
    assert_eq!(e.fiches(), [b, a, c, d], "la seconde tenue seule");
    e.texte("z", true, false);
    assert_eq!(e.fiches(), FICHES);
    // Une autre fiche : un autre geste.
    e.ranger(Key::RightArrow, 1);
    e.choisir(&[FICHIER]);
    e.ranger(Key::RightArrow, 1);
    assert_eq!(e.fiches(), [b, a, d, c]);
    e.texte("z", true, false);
    assert_eq!(e.fiches(), [b, a, c, d]);
}

/// Filtrée, la page range à côté de la fiche voisine que l'on voit, à son vrai rang.
#[test]
fn dans_la_liste_filtree_la_fiche_passe_sa_voisine_visible() {
    let e = Essai::neuf();
    let [a, b, c, d] = FICHES;
    // Restent « projet » et « note.txt ».
    e.geste(|p| p.invoke_chercher(UN, false));
    e.geste(|p| p.invoke_filtrer(UN, "o".into()));
    // Le champ garde ses touches ; ↓ passe à la première fiche.
    e.ranger(Key::RightArrow, 1);
    assert_eq!(e.fiches(), FICHES);
    e.presser(Key::DownArrow);
    assert_eq!(e.choisies(), [e.banc.chemin(a)]);
    e.ranger(Key::RightArrow, 1);
    assert_eq!(e.fiches(), [b, c, a, d]);
    e.ranger(Key::LeftArrow, 1);
    assert_eq!(e.fiches(), [b, a, c, d]);
}

/// Rien de choisi, un vrai dossier, un champ ouvert : l'ordre ne bouge pas, et Alt+flèche garde son rôle.
#[test]
fn hors_d_une_page_les_fleches_gardent_leur_role() {
    let e = Essai::neuf();
    e.ranger(Key::RightArrow, 1);
    assert_eq!(e.fiches(), FICHES);
    e.choisir(&[FICHIER]);
    e.action(Action::OuvrirEmplacement);
    assert!(!e.sur_la_page());
    e.ranger(Key::LeftArrow, 1);
    assert!(e.sur_la_page(), "Précédent, comme sans Maj");
    e.choisir(&[DOSSIER]);
    e.action(Action::Renommer);
    e.ranger(Key::DownArrow, 1);
    assert_eq!(e.fiches(), FICHES, "le champ du nom a le clavier");
}
