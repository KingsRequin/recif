//! Les actions sur les fichiers : lesquelles existent, quand chacune est disponible selon ce qui
//! est choisi. Le chantier (`chantier`) les mène, pour toutes les fenêtres à la fois.
//!
//! Une ligne de menu ou un bouton s'éteint si son action n'est pas [`disponible`] (« Désactivé » de `balise-notes.md`) ;
//! [`ligne`] dit son libellé, son raccourci et son état.

pub mod ailleurs;
pub mod chantier;
pub mod corbeille;
pub mod docker;
pub mod favoris;
pub mod fiche;
mod jeux;
mod ligne;
mod menus;
mod programme;
pub mod recents;
pub mod soundboard;
#[cfg(test)]
mod tests;
mod verbes;

use recif_core::assistants::{Assistant, Assistants};

use ailleurs::sur_un_distant;
use corbeille::sur_un_jete;
use docker::sur_les_conteneurs;
use fiche::{Reponse, sur_une_fiche};
pub use jeux::{JeuSeul, SurLesJeux};
pub use ligne::{LigneMenu, PAS_A_PLAT, Raccourci, ligne};
pub use menus::{CibleMenu, ligne_suivante, lignes_de_la_barre, lignes_du_menu, lignes_du_plus};
pub use programme::programme_pour;
use recents::sur_un_recent;
pub use verbes::{action_du_verbe, verbe_impossible};

use crate::liaison::outils;
use crate::raccourcis;

/// Déclare [`Action`] et [`TOUTES`] d'une seule liste : une action ajoutée passe dans chaque essai qui les
/// parcourt.
macro_rules! actions {
    ($($action:ident),+ $(,)?) => {
        /// Une action de la barre d'actions, du menu « Plus » ou du clic droit (dessin A).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Action {
            $($action),+
        }

        /// Toutes les actions, pour les essais qui les passent en revue.
        #[cfg(test)]
        pub const TOUTES: [Action; [$(Action::$action),+].len()] = [$(Action::$action),+];
    };
}

actions! {
    Ouvrir,
    OuvrirNouvelOnglet,
    OuvrirEnFace,
    OuvrirAvec,
    OuvrirEmplacement,
    Couper,
    Copier,
    CopierEnFace,
    DeplacerEnFace,
    Coller,
    Renommer,
    Supprimer,
    SupprimerDefinitivement,
    NouveauDossier,
    NouveauFichier,
    Annuler,
    CopierChemin,
    AjouterAUnePage,
    EpinglerAuxFavoris,
    RetirerDesFavoris,
    AjouterALaSoundboard,
    ClaudeCode,
    Codex,
    Terminal,
    VsCode,
    PlusDOptions,
    Proprietes,
    Restaurer,
    ViderLaCorbeille,
    EffacerLesRecents,
    Remontrer,
    MontrerLesMasques,
    TrierLesJeux,
    LancerLeJeu,
    OuvrirLesSauvegardes,
    AjouterUnJeu,
    ChoisirLeProgramme,
    ChoisirLesSauvegardes,
    ChoisirUneImage,
    RenommerEnLot,
    Compresser,
    ExtraireIci,
    Etiqueter,
    TrouverLesDoublons,
    ComparerEnProfondeur,
    ToutLire,
}

impl Action {
    /// L'action qui ouvre cet assistant.
    pub fn d_un_assistant(assistant: Assistant) -> Self {
        match assistant {
            Assistant::ClaudeCode => Self::ClaudeCode,
            Assistant::Codex => Self::Codex,
        }
    }

    /// L'assistant qu'elle ouvre.
    fn assistant(self) -> Option<Assistant> {
        (Assistant::TOUS.into_iter()).find(|assistant| Self::d_un_assistant(*assistant) == self)
    }
}

/// Ce que montre une liste.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Montre {
    #[default]
    Dossier,
    /// Les résultats de « Partout », qui ne sont ceux d'aucun dossier.
    Partout,
    /// Une page : ses éléments sont rangés ailleurs, et rien n'y arrive.
    Page,
    /// Ce que l'utilisateur a jeté : rien n'y arrive que par Suppr.
    Corbeille,
    /// Ce que Récif a ouvert : des éléments rangés ailleurs, qu'aucun geste d'ici ne change.
    Recents,
    /// Un dossier d'un serveur ou d'un téléphone : rien de ce qui s'y montre n'a de chemin sur ce PC (R2200).
    Ailleurs,
    /// Les conteneurs d'un serveur, qui ne sont les éléments d'aucune liste.
    Docker,
}

impl Montre {
    /// Pourquoi rien n'arrive dans cette liste ; vide pour un dossier.
    fn sans_arrivee(self) -> &'static str {
        match self {
            Self::Dossier => "",
            Self::Partout => "Pas de dossier d'arrivée dans « Partout »",
            Self::Page => fiche::PAS_D_ARRIVEE,
            Self::Corbeille => corbeille::pas_de_depot(),
            Self::Recents => recents::PAS_DE_DEPOT,
            Self::Ailleurs => ailleurs::PAS_LU_EN_FACE,
            Self::Docker => docker::PAS_DE_DEPOT,
        }
    }
}

