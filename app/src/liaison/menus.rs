//! Les menus d'actions d'une fenêtre : « Plus » dans la barre du bas, et le clic droit (et la
//! touche Menu, Maj+F10). Leurs actions passent par [`Liaison::action`]. Le menu
//! d'un dépôt au bouton droit (`depot::menu`), celui d'une page de la barre latérale (`pages`) ou d'un favori (`favoris`),
//! celui du tri (`vues`) et celui des options d'affichage (`options`) s'ouvrent par ici aussi. Celui de Windows est à part
//! (`windows`).

pub(super) mod favoris;
mod lieu;
mod lignes;
pub(super) mod options;
mod pages;
mod sous_menus;
mod windows;

use recif_core::depot::EffetsDepot;
use recif_core::disposition::Cote;
use recif_core::distant::Alias;
use recif_core::pages::IdPage;
use recif_core::selection::Modificateurs;
use recif_ui::{ActionUi, GenreMenuUi, LigneAction};
use slint::LogicalPosition;

use super::actions::depuis_ui;
use super::depot::menu::{DepotPropose, effet_choisi, vues_du_depot};
use super::docker::menu::{vues_de_docker, vues_du_serveur};
use super::vues::lignes_du_tri;
use super::{Liaison, cote_ui};
use crate::actions::ailleurs::SEULEMENT_SUR_CE_PC;
use crate::actions::chantier::Origine;
use crate::actions::{
    CibleMenu, Contexte, ligne_suivante, lignes_de_la_barre, lignes_du_menu, lignes_du_plus,
};
use crate::modeles::poser;
use crate::navigation::{Effets, Evenement};
use crate::panneau::{IdDeLigne, Panneau};
use crate::reglages::cibles::Cible;
use lieu::LieuDuMenu;
use lignes::actives;
pub(super) use lignes::vues_des_lignes;
use options::lignes_des_options;

const MENU_PERIME: &str = "La liste a changé sous le menu : rien n'a été fait.";

/// Le menu d'actions ouvert d'une fenêtre : d'où il vient, et lesquelles de ses lignes se
/// choisissent, refaites quand ce qui est choisi, le presse-papiers ou le chantier changent.
pub(super) struct MenuOuvert {
    genre: GenreMenu,
    actives: Vec<bool>,
    lieu: LieuDuMenu,
    /// La liste dont ses lignes disent les gestes : « Retirer des Récents » n'est jamais « Supprimer ».
    origine: Origine,
    /// La page sur laquelle le menu s'est ouvert : dans la barre latérale, ou au fond de sa liste.
    page: Option<IdPage>,
    /// Le serveur de la barre latérale sur lequel le menu s'est ouvert.
    pub(super) serveur: Option<Alias>,
    /// Le favori de la barre latérale sur lequel le menu s'est ouvert.
    favori: Option<Cible>,
    /// La ligne des conteneurs d'un serveur sur laquelle le menu s'est ouvert.
    pub(super) de_docker: Option<IdDeLigne>,
    /// Le dépôt que propose le menu d'un dépôt au bouton droit.
    pub(super) depot: Option<DepotPropose>,
}

/// D'où vient un menu d'actions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum GenreMenu {
    /// « Plus », dans la barre du bas.
    Plus,
    /// Le clic droit (ou Menu, Maj+F10) sur `cible`, au point `pointeur` de la fenêtre : « Plus
    /// d'options » y ouvre le menu de Windows, sur la même cible.
    Clic {
        cible: CibleMenu,
        pointeur: (f32, f32),
    },
    /// Un dépôt de fichiers au bouton droit : les effets qu'il propose, et celui en gras.
    Depot {
        deplacer: bool,
        copier: bool,
        defaut: EffetsDepot,
    },
    /// Le clic droit sur une page de la barre latérale (`MenuOuvert::page`) ; `reservee` : Projets ou Jeux.
    Page { reservee: bool },
    /// Le projet, ou le conteneur, choisi chez un serveur (`docker::menu`).
    Docker,
    /// Le clic droit sur un serveur de la barre latérale (`MenuOuvert::serveur`).
    Serveur,
    /// Le clic droit sur un favori de la barre latérale (`MenuOuvert::favori`), le `premier` ou le `dernier` de la liste.
    Favori { premier: bool, dernier: bool },
    /// Le tri d'une liste hors des Détails : des options à coche, et non des actions.
    Tri,
    /// Les options d'affichage, dont le bouton est dans la barre du bas.
    Options,
}

