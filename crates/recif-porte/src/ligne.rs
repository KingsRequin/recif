//! La ligne de commande, lue brute : dans `"D:\"`, la barre finale échapperait le guillemet, et le dossier d'un autre
//! programme ne se découpe pas en arguments. Un objet est tout ce qui suit l'option, ou rien.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

use recif_core::assistants::Assistant;
use windows::Win32::System::Environment::GetCommandLineW;

use Assistant::{ClaudeCode, Codex};
use recif_lien::reglages::Simples;

use crate::lien::{Geste, Racine};

/// Pourquoi ce qui est écrit ne s'ouvre pas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refus {
    PasUnDossier,
    /// Un nom finit par une espace ou un point : Windows les ôte, et ouvrirait le voisin.
    NomTrompeur,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Demande {
    Assistant(Assistant, Result<PathBuf, Refus>),
    /// Un dossier, un disque ou un objet du shell, tel qu'il est écrit ; `None` : rien de lisible.
    Ouvrir(Option<OsString>),
    Choix,
    Etat(Racine),
    /// Ce que disent les réglages, pour les scripts.
    Reglages(Racine),
    Lier(Geste, Racine),
    Illisible,
}

/// Celle de ce processus.
pub fn brute() -> Vec<u16> {
    // SAFETY: la chaîne de Windows, terminée par 0, vit autant que le processus.
    unsafe {
        let ligne = GetCommandLineW();
        ligne.as_wide().to_vec()
    }
}

pub fn lire(ligne: &[u16]) -> Demande {
    // Le chemin de la porte, cité ou non, finit au même endroit que pour Windows.
    let suite = match ligne {
        [GUILLEMET, suite @ ..] => en_deux(suite, |unite| unite == GUILLEMET).1,
        _ => en_deux(ligne, est_blanc).1,
    };
    let suite = sans_blancs_devant(suite);
    let (option, reste) = match suite {
        [TIRET, TIRET, ..] => en_deux(suite, est_blanc),
        _ => (&[][..], suite),
    };
    let reste = sans_blancs_devant(reste);
    let lier = |geste| match racine(reste) {
        Some(racine) => Demande::Lier(geste, racine),
        None => Demande::Illisible,
    };
    match &*String::from_utf16_lossy(option) {
        "--claude" => Demande::Assistant(ClaudeCode, dossier(reste)),
        "--codex" => Demande::Assistant(Codex, dossier(reste)),
        "--choix" if reste.is_empty() => Demande::Choix,
        "--choix" => Demande::Illisible,
        "--poser-claude" => lier(Geste::Placer(ClaudeCode, Simples::Toutes)),
        "--poser-codex" => lier(Geste::Placer(Codex, Simples::Toutes)),
        "--ceder-claude" => lier(Geste::Placer(ClaudeCode, Simples::Aucune)),
        "--ceder-codex" => lier(Geste::Placer(Codex, Simples::Aucune)),
        "--ceder-claude-des-dossiers" => lier(Geste::Placer(ClaudeCode, Simples::Disques)),
        "--ceder-codex-des-dossiers" => lier(Geste::Placer(Codex, Simples::Disques)),
        "--retirer-claude" => lier(Geste::Retirer(ClaudeCode)),
        "--retirer-codex" => lier(Geste::Retirer(Codex)),
        "--allumer" => lier(Geste::Allumer),
        "--rendre" => lier(Geste::Rendre),
        "--reglages" => racine(reste).map_or(Demande::Illisible, Demande::Reglages),
        "--etat" => racine(reste).map_or(Demande::Illisible, Demande::Etat),
        _ => Demande::Ouvrir(objet(reste)),
    }
}

const GUILLEMET: u16 = b'"' as u16;
const TIRET: u16 = b'-' as u16;

const ESPACE: u16 = b' ' as u16;
const POINT: u16 = b'.' as u16;

fn est_blanc(unite: u16) -> bool {
    unite == ESPACE || unite == u16::from(b'\t')
}

/// Ce qui précède la première unité qui `coupe`, et ce qui la suit.
fn en_deux(texte: &[u16], coupe: impl Fn(u16) -> bool) -> (&[u16], &[u16]) {
    match texte.iter().position(|&unite| coupe(unite)) {
        Some(rang) => (&texte[..rang], &texte[rang + 1..]),
        None => (texte, &[]),
    }
}

fn sans_blancs_devant(texte: &[u16]) -> &[u16] {
    let debut = texte.iter().position(|&unite| !est_blanc(unite));
    &texte[debut.unwrap_or(texte.len())..]
}