/// Ce dont dépend la disponibilité des actions. Un dossier seul : `choisis == 1 &&
/// dossiers_choisis == 1` ; un fichier seul : `choisis == 1 && dossiers_choisis == 0` ; plusieurs
/// éléments, dossiers ou non, comptent comme plusieurs fichiers (dessin A, R77).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contexte {
    /// Le nombre d'éléments choisis.
    pub choisis: usize,
    /// Combien d'entre eux sont des dossiers.
    pub dossiers_choisis: usize,
    /// Le presse-papiers annonce des fichiers, ou des éléments d'un lieu distant.
    pub peut_coller: bool,
    /// Ce que Ctrl+Z défera (« la copie de 3 éléments »), s'il y a quelque chose.
    pub annulable: Option<String>,
    /// Une opération est en cours.
    pub en_cours: bool,
    /// Le panneau d'en face se voit, sur un autre dossier, lu sans erreur (R617).
    pub en_face: bool,
    /// La liste montre le dossier à plat : un dossier créé n'y paraîtrait pas (R846).
    pub a_plat: bool,
    /// Ce que montre la liste.
    pub montre: Montre,
    /// Ce que montre le panneau d'en face, s'il se voit.
    pub montre_en_face: Montre,
    /// Les deux panneaux sont chez le même hôte distant.
    pub meme_hote: bool,
    /// Les serveurs multimédias de Ce PC se parcourent en lecture seule.
    pub lecture_seule: bool,
    pub lecture_seule_en_face: bool,
    /// Le lieu distant montré n'est pas lu : rien ne s'y crée.
    pub pas_lu: bool,
    /// La liste montre la racine d'un lieu distant : aucun dossier n'y naît (R2357).
    pub a_la_racine: bool,
    /// De même du panneau d'en face : aucun n'y arrive.
    pub racine_en_face: bool,
    /// Ce qui est choisi compte un dossier de cette racine : il ne la quitte pas, et garde son nom.
    pub premier_niveau: bool,
    /// La liste est celle d'avant le silence de son partage ([`crate::panneau::Panneau::gardee`]).
    pub muette: bool,
    /// De même en face.
    pub muette_en_face: bool,
    /// L'élément choisi, seul, est un résultat qui n'est pas dans le dossier montré.
    pub loin_du_dossier: bool,
    /// Le fichier des pages ne s'est pas encore laissé lire : elles ne se changent pas.
    pub pages_attendues: bool,
    /// La liste montre la corbeille, et il n'y a rien à y vider.
    pub corbeille_vide: bool,
    /// L'historique, ou ce que le disque en garde, a de quoi s'effacer.
    pub recents_a_effacer: bool,
    /// Il y a un choix, fait d'archives seulement.
    pub archives: bool,
    /// Ce qui est à dire de la page Jeux, si la liste la montre.
    pub jeux: Option<SurLesJeux>,
    /// Ceux qui se proposent : allumés dans la page de réglages, et installés.
    pub assistants: Assistants,
    /// VS Code n'est pas sur ce PC.
    pub sans_vscode: bool,
    /// Ni Windows Terminal, où s'ouvrent aussi les assistants.
    pub sans_terminal: bool,
    /// Ce que les favoris disent du choix.
    pub favoris: favoris::SurLesFavoris,
    /// Ce que l'appli de soundboard en dit.
    pub son: soundboard::SurUnSon,
    /// Pourquoi ni terminal ni assistant ne s'ouvre où est la liste ; vide sinon.
    pub refus_du_terminal: &'static str,
}

impl Contexte {
    pub(crate) fn dossier_seul(&self) -> bool {
        self.choisis == 1 && self.dossiers_choisis == 1
    }

    /// Vrai pour toute action, sauf celle d'un assistant éteint ou pas installé, de VS Code ou du terminal absents, et celles des
    /// favoris et de la soundboard sans objet ici : leurs lignes ne se montrent pas.
    fn montre_l_action(&self, action: Action) -> bool {
        match action {
            Action::EpinglerAuxFavoris => favoris::epingler_se_montre(self),
            Action::RetirerDesFavoris => favoris::retirer_se_montre(self),
            Action::AjouterALaSoundboard => soundboard::se_montre(self),
            Action::VsCode => !self.sans_vscode,
            Action::Terminal => !self.sans_terminal,
            _ => (action.assistant()).is_none_or(|assistant| self.assistants.a(assistant)),
        }
    }

    fn fichier_seul(&self) -> bool {
        self.choisis == 1 && self.dossiers_choisis == 0
    }

    /// La liste est celle d'un dossier : il reçoit, et se vise sans rien choisir.
    pub(crate) fn d_un_dossier(&self) -> bool {
        self.montre == Montre::Dossier
    }

