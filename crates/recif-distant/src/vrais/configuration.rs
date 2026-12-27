//! Les fichiers que lit `ssh.exe` pour connaître ses serveurs : `~/.ssh/config`, et ceux qu'il inclut. En lecture seule.
//!
//! **Aucune clé ne se lit** : ni ce qui en porte le nom habituel, ni ce qui a sa clé publique (`<nom>.pub`) à côté. Dans
//! `.ssh` lui-même, où les clés ont un nom libre, un motif (`Include ~/.ssh/*`) ne fait lire que ce qui s'appelle comme une
//! configuration, `config…`, `….conf` ou `….config` ; ailleurs (`Include config.d/*`), tout le reste se lit. Un chemin de
//! réseau ne se suit pas : nommer les serveurs ne joint personne.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};

use recif_core::distant::connus::{Identite, cles_d_hote};
use recif_core::distant::hotes;

use crate::Serveur;

/// Une configuration écrite à la main n'en approche pas.
const TAILLE_MAX: u64 = 1 << 20;

/// Les serveurs de l'utilisateur dont voici le dossier ; aucun si sa configuration est absente ou illisible.
pub fn serveurs(profil: &Path) -> Vec<Serveur> {
    let ssh = profil.join(".ssh");
    let Some(texte) = lire(&ssh.join("config")) else {
        return Vec::new();
    };
    let nommes = hotes::serveurs(&texte, &mut |motif| {
        let inclus = designes(motif, profil, &ssh);
        Box::new(inclus.into_iter().map(|fichier| lire(&fichier)))
    });
    // Des clés publiques, celles des serveurs déjà acceptés.
    let connus = lire(&ssh.join("known_hosts")).unwrap_or_default();
    let serveurs = nommes.into_iter().map(|nomme| Serveur {
        identite: Identite {
            compte: nomme.compte,
            cles: (nomme.sous.as_deref()).map_or_else(Vec::new, |nom| cles_d_hote(&connus, nom)),
        },
        alias: nomme.alias,
        autres: nomme.autres,
    });
    serveurs.collect()
}

fn lire(fichier: &Path) -> Option<String> {
    let mut octets = Vec::new();
    let ouvert = File::open(fichier).ok()?;
    ouvert.take(TAILLE_MAX).read_to_end(&mut octets).ok()?;
    Some(String::from_utf8_lossy(&octets).into_owned())
}

