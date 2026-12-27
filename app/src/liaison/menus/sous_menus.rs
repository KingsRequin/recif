//! Les sous-menus d'un menu d'actions : lequel s'ouvre d'une ligne, et ce qu'ils montrent.

use recif_ui::SousMenuUi;

use super::GenreMenu;
use crate::actions::{Action, CibleMenu};
use crate::liaison::{Liaison, outils};

/// Le sous-menu qu'ouvre la ligne de `action`.
pub(super) fn sous_menu_de(action: Action) -> SousMenuUi {
    match action {
        Action::AjouterAUnePage => SousMenuUi::Pages,
        Action::Etiqueter => SousMenuUi::Etiquettes,
        _ => SousMenuUi::Aucun,
    }
}

impl Liaison {
    /// Remplit les sous-menus du menu `genre`, à son ouverture puis à chaque changement.
    pub(super) fn poser_les_sous_menus(&self, genre: GenreMenu) {
        self.poser_les_pages_du_menu(genre);
        let des_elements = matches!(
            genre,
            GenreMenu::Plus
                | GenreMenu::Clic {
                    cible: CibleMenu::Lignes,
                    ..
                }
        );
        if des_elements {
            outils::etiquettes::remplir_le_menu(self);
        }
    }
}
