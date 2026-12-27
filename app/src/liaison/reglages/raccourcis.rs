//! La rubrique « Raccourcis » : chaque commande et sa touche, par groupes, puis les touches qui ne se changent pas (R2820).

mod saisie;

use std::cell::RefCell;
use std::collections::BTreeMap;

use recif_core::raccourcis::Commande;
use recif_core::reglages::Changement;
use recif_ui::{LigneDeReglage, SorteDeLigne};

pub(super) use self::saisie::Attendue;
use super::lignes::{gestes, ligne, titre};
use super::{Acte, Suite};
use crate::raccourcis::{self, Voulue};
use crate::reglages;

const PREFIXE: &str = "touche.";
/// La ligne de tous les raccourcis à la fois.
const TOUS: &str = "raccourcis";

thread_local! {
    /// Ceux que « Tout remettre d'origine » vient d'effacer (R2924).
    static EFFACES: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
}

const GROUPES: [(&str, &[Commande]); 5] = [
    (
        "Onglets",
        &[
            Commande::NouvelOnglet,
            Commande::FermerOnglet,
            Commande::RouvrirOnglet,
            Commande::OngletSuivant,
            Commande::OngletPrecedent,
        ],
    ),
    (
        "Se déplacer",
        &[
            Commande::TaperChemin,
            Commande::Rechercher,
            Commande::RechercherPartout,
            Commande::Actualiser,
        ],
    ),
    (
        "Affichage",
        &[
            Commande::DoublePanneau,
            Commande::Disposition,
            Commande::BarreLaterale,
            Commande::Apercu,
            Commande::VueDetails,
            Commande::VueMiniatures,
            Commande::VueCompacte,
        ],
    ),
    (
        "Fichiers",
        &[
            Commande::NouveauDossier,
            Commande::Renommer,
            Commande::CopierEnFace,
            Commande::DeplacerEnFace,
            Commande::CopierChemin,
            Commande::Supprimer,
            Commande::SupprimerDefinitivement,
        ],
    ),
    (
        "Outils",
        &[
            Commande::Assistant1,
            Commande::Assistant2,
            Commande::Reglages,
        ],
    ),
];

const FIXES: [(&str, &str); 13] = [
    ("Ouvrir", "Entrée"),
    ("Voir en grand", "Espace"),
    ("Propriétés", "Alt+Entrée"),
    ("Tout choisir", "Ctrl+A"),
    ("Copier, couper, coller", "Ctrl+C, X, V"),
    ("Annuler", "Ctrl+Z"),
    ("Précédent, suivant", "Alt+←, →"),
    ("Précédent", "Retour arrière"),
    ("Dossier parent", "Alt+↑"),
    ("Onglet suivant, précédent", "Ctrl+Tab, Ctrl+Maj+Tab"),
    ("L'autre panneau", "Tab"),
    ("Ouvrir l'emplacement d'un résultat", "Ctrl+Entrée"),
    ("Menu du clic droit", "Menu, Maj+F10"),
];

pub(super) fn lignes() -> Vec<LigneDeReglage> {
    let mut lignes = Vec::new();
    for (groupe, commandes) in GROUPES {
        lignes.push(titre(&format!("titre.{groupe}"), groupe));
        lignes.extend(commandes.iter().map(|commande| d_une_commande(*commande)));
    }
    lignes.push(titre("titre.fixes", "Touches fixes"));
    lignes.extend(FIXES.map(|(nom, touche)| LigneDeReglage {
        touche: touche.into(),
        fige: true,
        ..ligne(SorteDeLigne::Touche, &format!("fixe.{nom}"), "", nom)
    }));
    lignes.extend(tous());
    lignes
}

