//! La dernière garde de R1201 : ce qu'une page demande ne change jamais un vrai élément, même si un appelant
//! a oublié la règle des fiches (`actions::fiche`). La corbeille a la sienne : rien n'y est renommé, créé ni
//! jeté une seconde fois (`actions::corbeille`) ; et les Récents, où rien de vrai ne change ni n'arrive
//! (`actions::recents`) ; et les lieux distants, d'où rien ne change ce PC, et que rien d'ici ne change
//! (`actions::ailleurs`). Elle se fonde sur l'origine relevée au moment du geste,
//! jamais sur l'onglet montré quand l'opération part : l'utilisateur a pu en changer. Un élément qui a une
//! fiche quelque part se supprime toujours depuis son vrai dossier.

use recif_core::distant::DemandeDistante;
use recif_sys::operations::Demande;

use crate::actions::Montre;
use crate::incidents::signaler;

/// L'avis de ce qu'elle arrête.
pub(super) const REFUS: &str = "Une page ne change rien aux vrais dossiers.";
pub(super) const REFUS_DE_LA_CORBEILLE: &str =
    "À la corbeille, un élément se restaure, se déplace, se copie ou s'efface.";

pub(super) const REFUS_DES_RECENTS: &str =
    "Les Récents ne changent rien aux vrais fichiers : « Ouvrir l'emplacement » d'abord.";

pub(super) const REFUS_D_AILLEURS: &str = "Un lieu distant ne change rien aux disques de ce PC.";
pub(super) const REFUS_VERS_AILLEURS: &str =
    "Ce qui est dans un lieu distant ne se change que de là-bas.";

/// Vrai si `demande` retire un élément d'où il est, ou lui change son nom. Sans cas par défaut : une demande
/// ajoutée se range ici avant de compiler.
fn change_le_vrai(demande: &Demande) -> bool {
    match demande {
        Demande::Deplacer { .. }
        | Demande::Corbeille { .. }
        | Demande::Supprimer { .. }
        | Demande::Renommer { .. }
        | Demande::RenommerEnLot { .. } => true,
        // Une archive se fait ou s'extrait à côté, comme une copie : ce qu'elle lit reste tel quel (R1740). Ctrl+Z
        // défait une opération, qui n'est pas partie d'une page. Ce qui change un hôte a son refus à lui.
        Demande::Copier { .. }
        | Demande::Creer { .. }
        | Demande::Compresser { .. }
        | Demande::Extraire { .. }
        | Demande::Distante(_)
        | Demande::Inverse(_) => false,
    }
}

/// Vrai si `demande` n'a pas de sens sur ce qui est déjà à la corbeille.
fn insensee_a_la_corbeille(demande: &Demande) -> bool {
    match demande {
        Demande::Corbeille { .. }
        | Demande::Renommer { .. }
        | Demande::RenommerEnLot { .. }
        | Demande::Creer { .. }
        | Demande::Compresser { .. }
        | Demande::Extraire { .. } => true,
        Demande::Copier { .. }
        | Demande::Deplacer { .. }
        | Demande::Supprimer { .. }
        | Demande::Distante(_)
        | Demande::Inverse(_) => false,
    }
}

#[cfg(test)]
thread_local! {
    static RETENUES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Combien d'opérations la garde a dû arrêter sur ce fil.
#[cfg(test)]
pub fn retenues() -> usize {
    RETENUES.get()
}

/// Vrai si `demande`, qui ne part pas d'un lieu distant, y change autre chose que d'y copier, ou en rapporte ailleurs que
/// dans un dossier : un Ctrl+V. Sur ce PC, toujours faux.
fn change_un_hote(montre: Montre, demande: &Demande) -> bool {
    let Demande::Distante(demande) = demande else {
        return false;
    };
    match demande {
        DemandeDistante::Envoyer { .. } => false,
        DemandeDistante::Rapporter { .. } => montre != Montre::Dossier,
        DemandeDistante::Creer { .. }
        | DemandeDistante::Renommer { .. }
        | DemandeDistante::Deplacer { .. }
        | DemandeDistante::Supprimer { .. } => true,
    }
}

/// Pourquoi `demande`, venue d'une liste qui montrait `montre`, ne doit pas partir ; `None` si elle le peut.
/// Ce ne serait pas arrivé sans un oubli : le journal le dit.
pub(super) fn retenir(montre: Montre, demande: &Demande) -> Option<&'static str> {
    if demande.hote().is_some_and(|h| h.est_multimedia())
        && !matches!(
            demande,
            Demande::Distante(DemandeDistante::Rapporter {
                pour_deplacer: false,
                ..
            })
        )
    {
        arreter();
        return Some(crate::actions::ailleurs::LECTURE_SEULE);
    }
    let refus = match montre {
        Montre::Ailleurs => (!demande.est_distante()).then_some(REFUS_D_AILLEURS),
        Montre::Docker => Some(REFUS_D_AILLEURS),
        _ if change_un_hote(montre, demande) => Some(REFUS_VERS_AILLEURS),
        Montre::Page => change_le_vrai(demande).then_some(REFUS),
        Montre::Corbeille => insensee_a_la_corbeille(demande).then_some(REFUS_DE_LA_CORBEILLE),
        Montre::Recents => change_le_vrai(demande).then_some(REFUS_DES_RECENTS),
        Montre::Dossier | Montre::Partout => None,
    }?;
    arreter();
    Some(refus)
}

/// Pourquoi des éléments coupés depuis `origine` ne doivent pas l'être : un Ctrl+V les déplacerait, même dans
/// une autre appli. `None` s'ils le peuvent.
pub(super) fn retenir_la_coupe(origine: Origine) -> Option<&'static str> {
    let refus = match origine.montre {
        Montre::Page => REFUS,
        Montre::Recents => REFUS_DES_RECENTS,
        Montre::Ailleurs | Montre::Docker => REFUS_D_AILLEURS,
        Montre::Dossier | Montre::Partout | Montre::Corbeille => return None,
    };
    arreter();
    Some(refus)
}

fn arreter() {
    #[cfg(test)]
    RETENUES.set(RETENUES.get() + 1);
    signaler(
        "Une opération, demandée depuis une page, la corbeille, les Récents ou un lieu distant, a été arrêtée",
    );
}

/// La fenêtre qui demande, et ce que montre la liste d'où part le geste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(Default))]
pub struct Origine {
    pub fenetre: u64,
    pub(super) montre: Montre,
}

impl Origine {
    /// Le geste part d'une liste qui montre `montre`.
    pub fn de(fenetre: u64, montre: Montre) -> Self {
        Self { fenetre, montre }
    }

    /// Le geste ne prend rien à la liste montrée : coller, créer, annuler.
    pub(super) fn sans_liste(fenetre: u64) -> Self {
        Self::de(fenetre, Montre::Dossier)
    }
}

/// Dans les essais du chantier, une fenêtre montre un dossier, sauf dit.
#[cfg(test)]
impl From<u64> for Origine {
    fn from(fenetre: u64) -> Self {
        Self::sans_liste(fenetre)
    }
}

#[cfg(test)]
mod tests;
