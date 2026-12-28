//! Ce que devient chaque action dans un lieu distant, dont rien n'a de chemin sur ce PC (R2200). Un dossier s'y ouvre, dans
//! l'onglet ou, chez un serveur, dans un terminal ; ce qui y est choisi se copie, en face ou par le presse-papiers, se déplace, se renomme, et s'efface
//! pour de bon : il n'y a pas de corbeille là-bas (R2216). Ce qui ne s'y fait pas dit pourquoi. Le `match` n'a pas de cas par
//! défaut : une action ajoutée ne compile pas sans la sienne.
//! `chantier::garde` arrête de son côté ce qui partirait quand même.

use recif_core::raccourcis::Commande;

use super::docker::PAS_UN_FICHIER;
use super::fiche::Reponse;
use super::{Action, CibleMenu, Contexte, Montre, disponible};
use crate::ailleurs::PAS_A_LA_RACINE;
use crate::raccourcis;

/// « Comparer » ne regarde que les deux listes.
pub const PAS_EN_PROFONDEUR: &str =
    "Tout lire à travers le réseau serait trop long : « Comparer » compare les deux listes";
/// La liste n'est pas là : rien ne dit où cela irait.
pub const PAS_LU: &str = "Ce lieu n'est pas encore lu";
pub const LECTURE_SEULE: &str = "Ce serveur multimédia est en lecture seule";
/// Pourquoi rien n'arrive en face : pas lu, ou le même des deux côtés.
pub const PAS_LU_EN_FACE: &str = "Il faut en face un autre dossier, déjà lu";
pub fn rien_ne_quitte_ce_pc() -> &'static str {
    raccourcis::avec(
        "Rien ne quitte ce PC pour un lieu sans corbeille. Copie-le plutôt",
        Commande::CopierEnFace,
    )
}
pub const D_UN_LIEU_A_L_AUTRE: &str =
    "Rien ne se copie encore d'un lieu distant à un autre : passe par ce PC";
pub fn deplacer_au_clavier() -> &'static str {
    raccourcis::dire(Commande::DeplacerEnFace, |touche| {
        let geste = touche.unwrap_or("« Déplacer », entre les panneaux");
        format!("Pour déplacer dans ce lieu : {geste}")
    })
}
pub const DE_LA_CORBEILLE: &str = "Restaure-le d'abord : d'ici, il partirait sans son nom";
/// Ce que Windows seul sait faire, et seulement de vrais chemins.
pub const SANS_MENU_DE_WINDOWS: &str = "Pas de menu de Windows dans un lieu distant";
pub const SEULEMENT_SUR_CE_PC: &str = "Seulement sur les disques de ce PC";
/// Pourquoi un dossier de premier niveau reste où il est, et tel qu'il est (R2357).
pub const PREMIER_NIVEAU_NE_SE_RENOMME_PAS: &str =
    "Un dossier à la racine d'un lieu distant ne se renomme pas d'ici";
pub const PREMIER_NIVEAU_NE_S_EFFACE_PAS: &str =
    "Un dossier à la racine d'un lieu distant ne s'efface pas d'ici";
pub const PREMIER_NIVEAU_NE_SE_DEPLACE_PAS: &str =
    "Un dossier à la racine d'un lieu distant ne se déplace pas d'ici";
/// Ce qui n'a de sens que dans la liste d'où il vient.
const PAS_ICI: &str = "Pas dans un lieu distant";

pub fn sur_un_distant(action: Action, c: &Contexte) -> Reponse {
    if c.lecture_seule && super::change_la_liste(action) {
        return Reponse::Refusee(LECTURE_SEULE);
    }
    Reponse::Refusee(match action {
        Action::NouveauDossier if c.a_la_racine => PAS_A_LA_RACINE,
        Action::Renommer if c.premier_niveau => PREMIER_NIVEAU_NE_SE_RENOMME_PAS,
        Action::Supprimer | Action::SupprimerDefinitivement if c.premier_niveau => {
            PREMIER_NIVEAU_NE_S_EFFACE_PAS
        }
        Action::Couper if c.premier_niveau => PREMIER_NIVEAU_NE_SE_DEPLACE_PAS,
        Action::Coller if c.pas_lu => PAS_LU,
        Action::Ouvrir
        | Action::OuvrirNouvelOnglet
        | Action::OuvrirEnFace
        | Action::CopierEnFace
        | Action::DeplacerEnFace
        | Action::Couper
        | Action::Copier
        | Action::Coller
        | Action::CopierChemin
        | Action::Renommer
        | Action::NouveauDossier
        | Action::NouveauFichier
        | Action::Annuler => return Reponse::CommeAilleurs,
        // La même boîte pour les deux.
        Action::Supprimer | Action::SupprimerDefinitivement => return Reponse::PourDeBon,
        Action::ClaudeCode | Action::Codex | Action::Terminal => match c.refus_du_terminal {
            "" => return Reponse::CommeAilleurs,
            refus => refus,
        },
        Action::ComparerEnProfondeur | Action::ToutLire => PAS_EN_PROFONDEUR,
        Action::PlusDOptions => SANS_MENU_DE_WINDOWS,
        Action::OuvrirAvec
        | Action::AjouterAUnePage
        | Action::EpinglerAuxFavoris
        | Action::RetirerDesFavoris
        | Action::AjouterALaSoundboard
        | Action::VsCode
        | Action::Proprietes
        | Action::RenommerEnLot
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons => SEULEMENT_SUR_CE_PC,
        Action::OuvrirEmplacement
        | Action::Restaurer
        | Action::ViderLaCorbeille
        | Action::EffacerLesRecents
        | Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage => PAS_ICI,
    })
}