/// « Tout remettre d'origine », s'il y a de quoi, puis « Annuler ».
fn tous() -> Option<LigneDeReglage> {
    let (detail, geste) = if reglages::avec(|r| !r.raccourcis.is_empty()) {
        ("", "Tout remettre d'origine")
    } else if EFFACES.with_borrow(|effaces| !effaces.is_empty()) {
        ("Ils sont de nouveau d'origine.", "Annuler")
    } else {
        return None;
    };
    Some(LigneDeReglage {
        detail: detail.into(),
        gestes: gestes(&[(geste, "")]),
        ..ligne(SorteDeLigne::Chemin, TOUS, "", "Tous les raccourcis")
    })
}

/// Un autre geste que « Tout remettre d'origine » : il n'y a plus à l'annuler.
fn changer(changements: impl IntoIterator<Item = Changement>) {
    EFFACES.take();
    reglages::changer_ensemble(changements);
}

fn tout_remettre_ou_annuler() {
    let ecrits = reglages::avec(|r| r.raccourcis.clone());
    if ecrits.is_empty() {
        let effaces = EFFACES.take().into_iter();
        return changer(effaces.map(|(cle, touche)| Changement::Raccourci(cle, Some(touche))));
    }
    // Avant : chaque fenêtre ouverte sur cette page remontre sa ligne pendant le changement.
    EFFACES.set(ecrits.clone());
    let cles = ecrits.into_keys();
    reglages::changer_ensemble(cles.map(|cle| Changement::Raccourci(cle, None)));
}

/// Ce que l'avis dit de cette valeur fausse (« raccourcis.<commande> ») si elle donne une touche déjà prise, ou si la commande
/// n'a plus de touche.
pub(super) fn deja_prise(cle: &str) -> Option<String> {
    let cle = cle.strip_prefix("raccourcis.")?;
    let commande = Commande::TOUTES.into_iter().find(|c| c.cle() == cle)?;
    let touche = raccourcis::texte(commande);
    if !touche.is_empty() && !raccourcis::deja_prise(commande) {
        return None;
    }
    let pourquoi = raccourcis::explication(commande)?;
    Some(match touche {
        "" => format!("« {} » n'a plus de touche. {pourquoi}", commande.nom()),
        _ => format!("« {} » : {pourquoi}", commande.nom()),
    })
}

fn commande_de(cle: &str) -> Option<Commande> {
    let cle = cle.strip_prefix(PREFIXE)?;
    Commande::TOUTES.into_iter().find(|c| c.cle() == cle)
}

fn d_une_commande(commande: Commande) -> LigneDeReglage {
    let touche = raccourcis::textes(commande);
    // Aucun bouton ni menu ne le fait à sa place (R2907).
    let seule = commande == Commande::Actualiser && touche.is_empty();
    let seule = seule.then(|| "Sans touche, rien ne permet plus d'actualiser.".to_owned());
    let notes: Vec<_> = (raccourcis::explication(commande).into_iter())
        .chain(seule)
        .collect();
    LigneDeReglage {
        touche: touche.into(),
        change: reglages::avec(|r| r.raccourcis.contains_key(commande.cle())),
        note: notes.join(" ").into(),
        ..ligne(
            SorteDeLigne::Touche,
            &format!("{PREFIXE}{}", commande.cle()),
            "",
            commande.nom(),
        )
    }
}

pub(super) fn agir(cle: &str, acte: Acte) -> Suite {
    let attendue = match (acte, commande_de(cle)) {
        (Acte::Choisir, Some(commande)) => Some(Attendue::neuve(commande)),
        // Une autre a pu prendre celle d'origine : le même conflit se dit.
        (Acte::Remettre, Some(commande)) => Attendue::vouloir(Voulue::origine(commande)),
        (Acte::Faire(_), None) if cle == TOUS => {
            tout_remettre_ou_annuler();
            None
        }
        _ => None,
    };
    attendue.map_or(Suite::Rien, Suite::Toucher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_commande_est_dans_un_groupe() {
        let rangees: Vec<_> = GROUPES.iter().flat_map(|(_, c)| c.iter()).collect();
        assert_eq!(rangees.len(), Commande::TOUTES.len());
        for commande in Commande::TOUTES {
            assert!(rangees.contains(&&commande), "{commande:?}");
        }
    }
}
