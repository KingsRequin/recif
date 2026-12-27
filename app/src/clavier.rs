//! Le clavier de la liste : les touches qu'elle prend, et ce qu'elles font à la sélection.
//!
//! Slint remet le texte de la touche (`Key.UpArrow`…) et ses modificateurs ; [`touche`] dit ce
//! que la liste en fait, sans rien toucher, pour que le rappel de Slint puisse répondre tout de
//! suite s'il la prend.

use recif_core::entree::Entree;
use recif_core::grille::{Grille, Sens};
use recif_core::raccourcis::{Commande, Portee, Raccourcis};
use recif_core::selection::Selection;
use recif_core::vues::GenreVue;
use slint::platform::Key;

use crate::actions::Action;
use crate::raccourcis::Frappe;

/// Ce qu'une touche fait dans la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touche {
    /// Flèches : l'élément voisin (R812) ; Maj étend la sélection.
    Fleche { sens: Sens, maj: bool },
    /// Alt+Maj+flèches, sur une page : les fiches choisies changent de place. `tenue` : la touche répète, et ce
    /// pas se défait avec les précédents.
    Ranger { sens: Sens, tenue: bool },
    /// Page préc. et Page suiv. : une page de rangées, dans la même colonne.
    Page { vers_le_bas: bool, maj: bool },
    /// Origine.
    Debut { maj: bool },
    /// Fin.
    Fin { maj: bool },
    /// Ctrl+A.
    Tout,
    /// Entrée : ouvre l'élément du curseur, s'il est choisi (`Selection::a_ouvrir`).
    Ouvrir,
    /// Relire le dossier.
    Actualiser,
    /// Une action sur les fichiers (Ctrl+X, supprimer, renommer…), menée par la liaison comme un clic
    /// dans la barre ou un menu. Elle ne touche pas à la sélection (R132).
    Action(Action),
    /// Menu ou Maj+F10 : le clic droit au clavier (tâche 11).
    MenuContextuel,
    /// Espace : le fichier choisi, sur toute la fenêtre (R286).
    EnGrand,
    /// Ouvre ou referme le second panneau (R613).
    Double,
    /// Change la disposition des deux panneaux (R606).
    Disposition,
    /// Tab : l'autre panneau devient l'actif (R607).
    AutrePanneau,
    /// La vue du panneau.
    Vue(GenreVue),
    /// Un caractère : il s'ajoute à la recherche du dossier, qui s'ouvre au besoin (R836).
    Ecrire(char),
    /// Échap : la recherche ouverte se ferme (R838).
    FermerRecherche,
}

/// Ce qu'une touche fait dans la vue en grand (R292).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToucheGrand {
    /// Échap ou Espace.
    Fermer,
    /// ← (-1) et → (1) : le fichier voisin.
    Voisin(isize),
    /// Entrée : le fichier, avec son appli.
    Ouvrir,
    /// Ctrl+C : le fichier, comme dans la liste.
    Copier,
}

/// La touche de la vue en grand que font `texte` et ses modificateurs ; `None` pour toute autre,
/// et avec un modificateur, sauf Ctrl+C : la vue n'en fait rien.
pub fn touche_en_grand(texte: &str, ctrl: bool, maj: bool, alt: bool) -> Option<ToucheGrand> {
    if ctrl && !maj && !alt && matches!(texte, "c" | "C") {
        return Some(ToucheGrand::Copier);
    }
    if ctrl || maj || alt {
        return None;
    }
    let est = |k: Key| texte.chars().eq([char::from(k)]);
    if est(Key::Escape) || est(Key::Space) {
        Some(ToucheGrand::Fermer)
    } else if est(Key::LeftArrow) {
        Some(ToucheGrand::Voisin(-1))
    } else if est(Key::RightArrow) {
        Some(ToucheGrand::Voisin(1))
    } else if est(Key::Return) {
        Some(ToucheGrand::Ouvrir)
    } else {
        None
    }
}

