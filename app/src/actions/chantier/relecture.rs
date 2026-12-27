//! Agir sur les résultats d'une recherche : Everything a pu en rendre qui n'existent plus. Chacun se relit sur
//! un ouvrier avant l'opération ; les absents quittent la demande et les listes, et l'avis le dit. La
//! relecture tient la place de l'opération dans l'ordre, comme la lecture d'un collage : ce qui est
//! demandé après l'attend. Un doute (un accès refusé, un disque muet) laisse l'élément à l'opération, qui
//! le jugera.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::Arc;
use std::time::Instant;

use recif_core::depot::{EffetsDepot, refus_du_depot};
use recif_core::distant::DemandeDistante;
use recif_core::format::{accorder, elements};
use recif_core::noms::meme_nom;
use recif_sys::operations::Demande;

use super::archives::Geste;
use super::depart::sont_liees;
use super::operation::{LectureEnCours, Lue, Operation};
use super::passage::{Memoire, rejouer};
use super::{Chantier, Nature, Nouvelle, Origine, Suite};
use crate::exterieur::Accords;
use crate::exterieur::{self, Exterieur, Relu};

/// Des éléments posés sur le presse-papiers, relus après coup.
#[derive(Debug)]
pub struct Poses {
    origine: Origine,
    chemins: Vec<PathBuf>,
    coupes: bool,
    /// Le numéro de la pose : une autre a pu la remplacer.
    pose: u64,
}

/// Un nom validé dans une liste, à donner à l'élément `chemin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ARenommer {
    /// La liste où le nom a été saisi.
    pub origine: Origine,
    pub chemin: PathBuf,
    pub nom: OsString,
    /// C'est un résultat : lui et son nouveau nom se relisent d'abord, dans son vrai dossier.
    pub resultat: bool,
}

/// Un nom validé, sur ce PC ou chez un hôte distant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NomVoulu {
    Ici(ARenommer),
    /// La liste où il a été saisi, et ce que son hôte aura à faire.
    Ailleurs(Origine, DemandeDistante),
}

impl From<ARenommer> for NomVoulu {
    fn from(voulu: ARenommer) -> Self {
        Self::Ici(voulu)
    }
}

