//! Les Releases de Récif sur GitHub (R3016). Sans compte ni jeton : une petite question à l'API, deux fois par jour, puis les
//! fichiers de l'étiquette qu'elle donne.

use std::io::Write;

use serde::Deserialize;

use super::reseau::{Adresse, Session};
use super::{MANIFESTE, Offre, Panne, SIGNATURE, Source, en_signature};
use crate::EN_ESSAI;
use crate::cles::PUBLIE;
use crate::manifeste::{Fichier, TAILLE_DE_LA_SIGNATURE, TAILLE_DU_MANIFESTE, Version};

/// Le dépôt public de Récif.
pub const DEPOT: &str = "KingsRequin/recif";
/// Ce que l'API dit d'une Release : ses notes, et vingt lignes par fichier.
const TAILLE_DE_LA_REPONSE: u64 = 1024 * 1024;

/// Où prendre Récif à la main.
pub fn page_de_telechargement() -> String {
    format!("https://github.com/{DEPOT}/releases/latest")
}

pub struct GitHub {
    session: Session,
}

impl GitHub {
    /// `None` hors d'une version publiée : elle seule cherche (R3000). Un essai ne doit même pas le demander.
    pub fn nouveau(actuelle: Version) -> Option<Result<Self, Panne>> {
        if EN_ESSAI {
            panic!("un essai demande une mise à jour à GitHub");
        }
        PUBLIE.then(|| {
            let session = Session::ouvrir(&actuelle.to_string(), est_a_github)?;
            Ok(Self { session })
        })
    }

    fn lire(&self, adresse: &str, au_plus: u64) -> Result<Vec<u8>, Panne> {
        let mut octets = Vec::new();
        self.session.lire(adresse, au_plus, &mut octets)?;
        Ok(octets)
    }
}

/// GitHub, et les serveurs où il range ses fichiers.
fn est_a_github(adresse: &Adresse) -> bool {
    let hote = &*adresse.hote;
    ["github.com", "api.github.com"].contains(&hote) || hote.ends_with(".githubusercontent.com")
}

/// L'adresse d'un fichier de la version `version`.
fn adresse(version: Version, nom: &str) -> String {
    format!("https://github.com/{DEPOT}/releases/download/v{version}/{nom}")
}

/// La version que l'API donne pour dernière ; une étiquette d'une autre forme n'est pas une version de Récif.
fn etiquette(reponse: &[u8]) -> Result<Version, Panne> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let lue: Release = serde_json::from_slice(reponse)
        .map_err(|_| Panne::Reseau("GitHub a répondu autre chose qu'une version".into()))?;
    let version = lue
        .tag_name
        .strip_prefix('v')
        .and_then(|version| version.parse().ok());
    version.ok_or_else(|| Panne::Reseau("l'étiquette n'est pas une version".into()))
}

impl Source for GitHub {
    fn derniere(&self, actuelle: Version) -> Result<Option<Offre>, Panne> {
        let api = format!("https://api.github.com/repos/{DEPOT}/releases/latest");
        let etiquette = match self.lire(&api, TAILLE_DE_LA_REPONSE) {
            Ok(reponse) => etiquette(&reponse)?,
            // La seule Release a été retirée.
            Err(Panne::Absent) => return Ok(None),
            Err(panne) => return Err(panne),
        };
        if etiquette <= actuelle {
            return Ok(None);
        }
        let manifeste = self.lire(&adresse(etiquette, MANIFESTE), TAILLE_DU_MANIFESTE)?;
        let signature = self.lire(&adresse(etiquette, SIGNATURE), TAILLE_DE_LA_SIGNATURE)?;
        Ok(Some(Offre {
            etiquette,
            manifeste,
            signature: en_signature(signature)?,
        }))
    }

    fn prendre(&self, version: Version, quoi: &Fichier, vers: &mut dyn Write) -> Result<(), Panne> {
        self.session.lire(
            &adresse(version, &quoi.envoye()),
            quoi.comprime.taille,
            vers,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "un essai demande une mise à jour à GitHub")]
    fn la_vraie_source_panique_dans_un_essai() {
        let _ = GitHub::nouveau("0.1.0".parse().unwrap());
    }

    #[test]
    fn seuls_les_serveurs_de_github_repondent() {
        let permis = |adresse: &str| Adresse::lire(adresse).is_some_and(|a| est_a_github(&a));
        for a_lui in [
            "https://github.com/a/b",
            "https://api.github.com/x",
            "https://release-assets.githubusercontent.com/x?y=z",
        ] {
            assert!(permis(a_lui), "{a_lui}");
        }
        for autre in [
            "http://github.com/a",
            "https://github.com.exemple.fr/a",
            "https://github.com@exemple.fr/a",
            "https://github.com:8443/a",
            "https://exemple.fr/github.com",
            "https://xgithub.com/",
            "https://githubusercontent.com.exemple.fr/",
            "ftp://github.com/",
            "/a/b",
        ] {
            assert!(!permis(autre), "{autre}");
        }
        assert!(permis(&adresse("0.2.0".parse().unwrap(), "recif.exe")));
        assert!(permis(&page_de_telechargement()));
    }

    #[test]
    fn l_etiquette_se_lit_dans_la_reponse() {
        let lue = etiquette(br#"{"url":"x","tag_name":"v1.20.3","assets":[]}"#);
        assert_eq!(lue, Ok("1.20.3".parse().unwrap()));
        for fausse in [
            r#"{"tag_name":"lecteur-2026"}"#,
            r#"{"tag_name":"v1.2"}"#,
            "{}",
            "<html>",
        ] {
            assert!(etiquette(fausse.as_bytes()).is_err(), "{fausse}");
        }
    }
}
