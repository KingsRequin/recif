//! « Ouvrir dans Claude Code » et « Ouvrir dans Codex » au clic droit de Windows (« Afficher plus d'options ») : sur un
//! dossier, dans le fond d'un dossier, sur un disque. L'entrée ouvre l'assistant sans demande de permission (R20).

use std::ffi::{OsStr, OsString};
use std::path::Path;

use recif_core::assistants::Assistant;

use crate::cles::{Brut, Cle};

/// Des clés qui se posent et se rendent ensemble. Chaque lot a sa sauvegarde : le paquet du menu court peut prendre
/// la place de l'un et laisser l'autre.
pub struct Lot {
    assistant: Assistant,
    /// Le nom du fichier, à côté de la porte.
    pub sauvegarde: &'static str,
    lieux: &'static [&'static str],
}

/// Les deux lots d'un assistant : les dossiers et le fond d'un dossier, puis la racine d'un disque.
pub const fn lots(assistant: Assistant) -> [Lot; 2] {
    let (dossiers, disques) = match assistant {
        Assistant::ClaudeCode => ("claude.json", "claude-disques.json"),
        Assistant::Codex => ("codex.json", "codex-disques.json"),
    };
    [
        Lot {
            assistant,
            sauvegarde: dossiers,
            lieux: &[r"Directory\shell", r"Directory\Background\shell"],
        },
        Lot {
            assistant,
            sauvegarde: disques,
            lieux: &[r"Drive\shell"],
        },
    ]
}

/// L'option de la porte qui ouvre cet assistant.
pub const fn option(assistant: Assistant) -> &'static str {
    match assistant {
        Assistant::ClaudeCode => "--claude",
        Assistant::Codex => "--codex",
    }
}

/// Le nom de sa clé, sous chaque lieu.
const fn nom_de_la_cle(assistant: Assistant) -> &'static str {
    match assistant {
        Assistant::ClaudeCode => "Recif.ClaudeCode",
        Assistant::Codex => "Recif.Codex",
    }
}

/// Les titres des versions passées, si l'un change : ils reconnaissent une entrée posée avant lui.
const fn anciens_titres(assistant: Assistant) -> &'static [&'static str] {
    match assistant {
        Assistant::ClaudeCode | Assistant::Codex => &[],
    }
}

/// La ligne de commande qui ouvre cet assistant dans `dossier`. Le dossier est entre guillemets, sans rien doubler ni
/// échapper, même sa barre finale : Windows remplace « %V » ainsi, et la porte lit sa ligne brute.
pub fn commande(assistant: Assistant, porte: &Path, dossier: &OsStr) -> OsString {
    let mut commande = OsString::from("\"");
    commande.push(porte);
    commande.push("\" ");
    commande.push(option(assistant));
    commande.push(" \"");
    commande.push(dossier);
    commande.push("\"");
    commande
}

/// L'icône de l'entrée : celle de la porte.
pub fn icone(porte: &Path) -> OsString {
    let mut icone = porte.as_os_str().to_owned();
    icone.push(",0");
    icone
}

/// Toutes les clés de son entrée.
pub fn cles(assistant: Assistant, porte: &Path) -> Vec<Cle> {
    lots(assistant)
        .iter()
        .flat_map(|lot| lot.cles(porte))
        .collect()
}

impl Lot {
    /// Les clés du lot, qui visent cette `porte`.
    pub fn cles(&self, porte: &Path) -> Vec<Cle> {
        self.lieux
            .iter()
            .flat_map(|lieu| cles_du_lieu(self.assistant, lieu, porte))
            .collect()
    }
}

/// La commande d'abord : une pose coupée au milieu ne montre pas une entrée sans effet.
fn cles_du_lieu(assistant: Assistant, lieu: &str, porte: &Path) -> [Cle; 2] {
    let entree = format!(r"{lieu}\{}", nom_de_la_cle(assistant));
    [
        Cle {
            chemin: format!(r"{entree}\command"),
            valeurs: vec![(
                "",
                Brut::texte(commande(assistant, porte, OsStr::new("%V"))),
            )],
            anciennes: Vec::new(),
        },
        Cle {
            chemin: entree,
            valeurs: vec![
                ("", Brut::texte(assistant.titre())),
                ("Icon", Brut::texte(icone(porte))),
            ],
            anciennes: anciens_titres(assistant)
                .iter()
                .map(|titre| ("", Brut::texte(titre)))
                .collect(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_cles_de_chaque_entree() {
        for (assistant, nom, option, titre) in [
            (
                Assistant::ClaudeCode,
                "Recif.ClaudeCode",
                "--claude",
                "Ouvrir dans Claude Code",
            ),
            (
                Assistant::Codex,
                "Recif.Codex",
                "--codex",
                "Ouvrir dans Codex",
            ),
        ] {
            let cles = cles(assistant, Path::new(r"C:\a b\recif-porte.exe"));
            let dites: Vec<_> = cles
                .iter()
                .flat_map(|cle| {
                    let valeurs = cle.valeurs.iter();
                    valeurs.map(|v| (cle.chemin.clone(), v.0, v.1.clone()))
                })
                .collect();
            let commande = Brut::texte(format!(r#""C:\a b\recif-porte.exe" {option} "%V""#));
            let icone = Brut::texte(r"C:\a b\recif-porte.exe,0");
            let mut attendues = Vec::new();
            for lieu in ["Directory", r"Directory\Background", "Drive"] {
                let cle = format!(r"{lieu}\shell\{nom}");
                attendues.push((format!(r"{cle}\command"), "", commande.clone()));
                attendues.push((cle.clone(), "", Brut::texte(titre)));
                attendues.push((cle, "Icon", icone.clone()));
            }
            assert_eq!(dites, attendues);
        }
    }
}
