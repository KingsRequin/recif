//! Une session chez un faux hôte.

use std::io::Read;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::{
    CheminDistant, EntreeDistante, Etat, Genre, Hote, NomDistant, Panne, Place, Voulu,
};

use super::arbre::{Contenu, Noeud};
use super::maison::Maison;
use super::{Faux, Geste};
use crate::Lointain;
use crate::effacement::{self, Effaces, Juger};
use crate::ensemble::{Envoyes, Petit, Sort, un_par_un};

pub(super) struct SessionFausse {
    faux: Faux,
    hote: Hote,
    morte: bool,
    /// Ce qu'elle a écrit chez un serveur, et les droits qu'il aura à sa place : jusque-là, il n'est qu'à son compte.
    envoyes: Vec<(CheminDistant, u32)>,
}

/// Ceux d'un envoi qui attend sa place chez un serveur.
const DROITS_PENDANT: u32 = 0o600;

impl SessionFausse {
    pub fn nouvelle(faux: Faux, hote: Hote) -> Self {
        faux.monde().ouvertes += 1;
        Self {
            faux,
            hote,
            morte: false,
            envoyes: Vec::new(),
        }
    }

    /// Les droits à donner à ce provisoire ; `None` d'un téléphone. Celui d'une autre session ne se place pas.
    fn envoye(&self, provisoire: &CheminDistant) -> Result<Option<u32>, Panne> {
        if self.hote.est_un_telephone() {
            return Ok(None);
        }
        let mut siens = self.envoyes.iter().filter(|(p, _)| p == provisoire);
        siens
            .next()
            .map(|(_, droits)| Some(*droits))
            .ok_or(Panne::Interne)
    }

    /// Un geste entier : ce qui le précède, puis `f` ; une panne qui ferme la session l'achève.
    fn faire<R>(
        &mut self,
        geste: Geste,
        jeton: &Jeton,
        f: impl FnOnce(&mut Self) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        if self.morte {
            return Err(Panne::Coupee);
        }
        let debut = self.faux.commencer(&self.hote, geste, jeton);
        let rendu = debut.and_then(|()| f(self));
        if let Err(panne) = &rendu {
            self.morte |= panne.ferme_la_session();
        }
        rendu
    }

    fn chez<R>(&self, f: impl FnOnce(&mut Maison) -> R) -> R {
        self.faux.chez(&self.hote, f)
    }

    /// Laisse passer un bloc d'octets : l'hôte peut se taire, ou la session se couper en son milieu. Rend combien sont
    /// passés avant la coupure, s'il y en a une.
    fn passer(&self, octets: usize, jeton: &Jeton) -> Result<Option<usize>, Panne> {
        self.faux.ecouter(&self.hote, jeton)?;
        Ok(self.chez(|maison| {
            let reste = maison.avant_la_coupure.as_mut()?;
            match usize::try_from(*reste) {
                Ok(passes) if passes < octets => {
                    maison.avant_la_coupure = None;
                    Some(passes)
                }
                _ => {
                    *reste -= octets as u64;
                    None
                }
            }
        }))
    }

    fn taille_d_un_bloc(&self) -> usize {
        self.faux.monde().taille_d_un_bloc
    }

    /// Écrit `source` dans `provisoire`, qui vient de naître vide.
    fn verser(
        &self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<(), Panne> {
        let mut bloc = vec![0; self.taille_d_un_bloc()];
        let mut ecrits = 0;
        loop {
            let lus = source.read(&mut bloc).map_err(|_| Panne::SourceIllisible)?;
            if lus == 0 {
                break;
            }
            let coupe = self.passer(lus, jeton)?;
            let passes = &bloc[..coupe.unwrap_or(lus)];
            self.chez(|maison| {
                if let Some(place) = &mut maison.place {
                    let reste = place.libre.checked_sub(passes.len() as u64);
                    place.libre = reste.ok_or(Panne::PlacePleine)?;
                }
                let noeud = maison.arbre.noeud_mut(provisoire);
                match &mut noeud.ok_or(Panne::Introuvable)?.contenu {
                    Contenu::Octets(octets) => octets.extend_from_slice(passes),
                    _ => return Err(Panne::Interne),
                }
                Ok(())
            })?;
            if coupe.is_some() {
                return Err(Panne::Coupee);
            }
            if ecrits == 0 {
                (self.faux).interrompre(&self.hote, Geste::EcrireProvisoire);
            }
            ecrits += lus as u64;
            avance(ecrits);
        }
        match ecrits == taille {
            true => Ok(()),
            false => Err(Panne::AChange),
        }
    }
}

/// Une lecture en cours, le temps qu'elle dure.
struct EnLecture(Faux);

impl EnLecture {
    fn nouvelle(faux: &Faux) -> Self {
        let mut monde = faux.monde();
        monde.lectures += 1;
        monde.lectures_au_plus = monde.lectures_au_plus.max(monde.lectures);
        drop(monde);
        Self(faux.clone())
    }
}

impl Drop for EnLecture {
    fn drop(&mut self) {
        self.0.monde().lectures -= 1;
    }
}

/// Un dossier dont l'hôte ne dit rien de plus.
fn un_dossier(nom: NomDistant) -> EntreeDistante {
    EntreeDistante {
        nom,
        etat: Noeud::dossier().etat(),
        cible: None,
    }
}

impl Drop for SessionFausse {
    fn drop(&mut self) {
        self.faux.monde().ouvertes -= 1;
    }
}

impl Lointain for SessionFausse {
    fn depart(&mut self, jeton: &Jeton) -> Result<CheminDistant, Panne> {
        self.faire(Geste::Depart, jeton, |s| {
            Ok(s.chez(|maison| maison.depart.clone()))
        })
    }

