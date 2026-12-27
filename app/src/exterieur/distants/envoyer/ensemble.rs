//! Envoyer d'un coup de petits fichiers voisins (R2741). Ce qu'un ensemble refuse repasse seul, par le chemin de tous les fichiers : lui
//! seul sait poser un nom voisin, remplacer, ignorer, et dire pourquoi.

use std::collections::HashSet;
use std::fs;
use std::io::Read;

use recif_core::distant::Voulu;
use recif_core::distant::noms::sans_casse;
use recif_distant::{FICHIERS_MAX, OCTETS_MAX, Petit, Sort, TAILLE_MAX};

use super::super::a_envoyer::{date, est_en_ligne};
use super::super::arbre::Quoi;
use super::super::la_bas::{Verdict, nom_neuf};
use super::{Arret, Echec, EnCours, est_place, et_sa_copie};

/// Combien de voisins se regardent pour remplir un ensemble : de gros fichiers peuvent séparer les petits.
const VOISINS_VUS: usize = 4 * FICHIERS_MAX;

impl EnCours<'_, '_> {
    /// Les fichiers qui peuvent partir avec celui-ci, lui en tête : petits, du même dossier, sans rien à remplacer ; aucun, s'il doit
    /// partir seul.
    fn voisins(&self, rang: usize) -> Vec<usize> {
        let elements = &self.a_envoyer.arbre.elements;
        let parent = elements[rang].parent;
        let (mut ensemble, mut octets, mut noms) = (Vec::new(), 0, HashSet::new());
        let freres = (rang..elements.len()).take_while(|&r| elements[r].parent == parent);
        for r in freres.take(VOISINS_VUS) {
            let petit = match elements[r].quoi {
                Quoi::Fichier { taille, .. } => Some(taille).filter(|&t| t <= TAILLE_MAX),
                _ => None,
            };
            let taille = petit.filter(|_| !self.essayes.contains(&r) && self.attendu(r).is_none());
            // Deux homonymes du lot, à la casse près : le second verra le premier. Un serveur aussi peut les confondre (un volume de Mac, un
            // partage de Windows), et rien ne le dit d'avance.
            let pris = taille.filter(|taille| {
                octets + taille <= OCTETS_MAX && noms.insert(sans_casse(elements[r].nom.octets()))
            });
            match pris {
                Some(taille) => {
                    octets += taille;
                    ensemble.push(r);
                }
                None if r == rang => break,
                None => {}
            }
            if ensemble.len() == FICHIERS_MAX {
                break;
            }
        }
        ensemble
    }

    /// Le fichier de ce PC, entier et tel qu'il était d'un bout à l'autre de sa lecture ; `None` : il partira seul.
    fn lire(&self, rang: usize) -> Option<Petit> {
        let ici = self.a_envoyer.ici(rang);
        if est_en_ligne(&fs::symlink_metadata(&ici).ok()?) {
            return None;
        }
        let source = fs::File::open(&ici).ok()?;
        let avant = source.metadata().ok()?;
        let mut octets = Vec::new();
        source.take(TAILLE_MAX + 1).read_to_end(&mut octets).ok()?;
        let apres = fs::metadata(&ici).ok()?;
        let intact = octets.len() as u64 == avant.len()
            && avant.len() <= TAILLE_MAX
            && apres.len() == avant.len()
            && apres.modified().ok() == avant.modified().ok();
        let dossier = self.dossier(rang);
        intact.then(|| Petit {
            provisoire: dossier.joindre(&nom_neuf()),
            arrivee: dossier.joindre(&self.a_envoyer.arbre.elements[rang].nom),
            octets,
            voulu: Voulu {
                modifie: date(&avant),
                droits: None,
            },
        })
    }

