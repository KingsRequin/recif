//! Les pages d'un scénario (`pages`) : inventées, elles ne se lisent dans aucun fichier.

use std::path::Path;

use recif_core::pages::{Apparence, Couleur, Element, IdPage, Pages, Picto};
use serde::Deserialize;

use super::session::dans;
use super::{Scenario, relatif};

/// Une page que l'utilisateur aurait créée ; son pictogramme et sa couleur, par leur nom dans `pages.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageCreee {
    nom: String,
    picto: String,
    couleur: String,
    #[serde(default)]
    elements: Vec<String>,
}

impl PageCreee {
    fn creer(&self, dossier: &Path, pages: &mut Pages) -> Result<(), String> {
        let (nom, picto, couleur) = (&self.nom, &self.picto, &self.couleur);
        let apparence = Apparence {
            nom: nom.clone(),
            picto: Picto::de(picto).ok_or_else(|| format!("pictogramme inconnu « {picto} »"))?,
            couleur: Couleur::de(couleur)
                .ok_or_else(|| format!("couleur inconnue « {couleur} »"))?,
        };
        let elements = self.elements.iter().map(|e| element_de(e, dossier));
        let elements = elements.collect::<Result<Vec<_>, _>>()?;
        let creation = pages.fonder(&apparence, elements);
        (creation.map(drop)).map_err(|refus| format!("page « {nom} » : {}", refus.texte()))
    }
}

impl Scenario {
    /// Range dans `pages` les éléments du scénario, depuis le dossier d'essai.
    pub fn remplir_les_pages(&self, dossier: &Path, pages: &mut Pages) -> Result<(), String> {
        for (page, elements) in &self.pages {
            let elements = elements.iter().map(|e| element_de(e, dossier));
            let elements = elements.collect::<Result<Vec<_>, _>>()?;
            pages.ajouter(&page_de(page)?, elements);
        }
        self.regler_les_jeux(dossier, pages)?;
        (self.pages_creees.iter()).try_for_each(|page| page.creer(dossier, pages))
    }

    pub(super) fn verifier_les_pages(&self) -> Result<(), String> {
        let essai = Path::new(r"C:\essai");
        self.remplir_les_pages(essai, &mut Pages::default())
    }
}

/// La page de ce nom : « projets » ou « jeux ».
pub fn page_de(nom: &str) -> Result<IdPage, String> {
    match nom {
        "projets" => Ok(IdPage::projets()),
        "jeux" => Ok(IdPage::jeux()),
        _ => Err(format!("page inconnue « {nom} » (projets ou jeux)")),
    }
}

/// « nom/ » : un dossier ; « nom » : un fichier ; du dossier d'essai, ou d'un partage du réseau.
pub fn element_de(texte: &str, dossier: &Path) -> Result<Element, String> {
    let (chemin, est_dossier) = match texte.strip_suffix('/') {
        Some(chemin) => (chemin, true),
        None => (texte, false),
    };
    let chemin = if chemin.starts_with(r"\\") {
        Some(Path::new(chemin))
    } else {
        relatif(chemin)
    };
    let chemin = chemin.ok_or_else(|| {
        format!("page : « {texte} » : un chemin du dossier d'essai ou d'un partage est attendu")
    })?;
    Ok(Element::nouveau(dans(dossier, chemin), est_dossier))
}
