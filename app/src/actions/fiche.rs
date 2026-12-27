//! Ce que devient chaque action sur les fiches d'une page (R1201) : aucune ne supprime, ne renomme ni ne
//! déplace le vrai élément. Le `match` n'a pas de cas par défaut : une action ajoutée ne compile pas sans la
//! sienne. `chantier::garde` arrête de son côté ce qui partirait quand même.

use super::Action;

/// Rien de ce qu'une page réunit ne change.
pub const RIEN_DE_VRAI: &str = "Une page ne change rien aux vrais dossiers";
/// Une page n'est pas un dossier : rien n'y arrive.
pub(super) const PAS_D_ARRIVEE: &str = "Pas de dossier d'arrivée sur une page";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reponse {
    /// Comme sur un élément de n'importe quelle liste : l'action ne change rien au vrai.
    CommeAilleurs,
    /// La fiche quitte la page ; l'élément reste où il est.
    RetirerDeLaPage,
    /// La ligne quitte l'historique ; l'élément reste où il est.
    RetirerDesRecents,
    /// Le nom qui change est celui que la page affiche.
    NomAffiche,
    /// L'élément, déjà à la corbeille, s'efface pour de bon, après une confirmation.
    PourDeBon,
    /// L'élément ne s'ouvre pas : son aperçu se montre.
    MontrerLApercu,
    /// L'action ne se fait pas, pour cette raison.
    Refusee(&'static str),
}

pub fn sur_une_fiche(action: Action) -> Reponse {
    match action {
        Action::Supprimer | Action::SupprimerDefinitivement => Reponse::RetirerDeLaPage,
        Action::Renommer => Reponse::NomAffiche,
        Action::Couper | Action::DeplacerEnFace | Action::RenommerEnLot => {
            Reponse::Refusee(RIEN_DE_VRAI)
        }
        Action::Coller | Action::NouveauDossier | Action::NouveauFichier => {
            Reponse::Refusee(PAS_D_ARRIVEE)
        }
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
        // Le menu de Windows filtre lui-même ses verbes : voir `liaison::menus::windows`.
        | Action::PlusDOptions
        | Action::Proprietes
        // Une archive se fait, ou s'extrait, à côté du vrai élément ; une étiquette ne le change pas.
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons
        | Action::ComparerEnProfondeur
        | Action::ToutLire
        // Celles de la page Jeux ne changent qu'elle.
        | Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage
        // Hors de la corbeille et des Récents, elles ne sont pas `disponible`s.
        | Action::Restaurer
        | Action::EffacerLesRecents
        | Action::ViderLaCorbeille => Reponse::CommeAilleurs,
    }
}
