//! La plateforme Slint du rendu hors écran : une fenêtre du moteur logiciel qui ne dessine que
//! dans un tampon (`MinimalSoftwareWindow`), une file pour `invoke_from_event_loop`, et une
//! horloge propre au rendu. Aucune fenêtre Windows, aucun accès au presse-papiers (les
//! méthodes par défaut de Slint n'y font rien). API vérifiée dans les sources de Slint 1.19.1
//! (`i-slint-core/platform.rs`, `i-slint-renderer-software/minimal_software_window.rs`).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};
use slint::{EventLoopError, PlatformError};

/// Une fonction remise à la boucle par `slint::invoke_from_event_loop`, d'un fil quelconque.
type Travail = Box<dyn FnOnce() + Send>;

/// Ce que les autres fils remettent au fil du rendu.
#[derive(Default)]
pub struct FileDeTravaux {
    etat: Mutex<EtatFile>,
    reveil: Condvar,
}

#[derive(Default)]
struct EtatFile {
    travaux: VecDeque<Travail>,
    /// `slint::quit_event_loop` a été appelé.
    quitter: bool,
}

impl FileDeTravaux {
    fn etat(&self) -> MutexGuard<'_, EtatFile> {
        // Rien ne panique verrou tenu : un verrou empoisonné reste utilisable.
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Les travaux remis jusqu'ici, dans l'ordre ; la file se vide.
    pub fn prendre(&self) -> Vec<Travail> {
        self.etat().travaux.drain(..).collect()
    }

    /// Vrai si aucun travail n'attend.
    pub fn vide(&self) -> bool {
        self.etat().travaux.is_empty()
    }

    /// Attend un travail au plus `delai` (sans attendre s'il y en a déjà un).
    pub fn attendre(&self, delai: Duration) {
        let etat = self.etat();
        if etat.travaux.is_empty() {
            let _ = self
                .reveil
                .wait_timeout(etat, delai)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Vrai si quelqu'un a demandé l'arrêt de la boucle.
    pub fn arret_demande(&self) -> bool {
        self.etat().quitter
    }
}

/// Le mandataire de la boucle d'événements : `invoke_from_event_loop` met la fonction dans la
/// file, `quit_event_loop` lève un drapeau.
struct Mandataire(Arc<FileDeTravaux>);

impl EventLoopProxy for Mandataire {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.0.etat().quitter = true;
        self.0.reveil.notify_all();
        Ok(())
    }

    fn invoke_from_event_loop(&self, travail: Travail) -> Result<(), EventLoopError> {
        self.0.etat().travaux.push_back(travail);
        self.0.reveil.notify_all();
        Ok(())
    }
}

/// L'horloge du rendu : elle part de zéro et n'avance que par [`Horloge::avancer`]. Les
/// animations, minuteries et le double-clic ne dépendent donc que des gestes du scénario.
#[derive(Clone, Default)]
pub struct Horloge(Rc<Cell<Duration>>);

impl Horloge {
    pub fn avancer(&self, duree: Duration) {
        self.0.set(self.0.get() + duree);
    }

    pub fn maintenant(&self) -> Duration {
        self.0.get()
    }
}

/// Ce que le rendu garde de la plateforme une fois posée.
pub struct Commandes {
    pub file: Arc<FileDeTravaux>,
    pub horloge: Horloge,
    /// La dernière fenêtre créée par Slint.
    pub fenetre: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>,
}

struct Plateforme {
    file: Arc<FileDeTravaux>,
    horloge: Horloge,
    fenetre: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>,
}

impl Platform for Plateforme {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        // Chaque image est redessinée en entier dans un tampon neuf.
        let fenetre = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        *self.fenetre.borrow_mut() = Some(fenetre.clone());
        Ok(fenetre)
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Mandataire(self.file.clone())))
    }

    fn duration_since_start(&self) -> Duration {
        self.horloge.maintenant()
    }

    /// Le curseur de texte ne clignote pas : toujours visible, il se voit sur chaque image.
    fn cursor_flash_cycle(&self) -> Duration {
        Duration::ZERO
    }
}

/// Pose la plateforme du rendu : avant toute autre chose de Slint, une fois par processus. Son
/// horloge est aussi celle de l'aperçu (R297) : un GIF animé n'avance que par les gestes, et un
/// modèle 3D qu'on tient se dessine net, comme s'il ne prenait aucun temps.
pub fn poser() -> Result<Commandes, slint::platform::SetPlatformError> {
    let commandes = Commandes {
        file: Arc::default(),
        horloge: Horloge::default(),
        fenetre: Rc::default(),
    };
    slint::platform::set_platform(Box::new(Plateforme {
        file: commandes.file.clone(),
        horloge: commandes.horloge.clone(),
        fenetre: commandes.fenetre.clone(),
    }))?;
    let horloge = commandes.horloge.clone();
    crate::apercu::horloge::poser(Rc::new(move || horloge.maintenant()));
    crate::apercu::horloge::poser_la_duree_des_dessins(0);
    Ok(commandes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_file_rend_les_travaux_dans_l_ordre_et_note_l_arret() {
        let file = Arc::new(FileDeTravaux::default());
        let mandataire = Mandataire(file.clone());
        let (envoi, reception) = std::sync::mpsc::channel();
        for n in 0..3 {
            let envoi = envoi.clone();
            let fil = std::thread::spawn({
                let file = file.clone();
                move || {
                    Mandataire(file)
                        .invoke_from_event_loop(Box::new(move || envoi.send(n).unwrap()))
                        .unwrap();
                }
            });
            fil.join().unwrap();
        }
        assert!(!file.vide());
        // Un travail en attente : pas d'attente.
        file.attendre(Duration::from_secs(30));
        for travail in file.prendre() {
            travail();
        }
        assert_eq!(reception.try_iter().collect::<Vec<_>>(), [0, 1, 2]);
        assert!(file.vide());
        assert!(!file.arret_demande());
        mandataire.quit_event_loop().unwrap();
        assert!(file.arret_demande());
    }

    #[test]
    fn l_horloge_n_avance_que_quand_on_la_pousse() {
        let horloge = Horloge::default();
        assert_eq!(horloge.maintenant(), Duration::ZERO);
        horloge.clone().avancer(Duration::from_millis(300));
        horloge.avancer(Duration::from_secs(1));
        assert_eq!(horloge.maintenant(), Duration::from_millis(1300));
    }
}
