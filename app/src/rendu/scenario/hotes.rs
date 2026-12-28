//! Les hôtes distants d'un scénario (`hotes`) : inventés, en mémoire, jamais ceux de l'utilisateur.

use std::collections::HashMap;
use std::path::Path;

use recif_core::distant::docker::PanneDocker;
use recif_core::distant::{Alias, Hote, Multimedia, Panne, Place, Serie};
use recif_distant::Faux;
use serde::Deserialize;

use super::elements::{Element, lire};
use super::{Scenario, Serie as SerieDElements};
use crate::rendu::essai::DATE_FIXE;

/// La place de chaque volume.
const TOTAL: u64 = 500 << 30;

/// Un serveur, ou un téléphone s'il a une `serie`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoteDuRendu {
    /// L'alias d'un serveur, ou le nom montré d'un téléphone.
    nom: String,
    serie: Option<String>,
    #[serde(default)]
    multimedia: bool,
    /// Les autres alias d'un serveur.
    #[serde(default)]
    aussi: Vec<String>,
    /// Comme ceux du scénario, depuis la racine de l'hôte : « srv/jeux/ », « srv/notes.txt:1200@30 ».
    #[serde(default)]
    fichiers: Vec<String>,
    #[serde(default)]
    series: Vec<SerieDElements>,
    /// Des liens : leur chemin, et ce qui y est écrit.
    #[serde(default)]
    liens: Vec<(String, String)>,
    /// De vrais contenus : leur chemin, et celui du dossier d'essai qu'ils copient.
    #[serde(default)]
    contenus: Vec<(String, String)>,
    /// Les octets libres de son volume ; sans eux, il ne dit pas sa place.
    libre: Option<u64>,
    /// Il ne répond jamais ; le rendu ne l'attend pas.
    #[serde(default)]
    muet: bool,
    /// Il n'ouvre pas, pour cette raison : le nom d'une [`Panne`].
    panne: Option<String>,
    /// Sa première liste se coupe après tant d'éléments.
    coupe: Option<usize>,
    /// Ses conteneurs : nom, image, état, statut, projet, dossier du projet et service, comme Docker les écrit.
    #[serde(default)]
    conteneurs: Vec<[String; 7]>,
    /// Son Docker répond ainsi : le nom d'une [`PanneDocker`].
    docker_panne: Option<String>,
    /// Sa prochaine action sur un conteneur rate ainsi : de même.
    action_ratee: Option<String>,
    /// Ses prochains réglages, lus avant une question, ratent ainsi : de même.
    reglages_rates: Option<String>,
    /// Qui passe par le réseau de qui : deux noms de `conteneurs`.
    #[serde(default)]
    reseaux: Vec<(String, String)>,
    /// Ceux de `conteneurs` lancés avec `--rm`.
    #[serde(default)]
    jetables: Vec<String>,
    /// Aucune n'y finit.
    #[serde(default)]
    actions_retenues: bool,
    /// Docker n'y répond qu'à `sudo`.
    #[serde(default)]
    sudo: bool,
}

/// Celles de Docker lui-même ; les autres sont des pannes de l'hôte.
const PANNES_DE_DOCKER: [PanneDocker; 11] = [
    PanneDocker::Incertaine,
    PanneDocker::AChange,
    PanneDocker::Absent,
    PanneDocker::Eteint,
    PanneDocker::Refuse,
    PanneDocker::SudoRefuse,
    PanneDocker::Illisible,
    PanneDocker::Disparu,
    PanneDocker::PortPris,
    PanneDocker::TropLong,
    PanneDocker::Autre,
];

fn panne_de_docker(nom: Option<&String>) -> Result<Option<PanneDocker>, String> {
    let Some(nom) = nom else {
        return Ok(None);
    };
    let connue = (PANNES_DE_DOCKER.iter()).find(|p| format!("{p:?}") == *nom);
    let panne = connue.ok_or_else(|| format!("hotes : panne de Docker « {nom} » inconnue"))?;
    Ok(Some(*panne))
}

impl HoteDuRendu {
    fn hote(&self) -> Option<Hote> {
        if self.multimedia {
            return Multimedia::new(&self.nom).map(Hote::Multimedia);
        }
        match &self.serie {
            Some(serie) => Serie::new(serie).map(Hote::Telephone),
            None => Alias::new(&self.nom).map(Hote::Serveur),
        }
    }

