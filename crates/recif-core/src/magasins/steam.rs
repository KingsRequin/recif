//! Steam : ses dossiers de jeux dans `libraryfolders.vdf`, et dans chacun un `steamapps\appmanifest_<id>.acf` par
//! jeu. Un dossier de `common` sans manifeste est le reste d'un jeu parti : il ne compte pas.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::chemins::{chemin_entier, nom_simple};
use super::vdf::{self, Bloc, Valeur};
use super::{
    DOSSIERS_MAX, Jeu, Lancement, Magasin, NumeroSteam, Raison, TAILLE_MAX, champ, nom_lisible,
    texte,
};
use crate::chemin::CleDeChemin;

/// `StateFlags` : le jeu est installé en entier. C'est un bit parmi d'autres, jamais la valeur entière.
const INSTALLE: u64 = 4;
/// `StateFlags` : une mise à jour est requise (2), en cours (256), en pause (512) ou commencée (1024).
const A_METTRE_A_JOUR: u64 = 2 | 256 | 512 | 1024;

/// Des outils que Steam installe comme des jeux : « Steamworks Common Redistributables », puis des versions de
/// « Steam Linux Runtime » et de Proton.
pub(super) const OUTILS: [&str; 5] = ["228980", "1070560", "1391110", "1628350", "1493710"];

/// Le dossier de Steam, d'après `HKCU\Software\Valve\Steam`, valeur `SteamPath` (`c:/program files (x86)/steam`).
pub fn dossier(registre: &str) -> Result<PathBuf, Raison> {
    let registre = champ("SteamPath", Some(registre))?;
    chemin_entier(registre).ok_or(Raison::Refuse("SteamPath"))
}

/// Les dossiers qui contiennent un `steamapps` : ceux de `libraryfolders.vdf`, puis celui de Steam s'il n'y est
/// pas ; et pourquoi d'autres sont écartés.
pub fn bibliotheques(octets: &[u8], steam: &Path) -> (Vec<PathBuf>, Vec<Raison>) {
    let mut dossiers = Vec::new();
    let mut ecarts = Vec::new();
    match lire(octets, "libraryfolders") {
        Ok(racine) => {
            // Les autres clés sont des réglages.
            let numerotees = racine.paires().iter();
            let numerotees = numerotees.filter(|(cle, _)| cle.bytes().all(|o| o.is_ascii_digit()));
            for (rang, (_, valeur)) in numerotees.enumerate() {
                if rang == DOSSIERS_MAX {
                    ecarts.push(Raison::TropDeDossiers);
                    break;
                }
                match bibliotheque(valeur) {
                    Ok(dossier) => dossiers.push(dossier),
                    Err(raison) => ecarts.push(raison),
                }
            }
        }
        Err(raison) => ecarts.push(raison),
    }
    // En dernier : le registre l'écrit en minuscules, le fichier comme sur le disque.
    dossiers.push(steam.to_path_buf());
    let mut vus = HashSet::new();
    dossiers.retain(|dossier| vus.insert(CleDeChemin::des_composants(dossier)));
    (dossiers, ecarts)
}

/// Une bibliothèque est un bloc avec son `path` ; dans l'ancienne forme, le chemin seul.
fn bibliotheque(valeur: &Valeur) -> Result<PathBuf, Raison> {
    let chemin = match valeur {
        Valeur::Texte(chemin) => Some(chemin.as_str()),
        Valeur::Bloc(bloc) => bloc.texte("path"),
    };
    chemin_entier(champ("path", chemin)?).ok_or(Raison::Refuse("path"))
}

/// Le jeu d'un `appmanifest_<id>.acf` de cette bibliothèque.
pub fn jeu(octets: &[u8], bibliotheque: &Path) -> Result<Jeu, Raison> {
    let etat = lire(octets, "AppState")?;
    let numero = champ("appid", etat.texte("appid"))?;
    let numero = NumeroSteam::lire(numero).ok_or(Raison::Refuse("appid"))?;
    let dossier = champ("installdir", etat.texte("installdir"))?;
    // Un nom seulement : un chemin sortirait de `common`.
    let dossier = nom_simple(dossier).ok_or(Raison::Refuse("installdir"))?;
    let nom = etat.texte("name");
    if OUTILS.contains(&numero.to_string().as_str())
        || dossier.eq_ignore_ascii_case("Steam Controller Configs")
        || nom.is_some_and(est_un_nom_d_outil)
    {
        return Err(Raison::Outil);
    }
    // Sans ce champ, rien ne dit le jeu absent : son dossier tranchera.
    let drapeaux = match etat.texte("StateFlags") {
        Some(drapeaux) => drapeaux.parse().or(Err(Raison::Refuse("StateFlags")))?,
        None => INSTALLE,
    };
    if drapeaux & INSTALLE == 0 {
        return Err(Raison::PasInstalle);
    }
    let dossier = bibliotheque.join(r"steamapps\common").join(dossier);
    Ok(Jeu {
        source: Magasin::Steam,
        id: numero.to_string(),
        nom: nom_lisible(nom, &dossier),
        dossier,
        lancement: Lancement::Steam(numero),
        programme: None,
        a_mettre_a_jour: drapeaux & A_METTRE_A_JOUR != 0,
    })
}

/// Vrai pour les outils dont les versions, donc les numéros, se renouvellent. « Proton » seul est un mot qu'un jeu
/// peut porter : c'est la suite qui en fait un outil.
fn est_un_nom_d_outil(nom: &str) -> bool {
    const VERSIONS: [&str; 5] = [
        "experimental",
        "hotfix",
        "next",
        "easyanticheat",
        "battleye",
    ];
    let nom = nom.to_lowercase();
    let de_proton = nom.strip_prefix("proton ").is_some_and(|version| {
        version.starts_with(|c: char| c.is_ascii_digit())
            || VERSIONS.iter().any(|debut| version.starts_with(debut))
    });
    de_proton || nom.contains("redistributable") || nom.starts_with("steam linux runtime")
}

/// Le bloc `racine` d'un fichier de Steam.
fn lire(octets: &[u8], racine: &'static str) -> Result<Bloc, Raison> {
    let fichier = vdf::analyser(&texte(octets, TAILLE_MAX)?).ok_or(Raison::Illisible)?;
    fichier.prendre(racine).ok_or(Raison::Manque(racine))
}

#[cfg(test)]
pub(super) mod tests;
