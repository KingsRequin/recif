//! Un RAR lu par un processus à part (R1705) : UnRAR est du C++ sur des octets hostiles. L'enfant décompresse et envoie ; le
//! parent, seul, écrit. Le mot de passe passe par le tube.

use std::borrow::Cow;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use recif_core::apercu::Jeton;
use recif_core::extraction::{Borne, Mot};
use recif_core::session::CheminRetenu;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::EchecDExtraction;
use super::extraire::{Entete, Genre, Puits, Secret, lire};
use crate::processus::{Lancer, Processus};

/// L'argument qui fait de `recif.exe` cet enfant.
pub const ARGUMENT: &str = "--processus-des-rar";

/// Un message, au plus : l'enfant a pu être détourné.
const MESSAGE_MAX: usize = 1 << 20;
/// Des octets de l'archive dans un message.
const MORCEAU: usize = 256 << 10;
/// Les messages reçus d'avance.
const D_AVANCE: usize = 4;
/// Entre deux regards à l'arrêt, quand rien n'arrive.
const PAS: Duration = Duration::from_millis(50);

#[derive(Serialize, Deserialize)]
struct Demande<'a> {
    source: CheminRetenu,
    /// Emprunté pour l'envoyer : aucune copie ne reste derrière lui.
    secret: Option<Cow<'a, str>>,
    memoire_kio: u32,
}

#[derive(Serialize, Deserialize)]
enum Message {
    Annonce(u64),
    Entree {
        nom: String,
        genre: Genre,
        modifie: Option<Date>,
    },
    /// Suivi d'autant d'octets.
    Octets(usize),
    /// Des octets décompressés pour rien : le parent les compte dans le taux.
    Jetes(u64),
    FinIncertaine,
    Fin(Option<Raison>),
}

/// Une date, avant ou après 1970.
#[derive(Serialize, Deserialize)]
struct Date {
    avant: bool,
    ecart: Duration,
}

impl Date {
    fn de(date: SystemTime) -> Self {
        match date.duration_since(UNIX_EPOCH) {
            Ok(ecart) => Self {
                avant: false,
                ecart,
            },
            Err(e) => Self {
                avant: true,
                ecart: e.duration(),
            },
        }
    }

    fn lire(&self) -> Option<SystemTime> {
        if self.avant {
            UNIX_EPOCH.checked_sub(self.ecart)
        } else {
            UNIX_EPOCH.checked_add(self.ecart)
        }
    }
}

/// Un [`EchecDExtraction`] que la lecture d'un RAR peut rendre.
#[derive(Serialize, Deserialize)]
enum Raison {
    MotDePasse(Mot),
    Hostile,
    Memoire,
    FluxCaches,
    Abime,
    VolumeManquant,
    Methode(String),
    Absent,
    Refuse,
    Illisible,
}

impl Raison {
    fn de(echec: EchecDExtraction) -> Self {
        match echec {
            EchecDExtraction::MotDePasse(mot) => Self::MotDePasse(mot),
            EchecDExtraction::Hostile => Self::Hostile,
            EchecDExtraction::TropGros(Borne::FluxCaches) => Self::FluxCaches,
            // L'enfant n'a pas d'autre borne.
            EchecDExtraction::TropGros(_) => Self::Memoire,
            EchecDExtraction::VolumeManquant => Self::VolumeManquant,
            EchecDExtraction::Methode(nom) => Self::Methode(nom),
            EchecDExtraction::Disque(io::ErrorKind::NotFound) => Self::Absent,
            EchecDExtraction::Disque(io::ErrorKind::PermissionDenied) => Self::Refuse,
            EchecDExtraction::Disque(_) => Self::Illisible,
            _ => Self::Abime,
        }
    }