    /// Envoie ce fichier avec ses petits voisins, s'il en a, et règle le sort de ceux qui l'ont. Rend ce qui a tout arrêté.
    pub(super) fn envoyer_un_ensemble(&mut self, rang: usize) -> Option<Arret> {
        let voisins = self.voisins(rang);
        if voisins.len() < 2 {
            return None;
        }
        let lus = lire_tous(&voisins, || self.la.est_arrete(), |r| self.lire(r));
        let Some((vus, lus)) = lus else {
            return Some(Arret::Demande);
        };
        self.essayes.extend(&voisins[..vus]);
        let (rangs, petits): (Vec<_>, Vec<_>) = lus.into_iter().unzip();
        if petits.len() < 2 {
            return None;
        }
        let (sorts, fait) = self.la.session.envoyer_ensemble(&petits, &self.la.jeton);
        let mut incertains = Vec::new();
        let mut restes = Vec::new();
        for ((&rang, petit), sort) in rangs.iter().zip(&petits).zip(sorts) {
            match sort {
                Sort::La { ecrit, droits } => {
                    self.compter(rang, petit.arrivee.clone(), &ecrit);
                    self.compter_s_il_est_prive(droits);
                    self.regles.insert(rang);
                }
                Sort::Incertain(ecrit) => incertains.push((rang, petit, ecrit)),
                Sort::Refuse(_) | Sort::PasParti => restes.push((rang, &petit.provisoire)),
            }
        }
        let total = self.a_envoyer.arbre.octets;
        self.suivi.passer(self.faits, Some(total));
        let Err(panne) = fait else {
            return None;
        };
        let mut arret = None;
        let verdicts = (self.la).conclure_tous(panne, &incertains, |session, geste, jeton| {
            let (_, petit, ecrit) = geste;
            est_place(session, &petit.provisoire, &petit.arrivee, ecrit, jeton)
        });
        for ((rang, petit, ecrit), verdict) in incertains.iter().zip(verdicts) {
            self.regles.insert(*rang);
            let echec = match verdict {
                Verdict::Fait => {
                    self.compter(*rang, petit.arrivee.clone(), ecrit);
                    let vu = self.la.session.etat_suivi(&petit.arrivee, &self.la.jeton);
                    self.compter_s_il_est_prive(vu.ok().and_then(|vu| vu.droits));
                    continue;
                }
                Verdict::PasFait => {
                    restes.push((*rang, &petit.provisoire));
                    self.rompre(panne)
                }
                Verdict::Inconnu(pourquoi) => {
                    // Le provisoire reste : il est peut-être la seule bonne copie là-bas.
                    self.bilan.ancien_en_doute = true;
                    let pourquoi = et_sa_copie(pourquoi);
                    Echec::Incertain(pourquoi.into(), self.la.arret(panne))
                }
            };
            arret = self.noter_l_echec(*rang, echec);
        }
        if panne.ferme_la_session() {
            self.la
                .effacer_tous(restes.iter().map(|(_, provisoire)| *provisoire));
        }
        if arret.is_none() && !incertains.is_empty() {
            // Tout ce qui s'est perdu était fait : ceux qui n'étaient pas partis reprennent leur tour.
            for (rang, _) in restes {
                self.essayes.remove(&rang);
            }
            return None;
        }
        if arret.is_none()
            && let Some((rang, _)) = restes.first()
        {
            // Comme le fichier en cours d'un envoi un par un : c'est lui qui dit pourquoi tout s'arrête.
            self.regles.insert(*rang);
            arret = self.noter_l_echec(*rang, Echec::DeTout(self.la.arret(panne)));
        }
        arret.or_else(|| Some(self.la.arret(panne)))
    }
}

/// Lit ces fichiers tant que [`OCTETS_MAX`] n'est pas atteint : ils ont pu grossir depuis la liste. Rend combien ont été vus, et ceux
/// qui partent ; `None` après un arrêt, qui n'attend que la lecture en cours.
fn lire_tous(
    voisins: &[usize],
    est_arrete: impl Fn() -> bool,
    lire: impl Fn(usize) -> Option<Petit>,
) -> Option<(usize, Vec<(usize, Petit)>)> {
    let (mut lus, mut octets) = (Vec::new(), 0);
    for (vus, &rang) in voisins.iter().enumerate() {
        if est_arrete() {
            return None;
        }
        let Some(petit) = lire(rang) else {
            continue;
        };
        octets += petit.octets.len() as u64;
        if octets > OCTETS_MAX {
            return Some((vus, lus));
        }
        lus.push((rang, petit));
    }
    Some((voisins.len(), lus))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use recif_core::distant::CheminDistant;

    use super::*;

    fn petit(taille: u64) -> Petit {
        Petit {
            provisoire: CheminDistant::racine(),
            arrivee: CheminDistant::racine(),
            octets: vec![0; taille as usize],
            voulu: Voulu::default(),
        }
    }

    /// Un partage qui ne répond plus : chaque lecture attend Windows, et l'arrêt n'attend que celle en cours.
    #[test]
    fn un_arret_n_attend_pas_les_lectures_suivantes() {
        let lus = Cell::new(0);
        let lire = |_| {
            lus.set(lus.get() + 1);
            Some(petit(1))
        };
        let voisins: Vec<_> = (0..64).collect();
        assert!(lire_tous(&voisins, || lus.get() == 3, lire).is_none());
        assert_eq!(lus.get(), 3);
    }

    /// Ils ont grossi depuis la liste : ce qui est en mémoire reste borné, et ceux qui n'y tiennent pas partiront après.
    #[test]
    fn des_fichiers_qui_grossissent_ne_remplissent_pas_la_memoire() {
        let voisins: Vec<_> = (0..64).collect();
        let lire = |rang| (rang != 2).then(|| petit(TAILLE_MAX));
        let (vus, lus) = lire_tous(&voisins, || false, lire).unwrap();
        let octets: usize = lus.iter().map(|(_, petit)| petit.octets.len()).sum();
        assert_eq!(octets as u64, OCTETS_MAX);
        // Celui qui ne se lit pas est vu, et partira seul.
        assert_eq!((vus, lus.len()), (17, 16));
    }
}
