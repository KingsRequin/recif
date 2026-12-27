//! L'avis de ce qui a changé chez un hôte distant, qui n'a pas de corbeille : ce qui est fait, ce qui ne l'est pas, et ce
//! dont rien ne le dit. Aucun ne promet Ctrl+Z.

use recif_core::annulation::{Faite, Inverse, libelle};
use recif_core::citation::{citer, minuscule};
use recif_core::distant::regles::juger_la_saisie;
use recif_core::distant::{
    BilanDistant, CheminDistant, Defaut, DemandeDistante, Hote, LieuDistant, NomDistant,
};
use recif_core::format::{accorder, elements};
use recif_sys::operations::{Bilan, Demande};

use super::{ANNULATION_ABANDONNEE, distant, elements_participe};

/// Vrai si `demande` change un hôte : son avis est d'ici.
pub(in crate::actions::chantier) fn est_la_bas(demande: &Demande) -> bool {
    match demande {
        Demande::Distante(demande) => !demande.laisse_l_hote_intact(),
        demande => demande.est_distante(),
    }
}

/// Ce que dit la fin de `demande`, qui [change un hôte](est_la_bas) ; `None` s'il n'y a rien à dire. `abandonne` : cet
/// inverse ne se retentera pas.
pub(in crate::actions::chantier) fn dire(
    demande: &Demande,
    bilan: &Bilan,
    abandonne: bool,
) -> Option<String> {
    let vide = BilanDistant::default();
    let fait = bilan.distant.as_ref().unwrap_or(&vide);
    let dit = Dit { bilan, fait };
    match demande {
        Demande::Distante(DemandeDistante::Envoyer { vers, .. }) => {
            Some(distant::dire(bilan, fait, Some(&nom_du_lieu(&vers.chemin))))
        }
        Demande::Distante(DemandeDistante::Creer { dans, nom, .. }) => {
            match fait.crees.is_empty() {
                true => Some(dit.un_echec(nom, "créé")),
                false => etranger(&dans.hote, nom),
            }
        }
        Demande::Distante(DemandeDistante::Renommer { dans, nom, nouveau }) => {
            match fait.crees.is_empty() {
                true => Some(dit.un_echec(nom, "renommé")),
                false => etranger(&dans.hote, nouveau),
            }
        }
        Demande::Distante(DemandeDistante::Deplacer { noms, vers, .. }) => {
            Some(dit.un_deplacement(noms.len(), &nom_du_lieu(vers)))
        }
        Demande::Distante(DemandeDistante::Supprimer { noms, .. }) => {
            Some(dit.une_suppression(noms.len()))
        }
        Demande::Inverse(Inverse::RenommageDistant { paires }) => {
            let mut phrase = dit.un_inverse(paires);
            if abandonne {
                phrase = format!("{phrase} {ANNULATION_ABANDONNEE}");
            }
            Some(phrase)
        }
        _ => None,
    }
}

/// Vrai si l'avis attend d'être lu : quelque chose n'est pas fait, ou rien ne dit que ce le soit.
pub(in crate::actions::chantier) fn est_a_garder(bilan: &Bilan) -> bool {
    let sans_defaut = bilan
        .distant
        .as_ref()
        .is_some_and(BilanDistant::est_sans_defaut);
    // Un arrêt avant le premier geste est ce qu'on a demandé.
    let rien = bilan.annulee
        && !bilan.avance
        && (bilan.distant.as_ref()).is_none_or(|fait| fait.incertains == 0);
    !rien && (bilan.annulee || !bilan.erreurs.is_empty() || !sans_defaut)
}

/// Le nom d'un dossier distant, tel qu'une phrase le cite.
fn nom_du_lieu(chemin: &CheminDistant) -> String {
    let nom = chemin.nom();
    nom.map_or_else(|| "/".to_owned(), |nom| nom.affiche())
}

/// Un serveur prend des noms que Windows refuse.
fn etranger(hote: &Hote, nom: &NomDistant) -> Option<String> {
    let juge = juger_la_saisie(hote, str::from_utf8(nom.octets()).ok()?).ok()?;
    juge.etranger.then(|| {
        let nom = citer(&nom.affiche());
        format!("Windows n'accepte pas {nom} : copié sur ce PC, il y prendra un autre nom.")
    })
}

fn joindre(phrases: impl Iterator<Item = String>) -> String {
    let phrases = phrases.filter(|phrase| !phrase.is_empty());
    phrases.collect::<Vec<_>>().join(" ")
}

struct Dit<'a> {
    bilan: &'a Bilan,
    fait: &'a BilanDistant,
}

