//! Une commande chez un serveur, par un `ssh.exe` à elle : ce qu'elle écrit, et comment elle finit (R2566).

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::{Alias, Panne};

use super::{ADIEUX, Entree, OPTIONS, Plaintes, Ssh, cause, programme};

/// Le temps entre deux regards au jeton et à l'heure.
const TOUR: Duration = Duration::from_millis(50);

/// Jusqu'à quand attendre une commande.
#[derive(Clone, Copy, Debug)]
pub enum Attente<'a> {
    /// Une lecture : tant que le jeton vaut, et qu'un octet arrive dans ce délai.
    Lecture(&'a Jeton, Duration),
    /// Un changement déjà parti, qui ne s'arrête pas : ce délai en tout (R2572).
    Changement(Duration),
}

/// Pourquoi une commande n'a pas rendu sa réponse.
#[derive(Clone, PartialEq, Eq)]
pub enum Echec {
    /// Le serveur ne s'est pas laissé joindre, s'est tu ou s'est coupé, ou l'utilisateur a arrêté.
    Lieu(Panne),
    /// La commande a fini par ce code, qui n'est pas zéro ; ce qu'elle a écrit de ses erreurs, avec les lignes de `ssh.exe`.
    /// `ecrit` : sa réponse, peut-être à moitié.
    Commande {
        code: u32,
        plaintes: String,
        ecrit: Vec<u8>,
    },
    /// Sa réponse passe la taille permise.
    TropGrand,
    /// [`Attente::Changement`] a passé son délai ; là-bas, la commande tourne peut-être encore.
    TropLong,
    /// Un [`Attente::Changement`] est parti, ou a pu partir, et sa fin ne s'est pas sue.
    Incertain,
}

/// Sans ce que le serveur a écrit.
impl std::fmt::Debug for Echec {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Lieu(panne) => write!(f, "Lieu({panne:?})"),
            Self::Commande { code, .. } => write!(f, "Commande({code})"),
            Self::TropGrand => f.write_str("TropGrand"),
            Self::TropLong => f.write_str("TropLong"),
            Self::Incertain => f.write_str("Incertain"),
        }
    }
}

/// De quoi lancer `ligne` par le shell du compte de `alias`.
pub(super) fn arguments(alias: &Alias, ligne: &str) -> Vec<OsString> {
    let options = OPTIONS.iter().flat_map(|option| ["-o", option]);
    let suite = ["--", alias.texte(), ligne];
    options.chain(suite).map(OsString::from).collect()
}

/// Lance `ligne` chez `alias`, et rend tout ce qu'elle a écrit, `au_plus` octets, si elle a bien fini.
pub fn commander(
    alias: &Alias,
    ligne: &[u8],
    au_plus: usize,
    attente: Attente,
) -> Result<Vec<u8>, Echec> {
    let programme = programme().ok_or(Echec::Lieu(Panne::SshAbsent))?;
    let ligne = str::from_utf8(ligne).map_err(|_| Echec::Lieu(Panne::Interne))?;
    executer(&programme, &arguments(alias, ligne), au_plus, attente)
}

pub(super) fn executer(
    programme: &Path,
    arguments: &[OsString],
    au_plus: usize,
    attente: Attente,
) -> Result<Vec<u8>, Echec> {
    // L'entrée se ferme aussitôt : rien, là-bas, n'attend de réponse, et rien n'a à y passer vite.
    let lance = Ssh::lancer(programme, arguments, Entree::Ordinaire);
    let (ssh, _, sortie) = lance.map_err(Echec::Lieu)?;
    let (vers, morceaux) = sync_channel(4);
    thread::Builder::new()
        .name("recif-ssh-sortie".into())
        .spawn(move || tout_lire(sortie, &vers))
        .map_err(|_| Echec::Lieu(Panne::Interne))?;
    let ecrit = recevoir(&morceaux, au_plus, attente)?;
    let code = ssh.enfant.code_de_fin(ADIEUX);
    if code == Some(0) {
        return Ok(ecrit);
    }
    let (plaintes, entieres) = ssh.plaintes.dites();
    let change = matches!(attente, Attente::Changement(_));
    Err(echec(code, &plaintes, entieres, change, ecrit))
}

/// Remet ce qui s'écrit, jusqu'à la fin, ou jusqu'à ce que plus personne n'écoute.
fn tout_lire(mut sortie: File, vers: &SyncSender<Vec<u8>>) {
    let mut bloc = vec![0; 32 << 10];
    while let Ok(lus @ 1..) = sortie.read(&mut bloc) {
        if vers.send(bloc[..lus].to_vec()).is_err() {
            return;
        }
    }
}

fn recevoir(
    morceaux: &Receiver<Vec<u8>>,
    au_plus: usize,
    attente: Attente,
) -> Result<Vec<u8>, Echec> {
    let mut ecrit = Vec::new();
    let mut debut = Instant::now();
    loop {
        match attente {
            Attente::Lecture(jeton, _) if jeton.perime() => {
                return Err(Echec::Lieu(Panne::Arretee));
            }
            Attente::Lecture(_, silence) if debut.elapsed() >= silence => {
                return Err(Echec::Lieu(Panne::Muet));
            }
            Attente::Changement(delai) if debut.elapsed() >= delai => return Err(Echec::TropLong),
            _ => {}
        }
        match morceaux.recv_timeout(TOUR) {
            Ok(morceau) if ecrit.len() + morceau.len() > au_plus => {
                return Err(match attente {
                    Attente::Lecture(..) => Echec::TropGrand,
                    Attente::Changement(_) => Echec::Incertain,
                });
            }
            Ok(morceau) => {
                ecrit.extend(morceau);
                if matches!(attente, Attente::Lecture(..)) {
                    debut = Instant::now();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(ecrit),
        }
    }
}

/// Pourquoi la commande n'a pas rendu zéro. Une fois l'utilisateur reconnu, tout code d'un octet est le sien, sauf 255 : c'est
/// `ssh.exe` qui perd la connexion. Tant que `plaintes` ne sont pas `entieres`, ne pas y lire que l'utilisateur est reconnu ne
/// prouve rien. `change` : la commande change le serveur, et ne se dit donc jamais ratée si elle a pu partir.
fn echec(
    code: Option<u32>,
    plaintes: &Plaintes,
    entieres: bool,
    change: bool,
    ecrit: Vec<u8>,
) -> Echec {
    if let Some(code @ 1..=254) = code
        && (plaintes.reconnu || !entieres)
    {
        return Echec::Commande {
            code,
            plaintes: String::from_utf8_lossy(&plaintes.fin).into_owned(),
            ecrit,
        };
    }
    let coupee = match plaintes.reconnu {
        true => Panne::Coupee,
        false => cause(plaintes, code),
    };
    // Une cause reconnue ne vient que d'avant la connexion ; « a échoué », elle, veut dire qu'on n'en sait rien.
    let parti = plaintes.reconnu || !entieres && coupee == Panne::ConnexionEchouee;
    match change && parti {
        true => Echec::Incertain,
        false => Echec::Lieu(coupee),
    }
}

#[cfg(test)]
mod tests;
