//! Le `ssh.exe` de Windows : ses options, ses tubes, et la cause d'un échec (R2203, R2205, R2206).

pub mod commande;

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "garde-essais"))]
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use recif_core::distant::{Alias, Panne};
use recif_sys::dossiers;
use recif_sys::enfant::{Enfant, Lance, lancer_avec_erreurs};

use crate::sftp::{Bouts, Flux};

/// Données avant celles de `~/.ssh/config`, elles gagnent (R2205) : aucune question, aucun hôte inconnu, rien d'écrit dans
/// `known_hosts`, et rien de plus que la session demandée. `LogLevel` fait dire à `ssh.exe` qu'il a été reconnu (voir
/// [`RECONNU`]), même si l'utilisateur le veut muet.
const OPTIONS: [&str; 12] = [
    "BatchMode=yes",
    "StrictHostKeyChecking=yes",
    "UpdateHostKeys=no",
    "ConnectTimeout=8",
    "ServerAliveInterval=15",
    "ServerAliveCountMax=2",
    "ClearAllForwardings=yes",
    "ForwardAgent=no",
    "PermitLocalCommand=no",
    "RemoteCommand=none",
    "RequestTTY=no",
    "LogLevel=VERBOSE",
];

/// Dit au `ssh.exe` de Windows que son entrée se lit sans attendre. Sans cela, il la lit par 2 048 octets, un fil neuf à chaque
/// fois, et n'envoie pas 10 Mo/s ; avec, par 100 Kio (R2740).
///
/// C'est ainsi que ses programmes décrivent leurs tubes à ceux qu'ils lancent : `struct std_fd_state`, dans son `w32fd.c`. En
/// base64 : aucun tube de plus, puis l'entrée (2 : sans attendre), la sortie et les erreurs (3 : ordinaires). Ce n'est pas
/// documenté : une version qui l'ignorerait marcherait encore, en envoyant plus lentement ; une qui la lirait de travers planterait
/// aussitôt, et [`Ssh::joindre`] s'en passe alors.
const ENTREE_SANS_ATTENTE: (&str, &str) = (
    "c28fc6f98a2c44abbbd89d6a3037d0d9_POSIX_FD_STATE",
    "AAAAAAIDAwA=",
);

/// Ce qui se garde de la sortie d'erreur : la fin, où `ssh.exe` dit pourquoi il renonce.
const ERREURS_GARDEES: usize = 16 << 10;

/// Le temps laissé à un `ssh.exe` qui a fermé sa sortie pour finir et tout dire.
const ADIEUX: Duration = Duration::from_secs(1);

/// Celui de Windows, par son chemin entier : jamais un autre, que le PATH trouverait.
fn programme() -> Option<PathBuf> {
    Some(dossiers::systeme()?.join(r"OpenSSH\ssh.exe"))
}

/// De quoi joindre le SFTP de `alias`.
fn arguments(alias: &Alias) -> Vec<OsString> {
    avec_les_options(&["-s", "--", alias.texte(), "sftp"])
}

fn avec_les_options(suite: &[&str]) -> Vec<OsString> {
    let options = OPTIONS.iter().flat_map(|option| ["-o", option]);
    options
        .chain(suite.iter().copied())
        .map(OsString::from)
        .collect()
}

/// Comment `ssh.exe` lit ce qu'on lui envoie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entree {
    /// Vite : voir [`ENTREE_SANS_ATTENTE`].
    SansAttendre,
    /// Comme n'importe quel programme.
    Ordinaire,
}

/// `ssh.exe` a planté avec [`ENTREE_SANS_ATTENTE`], et pas sans : elle ne sert plus jusqu'à la fermeture de Récif.
static SANS_LA_VARIABLE: AtomicBool = AtomicBool::new(false);

/// Un `ssh.exe` qui tourne ; lâché, il est arrêté, et la connexion avec lui.
pub struct Ssh {
    enfant: Arc<Enfant>,
    plaintes: Ecoute,
    /// Vrai une fois [`Flux::cause`] demandée, s'il a [planté](a_plante).
    plante: Arc<AtomicBool>,
}

