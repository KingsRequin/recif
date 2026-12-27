//! Ubisoft : une clé du registre par jeu, `HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\<id>`, avec son
//! dossier ; son nom et son icône sont dans la clé de désinstallation `Uplay Install <id>`.

use super::chemins::{dossier_de_jeu, exe_d_une_icone};
use super::{Jeu, Lancement, Magasin, Numero, Raison, champ, nom_lisible};

/// Les valeurs de ces deux clés ; vide ce qui n'y est pas.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entree<'a> {
    /// Le nom de la première clé.
    pub id: &'a str,
    /// `InstallDir`
    pub dossier: &'a str,
    /// `DisplayName`
    pub nom: &'a str,
    /// `DisplayIcon`
    pub icone: &'a str,
}

/// Le jeu de ces clés.
pub fn jeu(entree: Entree<'_>) -> Result<Jeu, Raison> {
    let numero = Numero::lire(entree.id).ok_or(Raison::Refuse("id"))?;
    let dossier = champ("InstallDir", Some(entree.dossier))?;
    let dossier = dossier_de_jeu(dossier).ok_or(Raison::Refuse("InstallDir"))?;
    let mut nom = nom_lisible(Some(entree.nom), &dossier);
    // Sans aucune espace, c'est le nom du dossier, que le magasin donne parfois pour celui du jeu.
    if !nom.contains(' ') {
        nom = nom_lisible(Some(&nom.replace('_', " ")), &dossier);
    }
    Ok(Jeu {
        source: Magasin::Ubisoft,
        id: numero.to_string(),
        nom,
        programme: exe_d_une_icone(entree.icone, &dossier),
        dossier,
        lancement: Lancement::Ubisoft(numero),
        a_mettre_a_jour: false,
    })
}

#[cfg(test)]
mod tests;
