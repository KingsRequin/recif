//! L'affichage d'une liste, réglé par l'utilisateur : sa vue et son tri. C'est un geste : il valide
//! d'abord le renommage en cours, garde la sélection, et le dossier le retient (R808).

use recif_core::disposition::Cote;
use recif_core::tri::{Colonne, Tri};
use recif_core::vues::{GenreVue, Vue, apres_des_crans, borner_la_mini};
use recif_ui::LigneOption;

use super::menus::GenreMenu;
use super::vue::cote_ui;
use super::{FENETRES, Liaison, agir};

use crate::panneau::Panneau;

/// Les colonnes du tri, à leur rang dans l'interface (l'en-tête). Le menu du tri n'a que les premières : les
/// autres sont à la corbeille et aux Récents, dont l'en-tête montre toutes les leurs.
const COLONNES: [Colonne; 7] = [
    Colonne::Nom,
    Colonne::Modifie,
    Colonne::Type,
    Colonne::Taille,
    Colonne::Origine,
    Colonne::Supprime,
    Colonne::Ouvert,
];
const AU_MENU: usize = 4;

/// La colonne de ce rang.
pub(super) fn colonne_de(rang: usize) -> Option<Colonne> {
    COLONNES.get(rang).copied()
}

/// Le rang de cette colonne.
pub(super) fn rang_de(colonne: Colonne) -> i32 {
    let rang = COLONNES.iter().position(|&c| c == colonne);
    rang.and_then(|r| i32::try_from(r).ok()).unwrap_or(0)
}

/// Les lignes du menu du tri : celui en cours est coché, avec son sens.
pub(super) fn lignes_du_tri(tri: Tri) -> Vec<LigneOption> {
    COLONNES[..AU_MENU]
        .iter()
        .map(|&colonne| LigneOption {
            libelle: match colonne {
                Colonne::Nom => "Nom",
                Colonne::Modifie => "Date",
                Colonne::Type => "Type",
                Colonne::Taille => "Taille",
                Colonne::Origine => "Emplacement d'origine",
                Colonne::Supprime => "Supprimé le",
                Colonne::Ouvert => "Ouvert le",
            }
            .into(),
            coche: colonne == tri.colonne,
            croissant: tri.croissant,
            ..LigneOption::default()
        })
        .collect()
}

/// Un réglage de l'affichage, que l'essai de fluidité fait et mesure.
pub enum Reglage {
    Vue(GenreVue),
    Taille(u16),
    Tri(Colonne),
    /// Un rectangle, du premier élément à cette part de la hauteur de la vue.
    Rectangle(f32),
    FinDuRectangle,
}

/// Règle ainsi l'affichage du panneau actif de la fenêtre `numero`.
pub fn regler_l_affichage(numero: u64, reglage: Reglage) {
    agir(numero, move |l| {
        let actif = l.nav.actif();
        match reglage {
            Reglage::Vue(genre) => l.changer_de_vue(actif, genre),
            Reglage::Taille(mini) => l.changer_de_taille(actif, mini),
            Reglage::Tri(colonne) => l.trier(actif, colonne),
            Reglage::Rectangle(part) => l.tirer_depuis_le_debut(part),
            Reglage::FinDuRectangle => l.finir_le_rectangle(),
        }
    });
}

/// La vue du panneau actif de la fenêtre `numero` ; `None` si elle n'existe plus ou qu'elle travaille.
pub fn vue_montree(numero: u64) -> Option<Vue> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    Some(liaison.nav.panneau().vue())
}

impl Liaison {
    /// L'onglet montré de ce côté passe à cette vue ; rien si c'est la sienne.
    pub(super) fn changer_de_vue(&mut self, cote: Cote, genre: GenreVue) {
        let actuel = (self.nav.rangee(cote)).map(|rangee| rangee.panneau().vue().genre);
        if actuel == Some(genre) {
            return;
        }
        self.regler_l_affichage(cote, |panneau| {
            let mut affichage = panneau.affichage();
            affichage.vue.genre = genre;
            panneau.poser_affichage(affichage);
        });
    }

