//! Ce qui est copié ou coupé dans un lieu distant. Coupé, il se montre éteint tant qu'il est sur le presse-papiers ; ce que Récif
//! en retient ici est la seule preuve d'une coupe : le presse-papiers, n'importe quel programme peut l'écrire.

use std::collections::HashSet;

use recif_core::distant::{DemandeDistante, LieuDistant, NomDistant, Poses};
use recif_core::format::accorder;
use recif_sys::operations::{Bilan, Demande};

use super::avis::elements_participe;
use super::avis::la_bas::est_a_garder;
use super::{Chantier, Suite, avec_chantier};
use crate::ailleurs::meme_hote::est_le_meme;
use crate::exterieur::{self, Exterieur};

/// Les éléments coupés dans un lieu distant.
pub(super) struct CoupeLaBas {
    poses: Poses,
    /// Les mêmes : chaque ligne montrée demande si elle en est.
    noms: HashSet<NomDistant>,
}

impl CoupeLaBas {
    /// Vrai si `demande` emmène, ou rapporte pour les déplacer, exactement ces éléments.
    fn part_avec(&self, demande: &Demande) -> bool {
        let Demande::Distante(
            DemandeDistante::Deplacer { de, noms, .. }
            | DemandeDistante::Rapporter {
                de,
                noms,
                pour_deplacer: true,
                ..
            },
        ) = demande
        else {
            return false;
        };
        self.poses.de == *de
            && self.noms.len() == noms.len()
            && noms.iter().all(|nom| self.noms.contains(nom))
    }
}

/// À la sortie de Récif : ce qui y est copié reste sur le presse-papiers. Ce qui a été coupé chez un hôte le quitte : après lui,
/// personne ne saurait plus que c'est une vraie coupe.
pub fn laisser_le_presse_papiers() {
    let coupe = avec_chantier(|c| c.coupe_la_bas.take().is_some());
    if coupe == Some(true) {
        exterieur::avec(Exterieur::vider_le_notre);
    }
    exterieur::avec(Exterieur::garder_apres_la_sortie);
}

impl Chantier {
    /// Copie, ou coupe, des éléments d'un lieu distant : ils vont au presse-papiers, dans le format de Récif seul. S'il refuse,
    /// rien n'est marqué coupé.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn poser_d_ailleurs(&mut self, fenetre: u64, poses: Poses) -> Vec<Suite> {
        if let Err(e) = exterieur::avec(|e| e.copier_d_ailleurs(&poses)) {
            let texte = e.to_string();
            return vec![Suite::Avis { fenetre, texte }];
        }
        self.pose += 1;
        let n = poses.elements.len();
        let texte = match poses.coupes {
            false => format!("{}.", elements_participe(n, "copié")),
            true => format!(
                "{}. Ctrl+V pour {} coller.",
                elements_participe(n, "coupé"),
                accorder(n as u64, "le", "les")
            ),
        };
        let mut suites = vec![Suite::Avis { fenetre, texte }];
        suites.extend(self.oublier_les_coupes());
        if poses.coupes {
            let noms = poses.elements.iter().map(|(nom, _)| nom.clone()).collect();
            self.coupe_la_bas = Some(CoupeLaBas { poses, noms });
            suites.push(Suite::Coupes);
        }
        suites
    }

    /// Vrai si l'élément `nom` de ce dossier distant est coupé.
    pub fn est_coupe_la_bas(&self, dossier: &LieuDistant, nom: &NomDistant) -> bool {
        self.coupe_la_bas.as_ref().is_some_and(|coupe| {
            let de = &coupe.poses.de;
            coupe.noms.contains(nom)
                && de.chemin == dossier.chemin
                && est_le_meme(&de.hote, &dossier.hote)
        })
    }

    /// Vrai si ce sont bien ces éléments-là que Récif a coupés, et si rien ne les a remplacés sur le presse-papiers.
    pub fn a_coupe(&self, poses: &Poses) -> bool {
        (self.coupe_la_bas.as_ref()).is_some_and(|coupe| coupe.poses == *poses)
            && exterieur::avec(Exterieur::coupe_a_nous)
    }

    /// Vrai si ces éléments coupés sont déjà en train de partir : une coupe ne se colle qu'une fois.
    pub fn colle_deja(&self, poses: &Poses) -> bool {
        let coupe = self.coupe_la_bas.as_ref().filter(|c| c.poses == *poses);
        coupe.is_some_and(|coupe| {
            let mut operations = self.operations.iter().chain(&self.reservees);
            operations.any(|o| coupe.part_avec(&o.demande))
        })
    }

    /// `demande` est finie : si elle a emmené, ou rapporté, tout ce qui était coupé, il n'y a plus rien à coller. S'il en reste, le
    /// presse-papiers le garde.
    pub(super) fn apres_un_depart(&mut self, demande: &Demande, bilan: &Bilan) -> Vec<Suite> {
        let est_elle = (self.coupe_la_bas.as_ref()).is_some_and(|c| c.part_avec(demande));
        let entiere = !bilan.annulee && !est_a_garder(bilan);
        if !entiere || !est_elle {
            return Vec::new();
        }
        exterieur::avec(Exterieur::vider_le_notre);
        self.oublier_les_coupes()
    }
}
