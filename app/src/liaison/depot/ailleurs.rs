//! Des fichiers de ce PC lâchés sur un lieu distant s'y copient, jamais plus : rien ne quitte ce PC pour un endroit sans
//! corbeille, Maj tenue ou non. Et ce que le glissé dit de ce qui ne s'y fait pas.

use std::path::PathBuf;

use recif_core::corbeille::passe_par_elle;
use recif_core::depot::{Cible, EffetsDepot};
use recif_core::distant::{Ailleurs, CheminDistant, LieuDistant};

use super::decision::Pointeur;
use super::ordre;
use crate::actions::ailleurs::{D_UN_LIEU_A_L_AUTRE, DE_LA_CORBEILLE, PAS_LU, deplacer_au_clavier};
use crate::actions::{Montre, docker};
use crate::ailleurs::PAS_A_LA_RACINE;
use crate::liaison::Liaison;
use crate::panneau::Panneau;

const SEULS_DES_FICHIERS: &str = "Seuls des fichiers de ce PC s'y copient";
const DEPLACER_AUTREMENT: &str = "Pour déplacer dans ce lieu : coupe, puis colle (Ctrl+X, Ctrl+V)";
/// Un menu n'y aurait qu'un choix.
const AU_BOUTON_GAUCHE: &str = "Glisse avec le bouton gauche : il copie";
const PAS_DE_COPIE: &str = "L'appli d'où cela vient n'en permet pas la copie";
const EN_RENOMMAGE: &str = "Son nom est en train de changer : valide-le d'abord";

impl Liaison {
    /// Le dossier distant où une copie de `sources` irait, lâchée sur `cible`, ou pourquoi elle n'y va pas ; `None` si `cible` n'est
    /// pas d'un lieu distant.
    pub(super) fn envoi_vise(
        &self,
        cible: Option<Cible>,
        p: Pointeur,
        sources: &[PathBuf],
    ) -> Option<Result<LieuDistant, &'static str>> {
        let vers = self.lieu_distant_vise(cible?)?;
        Some(
            vers.and_then(|vers| match self.refus_d_envoyer(&vers, p, sources) {
                Some(refus) => Err(refus),
                None => Ok(vers),
            }),
        )
    }

    /// Le dossier distant sous `cible`, ou pourquoi il ne reçoit rien ; `None` : elle n'est pas d'un lieu distant.
    fn lieu_distant_vise(&self, cible: Cible) -> Option<Result<LieuDistant, &'static str>> {
        let montre = |panneau: &Panneau| {
            panneau.ailleurs()?;
            if panneau.docker().is_some() {
                return Some(Err(docker::PAS_DE_DEPOT));
            }
            let lu = panneau
                .lieu_distant()
                .filter(|_| panneau.peut_recevoir_ailleurs());
            Some(lu.cloned().ok_or(PAS_LU))
        };
        match cible {
            Cible::Liste(cote) => montre(self.nav.rangee(cote)?.panneau()),
            Cible::Ligne(cote, rang) => {
                let panneau = self.nav.rangee(cote)?.panneau();
                let ici = montre(panneau)?;
                let contenu = panneau.contenu();
                let nom = contenu.entrees().get(rang).map(|e| e.nom.as_os_str());
                if (panneau.renommage()).is_some_and(|renomme| Some(renomme) == nom) {
                    return Some(Err(EN_RENOMMAGE));
                }
                let dedans = panneau
                    .dossier_distant_de(rang)
                    .and_then(|lieu| lieu.ailleurs);
                let dedans = dedans.and_then(|ailleurs| ailleurs.dossier().cloned());
                Some(ici.map(|ici| dedans.unwrap_or(ici)))
            }
            Cible::Segment(cote, rang) => {
                let segment = self.nav.rangee(cote)?.segments().get(rang)?;
                let ailleurs = segment.lieu.ailleurs.as_ref()?;
                Some(Ailleurs::dossier(ailleurs).cloned().ok_or(PAS_LU))
            }
            Cible::Onglet(cote, rang) => {
                let panneau = self.nav.rangee(cote)?.panneaux().nth(rang)?;
                panneau.ailleurs()?;
                let refus = panneau.docker().map_or(PAS_LU, |_| docker::PAS_DE_DEPOT);
                Some(panneau.lieu_distant().cloned().ok_or(refus))
            }
            Cible::Favori(_) | Cible::Page(_) | Cible::Lieu(_) | Cible::Disque(_) => None,
        }
    }

    fn refus_d_envoyer(
        &self,
        vers: &LieuDistant,
        p: Pointeur,
        sources: &[PathBuf],
    ) -> Option<&'static str> {
        if vers.hote.est_multimedia() {
            return Some(crate::actions::ailleurs::LECTURE_SEULE);
        }
        if let Some(distants) = ordre::distants() {
            let en_face = self.face_visible().and_then(Panneau::lieu_distant);
            return Some(match vers.hote == distants.de.hote {
                false => D_UN_LIEU_A_L_AUTRE,
                // F8 n'irait que là.
                true if en_face == Some(vers) => deplacer_au_clavier(),
                true => DEPLACER_AUTREMENT,
            });
        }
        // Une autre appli peut donner un nom sans dire où il est.
        if sources.is_empty() || sources.iter().any(|source| !source.is_absolute()) {
            return Some(SEULS_DES_FICHIERS);
        }
        if ordre::d_ou_il_vient() == Montre::Corbeille
            || sources.iter().any(|source| passe_par_elle(source))
        {
            return Some(DE_LA_CORBEILLE);
        }
        if p.touches.droit {
            return Some(AU_BOUTON_GAUCHE);
        }
        if !p.permis.contient(EffetsDepot::COPIE) {
            return Some(PAS_DE_COPIE);
        }
        // Venu d'une autre appli, rien ne le dit encore : l'envoi le verra.
        (vers.chemin == CheminDistant::racine() && ordre::porte_un_dossier())
            .then_some(PAS_A_LA_RACINE)
    }

    /// Vrai si `cible` se montre comme l'arrivée d'un envoi : pas une ligne de fichier, qui vaut la liste.
    pub(super) fn envoi_marque(&self, cible: Option<Cible>) -> bool {
        match cible {
            Some(Cible::Ligne(cote, rang)) => (self.nav.rangee(cote))
                .is_some_and(|rangee| rangee.panneau().dossier_distant_de(rang).is_some()),
            Some(Cible::Segment(..) | Cible::Onglet(..)) => true,
            _ => false,
        }
    }
}
