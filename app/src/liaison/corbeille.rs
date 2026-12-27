//! La corbeille, dans la fenêtre : son en-tête, restaurer ce qui est choisi, montrer un élément sans l'ouvrir,
//! et la vider, compte relu juste avant et confirmation à chaque fois.

use std::path::Path;

use recif_core::annulation::ALaCorbeille;
use recif_core::format::{self, accorder, elements, taille_lisible};
use recif_core::selection::Modificateurs;
use recif_sys::corbeille::Racine;
use recif_ui::EnteteCorbeilleUi;

use super::boites::Boite;
use super::{Liaison, agir};
use crate::actions::chantier::{
    CORBEILLE_OCCUPEE, Vidage, agir_au_chantier, avec_chantier, message_du_vidage, nom_du_volume,
    noms_des_volumes,
};
use crate::exterieur::{self, Exterieur};
use crate::incidents::sur_la_boucle;
use crate::ouvriers::corbeille::{AVider, AuCompte, compter};
use crate::panneau::Panneau;
use crate::panneau::corbeille::BilanDeLaCorbeille;

const INTROUVABLE: &str = "Windows ne dit pas où est la corbeille : rien n'a été effacé.";
const DEJA_VIDE: &str = "La corbeille est déjà vide.";
const COMPTE_EN_COURS: &str = "Compte de ce que contient la corbeille…";
const DOSSIER_A_RESTAURER: &str =
    "À la corbeille, un dossier ne s'ouvre pas : restaure-le d'abord.";
pub(super) const PAS_PARTOUT: &str =
    "« Partout » ne cherche pas dans la corbeille ; la recherche, ici, la filtre.";

/// Ce que dit l'en-tête de la corbeille ; vide sur un dossier ou une page.
pub(super) fn entete(panneau: &Panneau) -> EnteteCorbeilleUi {
    let Some(bilan) = panneau.bilan_de_la_corbeille() else {
        return EnteteCorbeilleUi::default();
    };
    let compte = compte_montre(&bilan);
    let mut manques = Vec::new();
    if !bilan.illisibles.is_empty() {
        let volumes = noms_des_volumes(bilan.illisibles.iter().map(|v| v.as_path()));
        let n = bilan.illisibles.len() as u64;
        let verbe = accorder(n, "ne se lit pas", "ne se lisent pas");
        manques.push(format!("{volumes} {verbe}"));
    }
    if bilan.inconnus > 0 {
        let n = bilan.inconnus as u64;
        let quoi = accorder(
            n,
            "élément sans origine connue",
            "éléments sans origine connue",
        );
        manques.push(format!("{} {quoi}", format::nombre(n)));
    }
    EnteteCorbeilleUi {
        compte: compte.into(),
        manque: manques.join(" ; ").into(),
        choix: panneau.contenu().selection.bilan().0 > 0,
        a_vider: !est_vide(panneau),
    }
}

/// Ce que l'en-tête dit de ce qui est lu.
fn compte_montre(bilan: &BilanDeLaCorbeille) -> String {
    // Au-delà de deux, l'en-tête n'a pas la place de les nommer.
    let attendus = match bilan.attendus.len() {
        n @ 3.. => format!("{n} disques"),
        _ => noms_des_volumes(bilan.attendus.iter().map(|v| v.as_path())),
    };
    let lu = format!(
        "{}, {}",
        elements(bilan.nombre),
        taille_lisible(bilan.taille)
    );
    match (bilan.nombre, bilan.en_lecture) {
        (0, false) => String::new(),
        (0, true) if attendus.is_empty() => "Lecture…".to_owned(),
        (0, true) => format!("Lecture de {attendus}…"),
        (_, false) => lu,
        (_, true) if attendus.is_empty() => format!("{lu} (lecture…)"),
        (_, true) => format!("{lu} (lecture de {attendus}…)"),
    }
}

/// Vrai si l'onglet sait qu'il n'y a rien à vider : un disque pas encore lu, ou qui ne se lit pas, a pu garder
/// quelque chose.
pub(super) fn est_vide(panneau: &Panneau) -> bool {
    panneau.bilan_de_la_corbeille().is_some_and(|bilan| {
        bilan.nombre == 0 && bilan.inconnus == 0 && !bilan.en_lecture && bilan.illisibles.is_empty()
    })
}

/// La question posée avant de vider : ce que chaque disque contenait en la posant, et celui qui est choisi.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct QuestionDuVidage {
    /// Jamais aucun.
    disques: Vec<AVider>,
    /// Ceux que Récif ne vide pas : sans lettre, ou qui n'ont pas répondu.
    laisses: Vec<Racine>,
    /// Le disque choisi ; `None` : tous.
    choisi: Option<usize>,
}

impl QuestionDuVidage {
    /// `None` s'il n'y a rien à vider.
    fn de(comptes: Vec<AuCompte>) -> (Option<Self>, Vec<Racine>) {
        let (mut disques, mut laisses) = (Vec::new(), Vec::new());
        for AuCompte { racine, bilan } in comptes {
            match bilan {
                Some(attendu) if attendu.nombre > 0 => disques.push(AVider { racine, attendu }),
                Some(_) => {}
                None => laisses.push(racine),
            }
        }
        let question = (!disques.is_empty()).then(|| Self {
            disques,
            laisses: laisses.clone(),
            choisi: None,
        });
        (question, laisses)
    }

