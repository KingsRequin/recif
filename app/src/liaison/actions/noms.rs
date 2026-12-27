//! Le nom de chaque action, de l'interface au Rust et retour.

use recif_ui::ActionUi;

use crate::actions::Action;

/// L'action que l'interface nomme `action` ; `None` pour un choix du menu d'un dépôt ou d'une page, qui
/// n'en est pas une (`liaison::depot`, `liaison::menus::pages`).
pub(in crate::liaison) fn depuis_ui(action: ActionUi) -> Option<Action> {
    Some(match action {
        ActionUi::Ouvrir => Action::Ouvrir,
        ActionUi::OuvrirNouvelOnglet => Action::OuvrirNouvelOnglet,
        ActionUi::OuvrirEnFace => Action::OuvrirEnFace,
        ActionUi::OuvrirAvec => Action::OuvrirAvec,
        ActionUi::OuvrirEmplacement => Action::OuvrirEmplacement,
        ActionUi::Couper => Action::Couper,
        ActionUi::Copier => Action::Copier,
        ActionUi::CopierEnFace => Action::CopierEnFace,
        ActionUi::DeplacerEnFace => Action::DeplacerEnFace,
        ActionUi::Coller => Action::Coller,
        ActionUi::Renommer => Action::Renommer,
        ActionUi::Supprimer => Action::Supprimer,
        ActionUi::SupprimerDefinitivement => Action::SupprimerDefinitivement,
        ActionUi::NouveauDossier => Action::NouveauDossier,
        ActionUi::NouveauFichier => Action::NouveauFichier,
        ActionUi::Annuler => Action::Annuler,
        ActionUi::CopierChemin => Action::CopierChemin,
        ActionUi::AjouterAUnePage => Action::AjouterAUnePage,
        ActionUi::EpinglerAuxFavoris => Action::EpinglerAuxFavoris,
        ActionUi::RetirerDesFavoris => Action::RetirerDesFavoris,
        ActionUi::AjouterALaSoundboard => Action::AjouterALaSoundboard,
        ActionUi::ClaudeCode => Action::ClaudeCode,
        ActionUi::Codex => Action::Codex,
        ActionUi::Terminal => Action::Terminal,
        ActionUi::VsCode => Action::VsCode,
        ActionUi::PlusDOptions => Action::PlusDOptions,
        ActionUi::Proprietes => Action::Proprietes,
        ActionUi::Restaurer => Action::Restaurer,
        ActionUi::ViderLaCorbeille => Action::ViderLaCorbeille,
        ActionUi::EffacerLesRecents => Action::EffacerLesRecents,
        ActionUi::Remontrer => Action::Remontrer,
        ActionUi::MontrerLesMasques => Action::MontrerLesMasques,
        ActionUi::TrierLesJeux => Action::TrierLesJeux,
        ActionUi::LancerLeJeu => Action::LancerLeJeu,
        ActionUi::OuvrirLesSauvegardes => Action::OuvrirLesSauvegardes,
        ActionUi::AjouterUnJeu => Action::AjouterUnJeu,
        ActionUi::ChoisirLeProgramme => Action::ChoisirLeProgramme,
        ActionUi::ChoisirLesSauvegardes => Action::ChoisirLesSauvegardes,
        ActionUi::ChoisirUneImage => Action::ChoisirUneImage,
        ActionUi::RenommerEnLot => Action::RenommerEnLot,
        ActionUi::Compresser => Action::Compresser,
        ActionUi::ExtraireIci => Action::ExtraireIci,
        ActionUi::Etiqueter => Action::Etiqueter,
        ActionUi::TrouverLesDoublons => Action::TrouverLesDoublons,
        ActionUi::ComparerEnProfondeur => Action::ComparerEnProfondeur,
        ActionUi::ToutLire => Action::ToutLire,
        ActionUi::DeplacerIci
        | ActionUi::CopierIci
        | ActionUi::AbandonnerDepot
        | ActionUi::OuvrirLaPage
        | ActionUi::OuvrirLaPageDansUnOnglet
        | ActionUi::ModifierLaPage
        | ActionUi::SupprimerLaPage
        | ActionUi::Docker
        | ActionUi::DockerNouvelOnglet
        | ActionUi::Monter
        | ActionUi::Descendre
        | ActionUi::Journaux
        | ActionUi::Demarrer
        | ActionUi::Arreter
        | ActionUi::Redemarrer => return None,
    })
}