impl Chantier {
    /// Fait `demande` sur des résultats, une fois relus. Une demande distante qui ne prend rien sur ce PC part tout de
    /// suite : ce qu'elle vise, son hôte seul le relit.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn agir_sur_des_resultats(
        &mut self,
        origine: impl Into<Origine>,
        demande: Demande,
    ) -> Vec<Suite> {
        let origine = origine.into();
        let mut chemins = cibles(&demande).to_vec();
        if chemins.is_empty() {
            let part = matches!(&demande, Demande::Distante(distante) if distante.nombre() > 0);
            return self.suivre(|chantier| {
                if part {
                    let nature = nature_de(&demande);
                    chantier.lancer(origine, demande, nature, Instant::now());
                }
                Vec::new()
            });
        }
        if let Demande::Renommer { chemin, nom } = &demande {
            chemins.push(chemin.with_file_name(nom));
        }
        let demandee = Instant::now();
        self.suivre(|chantier| {
            let id = chantier.garder_une_place(Lue::Resultats);
            let retour = chantier.retour.clone();
            let rendre = Arc::new(move |relus| {
                retour(Nouvelle::Relus {
                    id,
                    origine,
                    demande: demande.clone(),
                    relus,
                    demandee,
                });
            });
            exterieur::avec(|e| e.relire(chemins, rendre));
            Vec::new()
        })
    }

    /// Donne son nouveau nom à un élément de n'importe quelle liste.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn renommer_l_element(&mut self, voulu: impl Into<NomVoulu>) -> Vec<Suite> {
        let ARenommer {
            origine,
            chemin,
            nom,
            resultat,
        } = match voulu.into() {
            NomVoulu::Ici(voulu) => voulu,
            NomVoulu::Ailleurs(origine, demande) => {
                return self.agir_sur_des_resultats(origine, Demande::Distante(demande));
            }
        };
        if resultat {
            self.agir_sur_des_resultats(origine, Demande::Renommer { chemin, nom })
        } else {
            self.renommer(origine, chemin, nom)
        }
    }

    /// La place de ce qui est demandé maintenant, que tout ce qui suit attend jusqu'à la fin de sa lecture :
    /// ce qu'elle touchera n'est pas encore sûr. Une boîte ouverte la suit aussi (R725).
    pub(super) fn garder_une_place(&mut self, quoi: Lue) -> u64 {
        let id = self.numeroter();
        for reservee in self.reservees.iter_mut().filter(|o| !o.tient_sa_place()) {
            reservee.apres.push(id);
        }
        self.lectures.push(LectureEnCours::nouvelle(id, quoi));
        id
    }

    /// Les cibles de `demande` sont relues : elle part à sa place, sans les absents.
    pub(super) fn recevoir_les_relus(
        &mut self,
        id: u64,
        origine: Origine,
        mut demande: Demande,
        relus: &[Relu],
        demandee: Instant,
    ) -> Vec<Suite> {
        let fenetre = origine.fenetre;
        let Some(rang) = self.lectures.iter().position(|l| l.id == id) else {
            return Vec::new();
        };
        let LectureEnCours {
            annulation,
            passages,
            ..
        } = self.lectures.remove(rang);
        // Tant que ce qui la précède change le disque, une absence ne prouve rien.
        let mut avant = self.operations.iter().filter(|o| o.id < id);
        let bouge = passages.iter().any(|passage| passage.emmene(&demande))
            || self.lectures.iter().any(|l| l.id < id)
            || avant.any(|o| sont_liees(&o.demande, &demande));
        let absents: Vec<PathBuf> = cibles(&demande)
            .iter()
            .zip(relus)
            .filter(|(_, relu)| !bouge && **relu == Relu::Absent)
            .map(|(chemin, _)| chemin.clone())
            .collect();
        let mut suites = Vec::new();
        if !absents.is_empty() {
            retirer(&mut demande, &absents);
            suites.push(Suite::Disparus {
                chemins: absents.clone(),
            });
        }
        let mut memoire = Memoire::default();
        let refus = if cibles(&demande).is_empty() || !absents.is_empty() && est_un_nom(&demande) {
            avis_des_disparus(absents.len()).map(|texte| Suite::Avis { fenetre, texte })
        } else if let Demande::Renommer { chemin, nom } = &demande
            && !bouge
            && matches!(relus.get(1), Some(Relu::La(_)))
            && !chemin
                .file_name()
                .is_some_and(|ancien| meme_nom(ancien, nom))
        {
            Some(Suite::NomPris {
                fenetre,
                chemin: chemin.clone(),
                nom: nom.clone(),
            })
        } else {
            let texte = match rejouer(&passages, &mut demande) {
                Ok(retenue) => {
                    memoire = retenue;
                    refus_du_transfert(&demande)
                }
                Err(raison) => Some(raison.to_owned()),
            };
            texte.map(|texte| Suite::Avis { fenetre, texte })
        };
        if let Some(refus) = refus {
            self.refuser_la_lecture(id);
            suites.push(refus);
            return suites;
        }
        let nature = nature_de(&demande);
        self.inscrire(Operation {
            annulation,
            memoire,
            disparus: absents.len(),
            ..Operation::nouvelle(id, origine, demande, nature, demandee)
        });
        suites
    }

    /// Copie ou coupe des résultats. Le presse-papiers les prend tout de suite, pour un Ctrl+V immédiat ;
    /// relus, les absents en sortent.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn poser_des_resultats(
        &mut self,
        origine: impl Into<Origine>,
        chemins: Vec<PathBuf>,
        coupes: bool,
    ) -> Vec<Suite> {
        let origine = origine.into();
        let avant = self.pose;
        let suites = self.poser(origine, chemins.clone().into(), coupes);
        if self.pose == avant {
            return suites;
        }
        let retour = self.retour.clone();
        let pose = self.pose;
        let a_relire = chemins.clone();
        let rendre = Arc::new(move |relus| {
            let poses = Poses {
                origine,
                chemins: chemins.clone(),
                coupes,
                pose,
            };
            retour(Nouvelle::PosesRelues { poses, relus });
        });
        exterieur::avec(|e| e.relire(a_relire, rendre));
        suites
    }

    /// Ces éléments posés sont relus : les absents quittent le presse-papiers, s'il est encore à eux.
    pub(super) fn recevoir_les_poses(&mut self, poses: Poses, relus: &[Relu]) -> Vec<Suite> {
        let Poses {
            origine,
            chemins,
            coupes,
            pose,
        } = poses;
        let fenetre = origine.fenetre;
        let paires = chemins.iter().cloned().zip(relus);
        let (absents, restants): (Vec<_>, Vec<_>) =
            paires.partition(|(_, relu)| **relu == Relu::Absent);
        let chemins_de = |paires: Vec<(PathBuf, &Relu)>| -> Vec<PathBuf> {
            paires.into_iter().map(|(chemin, _)| chemin).collect()
        };
        let (absents, restants) = (chemins_de(absents), chemins_de(restants));
        // Un déplacement fini entre-temps les a emmenés : le presse-papiers n'est plus à eux.
        if absents.is_empty() || pose != self.pose || !exterieur::avec(Exterieur::coupe_a_nous) {
            return Vec::new();
        }
        let disparus = avis_des_disparus(absents.len()).unwrap_or_default();
        let mut suites = vec![Suite::Disparus { chemins: absents }];
        if restants.is_empty() {
            exterieur::avec(|e| e.collage_fait(&chemins, coupes));
            suites.push(Suite::Avis {
                fenetre,
                texte: disparus,
            });
            suites.extend(self.oublier_les_coupes());
            return suites;
        }
        for suite in self.poser(origine, restants.into(), coupes) {
            suites.push(match suite {
                Suite::Avis { fenetre, texte } => Suite::Avis {
                    fenetre,
                    texte: format!("{texte} {disparus}"),
                },
                autre => autre,
            });
        }
        suites
    }
}

