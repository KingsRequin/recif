//! Le sous-menu d'« Ajouter à une page » : les pages, et ce que chacune a des éléments choisis. Et le menu du
//! clic droit sur une page de la barre latérale.

use recif_core::pages::{IdPage, Presence};
use recif_ui::{ActionUi, LigneAction, PageDuMenu, PagesDuMenu, PresenceUi};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::GenreMenu;
use crate::actions::CibleMenu;
use crate::barre_laterale::pages::signe;
use crate::liaison::Liaison;
use crate::modeles::poser;
use crate::{jeux, pages};

fn presence_ui(presence: Presence) -> PresenceUi {
    match presence {
        Presence::Aucun => PresenceUi::Aucun,
        Presence::Certains => PresenceUi::Certains,
        Presence::Tous => PresenceUi::Tous,
    }
}

const TOUJOURS_LA: &str = "Projets et Jeux restent toujours";
const PAS_LUES: &str = "Le fichier des pages ne se lit pas encore";

/// Ce que propose le menu d'une page.
#[derive(Clone, Copy)]
pub(super) enum ChoixDePage {
    Ouvrir { nouvel_onglet: bool },
    Modifier,
    Supprimer,
}

/// Le choix que nomme `action` ; `None` pour une autre action.
pub(super) fn choix_de_page(action: ActionUi) -> Option<ChoixDePage> {
    let ouvrir = |nouvel_onglet| Some(ChoixDePage::Ouvrir { nouvel_onglet });
    match action {
        ActionUi::OuvrirLaPage => ouvrir(false),
        ActionUi::OuvrirLaPageDansUnOnglet => ouvrir(true),
        ActionUi::ModifierLaPage => Some(ChoixDePage::Modifier),
        ActionUi::SupprimerLaPage => Some(ChoixDePage::Supprimer),
        _ => None,
    }
}

fn ligne(action: ActionUi, libelle: &str, refus: Option<&str>) -> LigneAction {
    LigneAction {
        action,
        libelle: libelle.into(),
        active: refus.is_none(),
        pourquoi: refus.unwrap_or_default().into(),
        ..LigneAction::default()
    }
}

/// Un séparateur, puis ce qui change une page ; `modifier` : ce que dit la première ligne. Projets et Jeux ne se
/// suppriment pas (R1213), et rien ne change tant que les pages ne se sont pas laissé lire.
fn changer_une_page(modifier: &str, reservee: bool) -> [LigneAction; 3] {
    let pas_lues = pages::avec(|_| ()).err().map(|_| PAS_LUES);
    let gardee = reservee.then_some(TOUJOURS_LA).or(pas_lues);
    [
        LigneAction {
            separateur: true,
            ..LigneAction::default()
        },
        ligne(ActionUi::ModifierLaPage, modifier, pas_lues),
        LigneAction {
            danger: true,
            ..ligne(ActionUi::SupprimerLaPage, "Supprimer la page", gardee)
        },
    ]
}

/// Les lignes du menu d'une page de la barre latérale.
pub(super) fn vues_d_une_page(reservee: bool) -> Vec<LigneAction> {
    let dans_un_onglet = ActionUi::OuvrirLaPageDansUnOnglet;
    let mut vues = vec![
        ligne(ActionUi::OuvrirLaPage, "Ouvrir", None),
        ligne(dans_un_onglet, "Ouvrir dans un nouvel onglet", None),
    ];
    vues.extend(changer_une_page("Modifier…", reservee));
    vues
}

/// Ce que le menu du fond de `page` a de plus que celui d'un dossier.
pub(super) fn vues_au_fond(page: &IdPage) -> [LigneAction; 3] {
    changer_une_page("Modifier la page…", page.est_reservee())
}

impl Liaison {
    /// La page que montre la liste, si le menu `genre` est celui de son fond ; `None` si elle n'existe plus.
    pub(super) fn page_du_fond(&self, genre: GenreMenu) -> Option<IdPage> {
        let au_fond = matches!(
            genre,
            GenreMenu::Clic {
                cible: CibleMenu::Fond,
                ..
            }
        );
        let page = self.nav.panneau().page_de_la_liste().filter(|_| au_fond)?;
        let partie = pages::avec(|pages| pages.page(page).is_none()) == Ok(true);
        (!partie).then(|| page.clone())
    }

    /// Le clic droit sur la page `id` de la barre latérale, au point (`x`, `y`) de la fenêtre.
    pub(in crate::liaison) fn menu_de_la_page(&mut self, id: IdPage, x: f32, y: f32) {
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return;
        }
        let reservee = id.est_reservee();
        self.ouvrir_menu(GenreMenu::Page { reservee }, (x, y), y, None);
        if let Some(menu) = &mut self.menu_actions {
            menu.page = Some(id);
        }
    }

    /// Une ligne du menu d'une page : le menu se ferme, et la page visée est celle du clic, même si la barre a
    /// changé depuis.
    pub(super) fn choisir_pour_la_page(&mut self, choix: ChoixDePage) {
        let page = self.menu_actions.as_ref().and_then(|m| m.page.clone());
        self.fermer_menu_actions();
        let Some(page) = page else {
            return;
        };
        match choix {
            ChoixDePage::Ouvrir { nouvel_onglet } => self.ouvrir_la_page(page, nouvel_onglet),
            ChoixDePage::Modifier => self.modifier_la_page(page),
            ChoixDePage::Supprimer => self.demander_la_suppression_de_la_page(page),
        }
    }

    /// Les pages ont changé : le menu d'une page qui n'existe plus se ferme.
    pub(in crate::liaison) fn suivre_la_page_du_menu(&mut self) {
        let page = self.menu_actions.as_ref().and_then(|m| m.page.as_ref());
        if page.is_some_and(|id| pages::avec(|p| p.page(id).is_none()) == Ok(true)) {
            self.fermer_menu_actions();
        }
    }

    /// Les pages du sous-menu, avec leurs coches, si le menu `genre` en a un.
    pub(super) fn poser_les_pages_du_menu(&self, genre: GenreMenu) {
        let des_elements = matches!(
            genre,
            GenreMenu::Clic {
                cible: CibleMenu::Lignes,
                ..
            }
        );
        let Some(ui) = self.ui.upgrade().filter(|_| des_elements) else {
            return;
        };
        let chemins = self.chemins_choisis();
        let lues = pages::avec(|pages| {
            let presences = jeux::avec(|releve| pages.presences(&chemins, releve));
            let vues = pages.toutes().iter().zip(presences);
            vues.map(|(page, presence)| PageDuMenu {
                nom: page.nom.as_str().into(),
                signe: signe(page.picto, page.couleur),
                presence: presence_ui(presence),
            })
            .collect()
        });
        let vues: Vec<PageDuMenu> = lues.unwrap_or_default();
        let global = ui.global::<PagesDuMenu>();
        // Le même modèle, que les lignes déjà montrées gardent leur survol.
        match global.get_pages().as_any().downcast_ref::<VecModel<_>>() {
            Some(modele) => poser(modele, vues),
            None => global.set_pages(ModelRc::new(VecModel::from(vues))),
        }
    }

    /// Le menu se ferme, et cette page se coche ou se décoche.
    pub(in crate::liaison) fn choisir_une_page(&mut self, page: Option<IdPage>) {
        let ouvert = self.menu_actions.is_some();
        self.fermer_menu_actions();
        if let Some(page) = page.filter(|_| ouvert) {
            self.cocher_la_page(page);
        }
    }
}