fn sans_blancs_derriere(texte: &[u16]) -> &[u16] {
    let fin = texte.iter().rposition(|&unite| !est_blanc(unite));
    &texte[..fin.map_or(0, |rang| rang + 1)]
}

/// Rien : les clés de Windows ; « --essai <numéro> » : une racine d'essai ; autre chose : aucune.
fn racine(reste: &[u16]) -> Option<Racine> {
    let reste = String::from_utf16_lossy(reste);
    let mots: Vec<&str> = reste.split_whitespace().collect();
    match mots[..] {
        [] => Some(Racine::Windows),
        ["--essai", numero] => numero.parse().ok().map(Racine::Essai),
        _ => None,
    }
}

/// L'objet dit par tout `reste`, cité ou non, sans guillemet.
fn objet(reste: &[u16]) -> Option<OsString> {
    let reste = sans_blancs_derriere(reste);
    let texte = match reste {
        [GUILLEMET, dedans @ .., GUILLEMET] => dedans,
        _ => reste,
    };
    let lisible = !texte.is_empty() && !texte.contains(&GUILLEMET) && !texte.contains(&0);
    lisible.then(|| OsString::from_wide(texte))
}

/// Le dossier dit par tout `reste` : un chemin entier.
fn dossier(reste: &[u16]) -> Result<PathBuf, Refus> {
    let chemin = objet(reste).map(PathBuf::from);
    let chemin = chemin.filter(|chemin| chemin.is_absolute());
    let chemin = chemin.ok_or(Refus::PasUnDossier)?;
    if nom_trompeur(&chemin) {
        Err(Refus::NomTrompeur)
    } else {
        Ok(chemin)
    }
}

