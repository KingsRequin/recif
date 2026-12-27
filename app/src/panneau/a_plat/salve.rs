//! Ce que fait une salve de la surveillance à une vue à plat.
//!
//! Un fichier qui change se met à jour seul. Un dossier qui part ou change de nom emmène ses
//! fichiers, puis tout se relit s'il a changé de nom, comme pour un dossier qui arrive. Le travail
//! suit le nombre de fichiers, pas celui des dossiers partis : en supprimer des centaines ne gèle pas
//! la fenêtre.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::ops::Bound;

use recif_core::entree::{Entree, sous_dossier};
use recif_sys::surveillance::Changement;

use super::destins::{Deplaces, Destins, Emportes, Suite, dans, rebaser};
use crate::contenu::PLAFOND_ECARTS;
use crate::liste::est_nom_court;
use crate::panneau::Panneau;
use crate::panneau::composition::Apport;
use crate::panneau::surveillance::Salve;

impl Panneau {
    /// Une salve de la surveillance, réduite aux fichiers que montre la vue à plat ; ce que font ses
    /// dossiers devient le départ ou le renommage de leurs fichiers, et fait relire. Hors d'une vue à
    /// plat, la salve telle quelle.
    pub(in crate::panneau) fn aplatir(&mut self, (changements, lus): Salve) -> Salve {
        let bilan = self
            .a_plat
            .as_mut()
            .and_then(|a_plat| a_plat.bilan.as_mut());
        let Some(bilan) = bilan else {
            return (changements, lus);
        };
        let mut tri = Aplatissage {
            dossiers: &mut bilan.dossiers,
            lus,
            fichiers: Vec::new(),
            deplaces: Deplaces::default(),
            relire: false,
        };
        for changement in changements {
            tri.ranger(changement);
        }
        let fichiers = tri.fichiers_restants();
        let Aplatissage {
            deplaces,
            mut lus,
            relire,
            ..
        } = tri;
        // Relu aussi : des dossiers, et ce qui ne se montre pas.
        let montres: HashSet<&OsStr> = fichiers.iter().filter_map(nom_arrive).collect();
        lus.retain(|nom, lu| !lu.est_dossier && montres.contains(nom.as_os_str()));
        let mut changements = if deplaces.combien == 0 {
            Vec::new()
        } else {
            self.suivre_les_dossiers(&deplaces, &mut lus)
        };
        changements.extend(fichiers);
        if relire {
            self.relire_a_plat_bientot();
        }
        (changements, lus)
    }

    /// Les fichiers des dossiers `deplaces` s'en vont ou les suivent. Peu nombreux, leurs changements
    /// sont rendus, et `lus` complété : chaque ligne suivra le sien. Au-delà, la liste se refait de
    /// toute façon : ils s'emportent tout de suite, en un parcours. Des homonymes renommés peuvent alors
    /// ne plus être rangés entre eux, jusqu'à la relecture qu'un renommage demande toujours.
    fn suivre_les_dossiers(
        &mut self,
        deplaces: &Deplaces,
        lus: &mut HashMap<OsString, Entree>,
    ) -> Vec<Changement> {
        let (destins, choix_perdus) = self.dans_le_dossier(|entrees| {
            let destins = Destins::nouveaux(entrees, deplaces);
            let contenu = self.contenu.borrow();
            let choix_perdus = destins.choix_perdus(entrees, |nom| contenu.choisi_ou_retenu(nom));
            (destins, choix_perdus)
        });
        self.contenu.borrow_mut().oublier_ces(&choix_perdus);
        if destins.touches <= PLAFOND_ECARTS || destins.croises {
            return self.dans_le_dossier(|entrees| destins.changements(entrees, lus));
        }
        self.composer(Apport::Emportes(Emportes { destins, deplaces }));
        Vec::new()
    }
}

/// Une salve en train d'être rangée, dans l'ordre de ses changements.
struct Aplatissage<'a> {
    /// Les dossiers lus, au point où en est la salve.
    dossiers: &'a mut BTreeSet<OsString>,
    lus: HashMap<OsString, Entree>,
    /// Ce qui arrive aux fichiers des dossiers lus, et combien de dossiers étaient alors partis.
    fichiers: Vec<(usize, Changement)>,
    deplaces: Deplaces,
    relire: bool,
}