impl GenreMenu {
    /// Le même, tel que Slint le nomme.
    fn ui(self) -> GenreMenuUi {
        match self {
            GenreMenu::Plus => GenreMenuUi::Plus,
            GenreMenu::Clic { .. }
            | GenreMenu::Depot { .. }
            | GenreMenu::Page { .. }
            | GenreMenu::Docker
            | GenreMenu::Serveur
            | GenreMenu::Favori { .. } => GenreMenuUi::Actions,
            GenreMenu::Tri => GenreMenuUi::Tri,
            GenreMenu::Options => GenreMenuUi::Affichage,
        }
    }

    /// Ses actions dans ce panneau, telles que Slint les dessine ; aucune pour des options.
    fn vues(self, c: &Contexte, panneau: &Panneau) -> Vec<LigneAction> {
        match self {
            GenreMenu::Plus => vues_des_lignes(&lignes_du_plus(c)),
            GenreMenu::Clic { cible, .. } => vues_des_lignes(&lignes_du_menu(cible, c)),
            GenreMenu::Depot {
                deplacer,
                copier,
                defaut,
            } => vues_du_depot(deplacer, copier, defaut),
            GenreMenu::Page { reservee } => pages::vues_d_une_page(reservee),
            GenreMenu::Docker => vues_de_docker(panneau),
            GenreMenu::Serveur => vues_du_serveur(),
            GenreMenu::Favori { premier, dernier } => favoris::vues_d_un_favori(premier, dernier),
            GenreMenu::Tri | GenreMenu::Options => Vec::new(),
        }
    }
}

impl Liaison {
    /// Les boutons de la barre du bas et le menu d'actions ouvert, d'après la sélection, le
    /// presse-papiers et le chantier.
    pub(crate) fn montrer_actions(&mut self) {
        // Un bouton de la souris, un geste ou une autre fenêtre changent d'endroit sans passer par le menu.
        if (self.menu_actions.as_ref()).is_some_and(|menu| !menu.lieu.tient(&self.nav)) {
            self.fermer_menu_actions();
        }
        self.suivre_le_menu_de_docker();
        let c = self.contexte();
        poser(&self.modele_barre, vues_des_lignes(&lignes_de_la_barre(&c)));
        if let Some(genre) = self.genre_du_menu() {
            let actives = self.poser_les_lignes(genre, &c);
            self.poser_les_sous_menus(genre);
            if let Some(menu) = &mut self.menu_actions {
                menu.actives = actives;
            }
        }
    }

    /// D'où vient le menu ouvert, s'il y en a un.
    pub(super) fn genre_du_menu(&self) -> Option<GenreMenu> {
        self.menu_actions.as_ref().map(|menu| menu.genre)
    }

    /// La ligne de ce rang du menu ouvert n'est pas éteinte.
    pub(super) fn se_choisit(&self, rang: usize) -> bool {
        (self.menu_actions.as_ref()).is_some_and(|menu| menu.actives.get(rang) == Some(&true))
    }

    /// Les lignes du menu `genre`, dans son modèle ; rend celles qui se choisissent.
    fn poser_les_lignes(&self, genre: GenreMenu, c: &Contexte) -> Vec<bool> {
        let panneau = self.nav.panneau();
        let options = match genre {
            GenreMenu::Tri => Some(lignes_du_tri(panneau.tri())),
            GenreMenu::Options => {
                // Ses sous-dossiers ne se parcourent pas d'eux-mêmes.
                let refus = panneau.ailleurs().map(|_| SEULEMENT_SUR_CE_PC);
                let a_plat = (panneau.a_plat(), refus.unwrap_or_default());
                Some(lignes_des_options(&panneau.affichage(), a_plat))
            }
            _ => None,
        };
        if let Some(lignes) = options {
            let actives = lignes.iter().map(|l| l.pourquoi.is_empty()).collect();
            poser(&self.modele_options, lignes);
            return actives;
        }
        let mut vues = genre.vues(c, panneau);
        if let Some(page) = self.page_du_fond(genre) {
            vues.extend(pages::vues_au_fond(&page));
        }
        let actives = actives(&vues);
        poser(&self.modele_actions, vues);
        actives
    }

    /// « Plus » : son menu s'ouvre au-dessus du bouton, dont `x`, `y` est le coin haut-gauche
    /// dans la fenêtre. Un second clic tombe sur le fond qui ferme le menu. Un renommage en
    /// cours se valide d'abord.
    pub(super) fn ouvrir_plus(&mut self, x: f32, y: f32) {
        if !self.quitter_le_renommage() {
            return;
        }
        self.ouvrir_menu(GenreMenu::Plus, (x, y), y, None);
    }

