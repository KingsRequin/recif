//! La relecture des doublons cochés, juste avant de les jeter (R1725). Rien n'y est cru sur parole : le disque doit avoir
//! une corbeille où tout tient, et chaque fichier d'un groupe, celui qui reste compris, se relit en entier. Au moindre
//! écart, le groupe entier est écarté.

use std::iter::repeat;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use recif_core::apercu::Jeton;
use recif_core::doublons::{Exemplaire, Groupe, Groupes};
use recif_sys::contenu::{self, Etat, PasLu};
use recif_sys::corbeille::{Accueil, PasDAccueil};
use recif_sys::operations::{Garant, Garants, trop_long};

use super::Arretee;
use super::envoi::Cadence;
use crate::exterieur::Corbeille;
use crate::incidents::signaler;
use crate::ouvriers::{Retour, lancer};

#[derive(Debug, Clone)]
pub struct DemandeDeRelecture {
    /// Celui de la recherche.
    pub dossier: PathBuf,
    /// Une copie de ce que la boîte montrait quand l'utilisateur a pressé le bouton.
    pub groupes: Groupes,
    pub corbeille: Corbeille,
    /// L'utilisateur sait que la corbeille est presque pleine, et continue.
    pub prevenu: bool,
    /// Périmé, la relecture s'arrête et ne dit plus rien.
    pub jeton: Jeton,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeLaRelecture {
    /// Tant d'octets réglés, sur `total`.
    Avance {
        faits: u64,
        total: u64,
    },
    /// Tout est lu ; un dernier regard sur chaque nom : tant de vus, sur `total`.
    Controle {
        faits: usize,
        total: usize,
    },
    Fin(Result<Relus, Refus>),
}

/// Un fichier qui part, sous tous ses noms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partant {
    pub groupe: usize,
    pub rang: usize,
    pub chemins: Vec<PathBuf>,
}

/// Ce qu'une relecture laisse partir.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relus {
    /// Chaque fichier qui part, groupe après groupe.
    pub partants: Vec<Partant>,
    /// Chaque nom de chacun, pour l'opération : la copie se fait ici, pas sur le fil de l'interface.
    pub cibles: Vec<PathBuf>,
    /// Celui qui reste à la place de chacune, tel qu'il vient d'être revu.
    pub garants: Garants,
    /// Les groupes où un fichier a changé, a disparu ou ne se lit plus.
    pub ecartes: Vec<usize>,
    /// Combien de fichiers cochés restent : la corbeille ne prend pas un chemin de cette longueur.
    pub trop_longs: usize,
}

/// Pourquoi rien ne part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    Corbeille(PasDAccueil),
    /// La corbeille ne garde que `place` octets : Windows effacerait le reste pour de bon.
    TropPetite {
        place: u64,
    },
    /// Tout y tiendrait, mais Windows effacerait les plus anciens de ceux qui y sont ; l'utilisateur doit le savoir.
    PresquePleine,
    /// L'ouvrier n'a pas pu mener la relecture.
    Interne,
}

/// Relit sur un ouvrier. La fin vient toujours, sauf si la demande se périme.
pub fn relire(demande: DemandeDeRelecture, retour: Retour<DeLaRelecture>) {
    let ouvrier = {
        let retour = Retour::clone(&retour);
        move || {
            let menee = catch_unwind(AssertUnwindSafe(|| mener(&demande, &|dit| retour(dit))));
            if menee.is_err() && !demande.jeton.perime() {
                signaler("Doublons : panique, la relecture s'arrête");
                retour(DeLaRelecture::Fin(Err(Refus::Interne)));
            }
        }
    };
    if let Err(e) = lancer("recif-doublons-relus", ouvrier) {
        signaler(format_args!("Relecture des doublons impossible : {e}"));
        retour(DeLaRelecture::Fin(Err(Refus::Interne)));
    }
}

