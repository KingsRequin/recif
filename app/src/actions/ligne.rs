//! La ligne de chaque action, dans les menus comme dans la barre du bas : son libellé, son raccourci, son état,
//! et pourquoi elle est éteinte.

use recif_core::assistants::Assistant;
use recif_core::raccourcis::Commande;

use super::fiche::Reponse;
use super::{
    Action, Contexte, Montre, SurLesJeux, ailleurs, disponible, jeux, ne_repond_plus, soundboard,
};
use crate::liaison::outils;
use crate::raccourcis;

/// Le raccourci que montre une ligne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raccourci {
    Aucun,
    /// Une touche qui ne se change pas (R2820).
    Fixe(&'static str),
    De(Commande),
}

impl Raccourci {
    /// « Ctrl+X » ; vide sans raccourci.
    pub fn texte(self) -> &'static str {
        match self {
            Self::Aucun => "",
            Self::Fixe(touche) => touche,
            Self::De(commande) => raccourcis::texte(commande),
        }
    }
}

/// Une ligne d'un menu d'actions (dessin A).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigneMenu {
    pub action: Action,
    pub libelle: String,
    pub raccourci: Raccourci,
    pub active: bool,
    /// Pourquoi elle est éteinte, pour son infobulle ; vide si cela se comprend sans.
    pub pourquoi: &'static str,
    /// Supprimer, et vider la corbeille : picto rouge, fond rouge sombre au survol.
    pub danger: bool,
    /// Supprimer, sur une page : la ligne en sort, rien ne se perd. Pas de corbeille.
    pub retire: bool,
    /// De même dans les Récents, qui ne sont pas une page.
    pub oublie: bool,
    /// Supprimer, sur la page Jeux : le jeu se masque.
    pub masque: bool,
    /// La ligne vise un dossier seul : « Ouvrir » y prend le picto du dossier ouvert (dessin A).
    pub vise_un_dossier: bool,
}

/// Ce qu'une vue à plat éteint (R846), « Comparer » compris.
pub const PAS_A_PLAT: &str = "Pas dans la vue à plat";

/// Pourquoi `action` est éteinte dans le contexte `c` ; vide si cela se comprend sans.
pub(super) fn pourquoi(action: Action, c: &Contexte) -> &'static str {
    if !c.montre_l_action(action) {
        return "";
    }
    if let Reponse::Refusee(raison) = c.reponse(action) {
        return raison;
    }
    match action {
        _ if disponible(action, c) => "",
        Action::CopierEnFace | Action::DeplacerEnFace => {
            let arrivee = || match (c.muette_en_face, c.en_face) {
                (true, _) => ne_repond_plus(),
                (false, true) => "",
                (false, false) => c.montre_en_face.sans_arrivee(),
            };
            ailleurs::refus_en_face(action, c).unwrap_or_else(arrivee)
        }
        Action::NouveauDossier | Action::NouveauFichier | Action::CopierChemin
            if c.montre == Montre::Ailleurs =>
        {
            ailleurs::PAS_LU
        }
        // Rien à coller : cela se comprend sans.
        Action::Coller if c.montre == Montre::Ailleurs => "",
        Action::Coller | Action::NouveauDossier | Action::NouveauFichier if !c.d_un_dossier() => {
            c.montre.sans_arrivee()
        }
        Action::ClaudeCode | Action::Codex | Action::Terminal => "Choisis d'abord un dossier",
        Action::VsCode => "Choisis d'abord un seul élément",
        Action::CopierChemin | Action::PlusDOptions | Action::Proprietes => {
            "Choisis d'abord un élément"
        }
        Action::NouveauDossier if c.a_plat => PAS_A_PLAT,
        Action::AjouterAUnePage if c.pages_attendues => "Le fichier des pages ne se lit pas encore",
        Action::AjouterALaSoundboard => soundboard::refus(c).unwrap_or_default(),
        Action::RenommerEnLot
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons
        | Action::ComparerEnProfondeur
        | Action::ToutLire => outils::refus(action, c).unwrap_or_default(),
        _ if c.jeux.is_some() => jeux::pourquoi(action, c.choisis),
        _ => "",
    }
}

/// Son libellé et son raccourci, qui dépend de l'autre : la première commande ouvre celui qui est seul.
fn d_un_assistant(assistant: Assistant, c: &Contexte) -> (&'static str, Raccourci) {
    let commande = c.assistants.commande(assistant);
    (
        assistant.titre(),
        commande.map_or(Raccourci::Aucun, Raccourci::De),
    )
}

