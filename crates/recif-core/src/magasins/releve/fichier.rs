//! `jeux.json` : le dernier relevé, pour montrer la page Jeux aussitôt. Il se refait : abîmé, ou d'une autre
//! version, il vaut un relevé vide, et rien ne se met de côté.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};

use super::super::chemins::{chemin_entier, exe_du_dossier};
use super::super::lancement::LancementEcrit;
use super::super::{Jeu, Numero, Presence, nom_lisible};
use super::{JeuReleve, Releve};
use crate::session::CheminRetenu;
use crate::stockage::lire_octets;

const VERSION: u64 = 1;

/// Le relevé de `chemin`, vide s'il ne se lit pas.
pub fn lire(chemin: &Path) -> Releve {
    let octets = lire_octets(chemin).ok().flatten();
    octets.and_then(|o| analyser(&o)).unwrap_or_default()
}

pub(super) fn analyser(octets: &[u8]) -> Option<Releve> {
    let ecrit: FichierEcrit = serde_json::from_slice(octets).ok()?;
    (ecrit.version == VERSION).then(|| Releve {
        jeux: ecrit.jeux.into_iter().filter_map(JeuEcrit::lire).collect(),
        complet: ecrit.complet,
        heure: ecrit.heure,
    })
}

#[derive(Serialize, Deserialize)]
struct FichierEcrit {
    version: u64,
    heure: u64,
    complet: bool,
    jeux: Vec<JeuEcrit>,
}

/// Le magasin n'y est pas : la façon de lancer le dit.
#[derive(Serialize, Deserialize)]
struct JeuEcrit {
    /// Seulement si la façon de lancer ne le dit pas (`Lancement::id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    nom: String,
    dossier: CheminRetenu,
    lancement: LancementEcrit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    programme: Option<CheminRetenu>,
    a_mettre_a_jour: bool,
    presence: Presence,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jaquette: Option<CheminRetenu>,
}

/// Le contenu de `jeux.json`.
impl Serialize for Releve {
    fn serialize<S: Serializer>(&self, sortie: S) -> Result<S::Ok, S::Error> {
        FichierEcrit {
            version: VERSION,
            heure: self.heure,
            complet: self.complet,
            jeux: self.jeux.iter().map(JeuEcrit::from).collect(),
        }
        .serialize(sortie)
    }
}

impl From<&JeuReleve> for JeuEcrit {
    fn from(releve: &JeuReleve) -> Self {
        let jeu = &releve.jeu;
        Self {
            id: jeu.lancement.id().is_none().then(|| jeu.id.clone()),
            nom: jeu.nom.clone(),
            dossier: jeu.dossier.as_path().into(),
            lancement: (&jeu.lancement).into(),
            programme: jeu.programme.as_deref().map(CheminRetenu::from),
            a_mettre_a_jour: jeu.a_mettre_a_jour,
            presence: releve.presence,
            jaquette: releve.jaquette.as_deref().map(CheminRetenu::from),
        }
    }
}

impl JeuEcrit {
    /// N'importe quel programme peut écrire ce fichier : rien n'y est cru sur parole, comme chez les magasins.
    fn lire(self) -> Option<JeuReleve> {
        // Aucun jeu n'est à la racine d'un disque.
        let dossier = entier(&self.dossier).filter(|dossier| dossier.parent().is_some())?;
        let lancement = self.lancement.lire(&dossier)?;
        let id = match lancement.id() {
            Some(id) => id,
            None => Numero::lire(&self.id?)?.to_string(),
        };
        let programme = self.programme.as_ref().and_then(entier);
        Some(JeuReleve {
            jeu: Jeu {
                source: lancement.magasin(),
                id,
                nom: nom_lisible(Some(&self.nom), &dossier),
                programme: programme.and_then(|exe| exe_du_dossier(exe, &dossier)),
                dossier,
                lancement,
                a_mettre_a_jour: self.a_mettre_a_jour,
            },
            presence: self.presence,
            jaquette: self.jaquette.as_ref().and_then(entier),
        })
    }
}

/// Ce chemin, s'il est entier et sur un disque à lettre. Un nom qui n'est pas de l'Unicode n'a pas de texte à
/// vérifier : ses composants suffisent.
fn entier(retenu: &CheminRetenu) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let chemin = PathBuf::from(retenu);
    if let Some(texte) = chemin.to_str() {
        return chemin_entier(texte).filter(|relu| *relu == chemin);
    }
    let mut composants = chemin.components();
    let disque = matches!(composants.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    let entier = disque
        && composants.next() == Some(Component::RootDir)
        && composants.all(|c| matches!(c, Component::Normal(_)));
    entier.then_some(chemin)
}
