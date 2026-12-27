//! GOG : une clé du registre par jeu, `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<id>`.

use super::chemins::{dossier_de_jeu, exe_d_une_icone};
use super::{Galaxy, Jeu, Lancement, Magasin, Numero, ProgrammeGog, Raison, champ, nom_lisible};

/// Les valeurs de cette clé ; vide ce qui n'y est pas.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entree<'a> {
    /// Le nom de la clé.
    pub id: &'a str,
    /// `gameName`
    pub nom: &'a str,
    /// `path`
    pub dossier: &'a str,
    /// `exe`
    pub programme: &'a str,
    /// `launchParam`
    pub parametres: &'a str,
    /// `dependsOn` : le jeu dont celui-ci est un contenu.
    pub depend_de: &'a str,
}

/// Le jeu de cette clé. `galaxy` : le chemin de `GalaxyClient.exe`, s'il est installé.
pub fn jeu(entree: Entree<'_>, galaxy: Option<&str>) -> Result<Jeu, Raison> {
    let numero = Numero::lire(entree.id).ok_or(Raison::Refuse("id"))?;
    let dossier = champ("path", Some(entree.dossier))?;
    let dossier = dossier_de_jeu(dossier).ok_or(Raison::Refuse("path"))?;
    if !entree.depend_de.trim().is_empty() {
        return Err(Raison::Contenu);
    }
    // Récif ne reprend pas de paramètres venus du registre : seul Galaxy sait lancer un tel jeu.
    let seul = entree.parametres.trim().is_empty();
    let programme = seul.then(|| ProgrammeGog::lire(entree.programme, &dossier));
    let par_galaxy = || Galaxy::lire(galaxy?, numero, entree.dossier).map(Lancement::Galaxy);
    let lancement = (programme.flatten().map(Lancement::Gog))
        .or_else(par_galaxy)
        .ok_or(Raison::Refuse("exe"))?;
    Ok(Jeu {
        source: Magasin::Gog,
        id: numero.to_string(),
        nom: nom_lisible(Some(entree.nom), &dossier),
        programme: exe_d_une_icone(entree.programme, &dossier),
        dossier,
        lancement,
        a_mettre_a_jour: false,
    })
}

#[cfg(test)]
mod tests;