    fn lire(self) -> EchecDExtraction {
        match self {
            Self::MotDePasse(mot) => EchecDExtraction::MotDePasse(mot),
            Self::Hostile => EchecDExtraction::Hostile,
            Self::Memoire => Borne::Memoire.into(),
            Self::FluxCaches => Borne::FluxCaches.into(),
            Self::Abime => EchecDExtraction::Abime,
            Self::VolumeManquant => EchecDExtraction::VolumeManquant,
            Self::Methode(nom) => EchecDExtraction::Methode(nom),
            Self::Absent => EchecDExtraction::Disque(io::ErrorKind::NotFound),
            Self::Refuse => EchecDExtraction::Disque(io::ErrorKind::PermissionDenied),
            Self::Illisible => EchecDExtraction::Disque(io::ErrorKind::Other),
        }
    }
}

/// Une longueur, puis autant d'octets de JSON.
fn ecrire(sortie: &mut impl Write, valeur: &impl Serialize) -> io::Result<()> {
    envoyer_le_texte(sortie, &serde_json::to_vec(valeur)?)
}

fn envoyer_le_texte(sortie: &mut impl Write, texte: &[u8]) -> io::Result<()> {
    let longueur = u32::try_from(texte.len()).map_err(io::Error::other)?;
    sortie.write_all(&longueur.to_le_bytes())?;
    sortie.write_all(texte)
}

fn recevoir<T: for<'a> Deserialize<'a>>(entree: &mut impl Read) -> io::Result<T> {
    let mut longueur = [0; 4];
    entree.read_exact(&mut longueur)?;
    // Une demande porte un mot de passe.
    let texte = Zeroizing::new(octets(entree, u32::from_le_bytes(longueur) as usize)?);
    Ok(serde_json::from_slice(&texte)?)
}

fn octets(entree: &mut impl Read, nombre: usize) -> io::Result<Vec<u8>> {
    if nombre > MESSAGE_MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut lus = vec![0; nombre];
    entree.read_exact(&mut lus)?;
    Ok(lus)
}

/// Le travail de l'enfant : une demande, l'archive entière, et il finit.
pub fn servir(mut entree: impl Read, sortie: impl Write) -> io::Result<()> {
    let demande: Demande<'_> = recevoir(&mut entree)?;
    let secret = demande
        .secret
        .map(|secret| Secret::new(secret.into_owned()));
    let secret = secret.unwrap_or_default();
    // Le parent arrête l'enfant en le tuant.
    let jeton = Jeton::new(Default::default(), 0);
    let source = PathBuf::from(&demande.source);
    envoyer(sortie, |puits| {
        lire(&source, &secret, demande.memoire_kio, &jeton, puits)
    })
}

/// Envoie au parent ce que `lire` pousse dans son puits, puis sa fin.
pub(super) fn envoyer(
    sortie: impl Write,
    lire: impl FnOnce(&mut dyn Puits) -> Result<(), EchecDExtraction>,
) -> io::Result<()> {
    let mut envoi = Envoi {
        sortie: BufWriter::with_capacity(MORCEAU, sortie),
    };
    let lue = lire(&mut envoi);
    ecrire(&mut envoi.sortie, &Message::Fin(lue.err().map(Raison::de)))?;
    envoi.sortie.flush()
}

/// Ce que l'enfant lit part au parent. Un tube rompu arrête tout : le parent n'est plus là.
struct Envoi<W: Write> {
    sortie: BufWriter<W>,
}

impl<W: Write> Envoi<W> {
    fn dire(&mut self, message: &Message) -> Result<(), EchecDExtraction> {
        ecrire(&mut self.sortie, message).map_err(|_| EchecDExtraction::Arrete)
    }
}

impl<W: Write> Puits for Envoi<W> {
    fn annoncer(&mut self, octets: u64) {
        // Rompu, l'entrée suivante le dira.
        let _ = self.dire(&Message::Annonce(octets));
    }

    fn entree(&mut self, entete: &Entete) -> Result<(), EchecDExtraction> {
        self.dire(&Message::Entree {
            nom: entete.nom.clone(),
            genre: entete.genre.clone(),
            modifie: entete.modifie.map(Date::de),
        })
    }

    fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction> {
        for morceau in octets.chunks(MORCEAU) {
            self.dire(&Message::Octets(morceau.len()))?;
            let envoye = self.sortie.write_all(morceau);
            envoye.map_err(|_| EchecDExtraction::Arrete)?;
        }
        Ok(())
    }

    fn jeter(&mut self, octets: u64) -> Result<(), EchecDExtraction> {
        self.dire(&Message::Jetes(octets))
    }

    fn fin_incertaine(&mut self) {
        // Rompu, la fin le dira.
        let _ = self.dire(&Message::FinIncertaine);
    }
}

/// Tué quoi qu'il arrive : un enfant coincé ne finirait pas de lui-même.
struct Tenu(Processus);

impl Drop for Tenu {
    fn drop(&mut self) {
        self.0.controle.tuer();
    }
}

/// [`lire`], par l'enfant que `lancer` fait naître. Un enfant qui meurt sans avoir fini rend une archive abîmée.
pub fn lire_par_un_enfant(
    lancer: &Lancer,
    source: &Path,
    secret: &Secret,
    memoire_kio: u32,
    jeton: &Jeton,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let en_lisant = |e: io::Error| EchecDExtraction::Disque(e.kind());
    let mut enfant = Tenu(lancer().map_err(en_lisant)?);
    let demande = Demande {
        source: source.into(),
        secret: secret.lire().map(Cow::Borrowed),
        memoire_kio,
    };
    // Assez grand d'emblée : en grandissant, il laisserait des bouts du mot de passe derrière lui.
    let place = source.as_os_str().len() + secret.lire().map_or(0, str::len);
    let mut texte = Zeroizing::new(Vec::with_capacity(8 * place + 256));
    serde_json::to_writer(&mut *texte, &demande).map_err(|e| en_lisant(e.into()))?;
    // Mort aussitôt, il ne la lit pas : la suite le dira.
    let _ = envoyer_le_texte(&mut enfant.0.entree, &texte).and_then(|()| enfant.0.entree.flush());
    let mut sortie = std::mem::replace(&mut enfant.0.sortie, Box::new(io::empty()));

    let (envoi, reception) = mpsc::sync_channel(D_AVANCE);
    let suivre = move || {
        while let Ok(message) = recevoir::<Message>(&mut sortie) {
            let contenu = match message {
                Message::Octets(nombre) => match octets(&mut sortie, nombre) {
                    Ok(contenu) => contenu,
                    Err(_) => return,
                },
                _ => Vec::new(),
            };
            let fini = matches!(message, Message::Fin(_));
            if envoi.send((message, contenu)).is_err() || fini {
                return;
            }
        }
    };
    (thread::Builder::new().name("recif-rar".into()))
        .spawn(suivre)
        .map_err(en_lisant)?;

    loop {
        let recu = reception.recv_timeout(PAS);
        if jeton.perime() {
            return Err(EchecDExtraction::Arrete);
        }
        let (message, contenu) = match recu {
            Ok(recu) => recu,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Err(EchecDExtraction::Abime),
        };
        match message {
            Message::Annonce(octets) => puits.annoncer(octets),
            Message::Entree {
                nom,
                genre,
                modifie,
            } => puits.entree(&Entete {
                nom,
                genre,
                modifie: modifie.and_then(|date| date.lire()),
            })?,
            Message::Octets(_) => puits.octets(&contenu)?,
            Message::Jetes(octets) => puits.jeter(octets)?,
            Message::FinIncertaine => puits.fin_incertaine(),
            Message::Fin(None) => return Ok(()),
            Message::Fin(Some(raison)) => return Err(raison.lire()),
        }
    }
}

#[cfg(test)]
pub(super) fn aller_retour(date: SystemTime) -> Option<SystemTime> {
    let texte = serde_json::to_vec(&Date::de(date)).ok()?;
    serde_json::from_slice::<Date>(&texte).ok()?.lire()
}