/// La ligne de `action` dans le contexte `c` : le seul endroit où naissent son libellé, son
/// raccourci et son état, pour les menus comme pour la barre du bas.
pub fn ligne(action: Action, c: &Contexte) -> LigneMenu {
    use Raccourci::{Aucun, De, Fixe};
    let (libelle, raccourci) = match action {
        Action::Ouvrir => ("Ouvrir", Fixe("Entrée")),
        Action::OuvrirNouvelOnglet => ("Ouvrir dans un nouvel onglet", Aucun),
        Action::OuvrirEnFace => ("Ouvrir dans l'autre panneau", Aucun),
        Action::OuvrirAvec => ("Ouvrir avec…", Aucun),
        Action::OuvrirEmplacement => ("Ouvrir l'emplacement", Fixe("Ctrl+Entrée")),
        Action::Couper => ("Couper", Fixe("Ctrl+X")),
        Action::Copier => ("Copier", Fixe("Ctrl+C")),
        Action::CopierEnFace => ("Copier dans l'autre panneau", De(Commande::CopierEnFace)),
        Action::DeplacerEnFace => (
            "Déplacer dans l'autre panneau",
            De(Commande::DeplacerEnFace),
        ),
        Action::Coller => ("Coller", Fixe("Ctrl+V")),
        Action::Renommer => ("Renommer", De(Commande::Renommer)),
        Action::Supprimer => ("Supprimer", De(Commande::Supprimer)),
        Action::SupprimerDefinitivement => (
            "Supprimer définitivement",
            De(Commande::SupprimerDefinitivement),
        ),
        Action::NouveauDossier => ("Nouveau dossier", De(Commande::NouveauDossier)),
        Action::NouveauFichier => ("Nouveau fichier texte", Aucun),
        Action::Annuler => ("Annuler", Fixe("Ctrl+Z")),
        Action::CopierChemin => ("Copier le chemin", De(Commande::CopierChemin)),
        Action::AjouterAUnePage => ("Ajouter à une page", Aucun),
        Action::EpinglerAuxFavoris => ("Épingler aux favoris", Aucun),
        Action::RetirerDesFavoris => ("Retirer des favoris", Aucun),
        Action::AjouterALaSoundboard => ("Ajouter à la soundboard", Aucun),
        Action::ClaudeCode => d_un_assistant(Assistant::ClaudeCode, c),
        Action::Codex => d_un_assistant(Assistant::Codex, c),
        Action::Terminal => ("Ouvrir un terminal ici", Aucun),
        Action::VsCode => ("Ouvrir dans VS Code", Aucun),
        Action::PlusDOptions => ("Plus d'options", Aucun),
        Action::Proprietes => ("Propriétés", Fixe("Alt+Entrée")),
        Action::Restaurer => ("Restaurer", Aucun),
        Action::ViderLaCorbeille => ("Vider la corbeille…", Aucun),
        Action::EffacerLesRecents => ("Tout effacer…", Aucun),
        Action::RenommerEnLot => ("Renommer plusieurs éléments", De(Commande::Renommer)),
        Action::Compresser => ("Compresser", Aucun),
        Action::ExtraireIci => ("Extraire ici", Aucun),
        Action::Etiqueter => ("Étiquette de couleur", Aucun),
        Action::TrouverLesDoublons => ("Trouver les doublons", Aucun),
        Action::ComparerEnProfondeur => ("Comparer tout", Aucun),
        Action::ToutLire => ("Comparer tout et tout lire", Aucun),
        Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage => jeux::nom(action),
    };
    let raccourci = match action {
        // La touche ne fait que l'une des deux.
        Action::Renommer | Action::RenommerEnLot if outils::renommer(c.choisis) != action => Aucun,
        _ => raccourci,
    };
    let jeux = c.jeux.as_ref();
    let reponse = c.reponse(action);
    let part = matches!(
        reponse,
        Reponse::RetirerDeLaPage | Reponse::RetirerDesRecents
    );
    let masque = part && jeux.is_some_and(SurLesJeux::se_masque);
    let oublie = reponse == Reponse::RetirerDesRecents;
    let retire = part && !masque && !oublie;
    let des_jeux = jeux.and_then(|jeux| jeux.libelle(action, c));
    let libelle = match (action, &c.annulable) {
        // « Annuler la copie de 3 éléments » : ce que Ctrl+Z défera.
        (Action::Annuler, Some(quoi)) => format!("{libelle} {quoi}"),
        _ if oublie => "Retirer des Récents".to_owned(),
        _ if retire => "Retirer de la page".to_owned(),
        _ if reponse == Reponse::PourDeBon => "Supprimer définitivement".to_owned(),
        _ if reponse == Reponse::MontrerLApercu => "Aperçu".to_owned(),
        _ => des_jeux.unwrap_or(libelle).to_owned(),
    };
    LigneMenu {
        action,
        libelle,
        raccourci,
        active: disponible(action, c),
        pourquoi: pourquoi(action, c),
        danger: !part
            && matches!(
                action,
                Action::Supprimer | Action::SupprimerDefinitivement | Action::ViderLaCorbeille
            ),
        retire,
        oublie,
        masque,
        vise_un_dossier: c.dossier_seul(),
    }
}