    /// Un élément peut y arriver, et elle a une adresse : un dossier de ce PC, ou un lieu distant dont la liste est là.
    fn se_remplit(&self) -> bool {
        self.d_un_dossier() || self.montre == Montre::Ailleurs && !self.pas_lu
    }

    /// Ce que la liste répond à `action` : la règle des fiches sur une page (R1201), celle des jetés à la
    /// corbeille, celle des Récents chez eux, celle des lieux distants ailleurs.
    pub fn reponse(&self, action: Action) -> Reponse {
        match self.montre {
            Montre::Page => sur_une_fiche(action),
            Montre::Corbeille => sur_un_jete(action),
            Montre::Recents => sur_un_recent(action),
            Montre::Ailleurs => sur_un_distant(action, self),
            Montre::Docker => sur_les_conteneurs(action, self),
            Montre::Dossier if self.muette && change_la_liste(action) => {
                Reponse::Refusee(ne_repond_plus())
            }
            Montre::Dossier | Montre::Partout => Reponse::CommeAilleurs,
        }
    }
}

/// Pourquoi rien ne change dans la liste gardée d'un partage muet : elle peut ne plus être vraie, et rien n'y montrerait ce
/// qui a été fait.
pub fn ne_repond_plus() -> &'static str {
    raccourcis::pour_actualiser("Ce partage ne répond plus.", "réessayer")
}

/// Vrai si `action` change, ou peut changer, ce que le dossier montré contient.
fn change_la_liste(action: Action) -> bool {
    matches!(
        action,
        Action::Couper
            | Action::DeplacerEnFace
            | Action::Coller
            | Action::Renommer
            | Action::RenommerEnLot
            | Action::Supprimer
            | Action::SupprimerDefinitivement
            | Action::NouveauDossier
            | Action::NouveauFichier
            | Action::Compresser
            | Action::ExtraireIci
            // Le menu de Windows supprime, renomme et colle.
            | Action::PlusDOptions
    )
}

/// Les règles seules : vrai si `action` a un sens dans le contexte `c`. Sans choix, les actions
/// qui visent un dossier (les assistants, terminal, VS Code, copier le chemin, propriétés, plus
/// d'options) visent le dossier courant ; avec plusieurs éléments, les assistants, le terminal et
/// VS Code le visent aussi (dessin A, [`programme_pour`]). « Partout » et une page n'ont pas de dossier
/// courant.
pub fn disponible(action: Action, c: &Contexte) -> bool {
    if !c.montre_l_action(action) || matches!(c.reponse(action), Reponse::Refusee(_)) {
        return false;
    }
    match action {
        Action::Ouvrir | Action::Renommer => c.choisis == 1,
        Action::OuvrirNouvelOnglet | Action::OuvrirEnFace => c.dossier_seul(),
        Action::OuvrirAvec => c.fichier_seul(),
        Action::OuvrirEmplacement => c.loin_du_dossier,
        Action::Copier | Action::Couper => c.choisis > 0,
        Action::Supprimer | Action::SupprimerDefinitivement => {
            c.choisis > 0 && !c.jeux.as_ref().is_some_and(SurLesJeux::deja_masques)
        }
        Action::CopierEnFace | Action::DeplacerEnFace => {
            c.choisis > 0 && c.en_face && ailleurs::refus_en_face(action, c).is_none()
        }
        Action::Coller => c.peut_coller && c.se_remplit(),
        Action::Annuler => c.annulable.is_some() && !c.en_cours,
        Action::NouveauDossier => !c.a_plat && c.se_remplit(),
        Action::NouveauFichier => c.se_remplit(),
        Action::ClaudeCode | Action::Codex | Action::Terminal => {
            let chez_un_hote = matches!(c.montre, Montre::Ailleurs | Montre::Docker);
            c.d_un_dossier() || chez_un_hote || c.dossier_seul()
        }
        Action::VsCode => c.d_un_dossier() || c.choisis == 1,
        Action::CopierChemin => c.se_remplit() || c.choisis > 0,
        Action::PlusDOptions | Action::Proprietes => c.d_un_dossier() || c.choisis > 0,
        Action::AjouterAUnePage => c.choisis > 0 && !c.pages_attendues,
        // Montrées, elles se font.
        Action::EpinglerAuxFavoris | Action::RetirerDesFavoris => true,
        Action::AjouterALaSoundboard => soundboard::refus(c).is_none(),
        Action::Restaurer => c.montre == Montre::Corbeille && c.choisis > 0,
        Action::ViderLaCorbeille => c.montre == Montre::Corbeille && !c.corbeille_vide,
        Action::EffacerLesRecents => c.montre == Montre::Recents && c.recents_a_effacer,
        Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage => {
            (c.jeux.as_ref()).is_some_and(|jeux| jeux.disponible(action, c))
        }
        // Chaque outil dit sa règle, et sa raison.
        Action::RenommerEnLot
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons
        | Action::ComparerEnProfondeur
        | Action::ToutLire => outils::refus(action, c).is_none(),
    }
}
