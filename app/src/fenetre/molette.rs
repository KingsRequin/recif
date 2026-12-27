//! Ctrl+molette juste après un défilement : pendant 800 ms, le `Flickable` de Slint 1.19 prend tout coup de
//! molette avant ses éléments, et la liste défilerait au lieu de changer la taille de ses miniatures. Un
//! coup d'aucune hauteur n'est pas pour lui : il lâche alors la molette, et ses éléments n'en font rien.
//!
//! Les essais de rendu ne couvrent que [`coup_a_vide`], pas [`suivre`] : sans winit, ils donnent la molette
//! à Slint eux-mêmes, en phase `Cancelled`, là où la vraie fenêtre la donne en phase `Moved`. Une mise à jour
//! de Slint demande donc un essai en vraie fenêtre : défiler, puis Ctrl+molette aussitôt.

use slint::platform::WindowEvent as Evenement;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{LogicalPosition, PhysicalPosition, Window};

use super::appuis;

/// Suit la souris et Ctrl de cette fenêtre : avant chaque Ctrl+molette, un coup à vide ; chaque appui et
/// chaque relâché se compte ([`appuis`]).
pub fn suivre(fenetre: &Window) {
    let mut ctrl = false;
    let mut place = LogicalPosition::default();
    fenetre.on_winit_window_event(move |fenetre, evenement| {
        match evenement {
            WindowEvent::ModifiersChanged(touches) => ctrl = touches.state().control_key(),
            WindowEvent::CursorMoved { position, .. } => {
                place = PhysicalPosition::new(position.x as i32, position.y as i32)
                    .to_logical(fenetre.scale_factor());
            }
            WindowEvent::MouseInput { .. } => appuis::noter(),
            WindowEvent::MouseWheel { .. } if ctrl => fenetre.dispatch_event(coup_a_vide(place)),
            _ => {}
        }
        EventResult::Propagate
    });
}

/// Un coup de molette d'aucune hauteur.
pub fn coup_a_vide(position: LogicalPosition) -> Evenement {
    Evenement::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: 0.0,
    }
}
