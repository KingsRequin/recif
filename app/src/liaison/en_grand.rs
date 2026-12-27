//! La vue en grand d'une fenêtre, côté liaison (R286, R292) : Espace ou le bouton du panneau
//! l'ouvrent sur le fichier choisi, les flèches passent au fichier voisin, que la sélection de la
//! liste suit, et Échap ou Espace en reviennent. Rien ne se fait derrière elle : ni touche, ni
//! bouton de la souris, ni dépôt.

use recif_core::apercu::{Sujet, voisin};
use recif_core::selection::Modificateurs;
use recif_ui::{ApercuUi, FenetrePrincipale};
use slint::ComponentHandle;

use super::{Liaison, agir};
use crate::actions::Action;
use crate::apercu::Visibilite;
use crate::clavier::{ToucheGrand, touche_en_grand};

/// Les rappels de la vue en grand de `ui`, pour la fenêtre `numero`.
pub(super) fn brancher_la_vue_en_grand(ui: &FenetrePrincipale, numero: u64) {
    let apercu = ui.global::<ApercuUi>();
    apercu.on_ouvrir_grand(move || {
        agir(numero, |liaison| {
            if liaison.quitter_le_renommage() {
                liaison.ouvrir_en_grand();
            }
        });
    });
    apercu.on_fermer_grand(move || agir(numero, Liaison::fermer_en_grand));
    apercu.on_voisin(move |pas| {
        agir(numero, move |liaison| {
            liaison.passer_au_voisin(pas as isize)
        });
    });
    // Une touche se décide tout de suite (Slint attend la réponse), puis s'applique quand la
    // fenêtre est libre, comme celles de la liste.
    apercu.on_touche_grand(move |texte, ctrl, maj, alt| {
        let Some(touche) = touche_en_grand(&texte, ctrl, maj, alt) else {
            return false;
        };
        agir(numero, move |liaison| liaison.touche_en_grand(touche));
        true
    });
}

impl Liaison {
    pub(super) fn touche_en_grand(&mut self, touche: ToucheGrand) {
        match touche {
            ToucheGrand::Fermer => self.fermer_en_grand(),
            ToucheGrand::Voisin(pas) => self.passer_au_voisin(pas),
            ToucheGrand::Ouvrir => self.action(Action::Ouvrir),
            ToucheGrand::Copier => self.action(Action::Copier),
        }
    }

    /// Ouvre la vue en grand sur le fichier choisi ; sans effet sur un dossier, plusieurs
    /// éléments ou rien. Le cadre change avant que l'aperçu ne se voie : une seule lecture part,
    /// même panneau fermé. C'est un geste : un élément collé qui arrive ensuite ne prend pas la
    /// place du fichier montré (R165). Un avis déjà dit dans la barre d'état s'en va : la tête de la vue
    /// ne redit que ceux qui viennent ensuite (R497).
    pub(super) fn ouvrir_en_grand(&mut self) {
        if self.apercu.en_grand() || !self.un_fichier_est_montre() {
            return;
        }
        self.nav.panneau_mut().noter_un_geste();
        self.apercu.ouvrir_en_grand();
        self.oublier_l_avis();
        self.montrer_la_vue_en_grand();
        self.demander_l_element_distant();
    }

    /// Ferme la vue en grand : le panneau reprend le fichier, s'il se voit ; sinon l'aperçu se
    /// cache d'abord, et rien ne se relit pour lui.
    pub(super) fn fermer_en_grand(&mut self) {
        if !self.apercu.en_grand() {
            return;
        }
        let visibilite = self.panneau_apercu.visibilite(false);
        if visibilite != Visibilite::Vu {
            self.apercu.voir(visibilite);
        }
        self.apercu.fermer_en_grand();
        self.montrer_la_vue_en_grand();
    }

    /// Le sujet de l'aperçu a pu changer, ou la liste autour de lui : la vue en grand ouverte se
    /// ferme s'il n'est plus un fichier (supprimé, autre onglet), et ses flèches suivent.
    pub(super) fn suivre_la_vue_en_grand(&mut self) {
        if !self.apercu.en_grand() {
            return;
        }
        if self.un_fichier_est_montre() {
            self.montrer_les_fleches();
        } else {
            self.fermer_en_grand();
        }
    }

    /// Passe au fichier voisin, après celui de la vue (`pas` positif) ou avant : il devient le
    /// choix de la liste, qui le fait voir. Il se cherche par rang dans la liste montrée (triée,
    /// filtrée), jamais par un nom affiché (R85).
    fn passer_au_voisin(&mut self, pas: isize) {
        if !self.apercu.en_grand() {
            return;
        }
        let Some(rang) = self.voisin_du_choix(pas) else {
            return;
        };
        self.faire(|nav| nav.cliquer(rang, Modificateurs::default()));
        if let Some(ui) = self.ui.upgrade() {
            self.montrer_la_ligne(&ui, self.nav.actif(), rang);
        }
    }

    fn voisin_du_choix(&self, pas: isize) -> Option<usize> {
        let contenu = self.nav.panneau().contenu();
        let courant = contenu.selection.seul_choisi(contenu.entrees())?;
        voisin(contenu.entrees(), courant, pas)
    }

    /// Un fichier distant s'y montre avant d'être venu : les flèches y passent de l'un à l'autre.
    fn un_fichier_est_montre(&self) -> bool {
        match &self.apercu.etat().sujet {
            Sujet::Fichier { .. } => true,
            Sujet::Absent { element, .. } => element.ailleurs.is_some() && !element.est_dossier,
            _ => false,
        }
    }

    /// Slint montre ou retire la vue en grand, telle que l'aperçu la tient, et l'aperçu se voit
    /// ou non avec elle.
    fn montrer_la_vue_en_grand(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<ApercuUi>().set_en_grand(self.apercu.en_grand());
        }
        self.quitter_le_texte();
        self.montrer_les_fleches();
        self.suivre_la_visibilite();
    }

    fn montrer_les_fleches(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<ApercuUi>()
                .set_a_des_voisins(self.voisin_du_choix(1).is_some());
        }
    }
}