    fn lister(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        self.faire(Geste::Lister, jeton, |s| {
            let entrees = s.chez(|maison| {
                let (dossier, _) = maison.suivi(dossier)?;
                maison.arbre.un_dossier(&dossier)?;
                let entree = |(nom, chemin, noeud): (NomDistant, &CheminDistant, &Noeud)| {
                    let lien = noeud.etat.genre == Genre::Lien;
                    let cible = lien.then(|| maison.arbre.suivre(chemin).ok()).flatten();
                    let cible = cible.and_then(|cible| maison.arbre.noeud(&cible));
                    EntreeDistante {
                        nom,
                        etat: noeud.etat(),
                        cible: cible.map(|noeud| noeud.etat.genre),
                    }
                };
                let boucles = maison.arbre.boucles.iter().filter(|(ou, _)| *ou == dossier);
                let boucles = boucles.map(|(_, nom)| un_dossier(nom.clone()));
                let entrees = maison.arbre.enfants(&dossier).map(entree).chain(boucles);
                Ok((entrees.collect(), maison.sans_fin.contains(&dossier)))
            });
            let (mut entrees, sans_fin): (Vec<EntreeDistante>, bool) = entrees?;
            let coupee = s.chez(|maison| maison.liste_coupee.take());
            if let Some((elements, _)) = coupee {
                entrees.truncate(elements);
            }
            let taille = s.faux.monde().taille_d_un_lot;
            for morceau in entrees.chunks(taille) {
                s.faux.ecouter(&s.hote, jeton)?;
                if lot(morceau.to_vec()).is_break() {
                    return Err(Panne::Arretee);
                }
            }
            let mut dits = 0..;
            if sans_fin {
                loop {
                    s.faux.ecouter(&s.hote, jeton)?;
                    let noms = dits.by_ref().take(taille);
                    let noms = noms.filter_map(|n: u64| NomDistant::new(format!("sans fin {n}")));
                    if lot(noms.map(un_dossier).collect()).is_break() {
                        return Err(Panne::Arretee);
                    }
                }
            }
            coupee.map_or(Ok(()), |(_, panne)| Err(panne))
        })
    }

    fn etat(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.faire(Geste::Etat, jeton, |s| {
            s.chez(|maison| Ok(maison.present(chemin)?.1.etat()))
        })
    }

    fn etat_suivi(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.faire(Geste::EtatSuivi, jeton, |s| {
            s.chez(|maison| Ok(maison.suivi(chemin)?.1.etat()))
        })
    }

    fn chemin_reel(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        self.faire(Geste::CheminReel, jeton, |s| {
            s.chez(|maison| Ok(maison.suivi(chemin)?.0))
        })
    }

    fn cible(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
        self.faire(Geste::Cible, jeton, |s| {
            s.chez(|maison| match &maison.present(chemin)?.1.contenu {
                Contenu::Cible(cible) => Ok(cible.clone()),
                _ => Err(Panne::Autre),
            })
        })
    }