impl Ssh {
    /// Rend aussi le bout où l'on écrit, puis celui où l'on lit : chacun peut attendre.
    pub fn lancer(
        programme: &Path,
        arguments: &[OsString],
        entree: Entree,
    ) -> Result<(Self, File, File), Panne> {
        let variable = (entree == Entree::SansAttendre).then_some(ENTREE_SANS_ATTENTE);
        let lance = lancer_avec_erreurs(programme, arguments, variable);
        let (lance, erreurs) = lance.map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Panne::SshAbsent,
            _ => Panne::ConnexionEchouee,
        })?;
        let Lance {
            enfant,
            entree,
            sortie,
        } = lance;
        let plaintes = Ecoute::commencer(erreurs)?;
        let enfant = Arc::new(enfant);
        let ssh = Self {
            enfant,
            plaintes,
            plante: Arc::default(),
        };
        Ok((ssh, entree, sortie))
    }

    /// Ce que fait `ouvrir` d'une connexion à `alias`, par le `ssh.exe` de Windows.
    pub fn joindre<R>(
        alias: &Alias,
        ouvrir: impl Fn(Bouts) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        let programme = programme().ok_or(Panne::SshAbsent)?;
        Self::essayer(&programme, &arguments(alias), &SANS_LA_VARIABLE, ouvrir)
    }

    /// Un seul nouvel essai, et seulement si `ssh.exe` a planté avec la variable : un refus, une panne du réseau ou un silence ne s'essaient
    /// pas deux fois.
    fn essayer<R>(
        programme: &Path,
        arguments: &[OsString],
        sans_la_variable: &AtomicBool,
        ouvrir: impl Fn(Bouts) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        let essai = |entree| {
            let lance = Self::lancer(programme, arguments, entree)?;
            let plante = Arc::clone(&lance.0.plante);
            let rendu = ouvrir(Self::bouts(lance));
            Ok((rendu, plante.load(Ordering::Relaxed)))
        };
        if !sans_la_variable.load(Ordering::Relaxed) {
            let (rendu, plante) = essai(Entree::SansAttendre)?;
            if !plante {
                return rendu;
            }
        }
        let (rendu, plante) = essai(Entree::Ordinaire)?;
        // S'il plante aussi sans elle, elle n'y était pour rien.
        sans_la_variable.fetch_or(!plante, Ordering::Relaxed);
        rendu
    }

    fn bouts((ssh, entree, sortie): (Self, File, File)) -> Bouts {
        Bouts {
            flux: Box::new(ssh),
            entree: Box::new(entree),
            sortie: Box::new(sortie),
        }
    }
}

/// Pour les essais à la main ([`HoteDEssai`](crate::HoteDEssai)) : ces `reglages` remplacent `~/.ssh/config`, les options restent.
#[cfg(any(test, feature = "garde-essais"))]
impl Ssh {
    /// [`Self::joindre`] ; rend aussi de quoi arrêter ce `ssh.exe`-là, tant que la session le garde.
    pub fn joindre_d_apres(alias: &Alias, reglages: &Path) -> Result<(Bouts, Weak<Enfant>), Panne> {
        let programme = programme().ok_or(Panne::SshAbsent)?;
        let reglages = reglages.to_str().ok_or(Panne::Interne)?;
        let suite = ["-F", reglages, "-s", "--", alias.texte(), "sftp"];
        let lance = Self::lancer(&programme, &avec_les_options(&suite), Entree::SansAttendre)?;
        let enfant = Arc::downgrade(&lance.0.enfant);
        Ok((Self::bouts(lance), enfant))
    }

    /// Ce qu'écrit `commande`, menée chez `alias` ; `None` si elle a échoué.
    pub fn commander(alias: &Alias, reglages: &Path, commande: &str) -> Option<String> {
        let suite = ["-F", reglages.to_str()?, "--", alias.texte(), commande];
        Self::lire_tout(&avec_les_options(&suite))
    }

    /// Ce que `ssh -G` dit des réglages d'`alias`. Il ne joint personne.
    pub fn reglages(alias: &Alias) -> Option<String> {
        Self::lire_tout(&["-G", "--", alias.texte()].map(OsString::from))
    }

    fn lire_tout(arguments: &[OsString]) -> Option<String> {
        let (ssh, entree, mut sortie) =
            Self::lancer(&programme()?, arguments, Entree::Ordinaire).ok()?;
        drop(entree);
        let mut dit = String::new();
        sortie.read_to_string(&mut dit).ok()?;
        (ssh.enfant.code_de_fin(ADIEUX) == Some(0)).then(|| dit.trim_end().to_owned())
    }
}

impl Flux for Ssh {
    fn cause(&mut self) -> Panne {
        let code = self.enfant.code_de_fin(ADIEUX);
        let plaintes = self.plaintes.dites().0;
        (self.plante).store(a_plante(&plaintes, code), Ordering::Relaxed);
        cause(&plaintes, code)
    }
}

/// Vrai s'il est mort de lui-même avant d'avoir joint personne. Quand il renonce, quoi que ce soit l'arrête, il finit par 255.
fn a_plante(plaintes: &Plaintes, code: Option<u32>) -> bool {
    !plaintes.reconnu && code.is_some_and(|code| code != 255)
}

/// Le début de la ligne par laquelle `ssh.exe` dit que l'utilisateur est reconnu.
const RECONNU: &[u8] = b"Authenticated to ";

/// La sortie d'erreur de `ssh.exe`, suivie sur un fil à part, et lisible avant sa fin.
struct Ecoute {
    lues: Arc<Mutex<Plaintes>>,
    /// Se coupe à la fin du tube.
    fin: Receiver<()>,
}

impl Ecoute {
    fn commencer(erreurs: impl Read + Send + 'static) -> Result<Self, Panne> {
        let lues = Arc::<Mutex<Plaintes>>::default();
        let (ouverte, fin) = sync_channel(1);
        let siennes = lues.clone();
        thread::Builder::new()
            .name("recif-ssh-erreurs".into())
            .spawn(move || suivre(erreurs, &siennes, ouverte))
            .map_err(|_| Panne::Interne)?;
        Ok(Self { lues, fin })
    }

