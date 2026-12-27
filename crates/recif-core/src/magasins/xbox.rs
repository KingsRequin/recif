//! Xbox et le Microsoft Store : chaque disque dit où sont ses jeux dans `.GamingRoot`, à sa racine, et chaque jeu
//! se décrit dans `Content\MicrosoftGame.config`. La liste des paquets de Windows ne sert pas : elle garde des jeux
//! dont le dossier n'est plus là.

use std::path::{Path, PathBuf};

use roxmltree::{Document, Node};

use crate::chemin::meme_chemin;

use super::chemins::{chemin_relatif, exe_du_dossier};
use super::{
    DOSSIERS_MAX, Jeu, Lancement, LogicielXbox, Magasin, Raison, TAILLE_MAX, XML_MAX, champ,
    nom_lisible, texte,
};

/// Où Xbox installe ses jeux quand l'utilisateur n'a rien choisi.
const DOSSIER_DE_DEPART: &str = "XboxGames";

/// Les dossiers de jeux de ce disque (`D:\`), d'après son `.GamingRoot` s'il en a un ; et pourquoi d'autres sont
/// écartés. Sans dossier déclaré, c'est `XboxGames`.
pub fn dossiers_de_jeux(octets: Option<&[u8]>, disque: &Path) -> (Vec<PathBuf>, Vec<Raison>) {
    let (mut dossiers, ecarts) = octets.map(declares).unwrap_or_default();
    if dossiers.is_empty() {
        dossiers.push(DOSSIER_DE_DEPART.into());
    }
    let dossiers = dossiers.iter().map(|dossier| disque.join(dossier));
    (dossiers.collect(), ecarts)
}

/// Les dossiers d'un `.GamingRoot` : `RGBX`, leur nombre sur quatre octets, puis chacun en UTF-16, fini par un zéro.
fn declares(octets: &[u8]) -> (Vec<PathBuf>, Vec<Raison>) {
    if octets.len() > TAILLE_MAX {
        return (Vec::new(), vec![Raison::TropGros]);
    }
    let entete = octets.strip_prefix(b"RGBX");
    let Some((nombre, suite)) = entete.and_then(|suite| suite.split_first_chunk()) else {
        return (Vec::new(), vec![Raison::Illisible]);
    };
    let unites: Vec<u16> = (suite.as_chunks().0.iter())
        .map(|&unite| u16::from_le_bytes(unite))
        .collect();
    let mut reste = unites.as_slice();
    let mut dossiers = Vec::new();
    let mut ecarts = Vec::new();
    for rang in 0..u32::from_le_bytes(*nombre) as usize {
        if rang == DOSSIERS_MAX {
            ecarts.push(Raison::TropDeDossiers);
            break;
        }
        // Sans son zéro, le nom est peut-être coupé.
        let Some(fin) = reste.iter().position(|&unite| unite == 0) else {
            ecarts.push(Raison::Illisible);
            break;
        };
        let nom = String::from_utf16(&reste[..fin]).ok();
        match nom.as_deref().and_then(chemin_relatif) {
            Some(dossier) => dossiers.push(dossier),
            None => ecarts.push(Raison::Refuse(".GamingRoot")),
        }
        reste = &reste[fin + 1..];
    }
    (dossiers, ecarts)
}

/// Le jeu de ce dossier, d'après son `MicrosoftGame.config` (du XML).
pub fn jeu(octets: &[u8], dossier: &Path) -> Result<Jeu, Raison> {
    let texte = texte(octets, XML_MAX)?;
    let document = Document::parse(&texte).or(Err(Raison::Illisible))?;
    let balises = |nom: &'static str| {
        let noeuds = document.descendants();
        noeuds.filter(move |noeud| noeud.tag_name().name() == nom)
    };
    let identite = balises("Identity").next();
    let attribut = |nom| champ("Identity", identite.and_then(|noeud| noeud.attribute(nom)));
    let (nom, editeur) = (attribut("Name")?, attribut("Publisher")?);
    let programme = balises("Executable")
        .find(est_pour_ce_pc)
        .ok_or(Raison::Manque("Executable"))?;
    // Sans `Id`, les outils de Microsoft donnent celui-ci à l'application.
    let application = programme.attribute("Id").unwrap_or("Game");
    let logiciel =
        LogicielXbox::lire(nom, editeur, application).ok_or(Raison::Refuse("Identity"))?;
    let affiche = balises("ShellVisuals")
        .find_map(|noeud| noeud.attribute("DefaultDisplayName"))
        // Un nom traduit est ailleurs, dans les ressources du paquet.
        .filter(|nom| !nom.starts_with("ms-resource:"));
    Ok(Jeu {
        source: Magasin::Xbox,
        id: logiciel.famille().to_owned(),
        nom: nom_lisible(affiche, dossier),
        programme: programme
            .attribute("Name")
            .and_then(|nom| programme_du_jeu(nom, dossier)),
        dossier: dossier.to_path_buf(),
        lancement: Lancement::Xbox(logiciel),
        a_mettre_a_jour: false,
    })
}

/// Le programme du jeu, sauf celui de Microsoft que beaucoup de jeux nomment à la place : son icône ne dit rien.
fn programme_du_jeu(nom: &str, dossier: &Path) -> Option<PathBuf> {
    let programme = dossier.join("Content").join(chemin_relatif(nom)?);
    let du_jeu = !meme_chemin(programme.file_name()?, "gamelaunchhelper.exe");
    du_jeu.then(|| exe_du_dossier(programme, dossier)).flatten()
}

/// Vrai pour un programme du jeu sur PC : ni sur console, ni un outil de ses auteurs.
fn est_pour_ce_pc(programme: &Node<'_, '_>) -> bool {
    let est = |nom, voulu: &str| {
        let valeur = programme.attribute(nom);
        valeur.map(|valeur| valeur.eq_ignore_ascii_case(voulu))
    };
    est("TargetDeviceFamily", "PC") != Some(false) && est("IsDevOnly", "true") != Some(true)
}

#[cfg(test)]
pub(super) mod tests;
