//! Un terminal ouvert chez un serveur : Windows Terminal, et dedans le `ssh.exe` de Windows. C'est un vrai terminal :
//! OpenSSH y pose ses questions, celle d'un serveur inconnu comprise (R2206), et suit la configuration de l'utilisateur.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use recif_core::distant::Alias;
use recif_core::distant::commande::CommandeDeTerminal;

use super::{Introuvable, echapper_pour_terminal, est_un_fichier, lancer_le_terminal};
use crate::dossiers;

/// Windows prend 32 767 unités, chemin de Windows Terminal et `;` échappés compris.
const LIGNE_MAX: usize = 30_000;

/// Ouvre `quoi` chez `alias`, dans une fenêtre de Windows Terminal.
pub fn ouvrir_chez_un_serveur(alias: &Alias, quoi: &CommandeDeTerminal) -> io::Result<()> {
    let introuvable = || io::Error::new(io::ErrorKind::NotFound, Introuvable::Ssh);
    // Celui de Windows, par son chemin entier : jamais un autre, que le PATH trouverait.
    let ssh = dossiers::systeme().ok_or_else(introuvable)?;
    let ssh = ssh.join(r"OpenSSH\ssh.exe");
    if !est_un_fichier(&ssh) {
        return Err(introuvable());
    }
    let arguments = arguments(&ssh, alias, quoi)?;
    let dossier = dossiers::profil()
        .ok_or_else(|| io::Error::other("Windows ne dit pas où est le dossier de l'utilisateur"))?;
    lancer_le_terminal(&dossier, |_| Ok(arguments))
}

/// Les arguments de Windows Terminal. L'alias sert de titre à l'onglet, tant que le serveur n'en donne pas un. Sans
/// `RemoteCommand=none`, celle du fichier de configuration ferait refuser la nôtre ; après `--`, rien n'est une option.
fn arguments(ssh: &Path, alias: &Alias, quoi: &CommandeDeTerminal) -> io::Result<Vec<OsString>> {
    let alias = alias.texte();
    let mut arguments: Vec<OsString> = vec!["--title".into(), alias.into(), ssh.into()];
    arguments.extend(["-t", "-o", "RemoteCommand=none", "--", alias].map(OsString::from));
    arguments.extend(quoi.ligne().map(OsString::from));
    let longueur: usize = arguments.iter().map(|a| a.encode_wide().count() + 3).sum();
    if longueur > LIGNE_MAX {
        return Err(refus("ce chemin est trop long pour Windows"));
    }
    arguments.into_iter().map(traverser).collect()
}

/// `argument`, écrit pour que le programme lancé par Windows Terminal le reçoive tel quel, ou refusé. Windows Terminal coupe
/// à chaque `;`, ce qui s'échappe. Il recolle ensuite les mots sans les échapper, entre guillemets s'ils portent une espace,
/// et y remplace `%NOM%` : ce qu'il changerait ainsi n'a aucune écriture qui passe.
fn traverser(argument: OsString) -> io::Result<OsString> {
    let mut unites = argument.encode_wide();
    let change = |u: u16| u < 0x20 || u == u16::from(b'"') || u == u16::from(b'%');
    let change = argument.is_empty() || unites.any(change);
    let guillemet_mange = argument.to_string_lossy().contains(' ')
        && argument.encode_wide().last() == Some(u16::from(b'\\'));
    if change || guillemet_mange {
        return Err(refus("Windows Terminal ne transmet pas ce nom tel quel"));
    }
    Ok(echapper_pour_terminal(Path::new(&argument)))
}

fn refus(pourquoi: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, pourquoi)
}

#[cfg(test)]
pub(super) mod tests;