    fn lire(
        &mut self,
        chemin: &CheminDistant,
        au_plus: Option<u64>,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        let _en_cours = EnLecture::nouvelle(&self.faux);
        self.faire(Geste::Lire, jeton, |s| {
            let contenu = s.chez(|maison| match &maison.suivi(chemin)?.1.contenu {
                contenu @ (Contenu::Octets(_) | Contenu::Zeros(_)) => Ok(contenu.clone()),
                Contenu::Aucun | Contenu::Cible(_) => Err(Panne::PasUnFichier),
            })?;
            let taille = match &contenu {
                Contenu::Zeros(taille) => *taille,
                Contenu::Octets(octets) => octets.len() as u64,
                Contenu::Aucun | Contenu::Cible(_) => 0,
            };
            let a_lire = au_plus.unwrap_or(u64::MAX).min(taille);
            let zeros = vec![0; s.taille_d_un_bloc()];
            let mut lus = 0;
            while lus < a_lire {
                let reste = usize::try_from(a_lire - lus).unwrap_or(usize::MAX);
                let taille = reste.min(zeros.len());
                let morceau = match &contenu {
                    Contenu::Octets(octets) => &octets[lus as usize..][..taille],
                    _ => &zeros[..taille],
                };
                let coupe = s.passer(taille, jeton)?;
                let passes = &morceau[..coupe.unwrap_or(taille)];
                s.faux.monde().octets_lus += passes.len() as u64;
                if !passes.is_empty() && bloc(passes).is_break() {
                    return Err(Panne::Arretee);
                }
                if coupe.is_some() {
                    return Err(Panne::Coupee);
                }
                if lus == 0 {
                    s.faux.interrompre(&s.hote, Geste::Lire);
                }
                lus += taille as u64;
            }
            Ok(lus)
        })
    }

    fn ecrire_provisoire(
        &mut self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        voulu: &Voulu,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne> {
        if !provisoire.est_provisoire() {
            return Err(Panne::Interne);
        }
        self.faire(Geste::EcrireProvisoire, jeton, |s| {
            let ici = s.chez(|maison| {
                let ici = maison.libre(provisoire)?;
                if maison.garde(&ici) {
                    return Err(Panne::NonPrisEnCharge);
                }
                let vide = Noeud::fichier(Contenu::Octets(Vec::new()));
                maison.arbre.poser(&ici, vide);
                Ok(ici)
            })?;
            let verse = s.verser(&ici, source, taille, jeton, avance);
            let serveur = !s.hote.est_un_telephone();
            let etat = s.chez(|maison| {
                if let Err(panne) = verse {
                    // Coupé, plus personne n'est là pour l'effacer.
                    if !panne.ferme_la_session() {
                        maison.effacer(&ici);
                    }
                    return Err(panne);
                }
                let noeud = maison.arbre.noeud_mut(&ici).ok_or(Panne::Introuvable)?;
                noeud.etat.modifie = voulu.modifie.or(noeud.etat.modifie);
                noeud.etat.droits = match serveur {
                    true => Some(DROITS_PENDANT),
                    false => voulu.droits.or(noeud.etat.droits),
                };
                Ok(noeud.etat())
            })?;
            let droits = voulu.droits.unwrap_or(crate::provisoire::DROITS);
            // Un autre l'a peut-être effacé, et son nom ressert.
            s.envoyes.retain(|(p, _)| p != provisoire);
            s.envoyes.push((provisoire.clone(), droits));
            Ok(etat)
        })
    }

    fn envoyer_ensemble(&mut self, petits: &[Petit], jeton: &Jeton) -> Envoyes {
        match self.faire(Geste::EnvoyerEnsemble, jeton, |_| Ok(())) {
            Ok(()) => {
                let Some(prevu) = self.chez(|maison| maison.ensemble.take()) else {
                    return un_par_un(self, petits, jeton);
                };
                let (sorts, fait) = prevu(&self.faux, petits);
                self.morte |= fait.is_err_and(|panne| panne.ferme_la_session());
                (sorts, fait)
            }
            Err(panne) => (vec![Sort::PasParti; petits.len()], Err(panne)),
        }
    }

    fn mettre_en_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.faire(Geste::MettreEnPlace, jeton, |s| {
            let droits = s.envoye(provisoire);
            s.chez(|maison| {
                let provisoire = maison.provisoire(provisoire)?;
                let droits = droits?;
                let arrivee = maison.libre(arrivee)?;
                maison.laisser_passer(&provisoire, &arrivee)?;
                maison.arbre.deplacer(&provisoire, &arrivee);
                let neuf = maison.arbre.noeud_mut(&arrivee).ok_or(Panne::Interne)?;
                neuf.etat.droits = droits.or(neuf.etat.droits);
                Ok(())
            })?;
            s.envoyes.retain(|(p, _)| p != provisoire);
            Ok(())
        })
    }