impl Dit<'_> {
    /// Pourquoi le premier de ceux qui ont ce défaut.
    fn raison(&self, defaut: Defaut) -> Option<String> {
        let premier = self.fait.manquants.iter().find(|m| m.defaut == defaut)?;
        Some(minuscule(&premier.raison))
    }

    /// Un seul élément, qui n'est pas là où il devait.
    fn un_echec(&self, nom: &NomDistant, participe: &str) -> String {
        let nom = citer(&nom.affiche());
        if let Some(incertain) = self.raison(Defaut::Incertain) {
            return format!("{nom} : {incertain}");
        }
        let premiere = || self.bilan.erreurs.first().map(|e| minuscule(e));
        match self.raison(Defaut::Rate).or_else(premiere) {
            Some(raison) => format!("{nom} n'a pas été {participe} : {raison}"),
            None => format!("Arrêté : {nom} n'a pas été {participe}."),
        }
    }

    /// Ce qui a échoué, puis ce dont on ne sait rien.
    fn manques(&self, participe: &str) -> Vec<String> {
        let mut phrases = Vec::new();
        let cite = |defaut| {
            let premier = self.fait.manquants.iter().find(|m| m.defaut == defaut);
            premier.map_or_else(|| ".".to_owned(), |m| format!(" : {}", m.dit()))
        };
        if self.fait.rates > 0 {
            let n = self.fait.rates;
            let ont = accorder(n as u64, "n'a", "n'ont");
            let s = accorder(n as u64, "", "s");
            let raison = cite(Defaut::Rate);
            phrases.push(format!(
                "{} {ont} pas pu être {participe}{s}{raison}",
                elements(n)
            ));
        } else if let Some(erreur) = self.bilan.erreurs.first() {
            phrases.push(erreur.clone());
        }
        if self.fait.incertains > 0 {
            phrases.push(format!("À vérifier{}", cite(Defaut::Incertain)));
        }
        phrases
    }

    fn un_deplacement(&self, nombre: usize, ou: &str) -> String {
        let faits = self.fait.crees.len();
        let debut = match (faits, self.bilan.annulee) {
            // Rien ne le dit.
            (0, false) if self.fait.incertains > 0 => String::new(),
            (0, true) if self.fait.incertains > 0 => "Déplacement arrêté.".to_owned(),
            (0, true) => "Déplacement arrêté : rien n'a été déplacé.".to_owned(),
            (0, false) => "Rien n'a été déplacé.".to_owned(),
            (_, arrete) => {
                let faits = elements_participe(faits, "déplacé");
                let debut = if arrete {
                    "Déplacement arrêté : "
                } else {
                    ""
                };
                let sur = if arrete {
                    format!(" sur {nombre}")
                } else {
                    String::new()
                };
                format!("{debut}{faits}{sur} dans {}.", citer(ou))
            }
        };
        let phrases = [debut].into_iter().chain(self.manques("déplacé"));
        joindre(phrases)
    }

    fn une_suppression(&self, nombre: usize) -> String {
        let faits = self.fait.supprimes;
        let compris = match faits > nombre {
            true => ", contenu des dossiers compris",
            false => "",
        };
        let supprimes = format!(
            "{} définitivement{compris}",
            elements_participe(faits, "supprimé")
        );
        let reste = !self.fait.restes.is_empty();
        let debut = match (faits, self.bilan.annulee) {
            (0, false) if self.fait.incertains > 0 => String::new(),
            (0, true) if self.fait.incertains > 0 => "Suppression arrêtée.".to_owned(),
            (0, true) => "Suppression arrêtée : rien n'a été supprimé.".to_owned(),
            (0, false) if reste => match (self.fait.rates, self.bilan.erreurs.first()) {
                (0, Some(erreur)) => return erreur.clone(),
                _ => "Rien n'a été supprimé.".to_owned(),
            },
            // Un autre l'avait déjà fait.
            (0, false) => match self.bilan.erreurs.first() {
                Some(erreur) => return format!("Rien n'a été supprimé : {}", minuscule(erreur)),
                None => "Ces éléments n'étaient déjà plus là.".to_owned(),
            },
            (_, true) => format!(
                "Suppression arrêtée : {supprimes}.{}",
                match self.fait.incertains {
                    // Un élément incertain est peut-être parti.
                    0 => " Le reste est encore là.",
                    _ => "",
                }
            ),
            (_, false) if reste => format!("Suppression incomplète : {supprimes}."),
            _ => format!("{supprimes}."),
        };
        let phrases = [debut].into_iter().chain(self.manques("supprimé"));
        joindre(phrases)
    }

    fn un_inverse(&self, paires: &[(LieuDistant, LieuDistant)]) -> String {
        let debut = match (self.fait.crees.len(), self.fait.restes.is_empty()) {
            (_, true) if !self.bilan.annulee => {
                let paires = paires.iter();
                let paires = paires.map(|(ici, avant)| (avant.clone(), ici.clone()));
                let faite = Faite::RenommageDistant {
                    paires: paires.collect(),
                };
                return format!("Annulé : {}.", libelle(&faite).defini());
            }
            (0, _) if self.fait.incertains > 0 => String::new(),
            (0, _) => "Rien n'a été annulé.".to_owned(),
            _ => "Tout n'est pas annulé.".to_owned(),
        };
        let phrases = [debut].into_iter().chain(self.manques("annulé"));
        joindre(phrases)
    }
}

#[cfg(test)]
mod tests;