    /// Les choix montrés : tous, puis chacun ; aucun s'il n'y a qu'un disque.
    pub(super) fn choix(&self) -> Vec<String> {
        if self.disques.len() < 2 {
            return Vec::new();
        }
        let chacun = (self.disques.iter()).map(|d| nom_du_volume(&d.racine.volume));
        std::iter::once("Tous les disques".to_owned())
            .chain(chacun)
            .collect()
    }

    /// Celui de ce rang dans [`Self::choix`].
    pub(super) fn choisir(&mut self, rang: usize) {
        if rang <= self.disques.len() {
            self.choisi = rang.checked_sub(1);
        }
    }

    pub(super) fn choisi(&self) -> usize {
        self.choisi.map_or(0, |rang| rang + 1)
    }

    fn vises(&self) -> &[AVider] {
        match self.choisi {
            Some(rang) => std::slice::from_ref(&self.disques[rang]),
            None => &self.disques,
        }
    }

    pub(super) fn message(&self) -> String {
        let message = message_du_vidage(self.vises());
        match laisses(&self.laisses) {
            Some(laisses) if self.choisi.is_none() => format!("{message} {laisses}"),
            _ => message,
        }
    }

    pub(super) fn a_vider(&self, fenetre: u64) -> Vidage {
        Vidage {
            fenetre,
            disques: self.vises().to_vec(),
        }
    }
}

/// Ce qui se dit des volumes que Récif ne vide pas.
fn laisses(racines: &[Racine]) -> Option<String> {
    let dire = |se_vide: bool, un: &str, plusieurs: &str| {
        let siens: Vec<&Path> = (racines.iter())
            .filter(|r| r.se_vide() == se_vide)
            .map(|r| r.volume.as_path())
            .collect();
        let suite = accorder(siens.len() as u64, un, plusieurs);
        let volumes = noms_des_volumes(siens.into_iter());
        (!volumes.is_empty()).then(|| format!("{volumes} {suite}"))
    };
    let phrases = [
        dire(
            false,
            "n'a pas de lettre de lecteur, et ne se vide pas d'ici.",
            "n'ont pas de lettre de lecteur, et ne se vident pas d'ici.",
        ),
        dire(
            true,
            "n'a pas répondu : sa corbeille reste.",
            "n'ont pas répondu : leur corbeille reste.",
        ),
    ];
    let phrases: Vec<String> = phrases.into_iter().flatten().collect();
    (!phrases.is_empty()).then(|| phrases.join(" "))
}

impl Liaison {
    /// « Restaurer » : les éléments choisis retournent d'où ils viennent.
    pub(super) fn restaurer_les_choisis(&mut self) {
        let elements: Vec<ALaCorbeille> = {
            let panneau = self.nav.panneau();
            let contenu = panneau.contenu();
            (contenu.selection.choisies(contenu.entrees()))
                .filter_map(|e| {
                    Some(ALaCorbeille {
                        origine: e.jete.as_ref()?.origine.clone(),
                        dans_la_corbeille: panneau.chemin_de(&e.nom)?,
                    })
                })
                .collect()
        };
        let origine = self.origine();
        agir_au_chantier(move |c| c.restaurer(origine, elements));
    }

    /// Double-clic, Entrée ou « Aperçu » sur l'élément jeté de ce rang : il se montre en grand, sans s'ouvrir.
    pub(super) fn montrer_le_jete(&mut self, i: usize) {
        self.faire(|nav| nav.cliquer(i, Modificateurs::default()));
        let dossier =
            (self.nav.panneau().contenu().entrees().get(i)).is_some_and(|e| e.est_dossier);
        if dossier {
            self.dire(DOSSIER_A_RESTAURER.to_owned());
        } else {
            self.ouvrir_en_grand();
        }
    }

    /// « Vider la corbeille… » : ce qu'elle contient se recompte, puis la question se pose.
    pub(super) fn demander_a_vider(&mut self) {
        if avec_chantier(|c| c.touche_la_corbeille()).unwrap_or(true) {
            return self.dire(CORBEILLE_OCCUPEE.to_owned());
        }
        let numero = self.numero;
        let rendre = move |comptes: Option<Vec<AuCompte>>| {
            sur_la_boucle(
                || "le compte de la corbeille",
                move || agir(numero, move |l| l.confirmer_le_vidage(comptes)),
            );
        };
        self.dire(COMPTE_EN_COURS.to_owned());
        compter(exterieur::avec(Exterieur::corbeille), rendre);
    }

    /// Le compte est revenu. L'utilisateur est peut-être passé à autre chose : rien ne s'ouvre alors.
    fn confirmer_le_vidage(&mut self, comptes: Option<Vec<AuCompte>>) {
        if self.boite.is_some() || !self.nav.panneau().montre_la_corbeille() {
            return;
        }
        let Some(comptes) = comptes else {
            return self.dire(INTROUVABLE.to_owned());
        };
        if !self.quitter_le_renommage() {
            return;
        }
        match QuestionDuVidage::de(comptes) {
            (Some(question), _) => {
                self.oublier_l_avis();
                self.demander_le_vidage(question);
            }
            (None, restants) => {
                let laisses = laisses(&restants);
                self.dire(laisses.unwrap_or_else(|| DEJA_VIDE.to_owned()));
            }
        }
    }

    /// Un des choix de la question : son compte se montre.
    pub(super) fn choisir_dans_la_boite(&mut self, rang: usize) {
        if let Some(Boite::ViderLaCorbeille(question)) = &mut self.boite {
            question.choisir(rang);
            self.montrer_la_question();
        }
    }
}

#[cfg(test)]
mod tests;
