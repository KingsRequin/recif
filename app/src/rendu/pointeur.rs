//! Les gestes du pointeur sur la fenêtre hors écran : le clic, le survol, l'appui, le relâché et la
//! molette, aux événements que Windows donnerait à la vraie.

use slint::LogicalPosition;
use slint::platform::{Key, PointerEventButton, WindowEvent};

use super::Rendu;
use super::exterieur_fictif::fictif;
use super::scenario::Appui;
use crate::fenetre::{appuis, molette};

impl Rendu<'_> {
    pub(super) fn cliquer(&self, x: f32, y: f32, button: PointerEventButton, maj: bool) {
        let position = LogicalPosition::new(x, y);
        let clic = [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ];
        self.en_tenant(maj, false, &clic);
    }

    pub(super) fn survoler(&mut self, x: f32, y: f32, ctrl: bool) {
        self.pointeur = Some(self.en_pixels(x, y));
        let position = LogicalPosition::new(x, y);
        self.en_tenant(false, ctrl, &[WindowEvent::PointerMoved { position }]);
    }

    pub(super) fn appuyer(&self, appui: &Appui) {
        let position = LogicalPosition::new(appui.x, appui.y);
        let button = appui.bouton;
        let evenements = [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
        ];
        self.en_tenant(appui.maj, appui.ctrl, &evenements);
    }

    pub(super) fn relacher(
        &mut self,
        x: f32,
        y: f32,
        button: PointerEventButton,
    ) -> Result<(), String> {
        fictif()?.pointeur.set(self.en_pixels(x, y));
        let position = LogicalPosition::new(x, y);
        self.donner(&WindowEvent::PointerReleased { position, button });
        self.ouvrir_les_demandees()
    }

    /// Un coup de molette de `pas` pixels ; avec Ctrl, le coup à vide de la vraie fenêtre d'abord.
    pub(super) fn tourner_la_molette(&self, x: f32, y: f32, pas: f32, maj: bool, ctrl: bool) {
        let position = LogicalPosition::new(x, y);
        let mut coups = vec![WindowEvent::PointerMoved { position }];
        if ctrl {
            coups.push(molette::coup_a_vide(position));
        }
        coups.push(WindowEvent::PointerScrolled {
            position,
            delta_x: 0.0,
            delta_y: pas,
        });
        self.en_tenant(maj, ctrl, &coups);
    }

    /// Ce point de la fenêtre, en pixels physiques.
    fn en_pixels(&self, x: f32, y: f32) -> (i32, i32) {
        let physique = |l: f32| (l * self.echelle).round() as i32;
        (physique(x), physique(y))
    }

    /// Ces événements, Maj et Ctrl tenues ou non pendant ce temps.
    fn en_tenant(&self, maj: bool, ctrl: bool, evenements: &[WindowEvent]) {
        let tenues = [(maj, Key::Shift), (ctrl, Key::Control)];
        let tenir = |pressee| {
            for (_, touche) in tenues.iter().filter(|(tenue, _)| *tenue) {
                self.clavier(char::from(*touche), pressee);
            }
        };
        tenir(true);
        for evenement in evenements {
            self.donner(evenement);
        }
        tenir(false);
    }

    /// Un appui et un relâché se comptent, comme dans la vraie fenêtre.
    fn donner(&self, evenement: &WindowEvent) {
        if let WindowEvent::PointerPressed { .. } | WindowEvent::PointerReleased { .. } = evenement
        {
            appuis::noter();
        }
        self.fenetre.dispatch_event(evenement.clone());
    }
}
