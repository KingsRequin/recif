//! Ce que devient chaque action sur ce qui est à la corbeille (R1403). Un élément jeté se restaure, se copie,
//! se déplace ailleurs, ou s'efface pour de bon après une confirmation ; rien ne s'y ouvre, ne s'y renomme ni
//! n'y arrive. Le `match` n'a pas de cas par défaut : une action ajoutée ne compile pas sans la sienne.

use recif_core::raccourcis::Commande;

use super::fiche::Reponse;
use super::{Action, CibleMenu, Contexte};
use crate::raccourcis;

/// Rien ne se dépose dans la corbeille : jeter est un autre geste.
pub fn pas_de_depot() -> &'static str {
    raccourcis::dire(Commande::Supprimer, |touche| {
        let geste = touche.unwrap_or("« Supprimer »");
        format!("Rien ne se dépose dans la corbeille : pour jeter, {geste}")
    })
}
const A_RESTAURER: &str = "Pas dans la corbeille : restaure d'abord l'élément";
const SANS_NOUVEAU_NOM: &str = "À la corbeille : restaure d'abord l'élément pour le renommer";
const SANS_COMPARAISON: &str = "Pas dans la corbeille";
/// Le menu de Windows y proposerait ce que Récif ne sait pas défaire.
pub const SANS_MENU_DE_WINDOWS: &str = "Pas de menu de Windows dans la corbeille";

pub fn sur_un_jete(action: Action) -> Reponse {
    match action {
        Action::Supprimer | Action::SupprimerDefinitivement => Reponse::PourDeBon,
        Action::Ouvrir => Reponse::MontrerLApercu,
        Action::Renommer | Action::RenommerEnLot => Reponse::Refusee(SANS_NOUVEAU_NOM),
        Action::Coller | Action::NouveauDossier | Action::NouveauFichier => {
            Reponse::Refusee(pas_de_depot())
        }
        Action::OuvrirNouvelOnglet
        | Action::OuvrirEnFace
        | Action::OuvrirAvec
        | Action::OuvrirEmplacement
        | Action::CopierChemin
        | Action::AjouterAUnePage
        | Action::EpinglerAuxFavoris
        | Action::RetirerDesFavoris
        | Action::AjouterALaSoundboard
        | Action::ClaudeCode
        | Action::Codex
        | Action::Terminal
        | Action::VsCode
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons => Reponse::Refusee(A_RESTAURER),
        Action::ComparerEnProfondeur | Action::ToutLire => Reponse::Refusee(SANS_COMPARAISON),
        Action::PlusDOptions => Reponse::Refusee(SANS_MENU_DE_WINDOWS),
        Action::Restaurer
        | Action::ViderLaCorbeille
        | Action::Couper
        | Action::Copier
        | Action::CopierEnFace
        | Action::DeplacerEnFace
        | Action::Annuler
        | Action::Proprietes
        // Celles des Récents et de la page Jeux, qui ne s'y montrent pas.
        | Action::EffacerLesRecents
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

/// Le clic droit dans la corbeille ; ce qui ne s'y fait jamais n'y est pas.
pub(super) fn menu(cible: CibleMenu, c: &Contexte) -> Vec<Option<Action>> {
    use Action as A;
    match cible {
        CibleMenu::Lignes => {
            let mut lignes = vec![Some(A::Restaurer)];
            if c.fichier_seul() {
                lignes.push(Some(A::Ouvrir));
            }
            lignes.extend([
                None,
                Some(A::Couper),
                Some(A::Copier),
                Some(A::SupprimerDefinitivement),
                None,
                Some(A::Proprietes),
            ]);
            lignes
        }
        CibleMenu::Fond => vec![Some(A::Annuler), None, Some(A::ViderLaCorbeille)],
    }
}
