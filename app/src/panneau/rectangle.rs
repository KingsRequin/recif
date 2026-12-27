//! Le choix d'un rectangle tiré à la souris (R832). Celui d'avant l'appui vit dans le contenu, et suit ses
//! éléments comme le choix.

use recif_core::rectangle::{ModeRectangle, Touche};

use super::Panneau;

impl Panneau {
    /// Un bouton de la souris se presse dans la liste : son choix d'avant l'appui est retenu.
    pub fn retenir_le_choix(&self) {
        self.noter_un_appui();
        self.contenu.borrow_mut().retenir_le_choix();
    }

    /// Le bouton est relâché.
    pub fn oublier_le_choix_retenu(&self) {
        self.contenu.borrow_mut().oublier_le_choix_retenu();
    }

    /// Le rectangle touche ces éléments : un choix de l'utilisateur, comme un clic.
    pub fn tirer(&mut self, touche: &Touche, mode: ModeRectangle) {
        self.noter_un_geste();
        self.contenu.borrow_mut().tirer(touche, mode);
        self.garder_le_renommage();
    }

    /// Un clic sur le fond : plus rien n'est choisi (R835).
    pub fn vider_le_choix(&mut self) {
        self.choisir(|selection, _| selection.vider());
    }
}