    /// Ce qui s'est dit, et si c'est tout. Un programme que `ssh.exe` a lancé (un rebond) peut tenir le tube après lui : passé
    /// [`ADIEUX`], ce qui est arrivé suffit.
    fn dites(&self) -> (Plaintes, bool) {
        let entieres = self.fin.recv_timeout(ADIEUX) == Err(RecvTimeoutError::Disconnected);
        let lues = self.lues.lock().unwrap_or_else(PoisonError::into_inner);
        (lues.clone(), entieres)
    }
}

/// Vide `erreurs` jusqu'au bout ; `_ouverte` se lâche ensuite.
fn suivre(mut erreurs: impl Read, lues: &Mutex<Plaintes>, _ouverte: SyncSender<()>) {
    let mut bloc = [0; 4096];
    while let Ok(nombre @ 1..) = erreurs.read(&mut bloc) {
        let mut lues = lues.lock().unwrap_or_else(PoisonError::into_inner);
        lues.ajouter(&bloc[..nombre]);
    }
}

/// Ce qu'a dit `ssh.exe` jusqu'ici.
#[derive(Clone, Default)]
struct Plaintes {
    /// Sa fin, [`ERREURS_GARDEES`] octets au plus ; rien d'avant [`RECONNU`], s'il y est passé.
    fin: Vec<u8>,
    /// [`RECONNU`] y est passé : la suite a pu être écrite par un programme du serveur.
    reconnu: bool,
}

impl Plaintes {
    fn ajouter(&mut self, octets: &[u8]) {
        // De quoi voir la ligne à cheval sur deux blocs.
        let debut = self.fin.len().saturating_sub(RECONNU.len());
        self.fin.extend_from_slice(octets);
        let mut places = self.fin[debut..].windows(RECONNU.len());
        if !self.reconnu
            && let Some(place) = places.position(|place| place == RECONNU)
        {
            self.reconnu = true;
            self.fin.drain(..debut + place);
        }
        let trop = self.fin.len().saturating_sub(ERREURS_GARDEES);
        self.fin.drain(..trop);
    }
}

/// Pourquoi `ssh.exe` a renoncé (R2206), si c'est certain ; sinon, la connexion a échoué, sans plus.
///
/// Une fois l'utilisateur reconnu, la même sortie est à un programme du serveur : un relais y met les phrases d'un autre
/// `ssh`, et peut finir par le même code. Rien ne s'en croit, sinon que le SFTP n'est pas venu.
///
/// Avant, le serveur peut encore afficher un message d'accueil : seule compte donc la dernière ligne, que `ssh.exe` écrit
/// en renonçant, par le code 255. Celles d'avant ne servent que pour une clé d'hôte refusée, quand le serveur n'a encore
/// rien pu afficher.
fn cause(plaintes: &Plaintes, code: Option<u32>) -> Panne {
    let erreurs = String::from_utf8_lossy(&plaintes.fin);
    let mut lignes = erreurs.lines().map(str::trim).filter(|l| !l.is_empty());
    let derniere = lignes.next_back().unwrap_or_default();
    let finit_par = |fins: &[&str]| fins.iter().any(|fin| derniere.ends_with(fin));
    if plaintes.reconnu {
        // 126 et 127 : le programme n'a pas pu se lancer.
        let absent = derniere.starts_with("subsystem request failed on channel ")
            || matches!(code, Some(126 | 127));
        return match absent {
            true => Panne::SansSftp,
            false => Panne::ConnexionEchouee,
        };
    }
    if code != Some(255) {
        return Panne::ConnexionEchouee;
    }
    if derniere == "Host key verification failed." {
        let change = "REMOTE HOST IDENTIFICATION HAS CHANGED";
        return if lignes.clone().any(|l| l.contains(change)) {
            Panne::CleChangee
        } else if lignes.any(|l| l.starts_with("No ") && l.contains(" host key is known for ")) {
            Panne::HoteInconnu
        } else {
            Panne::ConnexionEchouee
        };
    }
    let avant = lignes.next_back().unwrap_or_default();
    let trop_d_essais = derniere.starts_with("Disconnected from ")
        && avant.starts_with("Received disconnect from ")
        && avant.ends_with(": Too many authentication failures");
    if derniere.contains(": Permission denied (") && finit_par(&[")."]) || trop_d_essais {
        return Panne::Refuse;
    }
    let sans_reponse = [
        ": Connection timed out",
        ": No route to host",
        ": Network is unreachable",
        ": Host is down",
    ];
    if derniere.starts_with("ssh: Could not resolve hostname ")
        || derniere.starts_with("ssh: connect to host ") && finit_par(&sans_reponse)
    {
        return Panne::Injoignable;
    }
    Panne::ConnexionEchouee
}

#[cfg(test)]
mod tests;
