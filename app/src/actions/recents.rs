//! Ce que devient chaque action dans les Récents (R1405). Rien n'y change un élément : une ligne en sort, c'est
//! tout. Ce qui déplace, renomme ou efface demande d'abord d'aller le voir où il est. Le `match` n'a pas de cas
//! par défaut : une action ajoutée ne compile pas sans la sienne. `chantier::garde` arrête de son côté ce qui
//! partirait quand même.

use super::fiche::Reponse;
use super::{Action, CibleMenu, Contexte, disponible};

/// Rien n'y arrive : c'est un historique.
pub const PAS_DE_DEPOT: &str = "Rien n'arrive dans les Récents : c'est un historique";
const D_ABORD_L_EMPLACEMENT: &str = "Pas depuis les Récents : « Ouvrir l'emplacement » d'abord";
/// Ses entrées agissent sur les vrais fichiers, et Récif n'en connaît que quelques-unes.
pub const SANS_MENU_DE_WINDOWS: &str =
    "Pas de menu de Windows dans les Récents : « Ouvrir l'emplacement » d'abord";

pub fn sur_un_recent(action: Action) -> Reponse {
    match action {
        Action::Supprimer => Reponse::RetirerDesRecents,
        Action::SupprimerDefinitivement
        | Action::Renommer
        | Action::RenommerEnLot
        | Action::Couper
        | Action::DeplacerEnFace => Reponse::Refusee(D_ABORD_L_EMPLACEMENT),
        Action::Coller | Action::NouveauDossier | Action::NouveauFichier => {
            Reponse::Refusee(PAS_DE_DEPOT)
        }
        Action::PlusDOptions => Reponse::Refusee(SANS_MENU_DE_WINDOWS),
        Action::Ouvrir
        | Action::OuvrirNouvelOnglet
        | Action::OuvrirEnFace
        | Action::OuvrirAvec
        | Action::OuvrirEmplacement
        | Action::Copier
        | Action::CopierEnFace
        | Action::Annuler
        | Action::CopierChemin
        | Action::AjouterAUnePage
        | Action::EpinglerAuxFavoris
        | Action::RetirerDesFavoris
        | Action::AjouterALaSoundboard
        | Action::ClaudeCode
        | Action::Codex
        | Action::Terminal
        | Action::VsCode
        | Action::Proprietes
        // Une archive se fait, ou s'extrait, à côté du vrai élément ; une étiquette ne le change pas.
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons
        | Action::ComparerEnProfondeur
        | Action::ToutLire
        | Action::EffacerLesRecents
        // Ailleurs que chez elles, elles ne sont pas `disponible`s.
        | Action::Restaurer
        | Action::ViderLaCorbeille
        | Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage => Reponse::CommeAilleurs,
    }
}

/// Le clic droit dans les Récents ; ce qui ne s'y fait jamais n'y est pas.
pub(super) fn menu(cible: CibleMenu, c: &Contexte) -> Vec<Option<Action>> {
    use Action as A;
    if cible == CibleMenu::Fond {
        return vec![Some(A::Annuler), None, Some(A::EffacerLesRecents)];
    }
    let mut lignes = Vec::new();
    if c.choisis == 1 {
        lignes.push(Some(A::OuvrirEmplacement));
        lignes.push(Some(A::Ouvrir));
        match c.dossiers_choisis {
            0 => lignes.push(Some(A::OuvrirAvec)),
            _ => lignes.extend([Some(A::OuvrirNouvelOnglet), Some(A::OuvrirEnFace)]),
        }
        lignes.push(None);
    }
    lignes.extend([
        Some(A::Copier),
        Some(A::CopierChemin),
        Some(A::Supprimer),
        None,
        Some(A::ClaudeCode),
        Some(A::Codex),
        Some(A::Terminal),
        Some(A::VsCode),
        Some(A::AjouterAUnePage),
        Some(A::EpinglerAuxFavoris),
        Some(A::RetirerDesFavoris),
        Some(A::AjouterALaSoundboard),
        Some(A::Etiqueter),
        None,
        Some(A::Compresser),
    ]);
    if disponible(A::ExtraireIci, c) {
        lignes.push(Some(A::ExtraireIci));
    }
    lignes.extend([None, Some(A::Proprietes)]);
    lignes
}
