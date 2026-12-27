//! Ce que Récif et le processus de la vidéo se disent sur leurs deux tubes (R437), sans s'attendre :
//! des ordres dans un sens, des nouvelles dans l'autre. Tout écart est une erreur
//! (`processus/octets.rs`).

use std::io::{self, Read};
use std::path::PathBuf;

use super::{EvenementLecteur, ModeLecture};
use crate::processus::octets::{ajouter_chemin, ajouter_texte, chemin, malformee, octets, texte};

/// Une couleur `#RRGGBB`.
const FOND_AU_PLUS: u32 = 16;
/// Une note du journal, en octets ; plus longue, elle se coupe.
const NOTE_AU_PLUS: usize = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ordre {
    /// La couleur derrière l'image, `#RRGGBB` ; vient avant tout fichier.
    Fond(String),
    /// Lire ce fichier : une vidéo dans la fenêtre `wid`, toujours la même, ou un son sans fenêtre.
    Charger {
        chargement: u64,
        chemin: PathBuf,
        wid: Option<isize>,
    },
    Pause(bool),
    Chercher(f64),
    Son(bool),
    Arreter,
}

/// Ce qui vient du processus de la vidéo.
#[derive(Debug, Clone, PartialEq)]
pub enum Nouvelle {
    /// mpv commence à ouvrir ce chargement : le fichier d'avant ne le retient plus.
    Commence { mode: ModeLecture, chargement: u64 },
    Dit {
        chargement: u64,
        evenement: EvenementLecteur,
    },
    /// Une ligne pour le journal, sans nom de fichier.
    Note(String),
    /// Le processus est fini, et avec lui sa fenêtre : plus rien ne suivra. Dite par Récif.
    Fini,
}

impl Ordre {
    pub(super) fn en_octets(&self) -> Vec<u8> {
        let mut sortie = Vec::new();
        match self {
            Self::Fond(fond) => {
                sortie.push(1);
                ajouter_texte(&mut sortie, fond);
            }
            Self::Charger {
                chargement,
                chemin,
                wid,
            } => {
                sortie.push(2);
                sortie.extend(chargement.to_le_bytes());
                // Aucune fenêtre n'a le numéro 0.
                sortie.extend((wid.unwrap_or(0) as i64).to_le_bytes());
                ajouter_chemin(&mut sortie, chemin);
            }
            Self::Pause(oui) => sortie.extend([3, u8::from(*oui)]),
            Self::Chercher(secondes) => {
                sortie.push(4);
                sortie.extend(secondes.to_le_bytes());
            }
            Self::Son(oui) => sortie.extend([5, u8::from(*oui)]),
            Self::Arreter => sortie.push(6),
        }
        sortie
    }
}

pub(super) fn lire_ordre(entree: &mut dyn Read) -> io::Result<Ordre> {
    let [genre] = octets(entree)?;
    Ok(match genre {
        1 => Ordre::Fond(texte(entree, FOND_AU_PLUS)?),
        2 => {
            let chargement = u64::from_le_bytes(octets(entree)?);
            let wid = i64::from_le_bytes(octets(entree)?) as isize;
            Ordre::Charger {
                chargement,
                chemin: chemin(entree)?,
                wid: (wid != 0).then_some(wid),
            }
        }
        3 => Ordre::Pause(oui(entree)?),
        4 => Ordre::Chercher(nombre(entree)?),
        5 => Ordre::Son(oui(entree)?),
        6 => Ordre::Arreter,
        _ => return Err(malformee()),
    })
}

impl Nouvelle {
    pub(super) fn en_octets(&self) -> Vec<u8> {
        let mut sortie = Vec::new();
        match self {
            Self::Commence { mode, chargement } => {
                sortie.extend([1, u8::from(*mode == ModeLecture::Son)]);
                sortie.extend(chargement.to_le_bytes());
            }
            Self::Dit {
                chargement,
                evenement,
            } => {
                sortie.push(2);
                sortie.extend(chargement.to_le_bytes());
                match evenement {
                    EvenementLecteur::Pret => sortie.push(1),
                    EvenementLecteur::PremiereImage => sortie.push(2),
                    EvenementLecteur::Position { secondes, duree } => {
                        sortie.push(3);
                        sortie.extend(secondes.to_le_bytes());
                        sortie.extend(duree.to_le_bytes());
                    }
                    EvenementLecteur::EnPause(oui) => sortie.extend([4, u8::from(*oui)]),
                    EvenementLecteur::Fin => sortie.push(5),
                    EvenementLecteur::Erreur => sortie.push(6),
                    EvenementLecteur::Absent => sortie.push(7),
                    EvenementLecteur::RienALire => sortie.push(8),
                    EvenementLecteur::Libere(_) => unreachable!("dit par Récif seul"),
                }
            }
            Self::Note(note) => {
                sortie.push(3);
                ajouter_texte(&mut sortie, &note[..note.floor_char_boundary(NOTE_AU_PLUS)]);
            }
            Self::Fini => unreachable!("dite par Récif seul"),
        }
        sortie
    }
}

pub(super) fn lire_nouvelle(sortie: &mut dyn Read) -> io::Result<Nouvelle> {
    let [genre] = octets(sortie)?;
    Ok(match genre {
        1 => Nouvelle::Commence {
            mode: if oui(sortie)? {
                ModeLecture::Son
            } else {
                ModeLecture::Video
            },
            chargement: u64::from_le_bytes(octets(sortie)?),
        },
        2 => Nouvelle::Dit {
            chargement: u64::from_le_bytes(octets(sortie)?),
            evenement: lire_evenement(sortie)?,
        },
        3 => Nouvelle::Note(texte(sortie, NOTE_AU_PLUS as u32)?),
        _ => return Err(malformee()),
    })
}

fn lire_evenement(sortie: &mut dyn Read) -> io::Result<EvenementLecteur> {
    let [genre] = octets(sortie)?;
    Ok(match genre {
        1 => EvenementLecteur::Pret,
        2 => EvenementLecteur::PremiereImage,
        3 => EvenementLecteur::Position {
            secondes: nombre(sortie)?,
            duree: nombre(sortie)?,
        },
        4 => EvenementLecteur::EnPause(oui(sortie)?),
        5 => EvenementLecteur::Fin,
        6 => EvenementLecteur::Erreur,
        7 => EvenementLecteur::Absent,
        8 => EvenementLecteur::RienALire,
        _ => return Err(malformee()),
    })
}

fn oui(flux: &mut dyn Read) -> io::Result<bool> {
    match octets(flux)? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err(malformee()),
    }
}

fn nombre(flux: &mut dyn Read) -> io::Result<f64> {
    let nombre = f64::from_le_bytes(octets(flux)?);
    nombre.is_finite().then_some(nombre).ok_or_else(malformee)
}
