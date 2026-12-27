//! Les jeux qu'un scénario fait trouver (`jeux_trouves`) : inventés, aucun magasin ne se lit.

use std::path::{Path, PathBuf};

use recif_core::magasins::releve::{Jaquette, JeuTrouve, Releve, Trouvaille};
use recif_core::magasins::{
    ArticleEpic, ContenuEa, Jeu, Lancement, LogicielXbox, Numero, NumeroSteam, Presence,
    ProgrammeGog,
};
use recif_core::pages::{Pages, Reglage};
use serde::Deserialize;

use super::session::dans;
use super::{Scenario, element_de, relatif};

/// Un jeu trouvé.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JeuDuRendu {
    nom: String,
    /// « Jeux/Phare/ », ou d'un partage, qui ne répond jamais : le relevé l'y a vu une autre fois.
    dossier: String,
    #[serde(default = "steam")]
    magasin: String,
    /// Du dossier d'essai, comme `programme`.
    jaquette: Option<String>,
    programme: Option<String>,
    #[serde(default)]
    a_mettre_a_jour: bool,
    /// L'utilisateur l'a masqué.
    #[serde(default)]
    masque: bool,
    /// Il a choisi le dossier de ses sauvegardes.
    #[serde(default)]
    sauvegardes: bool,
}

fn steam() -> String {
    "steam".to_owned()
}

impl JeuDuRendu {
    fn trouver(&self, rang: usize, essai: &Path) -> Result<JeuTrouve, String> {
        let dossier = element_de(&self.dossier, essai)?.chemin;
        let muet = self.dossier.starts_with(r"\\");
        let fichier = |nom: &String| match relatif(nom) {
            Some(chemin) => Ok(dans(essai, chemin)),
            None => Err(format!(
                "jeu « {} » : « {nom} » n'est pas relatif",
                self.nom
            )),
        };
        let id = (rang + 1).to_string();
        let lancement = self.lancement(&id, &dossier);
        let lancement = lancement
            .ok_or_else(|| format!("jeu « {} » : magasin « {} »", self.nom, self.magasin))?;
        Ok(JeuTrouve {
            jeu: Jeu {
                source: lancement.magasin(),
                id,
                nom: self.nom.clone(),
                dossier,
                lancement,
                programme: self.programme.as_ref().map(fichier).transpose()?,
                a_mettre_a_jour: self.a_mettre_a_jour,
            },
            presence: match muet {
                true => Presence::Retenue,
                false => Presence::Presente,
            },
            jaquette: Jaquette::Connue(self.jaquette.as_ref().map(fichier).transpose()?),
        })
    }

    fn lancement(&self, id: &str, dossier: &Path) -> Option<Lancement> {
        Some(match self.magasin.as_str() {
            "steam" => Lancement::Steam(NumeroSteam::lire(id)?),
            "epic" => Lancement::Epic(ArticleEpic::lire("essai", id, "Essai")?),
            "xbox" => Lancement::Xbox(LogicielXbox::lire("Essai", "CN=Essai", "App")?),
            "gog" => {
                let programme = dossier.join("jeu.exe");
                Lancement::Gog(ProgrammeGog::lire(programme.to_str()?, dossier)?)
            }
            "ea" => Lancement::Ea(ContenuEa::lire(id)?),
            "ubisoft" => Lancement::Ubisoft(Numero::lire(id)?),
            _ => return None,
        })
    }
}

impl Scenario {
    /// Ce que la recherche des jeux trouvera, leurs dossiers sous `essai`.
    pub fn trouvaille(&self, essai: &Path) -> Result<Trouvaille, String> {
        let jeux = self.jeux_trouves.iter().enumerate();
        let jeux = jeux.map(|(rang, jeu)| jeu.trouver(rang, essai));
        Ok(Trouvaille {
            jeux: jeux.collect::<Result<_, _>>()?,
            heure: 1,
            ..Trouvaille::default()
        })
    }

    /// Ce que l'utilisateur a réglé des jeux trouvés.
    pub(super) fn regler_les_jeux(&self, essai: &Path, pages: &mut Pages) -> Result<(), String> {
        let trouvaille = self.trouvaille(essai)?;
        let dossiers: Vec<PathBuf> = (trouvaille.jeux.iter())
            .map(|trouve| trouve.jeu.dossier.clone())
            .collect();
        let releve = Releve::default().suivi_de(trouvaille);
        let parties = || Reglage::Sauvegardes(Some(essai.join("Parties")));
        for ajoute in &self.sauvegardes_choisies {
            let ajoute = element_de(ajoute, essai)?.chemin;
            pages.regler_un_jeu(&releve, &ajoute, parties());
        }
        for (voulu, dossier) in self.jeux_trouves.iter().zip(dossiers) {
            if voulu.sauvegardes {
                pages.regler_un_jeu(&releve, &dossier, parties());
            }
            if voulu.masque {
                pages.ecarter_des_jeux(&releve, &[dossier]);
            }
        }
        Ok(())
    }
}