/// Voir [`Refus::NomTrompeur`].
pub fn nom_trompeur(chemin: &Path) -> bool {
    chemin.components().any(|partie| match partie {
        Component::Normal(nom) => matches!(nom.encode_wide().last(), Some(ESPACE | POINT)),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use recif_lien::assistants;

    use super::*;

    fn demande(suite: &str) -> Demande {
        let ligne = format!(r#""C:\Récif\porte\recif-porte.exe" {suite}"#);
        lire(&ligne.encode_utf16().collect::<Vec<_>>())
    }

    #[track_caller]
    fn ouvre(suite: &str, dossier: &str) {
        assert_eq!(
            demande(suite),
            Demande::Assistant(ClaudeCode, Ok(dossier.into()))
        );
    }

    #[test]
    fn le_dossier_se_lit_brut() {
        for dossier in [
            r"D:\",
            r"C:\a b",
            r"C:\a b\",
            r"C:\a;b",
            r"C:\Été ; a & b\c",
            r"C:\100%",
            r"C:\%USERNAME%",
            r"C:\été\Ça",
            r"\\serveur\partage\a b",
            r"C:\a & calc.exe",
            r"C:\a^b --claude",
            r"C:\-d",
            r"C:\a  b",
        ] {
            // La ligne même que bâtissent les clés et le menu court.
            let porte = Path::new(r"C:\Récif à moi\porte\recif-porte.exe");
            for assistant in Assistant::TOUS {
                let commande = assistants::commande(assistant, porte, OsStr::new(dossier));
                let commande: Vec<u16> = commande.encode_wide().collect();
                let attendue = Demande::Assistant(assistant, Ok(dossier.into()));
                assert_eq!(lire(&commande), attendue);
            }
            ouvre(&format!(r#"  --claude   "{dossier}"  "#), dossier);
        }
        // Sans guillemets, tout ce qui suit.
        ouvre(r"--claude C:\a b ", r"C:\a b");
    }

    #[test]
    fn un_nom_hors_unicode_garde_ses_unites() {
        let mut ligne: Vec<u16> = r#"porte --claude "C:\"#.encode_utf16().collect();
        ligne.extend([0xD800, u16::from(b'"')]);
        let nom = [&r"C:\".encode_utf16().collect::<Vec<_>>()[..], &[0xD800]].concat();
        let attendu = PathBuf::from(OsString::from_wide(&nom));
        assert_eq!(lire(&ligne), Demande::Assistant(ClaudeCode, Ok(attendu)));
    }

    #[test]
    fn ce_qui_n_est_pas_un_seul_dossier_ne_s_ouvre_pas() {
        for suite in [
            "",
            r#""""#,
            r#"""#,
            r#""C:\a"#,
            r#""C:\a" "C:\b""#,
            r#""C:\a" --autre"#,
            r#"C:\a" ; calc "#,
            r#""C:\a" & calc"#,
            r#""a\b""#,
            r#""C:a""#,
            r#""\a""#,
            r#""::{20D04FE0-3AEA-1069-A2D8-08002B30309D}""#,
            r#""--dangerously""#,
            "\"C:\\a\u{0}b\"",
        ] {
            let lue = demande(&format!("--claude {suite}"));
            assert_eq!(
                lue,
                Demande::Assistant(ClaudeCode, Err(Refus::PasUnDossier)),
                "{suite}"
            );
        }
        // Windows y verrait le voisin sans l'espace ou le point.
        for suite in [r#""C:\a ""#, r#""C:\a.""#, r#""C:\a \b""#] {
            let lue = demande(&format!("--claude {suite}"));
            assert_eq!(
                lue,
                Demande::Assistant(ClaudeCode, Err(Refus::NomTrompeur)),
                "{suite}"
            );
        }
    }

    #[test]
    fn un_objet_se_lit_tel_qu_il_est_ecrit() {
        let long = format!(r"C:\{}", "long\\".repeat(100));
        for objet in [
            r"D:\",
            r"C:\a b\",
            r"C:\100% & calc",
            r"C:\été",
            r"\\serveur\partage",
            r"\\?\C:\a",
            "::{645FF040-5081-101B-9F08-00AA002F954E}",
            "shell:Downloads",
            "search-ms:query=a&crumb=b",
            "--win-e",
            "--rendre",
            &long,
        ] {
            let attendu = Demande::Ouvrir(Some(objet.into()));
            assert_eq!(demande(&format!(r#""{objet}""#)), attendu, "{objet}");
        }
    }

    #[test]
    fn une_option_inconnue_ouvre_ce_qui_la_suit() {
        let a = Some(OsString::from(r"C:\a b"));
        for suite in [
            r#""C:\a b""#,
            r"C:\a b",
            r#"--win-e "C:\a b""#,
            r#"--CLAUDE "C:\a b""#,
        ] {
            assert_eq!(demande(suite), Demande::Ouvrir(a.clone()), "{suite}");
        }
        for suite in [
            "",
            r#""""#,
            "--autre",
            "--win-e",
            r#""C:\a" "C:\b""#,
            "\"C:\\a\u{0}b\"",
        ] {
            assert_eq!(demande(suite), Demande::Ouvrir(None), "{suite}");
        }
        assert_eq!(lire(&[]), Demande::Ouvrir(None));
    }

    #[test]
    fn les_demandes_des_scripts() {
        let lier = |geste, racine| Demande::Lier(geste, racine);
        assert_eq!(demande("--choix"), Demande::Choix);
        assert_eq!(
            demande("--poser-claude"),
            lier(Geste::Placer(ClaudeCode, Simples::Toutes), Racine::Windows)
        );
        assert_eq!(
            demande("--retirer-claude "),
            lier(Geste::Retirer(ClaudeCode), Racine::Windows)
        );
        assert_eq!(
            demande("--ceder-codex-des-dossiers"),
            lier(Geste::Placer(Codex, Simples::Disques), Racine::Windows)
        );
        assert_eq!(
            demande("--poser-claude --essai 42"),
            lier(
                Geste::Placer(ClaudeCode, Simples::Toutes),
                Racine::Essai(42)
            )
        );
        assert_eq!(
            demande("--ceder-codex"),
            lier(Geste::Placer(Codex, Simples::Aucune), Racine::Windows)
        );
        assert_eq!(demande("--rendre"), lier(Geste::Rendre, Racine::Windows));
        assert_eq!(
            demande("--allumer --essai 42"),
            lier(Geste::Allumer, Racine::Essai(42))
        );
        assert_eq!(demande("--etat"), Demande::Etat(Racine::Windows));
        assert_eq!(demande("--reglages"), Demande::Reglages(Racine::Windows));
        // Un essai mal écrit ne touche jamais aux clés de Windows.
        for suite in ["--essai", "--essai x", "--essai -1", "--essai 1 2", "42"] {
            for option in [
                "--poser-claude",
                "--retirer-codex",
                "--ceder-claude",
                "--choix",
                "--allumer",
                "--rendre",
                "--etat",
                "--reglages",
            ] {
                let lue = demande(&format!("{option} {suite}"));
                assert_eq!(lue, Demande::Illisible, "{option} {suite}");
            }
        }
    }
}
