//! Quelles actions montrent la barre du bas, le menu « Plus » et le clic droit, et dans quel ordre.

use super::{Action, Contexte, LigneMenu, Montre, ailleurs, corbeille, disponible, ligne, recents};
use crate::liaison::outils;

/// Les boutons de la barre du bas (maquette `.ep-actions`), avant « Plus » ; `None` est le
/// trait qui sépare Nouveau dossier des autres. Leurs libellés et raccourcis (l'infobulle)
/// viennent de [`ligne`], comme ceux des menus. Renommer sert aussi à plusieurs éléments.
pub fn lignes_de_la_barre(c: &Contexte) -> Vec<Option<LigneMenu>> {
    [
        Some(Action::NouveauDossier),
        None,
        Some(Action::Couper),
        Some(Action::Copier),
        Some(Action::Coller),
        Some(outils::renommer(c.choisis)),
        Some(Action::Supprimer),
    ]
    .into_iter()
    .map(|action| action.map(|a| ligne(a, c)))
    .collect()
}

/// Les lignes d'un menu, sans séparateur au bord ni à la suite d'un autre, ni action qui ne se propose pas.
fn montrees(
    actions: impl IntoIterator<Item = Option<Action>>,
    c: &Contexte,
) -> Vec<Option<LigneMenu>> {
    let mut lignes: Vec<Option<LigneMenu>> = Vec::new();
    for action in actions {
        match action {
            Some(action) if !c.montre_l_action(action) => {}
            Some(action) => lignes.push(Some(ligne(action, c))),
            None if matches!(lignes.last(), Some(Some(_))) => lignes.push(None),
            None => {}
        }
    }
    lignes.pop_if(|derniere| derniere.is_none());
    lignes
}

/// Les lignes du menu « Plus » de la barre du bas (dessin A) ; `None` est un séparateur.
pub fn lignes_du_plus(c: &Contexte) -> Vec<Option<LigneMenu>> {
    let actions = [
        Some(Action::Annuler),
        None,
        Some(Action::NouveauFichier),
        Some(Action::RenommerEnLot),
        Some(Action::Compresser),
        Some(Action::ExtraireIci),
        None,
        Some(Action::CopierChemin),
        Some(Action::Etiqueter),
        Some(Action::TrouverLesDoublons),
        Some(Action::ComparerEnProfondeur),
        Some(Action::ToutLire),
        None,
        Some(Action::Proprietes),
    ];
    montrees(actions, c)
}

/// Ce que vise le clic droit : les éléments choisis, ou le fond de la liste (le dossier montré).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CibleMenu {
    Lignes,
    Fond,
}

/// Les lignes du clic droit (dessin A) ; `None` est un séparateur. Sur les éléments choisis :
/// « Ouvrir », dans l'onglet, un nouveau ou l'autre panneau, pour un dossier seul, « Ouvrir » et « Ouvrir
/// avec… » pour un fichier seul, aucun des trois pour plusieurs éléments ; avant eux, l'emplacement d'un
/// résultat qui n'est pas dans le dossier montré ; puis couper, copier,
/// renommer et supprimer. Sur le fond : coller, annuler, nouveau dossier et nouveau fichier
/// texte. Puis, partout, les lanceurs, copier le chemin, « Plus d'options » et les propriétés ; des éléments
/// s'ajoutent aussi à une page, s'étiquettent, se compressent ; une archive s'extrait, un dossier dit ses doublons.
/// Une ligne présente sans effet possible (Coller sans fichiers au presse-papiers) est éteinte, pas absente
/// (R182). La page Jeux a les siennes ([`SurLesJeux::menu`](super::SurLesJeux::menu)), la corbeille
/// ([`corbeille::menu`]), les Récents ([`recents::menu`]) et les lieux distants ([`ailleurs::menu`]) aussi.
pub fn lignes_du_menu(cible: CibleMenu, c: &Contexte) -> Vec<Option<LigneMenu>> {
    let actions = match &c.jeux {
        Some(jeux) => jeux.menu(cible, c),
        None => match c.montre {
            Montre::Corbeille => corbeille::menu(cible, c),
            Montre::Recents => recents::menu(cible, c),
            Montre::Ailleurs => ailleurs::menu(cible, c),
            // Un projet a le sien (`liaison::docker`).
            Montre::Docker => Vec::new(),
            Montre::Dossier | Montre::Partout | Montre::Page => actions_du_menu(cible, c),
        },
    };
    montrees(actions, c)
}

fn actions_du_menu(cible: CibleMenu, c: &Contexte) -> Vec<Option<Action>> {
    use Action as A;
    let mut actions = match cible {
        CibleMenu::Lignes => {
            let mut tete = Vec::new();
            if disponible(A::OuvrirEmplacement, c) {
                tete.push(Some(A::OuvrirEmplacement));
            }
            if c.dossier_seul() {
                let (onglet, en_face) = (A::OuvrirNouvelOnglet, A::OuvrirEnFace);
                tete.extend([Some(A::Ouvrir), Some(onglet), Some(en_face), None]);
            } else if c.fichier_seul() {
                tete.extend([Some(A::Ouvrir), Some(A::OuvrirAvec), None]);
            }
            tete.extend([
                Some(A::Couper),
                Some(A::Copier),
                Some(outils::renommer(c.choisis)),
                Some(A::Supprimer),
            ]);
            tete
        }
        CibleMenu::Fond => vec![
            Some(A::Coller),
            Some(A::Annuler),
            None,
            Some(A::NouveauDossier),
            Some(A::NouveauFichier),
        ],
    };
    actions.extend([
        None,
        Some(A::ClaudeCode),
        Some(A::Codex),
        Some(A::Terminal),
        Some(A::VsCode),
        Some(A::CopierChemin),
    ]);
    if cible == CibleMenu::Lignes {
        actions.extend([
            Some(A::AjouterAUnePage),
            Some(A::EpinglerAuxFavoris),
            Some(A::RetirerDesFavoris),
            Some(A::AjouterALaSoundboard),
            Some(A::Etiqueter),
            None,
            Some(A::Compresser),
        ]);
        if disponible(A::ExtraireIci, c) {
            actions.push(Some(A::ExtraireIci));
        }
    }
    if cible == CibleMenu::Fond || c.dossier_seul() {
        actions.push(Some(A::TrouverLesDoublons));
    }
    actions.extend([None, Some(A::PlusDOptions), Some(A::Proprietes)]);
    actions
}

/// La première ligne active (`actives` : ni séparateur ni éteinte) après `depart` dans le sens
/// `sens` (1 vers le bas, -1 vers le haut) : les flèches sautent séparateurs et lignes éteintes.
/// `depart` peut être hors du menu (-1 ou sa longueur : Début et Fin) ; `None` s'il n'y en a
/// pas, ou sans sens (`sens` nul).
pub fn ligne_suivante(actives: &[bool], depart: isize, sens: isize) -> Option<usize> {
    if sens == 0 {
        return None;
    }
    let mut i = depart.clamp(-1, actives.len() as isize);
    loop {
        i += sens.signum();
        let rang = usize::try_from(i).ok()?;
        if *actives.get(rang)? {
            return Some(rang);
        }
    }
}