/// Le nom de `action` pour l'interface.
pub(crate) fn vers_ui(action: Action) -> ActionUi {
    match action {
        Action::Ouvrir => ActionUi::Ouvrir,
        Action::OuvrirNouvelOnglet => ActionUi::OuvrirNouvelOnglet,
        Action::OuvrirEnFace => ActionUi::OuvrirEnFace,
        Action::OuvrirAvec => ActionUi::OuvrirAvec,
        Action::OuvrirEmplacement => ActionUi::OuvrirEmplacement,
        Action::Couper => ActionUi::Couper,
        Action::Copier => ActionUi::Copier,
        Action::CopierEnFace => ActionUi::CopierEnFace,
        Action::DeplacerEnFace => ActionUi::DeplacerEnFace,
        Action::Coller => ActionUi::Coller,
        Action::Renommer => ActionUi::Renommer,
        Action::Supprimer => ActionUi::Supprimer,
        Action::SupprimerDefinitivement => ActionUi::SupprimerDefinitivement,
        Action::NouveauDossier => ActionUi::NouveauDossier,
        Action::NouveauFichier => ActionUi::NouveauFichier,
        Action::Annuler => ActionUi::Annuler,
        Action::CopierChemin => ActionUi::CopierChemin,
        Action::AjouterAUnePage => ActionUi::AjouterAUnePage,
        Action::EpinglerAuxFavoris => ActionUi::EpinglerAuxFavoris,
        Action::RetirerDesFavoris => ActionUi::RetirerDesFavoris,
        Action::AjouterALaSoundboard => ActionUi::AjouterALaSoundboard,
        Action::ClaudeCode => ActionUi::ClaudeCode,
        Action::Codex => ActionUi::Codex,
        Action::Terminal => ActionUi::Terminal,
        Action::VsCode => ActionUi::VsCode,
        Action::PlusDOptions => ActionUi::PlusDOptions,
        Action::Proprietes => ActionUi::Proprietes,
        Action::Restaurer => ActionUi::Restaurer,
        Action::ViderLaCorbeille => ActionUi::ViderLaCorbeille,
        Action::EffacerLesRecents => ActionUi::EffacerLesRecents,
        Action::Remontrer => ActionUi::Remontrer,
        Action::MontrerLesMasques => ActionUi::MontrerLesMasques,
        Action::TrierLesJeux => ActionUi::TrierLesJeux,
        Action::LancerLeJeu => ActionUi::LancerLeJeu,
        Action::OuvrirLesSauvegardes => ActionUi::OuvrirLesSauvegardes,
        Action::AjouterUnJeu => ActionUi::AjouterUnJeu,
        Action::ChoisirLeProgramme => ActionUi::ChoisirLeProgramme,
        Action::ChoisirLesSauvegardes => ActionUi::ChoisirLesSauvegardes,
        Action::ChoisirUneImage => ActionUi::ChoisirUneImage,
        Action::RenommerEnLot => ActionUi::RenommerEnLot,
        Action::Compresser => ActionUi::Compresser,
        Action::ExtraireIci => ActionUi::ExtraireIci,
        Action::Etiqueter => ActionUi::Etiqueter,
        Action::TrouverLesDoublons => ActionUi::TrouverLesDoublons,
        Action::ComparerEnProfondeur => ActionUi::ComparerEnProfondeur,
        Action::ToutLire => ActionUi::ToutLire,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::TOUTES;

    #[test]
    fn chaque_action_a_son_nom_dans_l_interface() {
        let mut vues = std::collections::HashSet::new();
        for action in TOUTES {
            let vue = vers_ui(action);
            assert_eq!(depuis_ui(vue), Some(action), "{action:?}");
            assert!(
                vues.insert(format!("{vue:?}")),
                "{action:?} : nom déjà pris"
            );
        }
    }
}
