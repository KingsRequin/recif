//! Les gestes du clavier sur la fenêtre hors écran, aux événements que Windows donnerait à la vraie.

use slint::SharedString;
use slint::platform::{Key, WindowEvent};

use super::Rendu;
use super::exterieur_fictif::fictif;

impl Rendu<'_> {
    /// La touche `texte`, répétée `repetitions` fois, sous Ctrl, Maj et Alt tenues ou non.
    pub(super) fn presser(
        &self,
        texte: char,
        [ctrl, maj, alt]: [bool; 3],
        repetitions: u32,
    ) -> Result<(), String> {
        let tenues: Vec<char> = [(ctrl, Key::Control), (maj, Key::Shift), (alt, Key::Alt)]
            .into_iter()
            .filter(|(tenue, _)| *tenue)
            .map(|(_, touche)| touche.into())
            .collect();
        for &touche in &tenues {
            self.clavier(touche, true);
        }
        fictif()?.alt_tenu.set(alt);
        self.clavier(texte, true);
        for _ in 0..repetitions {
            self.fenetre.dispatch_event(WindowEvent::KeyPressRepeated {
                text: SharedString::from(texte),
            });
        }
        self.clavier(texte, false);
        fictif()?.alt_tenu.set(false);
        for &touche in tenues.iter().rev() {
            self.clavier(touche, false);
        }
        Ok(())
    }

    pub(super) fn taper(&self, touche: char) {
        self.clavier(touche, true);
        self.clavier(touche, false);
    }

    pub(super) fn clavier(&self, touche: char, pressee: bool) {
        let text = SharedString::from(touche);
        self.fenetre.dispatch_event(if pressee {
            WindowEvent::KeyPressed { text }
        } else {
            WindowEvent::KeyReleased { text }
        });
    }
}