/// La relecture entière, sur ce fil.
pub(super) fn mener(demande: &DemandeDeRelecture, rendre: &dyn Fn(DeLaRelecture)) {
    let mut relecture = Relecture {
        demande,
        rendre,
        cadence: Cadence::default(),
        faits: 0,
        total: 0,
        regard: None,
    };
    if let Ok(fin) = relecture.tout()
        && !demande.jeton.perime()
    {
        rendre(DeLaRelecture::Fin(fin));
    }
}

struct Relecture<'a> {
    demande: &'a DemandeDeRelecture,
    rendre: &'a dyn Fn(DeLaRelecture),
    cadence: Cadence,
    faits: u64,
    total: u64,
    /// Les noms revus, et à revoir, pendant le dernier regard.
    regard: Option<(usize, usize)>,
}

impl Relecture<'_> {
    fn tout(&mut self) -> Result<Result<Relus, Refus>, Arretee> {
        let demande = self.demande;
        let mut relus = Relus::default();
        let mut a_jeter: Vec<_> = demande.groupes.a_jeter().collect();
        for (_, groupe, coches) in &mut a_jeter {
            let tous = coches.len();
            coches.retain(|&rang| {
                !groupe.exemplaires()[rang]
                    .chemins
                    .iter()
                    .any(|c| trop_long(c))
            });
            relus.trop_longs += tous - coches.len();
        }
        a_jeter.retain(|(_, _, coches)| !coches.is_empty());
        if let Err(refus) = accueillis(demande, &a_jeter) {
            return Ok(Err(refus));
        }
        self.total = (a_jeter.iter()).fold(0, |total, (_, groupe, _)| {
            total.saturating_add(poids(groupe))
        });
        let mut bons = Vec::new();
        for (numero, groupe, coches) in a_jeter {
            let fin = self.faits + poids(groupe);
            // Le cœur en répond déjà ; jeter tout un groupe ne se rattraperait pas.
            let en_reste = coches.len() < groupe.exemplaires().len();
            match en_reste && self.pareils(groupe)? {
                true => bons.push((numero, groupe, coches)),
                false => relus.ecartes.push(numero),
            }
            self.faits = fin;
            self.avancer(0);
        }
        // Les lectures ont pu durer : un dernier regard sur chacun, bien plus court.
        self.regard = Some((0, bons.iter().map(|(_, groupe, _)| groupe.noms()).sum()));
        self.cadence = Cadence::default();
        let mut garants = Vec::new();
        for (numero, groupe, coches) in bons {
            if !self.inchanges(groupe)? {
                relus.ecartes.push(numero);
                continue;
            }
            // Un groupe coché en entier n'arrive pas ici.
            let Some(garant) = garant_de(groupe, &coches) else {
                relus.ecartes.push(numero);
                continue;
            };
            for rang in coches {
                let chemins = &groupe.exemplaires()[rang].chemins;
                garants.extend(chemins.iter().cloned().zip(repeat(garant.clone())));
                relus.cibles.extend(chemins.iter().cloned());
                relus.partants.push(Partant {
                    groupe: numero,
                    rang,
                    chemins: chemins.clone(),
                });
            }
        }
        relus.garants = garants.into_iter().collect();
        Ok(Ok(relus))
    }

    /// Un nom de plus vient d'être revu.
    fn revu(&mut self) {
        let Some((faits, total)) = &mut self.regard else {
            return;
        };
        *faits += 1;
        let (faits, total) = (*faits, *total);
        if self.cadence.c_est_l_heure() {
            (self.rendre)(DeLaRelecture::Controle { faits, total });
        }
    }

    fn avancer(&mut self, en_cours: u64) {
        if self.cadence.c_est_l_heure() && !self.demande.jeton.perime() {
            (self.rendre)(DeLaRelecture::Avance {
                faits: self.faits + en_cours,
                total: self.total,
            });
        }
    }

    /// Tous ses fichiers sont ceux que la recherche a vus, sous tous leurs noms.
    fn inchanges(&mut self, groupe: &Groupe) -> Result<bool, Arretee> {
        for exemplaire in groupe.exemplaires() {
            for chemin in &exemplaire.chemins {
                if self.demande.jeton.perime() {
                    return Err(Arretee);
                }
                let route = contenu::sans_lien(&self.demande.dossier, chemin);
                let etat = route.and_then(|()| contenu::etat(chemin));
                if !etat.is_ok_and(|etat| est_reste(groupe, exemplaire, &etat)) {
                    return Ok(false);
                }
                self.revu();
            }
        }
        Ok(true)
    }

    /// De même, et leurs contenus, relus en entier, sont pareils.
    fn pareils(&mut self, groupe: &Groupe) -> Result<bool, Arretee> {
        if !self.inchanges(groupe)? {
            return Ok(false);
        }
        let mut la_leur = None;
        let mut lus = 0;
        for exemplaire in groupe.exemplaires() {
            let jeton = &self.demande.jeton;
            let mut avance = |octets| {
                lus += octets;
                self.avancer(lus);
            };
            let chemin = &exemplaire.chemins[0];
            let lue = contenu::empreinte_suivie(chemin, u64::MAX, jeton, &mut avance);
            let lue = match lue {
                Ok(lue) if est_reste(groupe, exemplaire, &lue.etat) => lue.somme,
                Err(PasLu::Arrete) => return Err(Arretee),
                Ok(_) | Err(PasLu::Change | PasLu::Saute(_)) => return Ok(false),
            };
            if *la_leur.get_or_insert(lue) != lue {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Le disque a une corbeille, et tout y tient, sans rien en chasser que l'utilisateur ne sache.
fn accueillis(
    demande: &DemandeDeRelecture,
    a_jeter: &[(usize, &Groupe, Vec<usize>)],
) -> Result<(), Refus> {
    let accueil = demande.corbeille.accueil(&demande.dossier);
    let Accueil { volume, place } = accueil.map_err(Refus::Corbeille)?;
    let octets = |(_, groupe, coches): &(usize, &Groupe, Vec<usize>)| {
        let noms = (coches.iter()).map(|&rang| groupe.exemplaires()[rang].chemins.len() as u64);
        groupe.taille().saturating_mul(noms.sum())
    };
    let total = (a_jeter.iter().map(octets)).fold(0, u64::saturating_add);
    if total > place {
        return Err(Refus::TropPetite { place });
    }
    if demande.prevenu || total == 0 {
        return Ok(());
    }
    // Un volume sans lettre ne dit pas ce que contient la sienne : rien à en annoncer.
    let deja = demande.corbeille.bilan(&volume).map_or(0, |b| b.taille);
    match total.saturating_add(deja) > place {
        true => Err(Refus::PresquePleine),
        false => Ok(()),
    }
}

/// Le premier de ceux que `groupe` garde.
fn garant_de(groupe: &Groupe, coches: &[usize]) -> Option<Arc<Garant>> {
    let mut exemplaires = groupe.exemplaires().iter().enumerate();
    let (_, garde) = exemplaires.find(|(rang, _)| !coches.contains(rang))?;
    Some(Arc::new(Garant {
        chemin: garde.chemins[0].clone(),
        identite: garde.identite,
        taille: groupe.taille(),
        modifie: garde.modifie,
        change: garde.change,
    }))
}

/// Ce qu'il y a à lire d'un groupe.
fn poids(groupe: &Groupe) -> u64 {
    (groupe.taille()).saturating_mul(groupe.exemplaires().len() as u64)
}

/// Ce fichier est encore celui que la recherche a vu, et rien n'y a changé.
fn est_reste(groupe: &Groupe, exemplaire: &Exemplaire, etat: &Etat) -> bool {
    etat.identite == Some(exemplaire.identite)
        && etat.taille == groupe.taille()
        && etat.liens == exemplaire.liens
        && etat.modifie == exemplaire.modifie
        && etat.change == exemplaire.change
}