    fn panne(&self) -> Result<Option<Panne>, String> {
        let Some(nom) = &self.panne else {
            return Ok(None);
        };
        let connue = Panne::TOUTES.iter().find(|p| format!("{p:?}") == *nom);
        let panne = connue.ok_or_else(|| format!("hotes : panne « {nom} » inconnue"))?;
        Ok(Some(*panne))
    }

    fn elements(&self) -> Result<Vec<Element>, String> {
        lire(&self.fichiers, &self.series)
    }

    fn poser(&self, faux: &Faux, dossier: &Path) -> Result<(), String> {
        let hote = match &self.serie {
            _ if self.multimedia => faux.multimedia(&self.nom),
            Some(serie) => faux.telephone(serie, &self.nom),
            None => faux.serveur(&self.nom),
        };
        for element in self.elements()? {
            let chemin = element.chemin.to_string_lossy().replace('\\', "/");
            let chemin = format!("/{chemin}");
            match element.taille {
                Some(taille) => faux.gros_fichier(&hote, &chemin, taille),
                None => faux.dossier(&hote, &chemin),
            }
            let secondes = DATE_FIXE.as_secs().saturating_add_signed(element.decalage);
            faux.regler(&hote, &chemin, |etat| {
                etat.modifie = i64::try_from(secondes).ok();
            });
        }
        for (chemin, source) in &self.contenus {
            let contenu = std::fs::read(dossier.join(source))
                .map_err(|e| format!("hotes : contenu « {source} » : {e}"))?;
            faux.fichier(&hote, format!("/{chemin}"), contenu);
        }
        for (chemin, cible) in &self.liens {
            faux.lien(&hote, format!("/{chemin}"), cible.as_str());
        }
        if !self.aussi.is_empty() {
            let aussi: Vec<&str> = self.aussi.iter().map(String::as_str).collect();
            faux.aussi_nomme(&hote, &aussi);
        }
        let place = |libre| Place {
            libre,
            total: TOTAL,
        };
        faux.poser_la_place(&hote, self.libre.map(place));
        faux.fermer(&hote, self.panne()?);
        faux.taire(&hote, self.muet);
        let ids: HashMap<_, _> = (self.conteneurs.iter())
            .map(|champs| {
                let id = faux.conteneur_brut(&hote, champs.each_ref().map(String::as_str));
                (champs[0].as_str(), id)
            })
            .collect();
        let id = |nom: &String| {
            let id = ids.get(nom.as_str());
            id.ok_or_else(|| format!("hotes : conteneur « {nom} » inconnu"))
        };
        for (emprunteur, preteur) in &self.reseaux {
            faux.emprunter_le_reseau(&hote, id(emprunteur)?, id(preteur)?);
        }
        for nom in &self.jetables {
            faux.rendre_jetable(&hote, id(nom)?);
        }
        if let Some(panne) = panne_de_docker(self.reglages_rates.as_ref())? {
            faux.rater_les_reglages(&hote, panne);
        }
        faux.docker_en_panne(&hote, panne_de_docker(self.docker_panne.as_ref())?);
        if let Some(panne) = panne_de_docker(self.action_ratee.as_ref())? {
            faux.rater_l_action(&hote, panne);
        }
        faux.retenir_les_actions(&hote, self.actions_retenues);
        faux.docker_par_sudo(&hote, self.sudo);
        if let Some(elements) = self.coupe {
            faux.couper_la_liste_apres(&hote, elements, Panne::Coupee);
        }
        Ok(())
    }
}

impl Scenario {
    /// `dossier` est celui de l'essai.
    pub fn poser_les_hotes(&self, faux: &Faux, dossier: &Path) -> Result<(), String> {
        (self.hotes.iter()).try_for_each(|hote| hote.poser(faux, dossier))
    }

    /// Un aperçu lit ces contenus : il lui faut un dossier où les faire venir.
    pub fn a_des_contenus(&self) -> bool {
        self.hotes.iter().any(|hote| !hote.contenus.is_empty())
    }

    pub(super) fn verifier_les_hotes(&self) -> Result<(), String> {
        for hote in &self.hotes {
            let alias = |a: &String| Alias::new(a).is_some();
            if hote.hote().is_none()
                || !hote.aussi.iter().all(alias)
                || (hote.multimedia && (hote.serie.is_some() || !hote.aussi.is_empty()))
            {
                return Err(format!("hotes : « {} » : hôte invalide", hote.nom));
            }
            hote.panne()?;
            panne_de_docker(hote.docker_panne.as_ref())?;
            panne_de_docker(hote.action_ratee.as_ref())?;
            panne_de_docker(hote.reglages_rates.as_ref())?;
            hote.elements()?;
        }
        Ok(())
    }
}