    /// Ctrl+molette dans la liste de ce côté, de `delta` pixels : en miniatures, un cran en change la
    /// taille. Un pavé tactile y arrive par petits pas.
    pub(super) fn tourner_la_molette(&mut self, cote: Cote, delta: f32) {
        let Some(vue) = (self.nav.rangee(cote)).map(|rangee| rangee.panneau().vue()) else {
            return;
        };
        if vue.genre != GenreVue::Miniatures {
            return;
        }
        let crans = (self.vue_mut(cote)).map_or(0, |vue| vue.crans.ajouter(delta));
        if crans != 0 {
            self.changer_de_taille(cote, apres_des_crans(vue.mini, crans));
        }
    }

    /// Les miniatures de l'onglet montré de ce côté passent à cette largeur, bornée.
    pub(super) fn changer_de_taille(&mut self, cote: Cote, mini: u16) {
        let mini = borner_la_mini(mini);
        let actuelle = (self.nav.rangee(cote)).map(|rangee| rangee.panneau().vue().mini);
        if actuelle == Some(mini) {
            return;
        }
        self.regler_l_affichage(cote, |panneau| {
            let mut affichage = panneau.affichage();
            affichage.vue.mini = mini;
            panneau.poser_affichage(affichage);
        });
    }

    /// Trie la liste de ce côté par `colonne` ; celle du tri en cours en inverse le sens.
    pub(super) fn trier(&mut self, cote: Cote, colonne: Colonne) {
        self.regler_l_affichage(cote, |panneau| panneau.trier_par(colonne));
    }

    /// Règle l'affichage de l'onglet montré de ce côté. Un nom refusé, et rien ne change.
    pub(super) fn regler_l_affichage(&mut self, cote: Cote, regler: impl FnOnce(&mut Panneau)) {
        if !self.quitter_le_renommage() {
            return;
        }
        if let Some(rangee) = self.nav.rangee_mut(cote) {
            regler(rangee.panneau_mut());
        }
        self.montrer_panneau(cote);
    }

    /// La vue par défaut a changé : les listes dont le dossier n'est pas réglé la prennent.
    pub(super) fn suivre_la_vue_par_defaut(&mut self) {
        for cote in self.nav.suivre_la_vue_par_defaut() {
            self.montrer_panneau(cote);
        }
        self.montrer_actions();
    }

    /// Le bouton du tri, hors des Détails : son menu s'ouvre dessous, ou au-dessus sans place. Un
    /// second clic tombe sur le voile qui ferme le menu. Un renommage en cours se valide d'abord.
    pub(super) fn ouvrir_le_tri(&mut self) {
        if !self.quitter_le_renommage() {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            let vue = ui.invoke_vue_de_la_liste(cote_ui(self.nav.actif()));
            self.ouvrir_menu(GenreMenu::Tri, (vue.tri_x, vue.tri_bas), vue.tri_haut, None);
        }
    }

    /// La ligne de ce rang du menu d'options ouvert. Celui du tri se ferme, puis le choix se fait.
    pub(super) fn choisir_une_option(&mut self, rang: usize) {
        if self.genre_du_menu() == Some(GenreMenu::Options) {
            if self.se_choisit(rang) {
                self.regler_une_option(rang);
            }
            return;
        }
        self.fermer_menu_actions();
        if let Some(colonne) = colonne_de(rang) {
            self.trier(self.nav.actif(), colonne);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_menu_du_tri_coche_celui_en_cours() {
        let lignes = lignes_du_tri(Tri {
            colonne: Colonne::Type,
            croissant: false,
            ..Tri::default()
        });
        let vues: Vec<(&str, bool)> = (lignes.iter())
            .map(|l| (l.libelle.as_str(), l.coche))
            .collect();
        assert_eq!(
            vues,
            [
                ("Nom", false),
                ("Date", false),
                ("Type", true),
                ("Taille", false)
            ]
        );
        assert!(!lignes[2].croissant);
    }

    #[test]
    fn chaque_colonne_a_son_rang() {
        for (rang, &colonne) in COLONNES.iter().enumerate() {
            assert_eq!(rang_de(colonne), rang as i32);
            assert_eq!(colonne_de(rang), Some(colonne));
        }
        assert_eq!(colonne_de(COLONNES.len()), None);
    }
}