    /// Le clic droit sur la ligne `i` de ce côté, au point (`x`, `y`) de la fenêtre : une ligne qui n'est
    /// pas choisie est choisie seule d'abord (R70 : « Ouvrir » du menu vise alors cette ligne,
    /// R146), une ligne choisie garde la sélection (R189). Puis le menu d'actions s'ouvre au
    /// point ou, Maj tenue (`etendu`), le menu de Windows avec ses verbes étendus (R60). Un
    /// renommage en cours se valide d'abord ; refusé, rien ne s'ouvre (R150).
    pub(super) fn menu_ligne(&mut self, cote: Cote, i: usize, x: f32, y: f32, etendu: bool) {
        if self.boite.is_some() {
            return;
        }
        let Some(i) = self.prendre_la_ligne(cote, i) else {
            return;
        };
        let choisie = {
            let contenu = self.nav.panneau().contenu();
            contenu
                .entrees()
                .get(i)
                .map(|entree| contenu.selection.est_choisi(&entree.nom))
        };
        match choisie {
            None => return,
            Some(false) => self.faire(|nav| nav.cliquer(i, Modificateurs::default())),
            Some(true) => {}
        }
        self.ouvrir_le_clic(CibleMenu::Lignes, (x, y), y, etendu);
    }

    /// Le clic droit sur le fond de la liste, au point (`x`, `y`) de la fenêtre : la sélection
    /// se vide, puis le menu du fond s'ouvre (le menu de Windows du dossier, Maj tenue). Mêmes
    /// règles que [`Liaison::menu_ligne`].
    pub(super) fn menu_fond(&mut self, x: f32, y: f32, etendu: bool) {
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return;
        }
        self.faire(|nav| nav.panneau_mut().vider_le_choix());
        self.ouvrir_le_clic(CibleMenu::Fond, (x, y), y, etendu);
    }

    /// La touche Menu ou Maj+F10 (le renommage déjà validé) : le menu d'actions des éléments
    /// choisis, sous la ligne du curseur, ou au-dessus d'elle s'il ne tient pas dessous ; sans choix, celui
    /// du fond, en haut de la liste (R60, R188, R200).
    pub(super) fn menu_au_clavier(&mut self) {
        if let Some((cible, pointeur, haut)) = self.au_clavier() {
            self.ouvrir_le_clic(cible, pointeur, haut, false);
        }
    }

    /// Ce que vise un menu ouvert au clavier, et sa place : les éléments choisis, ou le fond
    /// sans choix ; sous la ligne du curseur, que la liste fait d'abord voir, ou en haut de la
    /// liste pour le fond ; puis le haut de cette ligne, que le menu ne couvre pas.
    pub(super) fn au_clavier(&mut self) -> Option<(CibleMenu, (f32, f32), f32)> {
        let ui = self.ui.upgrade()?;
        let (choisis, curseur) = {
            let contenu = self.nav.panneau().contenu();
            let choisis = contenu.selection.bilan().0;
            // Sans choix, le curseur gardé (R907) ne dit rien du fond.
            (choisis, contenu.curseur().filter(|_| choisis > 0))
        };
        let cible = if choisis > 0 {
            CibleMenu::Lignes
        } else {
            CibleMenu::Fond
        };
        let cote = self.nav.actif();
        if let Some(rang) = curseur {
            self.montrer_la_ligne(&ui, cote, rang);
        }
        let vue = ui.invoke_vue_de_la_liste(cote_ui(cote));
        let grille = self.vue(cote)?.liste.grille();
        let element = curseur.map(|rang| grille.place(rang)).unwrap_or_default();
        let haut = curseur.map_or(vue.y, |_| vue.y + element.y - vue.haut);
        let place = (
            vue.x + element.x + vue.retrait_du_menu,
            haut + element.hauteur,
        );
        Some((cible, place, haut))
    }

    /// Le menu du clic droit sur `cible`, au point `pointeur` (`haut` : le haut de ce qu'il ne
    /// couvre pas s'il s'ouvre au-dessus, voir [`Liaison::ouvrir_menu`]), ou le menu de Windows
    /// si `etendu`.
    fn ouvrir_le_clic(&mut self, cible: CibleMenu, pointeur: (f32, f32), haut: f32, etendu: bool) {
        // Rien n'a de menu au fond des conteneurs d'un serveur.
        if self.nav.panneau().docker().is_some() {
            return;
        }
        if etendu {
            self.plus_d_options(cible, pointeur, true);
        } else {
            self.ouvrir_menu(GenreMenu::Clic { cible, pointeur }, pointeur, haut, None);
        }
    }

    /// Ouvre le menu d'actions `genre` depuis `place` (pixels logiques de la fenêtre) : le
    /// pointeur du clic droit, le coin haut-gauche du bouton « Plus », ou le bord droit du menu des
    /// options et le haut de leur bouton. Slint le place d'après sa vraie taille, connue de lui seul
    /// (R194) : retourné vers la gauche, son bord droit est au pointeur. `haut` est le haut de
    /// ce qu'il ne couvre pas s'il s'ouvre au-dessus : la ligne d'un menu ouvert au clavier, le bouton
    /// du tri, le pointeur sinon (R200). Un menu d'un dépôt porte le dépôt qu'il propose (`depot`) ; le
    /// menu qu'il remplace ne fait plus rien.
    pub(super) fn ouvrir_menu(
        &mut self,
        genre: GenreMenu,
        place: (f32, f32),
        haut: f32,
        depot: Option<DepotPropose>,
    ) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let actives = self.poser_les_lignes(genre, &self.contexte());
        self.poser_les_sous_menus(genre);
        self.menu_actions = Some(MenuOuvert {
            genre,
            actives,
            lieu: LieuDuMenu::de(&self.nav),
            origine: self.origine(),
            page: self.page_du_fond(genre),
            serveur: None,
            favori: None,
            de_docker: None,
            depot,
        });
        ui.set_menu_actions_curseur(-1);
        ui.set_menu_actions_place(LogicalPosition::new(place.0, place.1));
        ui.set_menu_actions_haut(haut);
        ui.set_menu_genre(genre.ui());
    }

    /// La navigation reçoit `evenement`, et le menu ouvert suit le dossier dont l'écriture se corrige.
    pub(super) fn naviguer(&mut self, evenement: Evenement) -> Effets {
        let menu = self.menu_actions.as_mut().map(|menu| &mut menu.lieu);
        lieu::recevoir(&mut self.nav, menu, evenement)
    }

    /// `menu` reste à l'écran, trompé sur l'endroit : seule son origine le retient encore.
    #[cfg(test)]
    pub(super) fn remettre_le_menu(&mut self, menu: MenuOuvert) {
        let lieu = LieuDuMenu::de(&self.nav);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_menu_genre(menu.genre.ui());
        }
        self.menu_actions = Some(MenuOuvert { lieu, ..menu });
        self.montrer_actions();
    }

    pub(super) fn fermer_menu_actions(&mut self) {
        self.menu_actions = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_menu_genre(GenreMenuUi::Aucun);
        }
    }

    /// ↑ ↓ Début Fin dans le menu ouvert : le curseur va à la ligne active suivante après
    /// `depart`, dans le sens `sens` ; il ne bouge pas s'il n'y en a pas.
    pub(super) fn deplacer_menu_actions(&mut self, depart: i32, sens: i32) {
        let Some(menu) = &self.menu_actions else {
            return;
        };
        let suivante = ligne_suivante(&menu.actives, depart as isize, sens as isize);
        if let (Some(i), Some(ui)) = (suivante, self.ui.upgrade()) {
            ui.set_menu_actions_curseur(i32::try_from(i).unwrap_or(-1));
        }
    }

    /// Un clic dans la barre ou un menu : le menu se ferme, puis l'action se fait, depuis le
    /// clic droit qui a ouvert le menu s'il y en a un. Un choix du menu d'un dépôt fait (ou
    /// abandonne) ce dépôt ; un choix du menu d'une page vise cette page. Un menu resté ouvert alors que la
    /// liste n'est plus la même ne fait rien, et le dit : le geste ne serait plus celui de sa ligne.
    pub(super) fn choisir_action(&mut self, action: ActionUi) {
        if let Some(effet) = effet_choisi(action) {
            self.choisir_au_depot(effet);
            return;
        }
        if let Some(choix) = pages::choix_de_page(action) {
            self.choisir_pour_la_page(choix);
            return;
        }
        match self.genre_du_menu() {
            Some(GenreMenu::Docker) => return self.choisir_pour_docker(action),
            Some(GenreMenu::Serveur) => return self.choisir_pour_le_serveur(action),
            Some(GenreMenu::Favori { .. }) => return self.choisir_pour_le_favori(action),
            _ => {}
        }
        let clic = match self.genre_du_menu() {
            Some(GenreMenu::Clic { cible, pointeur }) => Some((cible, pointeur)),
            _ => None,
        };
        let perime = (self.menu_actions.as_ref())
            .is_some_and(|menu| menu.origine != self.origine() || !menu.lieu.tient(&self.nav));
        self.fermer_menu_actions();
        if perime {
            return self.dire(MENU_PERIME.to_owned());
        }
        if let Some(action) = depuis_ui(action) {
            self.action_du_menu(action, clic);
        }
    }
}

#[cfg(test)]
mod tests;