impl Touche {
    /// Ce que fait cette commande dans la liste ; `None` pour celles que la fenêtre mène avant elle
    /// (`liaison::rappels::raccourcis`).
    pub fn de(commande: Commande) -> Option<Self> {
        Some(match commande {
            Commande::Actualiser => Self::Actualiser,
            Commande::DoublePanneau => Self::Double,
            Commande::Disposition => Self::Disposition,
            Commande::VueDetails => Self::Vue(GenreVue::Details),
            Commande::VueMiniatures => Self::Vue(GenreVue::Miniatures),
            Commande::VueCompacte => Self::Vue(GenreVue::Compacte),
            Commande::CopierEnFace => Self::Action(Action::CopierEnFace),
            Commande::DeplacerEnFace => Self::Action(Action::DeplacerEnFace),
            Commande::Renommer => Self::Action(Action::Renommer),
            Commande::Supprimer => Self::Action(Action::Supprimer),
            Commande::SupprimerDefinitivement => Self::Action(Action::SupprimerDefinitivement),
            Commande::NouveauDossier => Self::Action(Action::NouveauDossier),
            Commande::CopierChemin => Self::Action(Action::CopierChemin),
            Commande::OngletSuivant
            | Commande::OngletPrecedent
            | Commande::NouvelOnglet
            | Commande::FermerOnglet
            | Commande::RouvrirOnglet
            | Commande::TaperChemin
            | Commande::Rechercher
            | Commande::RechercherPartout
            | Commande::BarreLaterale
            | Commande::Apercu
            | Commande::Reglages
            | Commande::Assistant1
            | Commande::Assistant2 => return None,
        })
    }

    /// Vrai si la touche agit encore quand elle est tenue (répétition du clavier) : les
    /// déplacements et les caractères. Tenir Ctrl+V ne colle qu'une fois, tenir Suppr ne relance
    /// pas la corbeille, tenir Entrée n'ouvre pas dix fois.
    pub fn se_repete(self) -> bool {
        matches!(
            self,
            Touche::Fleche { .. }
                | Touche::Ranger { .. }
                | Touche::Page { .. }
                | Touche::Debut { .. }
                | Touche::Fin { .. }
                | Touche::Tout
                | Touche::Ecrire(_)
        )
    }

    /// La même, que le clavier répète si `tenue`.
    pub fn repetee(self, tenue: bool) -> Self {
        match self {
            Touche::Ranger { sens, .. } => Touche::Ranger { sens, tenue },
            autre => autre,
        }
    }
}

/// La touche de la liste que fait `frappe` ; `None` si la liste ne la prend pas (elle reste aux autres
/// raccourcis). Les touches fixes (R2820) se reconnaissent ici, les autres dans `raccourcis`. Avec Alt : Alt+Entrée (les
/// propriétés) et, sur une page, Alt+Maj+flèches ; Alt+flèches navigue. `dans_un_champ` : la saisie du chemin ou la
/// recherche a le focus et n'a pas pris la touche ; seules valent alors les commandes qui agissent de partout
/// (actualiser, les panneaux de la fenêtre), sans toucher à la sélection ; Ctrl+C, X, V, Z, Suppr ou F2 restent au
/// texte. `touche_du_signe` : le code virtuel de la touche qui écrit un signe dans la disposition en cours
/// ([`recif_sys::clavier::touche_du_signe`]).
pub fn touche(
    frappe: Frappe,
    dans_un_champ: bool,
    raccourcis: &Raccourcis,
    touche_du_signe: impl Fn(char) -> Option<u8>,
) -> Option<Touche> {
    let Frappe { ctrl, maj, alt, .. } = frappe;
    let c = frappe.signe()?;
    let portee = if dans_un_champ {
        Portee::Partout
    } else {
        Portee::Liste
    };
    if let Some(commande) = frappe.commande(raccourcis, portee, touche_du_signe) {
        return Touche::de(commande);
    }
    if dans_un_champ {
        return None;
    }
    let est = |k: Key| c == char::from(k);
    let fleche = || {
        let sens = [
            (Key::LeftArrow, Sens::Gauche),
            (Key::RightArrow, Sens::Droite),
            (Key::UpArrow, Sens::Haut),
            (Key::DownArrow, Sens::Bas),
        ];
        sens.into_iter()
            .find(|(k, _)| est(*k))
            .map(|(_, sens)| sens)
    };
    if alt {
        if maj
            && !ctrl
            && let Some(sens) = fleche()
        {
            return Some(Touche::Ranger { sens, tenue: false });
        }
        let proprietes = est(Key::Return) && !ctrl && !maj;
        return proprietes.then_some(Touche::Action(Action::Proprietes));
    }
    if let Some(action) = action_fixe(c, ctrl, maj) {
        return Some(Touche::Action(action));
    }
    if (est(Key::Menu) && !ctrl) || (est(Key::F10) && maj && !ctrl) {
        return Some(Touche::MenuContextuel);
    }
    // Ctrl+flèches et Ctrl+Page déplaceront le curseur seul avec la sélection multiple au
    // clavier (plan ultérieur) : d'ici là, Ctrl ne change rien à ces touches.
    if let Some(sens) = fleche() {
        Some(Touche::Fleche { sens, maj })
    } else if est(Key::PageUp) && !ctrl {
        let vers_le_bas = false;
        Some(Touche::Page { vers_le_bas, maj })
    } else if est(Key::PageDown) && !ctrl {
        let vers_le_bas = true;
        Some(Touche::Page { vers_le_bas, maj })
    } else if est(Key::Home) {
        Some(Touche::Debut { maj })
    } else if est(Key::End) {
        Some(Touche::Fin { maj })
    } else if est(Key::Return) && !ctrl {
        Some(Touche::Ouvrir)
    } else if est(Key::Space) && !ctrl && !maj {
        Some(Touche::EnGrand)
    } else if est(Key::Tab) && !ctrl && !maj {
        Some(Touche::AutrePanneau)
    } else if ctrl && !maj && (c == 'a' || c == 'A') {
        Some(Touche::Tout)
    } else if est(Key::Escape) && !ctrl && !maj {
        Some(Touche::FermerRecherche)
    } else if !ctrl && s_ecrit(c) {
        Some(Touche::Ecrire(c))
    } else {
        None
    }
}