/// Pourquoi rien ne va d'ici au panneau d'en face par `action`, F7 ou F8, si l'un des deux est un lieu distant. Une copie
/// peut toujours venir sur ce PC ou en partir ; un déplacement en vient, ou reste chez son hôte.
pub(super) fn refus_en_face(action: Action, c: &Contexte) -> Option<&'static str> {
    if c.lecture_seule_en_face {
        return Some(LECTURE_SEULE);
    }
    let deplacer = action == Action::DeplacerEnFace;
    if deplacer && c.premier_niveau {
        return Some(PREMIER_NIVEAU_NE_SE_DEPLACE_PAS);
    }
    if c.montre_en_face != Montre::Ailleurs {
        return None;
    }
    match c.montre {
        Montre::Ailleurs => (!(deplacer && c.meme_hote)).then_some(D_UN_LIEU_A_L_AUTRE),
        Montre::Corbeille => Some(DE_LA_CORBEILLE),
        Montre::Docker => Some(PAS_UN_FICHIER),
        Montre::Dossier | Montre::Partout | Montre::Page | Montre::Recents => match deplacer {
            true => Some(rien_ne_quitte_ce_pc()),
            false => (c.racine_en_face && c.dossiers_choisis > 0).then_some(PAS_A_LA_RACINE),
        },
    }
}

/// Le clic droit dans un lieu distant : seulement ce qui peut s'y faire ; chez un serveur, le terminal et les assistants en
/// dernier, sur un dossier ou sur le fond.
pub(super) fn menu(cible: CibleMenu, c: &Contexte) -> Vec<Option<Action>> {
    let possible = |action| disponible(action, c).then_some(Some(action));
    let programmes = [Action::ClaudeCode, Action::Codex, Action::Terminal].into_iter();
    let programmes = programmes.filter_map(possible);
    match cible {
        CibleMenu::Lignes => {
            let ouvrir = [
                Some(Action::Ouvrir),
                Some(Action::OuvrirNouvelOnglet),
                Some(Action::OuvrirEnFace),
                None,
            ];
            // D'un fichier, « Ouvrir » seul.
            let ouvrir = ouvrir.into_iter().filter(|action| match action {
                Some(Action::Ouvrir) | None => c.dossier_seul() || c.fichier_seul(),
                Some(_) => c.dossier_seul(),
            });
            let en_face = [Action::CopierEnFace, Action::DeplacerEnFace];
            let sur_place = [
                Action::Couper,
                Action::Copier,
                Action::Renommer,
                Action::Supprimer,
            ];
            (ouvrir.chain(en_face.into_iter().filter_map(possible)))
                .chain([None])
                .chain(sur_place.into_iter().filter_map(possible))
                .chain([None])
                .chain(programmes.filter(|_| c.dossier_seul()))
                .chain(possible(Action::CopierChemin))
                .collect()
        }
        CibleMenu::Fond => {
            let creer = [Action::NouveauDossier, Action::NouveauFichier];
            // « Coller » s'y montre éteint, comme sur ce PC, tant qu'il n'y a rien à coller.
            ((!c.lecture_seule)
                .then_some(Some(Action::Coller))
                .into_iter()
                .chain(possible(Action::Annuler)))
            .chain([None])
            .chain(creer.into_iter().filter_map(possible))
            .chain([None])
            .chain(programmes)
            .chain(possible(Action::CopierChemin))
            .collect()
        }
    }
}