impl Aplatissage<'_> {
    fn ranger(&mut self, changement: Changement) {
        match changement {
            Changement::Ajoute(nom) => {
                if self.concerne(&nom) {
                    if self.est_un_dossier(&nom) {
                        self.arrive(&nom);
                    } else {
                        self.noter(Changement::Ajoute(nom));
                    }
                }
            }
            Changement::Modifie(nom) => {
                if self.concerne(&nom) && !self.est_un_dossier(&nom) {
                    self.noter(Changement::Modifie(nom));
                }
            }
            Changement::Supprime(nom) => {
                if self.dossiers.contains(&nom) {
                    self.deplacer(nom, None);
                } else if self.concerne(&nom) {
                    self.noter(Changement::Supprime(nom));
                }
            }
            Changement::Renomme { ancien, nouveau } => {
                let (partait, arrive) = (self.concerne(&ancien), self.concerne(&nouveau));
                if self.dossiers.contains(&ancien) {
                    self.deplacer(ancien, arrive.then_some(nouveau));
                } else {
                    // Un fichier renommé a pu partir depuis, et un dossier reprendre son nouveau nom.
                    if arrive && self.est_un_dossier(&nouveau) {
                        self.arrive(&nouveau);
                    }
                    match (partait, arrive) {
                        (true, true) => {
                            self.noter(Changement::Renomme { ancien, nouveau });
                        }
                        (true, false) => self.noter(Changement::Supprime(ancien)),
                        (false, true) => self.noter(Changement::Ajoute(nouveau)),
                        (false, false) => {}
                    }
                }
            }
            // Le panneau les prend avant.
            Changement::ARelire | Changement::Deplace(_) => {}
        }
    }

    fn noter(&mut self, changement: Changement) {
        self.fichiers.push((self.deplaces.combien, changement));
    }

    /// Vrai si le dossier de `nom` a été lu : sinon, il est caché, derrière un lien ou illisible, et
    /// ce qui s'y passe ne se montre pas. Signalé sous un nom court, il ne se reconnaît pas : tout se
    /// relit.
    fn concerne(&mut self, nom: &OsStr) -> bool {
        let dossier = sous_dossier(nom).unwrap_or_default();
        let lu = self.dossiers.contains(dossier);
        self.relire |= !lu && (dossier.to_string_lossy().split('\\')).any(est_nom_court);
        lu
    }

    fn est_un_dossier(&self, nom: &OsStr) -> bool {
        self.dossiers.contains(nom) || self.lus.get(nom).is_some_and(|e| e.est_dossier)
    }

    /// Un dossier arrivé, que la lecture n'a pas déjà vu : lui seul dit ce qu'il contient.
    fn arrive(&mut self, nom: &OsStr) {
        self.relire |= !self.dossiers.contains(nom);
    }

    /// Le dossier `ancien` est parti, ou s'appelle `nouveau` : ceux qu'il contient le suivent.
    fn deplacer(&mut self, ancien: OsString, nouveau: Option<OsString>) {
        for dossier in avec_ses_dossiers(self.dossiers, &ancien) {
            self.dossiers.remove(&dossier);
            self.dossiers
                .extend(nouveau.as_ref().map(|n| rebaser(&dossier, &ancien, n)));
        }
        // Parti, il emmène ses fichiers et il n'y a rien de plus à lire.
        self.relire |= nouveau.is_some();
        self.deplaces.noter(ancien, nouveau);
    }

    /// Ce qui arrive aux fichiers, une fois suivis les départs de leurs dossiers.
    fn fichiers_restants(&mut self) -> Vec<Changement> {
        let fichiers = std::mem::take(&mut self.fichiers);
        let restant = |(depuis, changement): (usize, Changement)| {
            let dossier = sous_dossier(nom_de_depart(&changement)?).unwrap_or_default();
            match self.deplaces.suite(dossier, depuis) {
                Suite::Reste => Some(changement),
                Suite::Parti => None,
                Suite::Devient(dossier) => match changement {
                    // Relu là où il n'est déjà plus, il s'en va, et le choix avec lui : un autre a pu
                    // prendre son nom. La relecture le montrera.
                    Changement::Renomme { ancien, nouveau }
                        if sous_dossier(&ancien) == sous_dossier(&nouveau) =>
                    {
                        Some(Changement::Renomme {
                            ancien: dans(&dossier, &ancien),
                            nouveau: dans(&dossier, &nouveau),
                        })
                    }
                    Changement::Supprime(nom) | Changement::Renomme { ancien: nom, .. } => {
                        Some(Changement::Supprime(dans(&dossier, &nom)))
                    }
                    _ => None,
                },
            }
        };
        fichiers.into_iter().filter_map(restant).collect()
    }
}

/// Le nom de ce fichier avant ce changement.
fn nom_de_depart(changement: &Changement) -> Option<&OsStr> {
    match changement {
        Changement::Ajoute(nom)
        | Changement::Modifie(nom)
        | Changement::Supprime(nom)
        | Changement::Renomme { ancien: nom, .. } => Some(nom),
        Changement::ARelire | Changement::Deplace(_) => None,
    }
}

/// Le dossier `dossier` et ceux qu'il contient, parmi `dossiers`.
fn avec_ses_dossiers(dossiers: &BTreeSet<OsString>, dossier: &OsStr) -> Vec<OsString> {
    let suivi_de = |fin: &str| {
        let mut nom = dossier.to_os_string();
        nom.push(fin);
        nom
    };
    // Leurs noms commencent par « dossier\ » ; « ] » suit « \ » dans l'ordre des octets.
    let (debut, fin) = (suivi_de("\\"), suivi_de("]"));
    let dedans = dossiers.range::<OsStr, _>((
        Bound::Included(debut.as_os_str()),
        Bound::Excluded(fin.as_os_str()),
    ));
    dossiers
        .get(dossier)
        .into_iter()
        .chain(dedans)
        .cloned()
        .collect()
}

/// Le nom sous lequel un élément est là après ce changement.
fn nom_arrive(changement: &Changement) -> Option<&OsStr> {
    match changement {
        Changement::Ajoute(nom) | Changement::Modifie(nom) => Some(nom),
        Changement::Renomme { nouveau, .. } => Some(nouveau),
        Changement::Supprime(_) | Changement::ARelire | Changement::Deplace(_) => None,
    }
}
