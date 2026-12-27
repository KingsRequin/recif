//! Les commandes que Récif donne au shell d'un hôte : celles d'un téléphone ici, celles de Docker dans `docker`, celles d'un terminal dans
//! `terminal`. Tout nom y passe par [`citer`].
//!
//! La liste des commandes d'un téléphone est fermée : rien d'autre ne se lance là-bas. Tout y est cité, le programme et ses options compris,
//! et `--` finit toujours les options : un nom ne peut donc être ni une option, ni un signe du shell. Seuls [`SANS_ECRIRE`] et
//! [`DIRE_LA_FIN`] ne le sont pas : ce sont des textes fixes.

use std::fmt;

use super::CheminDistant;
use citer::citer;

mod citer;
mod docker;
mod terminal;

pub use docker::{Cibles, CommandeDocker};
pub(in crate::distant) use docker::{SANS_SUDO, SUDO_REFUSE};
pub use terminal::CommandeDeTerminal;

/// Devant un `mv` : tué à la première écriture dans un fichier. Un vrai renommage n'écrit rien ; mais si le téléphone le refuse, `mv`
/// recopie sans vérifier sa copie, puis efface l'original. Il meurt avant.
const SANS_ECRIRE: &[u8] = b"ulimit -f 0 && ";

/// Derrière chaque commande d'une [suite](Commande::Suite) : son code de fin, sur une ligne.
const DIRE_LA_FIN: &[u8] = b"; echo $?";

/// Ce qui se lance chez un téléphone (`toybox`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Commande<'a> {
    /// N'écrase rien, mais finit bien aussi quand un fichier porte déjà ce nom : seule une relecture dit ce qu'il en est.
    Renommer {
        de: &'a CheminDistant,
        vers: &'a CheminDistant,
    },
    /// Met `de` à la place de `vers`, d'un coup s'ils sont du même volume.
    Remplacer {
        de: &'a CheminDistant,
        vers: &'a CheminDistant,
    },
    /// Un lien, jamais sa cible ; un dossier, jamais. Un absent n'est pas une erreur.
    Effacer(&'a CheminDistant),
    /// De même, plusieurs.
    EffacerTous(&'a [&'a CheminDistant]),
    EffacerDossier(&'a CheminDistant),
    CreerDossier(&'a CheminDistant),
    /// Les douze bits des droits.
    Droits(u32, &'a CheminDistant),
    /// Écrit le chemin, tous les liens suivis.
    CheminReel(&'a CheminDistant),
    /// Écrit ce que porte ce lien.
    Cible(&'a CheminDistant),
    /// L'une après l'autre dans le même shell, même si l'une échoue. Écrit le code de fin de chacune, et finit toujours bien : aucune ne
    /// doit rien écrire elle-même.
    Suite(&'a [Commande<'a>]),
}

/// Sans aucun chemin.
impl fmt::Debug for Commande<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.programme())
    }
}

impl Commande<'_> {
    /// Son chemin entier : un `alias` ou un `PATH` du téléphone n'y change rien.
    fn programme(&self) -> &'static str {
        match self {
            Self::Renommer { .. } | Self::Remplacer { .. } => "/system/bin/mv",
            Self::Effacer(_) | Self::EffacerTous(_) => "/system/bin/rm",
            Self::EffacerDossier(_) => "/system/bin/rmdir",
            Self::CreerDossier(_) => "/system/bin/mkdir",
            Self::Droits(..) => "/system/bin/chmod",
            Self::CheminReel(_) | Self::Cible(_) => "/system/bin/readlink",
            Self::Suite(commandes) => commandes.first().map_or("", Commande::programme),
        }
    }

    /// La ligne à donner au shell.
    pub fn ligne(&self) -> Vec<u8> {
        let droits;
        // `-T` : une arrivée devenue un dossier entre-temps ne reçoit rien dedans.
        let (options, arguments): (&[&str], Vec<&[u8]>) = match self {
            Self::Renommer { de, vers } => (&["-nT"], vec![de.octets(), vers.octets()]),
            Self::Remplacer { de, vers } => (&["-fT"], vec![de.octets(), vers.octets()]),
            Self::Effacer(chemin) => (&["-f"], vec![chemin.octets()]),
            Self::EffacerTous(chemins) => (&["-f"], chemins.iter().map(|c| c.octets()).collect()),
            Self::EffacerDossier(chemin) => (&[], vec![chemin.octets()]),
            Self::CreerDossier(chemin) => (&["-m", "755"], vec![chemin.octets()]),
            Self::Droits(mode, chemin) => {
                droits = format!("{:o}", mode & 0o7777);
                (&[], vec![droits.as_bytes(), chemin.octets()])
            }
            Self::CheminReel(chemin) => (&["-n", "-f"], vec![chemin.octets()]),
            Self::Cible(chemin) => (&["-n"], vec![chemin.octets()]),
            Self::Suite(commandes) => {
                let lignes = commandes
                    .iter()
                    .map(|c| [&c.ligne()[..], DIRE_LA_FIN].concat());
                return lignes.collect::<Vec<_>>().join(&b"; "[..]);
            }
        };
        let debut = [self.programme()]
            .into_iter()
            .chain(options.iter().copied());
        let mots = debut.chain(["--"]).map(str::as_bytes).chain(arguments);
        let ligne = mots.map(citer).collect::<Vec<_>>().join(&b' ');
        match self {
            Self::Renommer { .. } | Self::Remplacer { .. } => [SANS_ECRIRE, &ligne].concat(),
            _ => ligne,
        }
    }
}

#[cfg(test)]
mod tests;