    fn remplacer(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.faire(Geste::Remplacer, jeton, |s| {
            let droits = s.envoye(provisoire);
            s.chez(|maison| {
                let provisoire = maison.provisoire(provisoire)?;
                droits?;
                let (arrivee, ancien) = maison.suivi(arrivee)?;
                let ancien = ancien.etat;
                if ancien.genre != Genre::Fichier {
                    return Err(Panne::PasUnFichier);
                }
                if provisoire.parent() != arrivee.parent() {
                    return Err(Panne::Interne);
                }
                maison.laisser_passer(&provisoire, &arrivee)?;
                let arrivee = maison.change(arrivee)?;
                if maison.sans_remplacement {
                    return Err(Panne::NonPrisEnCharge);
                }
                if maison.proprietaire_refuse {
                    return Err(Panne::ProprietaireRefuse);
                }
                maison.effacer(&arrivee);
                maison.arbre.deplacer(&provisoire, &arrivee);
                let neuf = maison.arbre.noeud_mut(&arrivee).ok_or(Panne::Interne)?;
                neuf.etat.droits = ancien.droits;
                neuf.etat.proprietaire = ancien.proprietaire;
                neuf.etat.groupe = ancien.groupe;
                Ok(())
            })?;
            s.envoyes.retain(|(p, _)| p != provisoire);
            Ok(())
        })
    }

    fn renommer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.faire(Geste::Renommer, jeton, |s| {
            s.chez(|maison| {
                let (de, noeud) = maison.present(de)?;
                let genre = noeud.etat.genre;
                maison.proteger(&de, genre)?;
                let de = maison.change(de)?;
                let vers = maison.libre(vers)?;
                maison.proteger(&vers, genre)?;
                if vers.est_dans(&de) {
                    return Err(Panne::NomRefuse);
                }
                maison.laisser_passer(&de, &vers)?;
                maison.arbre.deplacer(&de, &vers);
                Ok(())
            })
        })
    }

    fn creer_dossier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.faire(Geste::CreerDossier, jeton, |s| {
            s.chez(|maison| {
                let chemin = maison.libre(chemin)?;
                maison.arbre.poser(&chemin, Noeud::dossier());
                Ok(())
            })
        })
    }

    /// Seul un téléphone les regroupe.
    fn suppressions_a_la_fois(&self) -> usize {
        match self.hote.est_un_telephone() {
            true => 16,
            false => 1,
        }
    }

    fn supprimer_fichiers(
        &mut self,
        chemins: &[&CheminDistant],
        juger: Option<&mut Juger>,
        jeton: &Jeton,
    ) -> Effaces {
        let Some(prevu) = self.chez(|maison| maison.suppression.take()) else {
            return effacement::un_par_un(self, chemins, juger, jeton);
        };
        let (sorts, fait) = prevu(&self.faux, chemins);
        self.morte |= fait.is_err_and(|panne| panne.ferme_la_session());
        (sorts, fait)
    }

    fn supprimer_fichier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.faire(Geste::SupprimerFichier, jeton, |s| {
            s.chez(|maison| {
                let (chemin, noeud) = maison.present(chemin)?;
                if noeud.etat.genre == Genre::Dossier {
                    return Err(Panne::PasUnFichier);
                }
                maison.proteger(&chemin, noeud.etat.genre)?;
                let chemin = maison.change(chemin)?;
                maison.effacer(&chemin);
                Ok(())
            })
        })
    }

    fn supprimer_dossier_vide(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.faire(Geste::SupprimerDossierVide, jeton, |s| {
            s.chez(|maison| {
                let (chemin, _) = maison.present(chemin)?;
                maison.arbre.un_dossier(&chemin)?;
                maison.proteger(&chemin, Genre::Dossier)?;
                if maison.arbre.enfants(&chemin).next().is_some() {
                    return Err(Panne::PasVide);
                }
                let chemin = maison.change(chemin)?;
                maison.effacer(&chemin);
                Ok(())
            })
        })
    }

    fn place(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<Option<Place>, Panne> {
        self.faire(Geste::Place, jeton, |s| {
            s.chez(|maison| {
                maison.suivi(dossier)?;
                Ok(maison.place)
            })
        })
    }

    /// Celui d'un volume [monté](Faux::monter) est son rang ; 0, le reste.
    fn volume(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<Option<u64>, Panne> {
        self.faire(Geste::Volume, jeton, |s| {
            s.chez(|maison| {
                let (vrai, _) = maison.suivi(dossier)?;
                let porte = maison.volume(&vrai);
                let rang = maison.volumes.iter().position(|v| Some(v) == porte);
                Ok(Some(rang.map_or(0, |rang| rang as u64 + 1)))
            })
        })
    }

    fn est_protege(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<bool, Panne> {
        self.faire(Geste::EstProtege, jeton, |s| {
            Ok(s.hote.est_multimedia()
                || s.chez(|maison| maison.proteger(dossier, Genre::Dossier).is_err()))
        })
    }
}
