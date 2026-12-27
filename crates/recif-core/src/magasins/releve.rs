//! Le relevé des jeux de ce PC : ce qu'une recherche a trouvé, rapproché du relevé d'avant. Un disque qui se tait
//! ne dit pas que ses jeux sont partis : ceux qu'on y avait vus restent. Il se garde dans `jeux.json` ([`fichier`]).

mod fichier;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub use fichier::lire;

use super::{Jeu, Magasin, Presence, un_par_dossier};
use crate::chemin::{CleDeChemin, rebaser};

/// Les jeux de ce PC, à une certaine heure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Releve {
    /// Un par dossier, rangés par magasin puis par identifiant.
    pub jeux: Vec<JeuReleve>,
    /// Faux si un disque ou un fichier n'a pas répondu : il manque peut-être des jeux.
    pub complet: bool,
    /// En secondes depuis 1970 (UTC) ; 0 si aucun relevé n'a été fait.
    pub heure: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JeuReleve {
    pub jeu: Jeu,
    pub presence: Presence,
    /// Une image du disque, pas encore décodée. À défaut, l'icône de [`Jeu::programme`].
    pub jaquette: Option<PathBuf>,
}

/// Ce qu'une recherche a trouvé.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trouvaille {
    /// Ceux dont le dossier est là, ou dont le disque se tait ([`Presence::PasSue`]).
    pub jeux: Vec<JeuTrouve>,
    /// Les dossiers que leur magasin déclare, et que leur disque dit absents.
    pub absents: Vec<PathBuf>,
    /// Ce qui n'a pas pu se lire.
    pub inconnus: Vec<Inconnu>,
    /// En secondes depuis 1970 (UTC).
    pub heure: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JeuTrouve {
    pub jeu: Jeu,
    pub presence: Presence,
    pub jaquette: Jaquette,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jaquette {
    Connue(Option<PathBuf>),
    /// Son disque ne répond pas.
    PasSue,
}

/// Des jeux dont on ne sait rien : ce qui les décrit n'a pas pu se lire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inconnu {
    pub magasin: Magasin,
    /// Ceux de ce dossier seulement ; sans lui, tous ceux du magasin.
    pub sous: Option<PathBuf>,
}

impl Releve {
    /// Le relevé que donne cette trouvaille, faite après celui-ci.
    pub fn suivi_de(&self, trouvaille: Trouvaille) -> Self {
        let complet =
            trouvaille.inconnus.is_empty() && trouvaille.jeux.iter().all(JeuTrouve::est_su);
        let dossiers_vus: HashSet<CleDeChemin> =
            self.vus().map(|vu| cle(&vu.jeu.dossier)).collect();
        let retenus = self.pas_redits(&trouvaille).into_iter();
        let retenus = retenus.map(|vu| JeuReleve {
            presence: Presence::Retenue,
            ..vu.clone()
        });

        let mut jeux: Vec<JeuReleve> = (trouvaille.jeux.into_iter())
            .map(|trouve| JeuReleve {
                presence: match trouve.presence {
                    Presence::PasSue if dossiers_vus.contains(&cle(&trouve.jeu.dossier)) => {
                        Presence::Retenue
                    }
                    presence => presence,
                },
                jaquette: match trouve.jaquette {
                    Jaquette::Connue(jaquette) => jaquette,
                    Jaquette::PasSue => self.jaquette_de(&trouve.jeu).map(Path::to_path_buf),
                },
                jeu: trouve.jeu,
            })
            .collect();
        jeux.extend(retenus);
        // Deux magasins peuvent dire le même dossier, et un seul l'avoir vérifié : sa présence vaut pour l'autre.
        let mut presences: HashMap<CleDeChemin, Presence> = HashMap::new();
        for releve in &jeux {
            let meilleure = presences.entry(cle(&releve.jeu.dossier));
            let meilleure = meilleure.or_insert(releve.presence);
            *meilleure = releve.presence.min(*meilleure);
        }
        for releve in &mut jeux {
            releve.presence = presences[&cle(&releve.jeu.dossier)];
        }
        // Les disques répondent dans un ordre quelconque : entre deux exemplaires, il ne doit pas décider.
        jeux.sort_by(|a, b| (&a.jeu.dossier, &a.jeu.id).cmp(&(&b.jeu.dossier, &b.jeu.id)));
        let mut jeux = un_par_dossier(jeux, |releve| (&releve.jeu, releve.presence));
        jeux.sort_by(|a, b| (a.jeu.source, &a.jeu.id).cmp(&(b.jeu.source, &b.jeu.id)));
        Self {
            jeux,
            complet,
            heure: trouvaille.heure,
        }
    }