/// Sur un disque de ce PC, d'après son seul chemin.
fn est_sur_un_disque(chemin: &Path) -> bool {
    match chemin.components().next() {
        Some(Component::Prefix(debut)) => {
            matches!(debut.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        _ => false,
    }
}

/// Le nom, en minuscules, est celui d'une configuration.
fn dit_une_configuration(nom: &str) -> bool {
    nom.starts_with("config") || nom.ends_with(".conf") || nom.ends_with(".config")
}

/// Une clé, ou ce que `ssh` range avec elles, d'après son nom et sa voisine.
fn est_une_cle(chemin: &Path) -> bool {
    let mut publique = chemin.as_os_str().to_owned();
    publique.push(".pub");
    let nom = nom_de(chemin);
    ["id_", "known_hosts", "authorized_keys"]
        .iter()
        .any(|debut| nom.starts_with(debut))
        || [".pem", ".ppk", ".key", ".pub"]
            .iter()
            .any(|fin| nom.ends_with(fin))
        || Path::new(&publique).exists()
}

/// Le dernier segment, en minuscules.
fn nom_de(chemin: &Path) -> String {
    let nom = chemin.file_name().unwrap_or_default();
    nom.to_string_lossy().to_lowercase()
}

/// Dans le doute, oui.
fn est_le_meme_dossier(un: &Path, autre: &Path) -> bool {
    match (un.canonicalize(), autre.canonicalize()) {
        (Ok(un), Ok(autre)) => un == autre,
        _ => true,
    }
}

/// Les fichiers d'un `Include`, dans l'ordre de leur nom : `~` est le dossier de l'utilisateur, un chemin relatif part de
/// `.ssh`, et le dernier segment peut être un motif.
fn designes(motif: &str, profil: &Path, ssh: &Path) -> Vec<PathBuf> {
    let chemin = match motif.strip_prefix("~/").or(motif.strip_prefix(r"~\")) {
        Some(reste) => profil.join(reste),
        None => ssh.join(motif),
    };
    // Un profil déjà sur le réseau s'y lit de toute façon.
    if !est_sur_un_disque(&chemin) && chemin.components().next() != profil.components().next() {
        return Vec::new();
    }
    let nom = nom_de(&chemin);
    if !nom.contains(['*', '?']) {
        return match est_une_cle(&chemin) {
            true => Vec::new(),
            false => vec![chemin],
        };
    }
    let dossier = chemin.parent().unwrap_or(ssh);
    let parmi_les_cles = est_le_meme_dossier(dossier, ssh);
    let suivent = |chemin: &PathBuf| {
        let sien = nom_de(chemin);
        hotes::suit(&nom, &sien)
            && (!parmi_les_cles || dit_une_configuration(&sien))
            && !est_une_cle(chemin)
    };
    let elements = fs::read_dir(dossier);
    let mut fichiers: Vec<_> = (elements.into_iter().flatten().flatten())
        .map(|element| element.path())
        .filter(suivent)
        .collect();
    fichiers.sort();
    fichiers
}

#[cfg(test)]
mod tests {
    use recif_core::distant::connus::Parente;

    use super::*;

    fn lus(profil: &Path) -> Vec<String> {
        let serveurs = serveurs(profil).into_iter();
        serveurs.map(|s| s.alias.texte().to_owned()).collect()
    }

    #[test]
    fn sans_configuration_aucun_serveur() {
        let profil = tempfile::tempdir().unwrap();
        assert!(lus(profil.path()).is_empty());
        // Un dossier à sa place ne se lit pas non plus.
        fs::create_dir_all(profil.path().join(".ssh/config")).unwrap();
        assert!(lus(profil.path()).is_empty());
    }

    /// Deux adresses d'un même serveur se reconnaissent à sa clé, qui est publique.
    #[test]
    fn la_cle_d_hote_dit_qui_est_le_meme() {
        let profil = tempfile::tempdir().unwrap();
        let ssh = profil.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        let config = "Host a\nHostName 192.0.2.7\nUser u\nHost b\nHostName essai.lan\nPort 2222\nUser u\n\
                      Host c\nHostName 192.0.2.8\nUser u\nHost d\nHostName 192.0.2.9\nUser u\n";
        fs::write(ssh.join("config"), config).unwrap();
        let connus = "192.0.2.7 ssh-ed25519 UN\n[essai.lan]:2222 ssh-ed25519 UN\n192.0.2.8 ssh-ed25519 DEUX\n";
        fs::write(ssh.join("known_hosts"), connus).unwrap();
        let identites: Vec<_> = serveurs(profil.path())
            .into_iter()
            .map(|s| s.identite)
            .collect();
        let parente = |a: usize, b: usize| identites[a].parente(&identites[b]);
        assert_eq!(parente(0, 1), Parente::Meme);
        assert_eq!(parente(0, 2), Parente::Autre);
        assert_eq!(parente(0, 3), Parente::Inconnue);
    }

    #[test]
    fn les_fichiers_inclus_se_trouvent() {
        let profil = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let ecrire = |chemin: PathBuf, texte: &str| {
            fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            fs::write(chemin, texte).unwrap();
        };
        let entier = ailleurs.path().join("entier.txt");
        let config = format!(
            "Include conf.d/*.conf ~/maison absent\nInclude \"{}\"\nHost fin\n",
            entier.display()
        );
        ecrire(profil.path().join(".ssh/config"), &config);
        ecrire(profil.path().join(".ssh/conf.d/b.conf"), "Host b");
        ecrire(profil.path().join(".ssh/conf.d/A.CONF"), "Host a");
        ecrire(profil.path().join(".ssh/conf.d/note.txt"), "Host note");
        ecrire(profil.path().join("maison"), "Host maison\nInclude niveau");
        ecrire(profil.path().join(".ssh/niveau"), "Host perdu");
        ecrire(entier, "Host entier");
        assert_eq!(lus(profil.path()), ["a", "b", "maison", "entier", "fin"]);
    }

    /// Un motif large passe sur les clés : aucune ne se lit. Un essai qui les lirait y verrait un serveur.
    #[test]
    fn un_motif_ne_fait_jamais_lire_une_cle() {
        let profil = tempfile::tempdir().unwrap();
        let ssh = profil.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        for nom in [
            "id_ed25519",
            "cle-de-la-configuration",
            "ID_RSA",
            "serveur",
            "cle.pem",
            "config-maison.pem",
            "cle.pub",
            "known_hosts",
            "authorized_keys",
        ] {
            fs::write(ssh.join(nom), "Host lu").unwrap();
        }
        fs::write(ssh.join("config-travail"), "Host travail").unwrap();
        fs::write(ssh.join("maison.conf"), "Host maison").unwrap();
        fs::write(
            ssh.join("config"),
            "Include ~/.ssh/* *\nInclude ~/.ssh/id_ed25519",
        )
        .unwrap();
        assert_eq!(lus(profil.path()), ["travail", "maison"]);
    }

    /// `config.d/travail` n'a pas d'extension, et marche avec `ssh`. Une clé rangée là ne se lit pas pour autant.
    #[test]
    fn hors_de_ssh_un_fichier_sans_extension_se_lit() {
        let profil = tempfile::tempdir().unwrap();
        let ssh = profil.path().join(".ssh");
        fs::create_dir_all(ssh.join("config.d")).unwrap();
        for nom in [
            "travail",
            "id_travail",
            "cle.pem",
            "deploiement",
            "deploiement.pub",
            "known_hosts.old",
            "authorized_keys2",
        ] {
            fs::write(ssh.join("config.d").join(nom), "Host lu").unwrap();
        }
        fs::write(ssh.join("config.d/travail"), "Host travail").unwrap();
        fs::write(ssh.join("secrete"), "Host lu").unwrap();
        // `.ssh` par un autre chemin reste `.ssh`.
        let config =
            "Include config.d/*\nInclude config.d/deploiement\nInclude config.d/../* ~/.SSH/*";
        fs::write(ssh.join("config"), config).unwrap();
        assert_eq!(lus(profil.path()), ["travail"]);
    }

    /// Nommer les serveurs ne joint personne : ni partage, ni chemin de périphérique.
    #[test]
    fn un_partage_ne_se_joint_pas() {
        let (profil, ssh) = (
            Path::new(r"C:\Users\essai"),
            Path::new(r"C:\Users\essai\.ssh"),
        );
        for motif in [
            r"\\machine\partage\config",
            "//machine/partage/config",
            r"\\machine\partage\*.conf",
            r"\\.\pipe\config",
            r"\\?\UNC\machine\partage\config",
        ] {
            assert!(designes(motif, profil, ssh).is_empty(), "{motif}");
        }
        assert_eq!(designes(r"D:\x\config", profil, ssh).len(), 1);
    }
}