/// « 1 élément n'existe plus. »
pub fn avis_des_disparus(n: usize) -> Option<String> {
    let existe = accorder(n as u64, "n'existe", "n'existent");
    (n > 0).then(|| format!("{} {existe} plus.", elements(n)))
}

/// Ce que `demande` prend où il est.
fn cibles(demande: &Demande) -> &[PathBuf] {
    match demande {
        Demande::Copier { sources, .. } | Demande::Deplacer { sources, .. } => sources,
        Demande::Corbeille { cibles } | Demande::Supprimer { cibles } => cibles,
        Demande::Renommer { chemin, .. } => slice::from_ref(chemin),
        Demande::Compresser { sources, .. } => sources,
        Demande::Extraire { archive, .. } => slice::from_ref(archive),
        Demande::Distante(DemandeDistante::Envoyer { sources, .. }) => sources,
        // Ce qui vient d'un hôte se relit chez lui, pas sur ce PC.
        Demande::Distante(_) => &[],
        // Un renommage en lot ne part que d'un dossier (R1717), dont la liste est à jour.
        Demande::RenommerEnLot { .. } | Demande::Creer { .. } | Demande::Inverse(_) => &[],
    }
}

fn est_un_nom(demande: &Demande) -> bool {
    matches!(demande, Demande::Renommer { .. })
}

pub(super) fn retirer(demande: &mut Demande, absents: &[PathBuf]) {
    let absents: HashSet<&Path> = absents.iter().map(PathBuf::as_path).collect();
    let est_la = |chemin: &PathBuf| !absents.contains(chemin.as_path());
    if let Demande::Distante(DemandeDistante::Envoyer {
        sources, attendus, ..
    }) = demande
    {
        // Chacun, s'il y en a, va avec sa source.
        let mut presents = sources.iter().map(est_la);
        attendus.retain(|_| presents.next().unwrap_or(false));
        sources.retain(est_la);
    } else if let Demande::Copier {
        sources: chemins, ..
    }
    | Demande::Deplacer {
        sources: chemins, ..
    }
    | Demande::Corbeille { cibles: chemins }
    | Demande::Supprimer { cibles: chemins }
    | Demande::Compresser {
        sources: chemins, ..
    } = demande
    {
        chemins.retain(est_la);
    }
}

fn refus_du_transfert(demande: &Demande) -> Option<String> {
    let (sources, dossier, effet) = match demande {
        Demande::Copier { sources, dossier } => (sources, dossier, EffetsDepot::COPIE),
        Demande::Deplacer { sources, dossier } => (sources, dossier, EffetsDepot::DEPLACEMENT),
        _ => return None,
    };
    refus_du_depot(sources, dossier, effet).map(|refus| refus.to_string())
}

pub(super) fn nature_de(demande: &Demande) -> Nature {
    let transfert = |deplacement| Nature::Transfert {
        deplacement,
        colles: None,
        fin: None,
        apres_le_glisse: false,
        d_ailleurs: false,
    };
    match demande {
        Demande::Copier { .. } => transfert(false),
        Demande::Compresser { .. } | Demande::Extraire { .. } => Nature::Archive {
            extraction: matches!(demande, Demande::Extraire { .. }),
            accords: Accords::default(),
            geste: Geste::default(),
        },
        Demande::Deplacer { .. } => transfert(true),
        Demande::Corbeille { .. } => Nature::Corbeille,
        Demande::Supprimer { cibles } => Nature::Suppression {
            nombre: cibles.len(),
        },
        Demande::Renommer { .. } | Demande::RenommerEnLot { .. } => Nature::Renommage,
        Demande::Distante(demande) => match demande {
            DemandeDistante::Rapporter { .. } | DemandeDistante::Envoyer { .. } => transfert(false),
            DemandeDistante::Creer { .. } => Nature::Creation,
            DemandeDistante::Renommer { .. } => Nature::Renommage,
            DemandeDistante::Deplacer { .. } => transfert(true),
            DemandeDistante::Supprimer { noms, .. } => Nature::Suppression { nombre: noms.len() },
        },
        Demande::Creer { .. } | Demande::Inverse(_) => {
            unreachable!("sans cible, elle ne se relit pas")
        }
    }
}

#[cfg(test)]
mod tests;