/// Vrai pour un caractère qui se cherche dans un nom : ni un code de contrôle, ni une touche que Slint
/// code dans la plage privée (`Key`), ni une espace (R837).
fn s_ecrit(c: char) -> bool {
    !c.is_control() && !c.is_whitespace() && !('\u{e000}'..='\u{f8ff}').contains(&c)
}

/// L'action d'une touche fixe, sans Alt : Ctrl+X, C, V, Z, Entrée ; Maj+Entrée.
fn action_fixe(c: char, ctrl: bool, maj: bool) -> Option<Action> {
    let entree = c == char::from(Key::Return);
    Some(match (ctrl, maj, c.to_ascii_lowercase()) {
        (true, false, 'x') => Action::Couper,
        (true, false, 'c') => Action::Copier,
        (true, false, 'v') => Action::Coller,
        (true, false, 'z') => Action::Annuler,
        (true, false, _) if entree => Action::OuvrirEmplacement,
        // Hors de la page Jeux, elle ouvre, comme sans Maj (`Liaison::touche`).
        (false, true, _) if entree => Action::LancerLeJeu,
        _ => return None,
    })
}

/// Vrai pour ← et → dans une seule colonne : elles n'y mènent nulle part (R812).
pub fn sans_effet(touche: Touche, grille: &Grille) -> bool {
    let de_cote = matches!(
        touche,
        Touche::Fleche {
            sens: Sens::Gauche | Sens::Droite,
            ..
        }
    );
    de_cote && grille.colonnes() <= 1
}

/// Applique à la sélection une touche qui la déplace, dans une vue haute de `hauteur` où `grille`
/// place les éléments. Sans curseur, une flèche ou une page part du bout d'où elle vient. Faux
/// pour une touche qui ne la touche pas (Entrée, F5, une action, le menu, Espace, celles des
/// panneaux et de la vue).
pub fn choisir(
    touche: Touche,
    selection: &mut Selection,
    liste: &[Entree],
    grille: &Grille,
    hauteur: f32,
) -> bool {
    let curseur = selection.curseur(liste);
    let bout = |vers_la_fin: bool| if vers_la_fin { 0 } else { usize::MAX };
    match touche {
        Touche::Fleche { sens, maj } => {
            let cible = match curseur {
                Some(rang) => grille.voisin(rang, sens).unwrap_or(rang),
                None => bout(matches!(sens, Sens::Droite | Sens::Bas)),
            };
            selection.aller_a(liste, cible, maj);
        }
        Touche::Page { vers_le_bas, maj } => {
            let cible = match curseur {
                Some(rang) => grille.page(rang, vers_le_bas, hauteur),
                None => bout(vers_le_bas),
            };
            selection.aller_a(liste, cible, maj);
        }
        Touche::Debut { maj } => selection.aller_a(liste, 0, maj),
        Touche::Fin { maj } => selection.aller_a(liste, usize::MAX, maj),
        Touche::Tout => selection.tout(liste),
        Touche::Ranger { .. }
        | Touche::Ouvrir
        | Touche::Actualiser
        | Touche::Action(_)
        | Touche::MenuContextuel
        | Touche::EnGrand
        | Touche::Double
        | Touche::Disposition
        | Touche::AutrePanneau
        | Touche::Vue(_)
        | Touche::Ecrire(_)
        | Touche::FermerRecherche => return false,
    }
    true
}

#[cfg(test)]
mod tests;