    /// Les jeux d'ici que cette trouvaille n'a pas pu redire, et retiendrait. Leur dossier est à revoir : tant que
    /// leur magasin ne se lit pas, lui seul peut dire qu'ils sont partis.
    pub fn a_revoir(&self, trouvaille: &Trouvaille) -> Vec<Jeu> {
        let redits = trouvaille.jeux.iter().map(|trouve| &trouve.jeu.dossier);
        let redits: HashSet<CleDeChemin> = redits.map(|dossier| cle(dossier)).collect();
        (self.pas_redits(trouvaille).into_iter())
            .filter(|vu| !redits.contains(&cle(&vu.jeu.dossier)))
            .map(|vu| vu.jeu.clone())
            .collect()
    }

    /// Ceux dont le dossier a été vu un jour.
    fn vus(&self) -> impl Iterator<Item = &JeuReleve> {
        let jeux = self.jeux.iter();
        jeux.filter(|vu| vu.presence != Presence::PasSue)
    }

    /// Ceux que couvre un inconnu, sauf si leur disque les dit absents, ou si leur magasin vient de redire le jeu ou
    /// son dossier : c'est ce qu'il vient de dire qui vaut.
    fn pas_redits(&self, trouvaille: &Trouvaille) -> Vec<&JeuReleve> {
        let absents = trouvaille.absents.iter();
        let absents: HashSet<CleDeChemin> = absents.map(|dossier| cle(dossier)).collect();
        let trouves = trouvaille.jeux.iter().map(|trouve| &trouve.jeu);
        let dossiers: HashSet<(Magasin, CleDeChemin)> = (trouves.clone())
            .map(|jeu| (jeu.source, cle(&jeu.dossier)))
            .collect();
        let ids: HashSet<(Magasin, &str)> =
            trouves.map(|jeu| (jeu.source, jeu.id.as_str())).collect();
        let inconnus = &trouvaille.inconnus;
        (self.vus())
            .filter(|JeuReleve { jeu, .. }| {
                let dossier = cle(&jeu.dossier);
                inconnus.iter().any(|inconnu| inconnu.couvre(jeu))
                    && !absents.contains(&dossier)
                    && !dossiers.contains(&(jeu.source, dossier))
                    && !ids.contains(&(jeu.source, jeu.id.as_str()))
            })
            .collect()
    }

    /// La jaquette qu'avait ce jeu ici.
    pub fn jaquette_de(&self, jeu: &Jeu) -> Option<&Path> {
        let mut jeux = self.jeux.iter();
        let releve = jeux.find(|vu| vu.jeu.source == jeu.source && vu.jeu.id == jeu.id)?;
        releve.jaquette.as_deref()
    }
}

impl Trouvaille {
    /// Les magasins qui déclarent des jeux différents dans un même dossier : un seul s'y montrera.
    pub fn magasins_aux_dossiers_partages(&self) -> BTreeSet<Magasin> {
        let mut premiers: HashMap<(Magasin, CleDeChemin), &str> = HashMap::new();
        let jeux = self.jeux.iter().map(|trouve| &trouve.jeu);
        jeux.filter(|jeu| {
            let premier = premiers.entry((jeu.source, cle(&jeu.dossier)));
            *premier.or_insert(&jeu.id) != jeu.id
        })
        .map(|jeu| jeu.source)
        .collect()
    }
}

impl JeuTrouve {
    fn est_su(&self) -> bool {
        self.presence == Presence::Presente && self.jaquette != Jaquette::PasSue
    }
}

impl Inconnu {
    fn couvre(&self, jeu: &Jeu) -> bool {
        let dessous = |sous: &PathBuf| rebaser(&jeu.dossier, sous, sous).is_some();
        self.magasin == jeu.source && self.sous.as_ref().is_none_or(dessous)
    }
}

fn cle(dossier: &Path) -> CleDeChemin {
    CleDeChemin::des_composants(dossier)
}

#[cfg(test)]
mod tests;
