//! Ce qu'une fenêtre dit à la vie de l'appli, sans la connaître : ouvrir une autre fenêtre, et ce
//! que la session ou les dossiers doivent retenir a changé. La vie s'y branche ; le rendu hors écran, qui n'en a pas, y
//! branche la sienne.

use std::cell::RefCell;

use crate::journal;
use crate::navigation::decrit::FenetreDecrite;
use crate::reglages::Quoi;
use crate::theme;

pub struct Relais {
    /// Ouvre la fenêtre décrite, une fois rendue la main : celle qui le demande travaille encore.
    pub ouvrir: Box<dyn Fn(FenetreDecrite)>,
    /// Un onglet, son dossier, l'actif ou la disposition d'une fenêtre a changé. Elle travaille
    /// encore.
    pub session_changee: Box<dyn Fn()>,
    /// L'affichage que retient un dossier a changé (`crate::vues`). La fenêtre travaille encore.
    pub vues_changees: Box<dyn Fn()>,
    /// Les pages ont changé, ou viennent de se lire (`crate::pages`) : chaque fenêtre les suit. La fenêtre
    /// travaille peut-être encore.
    pub pages_changees: Box<dyn Fn()>,
    /// Des réglages ont changé (`crate::reglages`) : chaque fenêtre suit ceux-là. La fenêtre travaille peut-être
    /// encore.
    pub reglages_changes: Box<dyn Fn(Quoi)>,
    /// L'historique a changé (`crate::recents`) : chaque fenêtre qui le montre le suit. La fenêtre travaille
    /// peut-être encore.
    pub recents_changes: Box<dyn Fn()>,
    /// Un avis qu'aucun geste n'attend, dans la barre d'état de la fenêtre où est l'utilisateur.
    pub dire: Box<dyn Fn(&str)>,
    /// Cette fenêtre a pris le clavier : la dernière utilisée, c'est elle.
    pub activee: Box<dyn Fn(u64)>,
}

thread_local! {
    static RELAIS: RefCell<Option<Relais>> = const { RefCell::new(None) };
}

pub fn poser(relais: Relais) {
    RELAIS.replace(Some(relais));
}

/// Demande la fenêtre décrite ; faux si personne n'est branché pour l'ouvrir.
pub fn ouvrir_decrite(decrite: FenetreDecrite) -> bool {
    RELAIS.with_borrow(|relais| match relais {
        Some(relais) => {
            (relais.ouvrir)(decrite);
            true
        }
        None => {
            journal::avertissement("Fenêtre demandée, mais rien n'est branché pour l'ouvrir");
            false
        }
    })
}

/// Voir [`Relais::session_changee`] ; rien si personne n'est branché (un essai).
pub fn session_changee() {
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.session_changee)();
        }
    });
}

/// Voir [`Relais::pages_changees`] ; rien si personne n'est branché (un essai).
pub fn pages_changees() {
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.pages_changees)();
        }
    });
}

/// Le thème d'abord, qui a sa liste de fenêtres ; puis voir [`Relais::reglages_changes`] ; rien si personne n'est
/// branché (un essai).
pub fn reglages_changes(quoi: Quoi) {
    if quoi.theme {
        theme::choix_change();
    }
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.reglages_changes)(quoi);
        }
    });
}

/// Voir [`Relais::recents_changes`] ; rien si personne n'est branché (un essai).
pub fn recents_changes() {
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.recents_changes)();
        }
    });
}

/// Voir [`Relais::dire`] ; rien si personne n'est branché (un essai).
pub fn dire(texte: &str) {
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.dire)(texte);
        }
    });
}

/// Voir [`Relais::activee`] ; rien si personne n'est branché (un essai).
pub fn activee(numero: u64) {
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.activee)(numero);
        }
    });
}

/// Voir [`Relais::vues_changees`] ; rien si personne n'est branché (un essai).
pub fn vues_changees() {
    RELAIS.with_borrow(|relais| {
        if let Some(relais) = relais {
            (relais.vues_changees)();
        }
    });
}
