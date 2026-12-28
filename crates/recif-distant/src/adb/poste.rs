//! Le serveur adb de ce PC : le joindre, le démarrer s'il manque, et lui demander ses téléphones (R2208).
//!
//! Il peut être celui d'une autre appli, d'une autre version : Récif parle à celui qui est là, et ne l'arrête jamais.

use std::ffi::OsString;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, Joint, Liaison, Presentation, marque};
use recif_core::distant::{Panne, Serie};
use recif_core::signes::sans_tromper;
use recif_sys::dossiers;
use recif_sys::enfant::{Autonome, rompre};

use super::prise::{Cable, Prise, TOUR, sur_un_fil};
use crate::Appareil;

/// Le port de tout serveur adb qu'on n'a pas réglé autrement.
pub const PORT: u16 = 5037;

/// Sur ce PC, un serveur qui écoute accepte aussitôt. Windows, lui, met 2 s à dire que personne n'écoute.
const ACCUEIL: Duration = Duration::from_millis(300);

/// Le temps laissé à un serveur neuf pour écouter.
const DEMARRAGE: Duration = Duration::from_secs(10);

/// Sans rien recevoir pendant ce temps, le serveur ou le téléphone est muet.
const PATIENCE: Duration = Duration::from_secs(5);

/// Un téléphone qui écrit sur sa carte peut cesser de lire un moment : un envoi l'attend plus longtemps.
pub const ECRITURE: Duration = Duration::from_secs(30);

/// Combien de tours sans que rien ne change disent que les téléphones d'un serveur neuf sont tous là : 1,5 s.
const TOURS_CALMES: u32 = 30;

/// Le nom d'un téléphone qui n'en dit aucun.
const SANS_NOM: &str = "Téléphone";

/// Ce qui se lit au plus d'un téléphone qui se présente, en octets.
const PRESENTATION_MAX: usize = 300;

/// Où est le serveur adb ; un faux, dans les essais.
pub trait Poste: Send + Sync {
    /// Une connexion neuve ; `None` si personne n'écoute.
    fn joindre(&self) -> Result<Option<Cable>, Panne>;

    /// Démarre un serveur, s'il n'y en a toujours pas. Il survit à Récif.
    fn demarrer(&self, jeton: &Jeton) -> Result<(), Panne>;

    /// Récif vient de le démarrer, et n'a pas vu tous ses téléphones arriver : un arrêt a pu l'en empêcher.
    fn est_tout_neuf(&self) -> bool;

    /// Ses téléphones ont eu le temps d'arriver.
    fn a_ses_telephones(&self);

    /// Le plus long silence permis, pour chaque réponse.
    fn patience(&self) -> Duration;
}

/// Quand Récif a démarré le serveur de ce PC, tant que ses téléphones n'ont pas eu le temps d'arriver.
static DEMARRE: Mutex<Option<Instant>> = Mutex::new(None);

fn demarre() -> MutexGuard<'static, Option<Instant>> {
    DEMARRE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Celui de ce PC.
pub struct Local {
    pub adresse: SocketAddr,
    /// Où est `adb.exe`, qui ne sert qu'à démarrer un serveur.
    pub programme: fn() -> Option<PathBuf>,
    /// L'utilisateur a réglé `adb.exe` pour un autre serveur : celui d'ici ne se démarre pas.
    pub ailleurs: bool,
}

/// Vrai si ces variables d'environnement, que lit `adb.exe`, placent son serveur ailleurs qu'à [`PORT`] sur ce PC. La
/// première l'emporte sur les deux autres.
pub fn est_regle_ailleurs(variable: impl Fn(&str) -> Option<String>) -> bool {
    let dite = |nom| variable(nom).filter(|valeur| !valeur.is_empty());
    let est_ici = |machine: &str| ["localhost", "127.0.0.1"].contains(&machine);
    if let Some(prise) = dite("ADB_SERVER_SOCKET") {
        let prise = prise.strip_prefix("tcp:").unwrap_or_default();
        let (machine, port) = prise.rsplit_once(':').unwrap_or(("localhost", prise));
        return !est_ici(machine) || port.parse() != Ok(PORT);
    }
    dite("ANDROID_ADB_SERVER_PORT").is_some_and(|port| port.parse() != Ok(PORT))
        || dite("ANDROID_ADB_SERVER_ADDRESS").is_some_and(|machine| !est_ici(&machine))
}

impl Local {
    fn garder_des_essais(&self) {
        #[cfg(feature = "garde-essais")]
        assert_ne!(self.adresse.port(), PORT, "un essai a voulu joindre adb");
    }

    /// Vrai si un serveur y est déjà : ici même, il répond aussitôt.
    pub fn repond_deja(&self) -> bool {
        self.garder_des_essais();
        TcpStream::connect_timeout(&self.adresse, Duration::from_millis(200)).is_ok()
    }

    /// Attend que Windows dise pour de bon si quelqu'un écoute, et pas seulement que la réponse tarde.
    fn quelqu_un_ecoute(&self, jeton: &Jeton) -> Result<bool, Panne> {
        let adresse = self.adresse;
        let (dire, reponse) = channel();
        // Sur un fil à part : cette attente ne s'interrompt pas.
        sur_un_fil("recif-adb-cherche", move || {
            let _ = dire.send(TcpStream::connect(adresse).map(drop));
        })?;
        loop {
            if jeton.perime() {
                return Err(Panne::Arretee);
            }
            match reponse.recv_timeout(TOUR) {
                Ok(Ok(())) => return Ok(true),
                Ok(Err(e)) if personne(&e) => return Ok(false),
                Ok(Err(_)) => return Err(Panne::ConnexionEchouee),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Panne::Interne),
            }
        }
    }

    /// Lance le serveur lui-même (`server nodaemon`), et non `start-server` : celui-ci commence par parler au serveur en
    /// place, et arrête celui d'une autre version. Lui prend le port, ou renonce en une demi-seconde s'il est pris.
    pub fn lancer(&self) -> Result<Autonome, Panne> {
        let programme = (self.programme)().ok_or(Panne::SansSdk)?;
        let ici = dossiers::systeme().ok_or(Panne::Interne)?;
        // L'adresse entière : les variables d'environnement ne comptent plus.
        let prise = format!("tcp:localhost:{}", self.adresse.port());
        let arguments = ["-L", &prise, "server", "nodaemon"].map(OsString::from);
        Autonome::lancer(&programme, &arguments, &ici).map_err(|_| Panne::ConnexionEchouee)
    }
}

/// Ferme la connexion dans les deux sens, même tenue par les fils qui y lisent et y écrivent : ils finissent aussitôt.
struct Fermeture(TcpStream);

impl Drop for Fermeture {
    fn drop(&mut self) {
        rompre(&self.0);
    }
}

/// `delai` : le plus long temps qu'une écriture peut rester sans que l'autre bout lise.
pub fn cable(flux: TcpStream, delai: Duration) -> io::Result<Cable> {
    flux.set_nodelay(true)?;
    flux.set_write_timeout(Some(delai))?;
    Ok(Cable {
        vers: Box::new(flux.try_clone()?),
        de: Box::new(flux.try_clone()?),
        fermeture: Box::new(Fermeture(flux)),
    })
}

impl Poste for Local {
    fn joindre(&self) -> Result<Option<Cable>, Panne> {
        self.garder_des_essais();
        match TcpStream::connect_timeout(&self.adresse, ACCUEIL)
            .and_then(|flux| cable(flux, ECRITURE))
        {
            Ok(cable) => Ok(Some(cable)),
            Err(e) if personne(&e) || e.kind() == io::ErrorKind::TimedOut => Ok(None),
            Err(_) => Err(Panne::ConnexionEchouee),
        }
    }

    fn demarrer(&self, jeton: &Jeton) -> Result<(), Panne> {
        self.garder_des_essais();
        // Ailleurs, un serveur a peut-être déjà le téléphone : celui d'ici le lui disputerait.
        if self.ailleurs {
            return Err(Panne::ConnexionEchouee);
        }
        if self.quelqu_un_ecoute(jeton)? {
            return Ok(());
        }
        let adb = self.lancer()?;
        *demarre() = Some(Instant::now());
        let debut = Instant::now();
        while debut.elapsed() < DEMARRAGE {
            // Fini avant qu'on regarde : le port est à un autre, ou à personne.
            let fini = adb.code_de_fin(TOUR).is_some();
            if self.joindre()?.is_some() {
                return Ok(());
            }
            if fini {
                break;
            }
            if jeton.perime() {
                return Err(Panne::Arretee);
            }
        }
        Err(Panne::ConnexionEchouee)
    }

    fn est_tout_neuf(&self) -> bool {
        demarre().is_some_and(|debut| debut.elapsed() < DEMARRAGE)
    }

    fn a_ses_telephones(&self) {
        *demarre() = None;
    }

    fn patience(&self) -> Duration {
        PATIENCE
    }
}

fn personne(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::ConnectionRefused
}

/// Une prise neuve vers un serveur qui tourne.
pub(super) fn entrer(poste: &dyn Poste) -> Result<Prise, Panne> {
    // Il répondait à l'instant.
    let cable = poste.joindre()?.ok_or(Panne::Coupee)?;
    Prise::nouvelle(cable, poste.patience())
}

/// Demande un service ; s'il est refusé, rend la phrase du refus, dont l'appelant sait qui l'a dite.
pub fn appeler(
    prise: &mut Prise,
    service: impl AsRef<[u8]>,
    jeton: &Jeton,
) -> Result<Result<(), Vec<u8>>, Panne> {
    prise.envoyer(adb::service(service))?;
    match prise.fixe(jeton)? {
        marque::OUI => Ok(Ok(())),
        marque::NON => Ok(Err(lire_un_texte(prise, jeton)?)),
        _ => Err(Panne::ReponseIllisible),
    }
}

fn lire_un_texte(prise: &mut Prise, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
    let longueur = adb::longueur(prise.fixe(jeton)?).ok_or(Panne::ReponseIllisible)?;
    prise.octets(longueur, jeton)
}

/// Une question au serveur lui-même, et sa réponse.
pub(super) fn interroger(mut prise: Prise, service: &str, jeton: &Jeton) -> Result<String, Panne> {
    appeler(&mut prise, service, jeton)?.map_err(|phrase| adb::refus(&phrase))?;
    let texte = lire_un_texte(&mut prise, jeton)?;
    Ok(String::from_utf8_lossy(&texte).into_owned())
}

/// S'assure qu'un serveur adb écoute, quelle que soit sa version. Sans lui, `permis` dit s'il peut se démarrer ; il laisse
/// alors à `attendu`, ou à tous, le temps d'arriver.
pub fn eveiller(
    poste: &dyn Poste,
    permis: bool,
    attendu: Option<&Serie>,
    jeton: &Jeton,
) -> Result<(), Panne> {
    if jeton.perime() {
        return Err(Panne::Arretee);
    }
    if let Some(cable) = poste.joindre()? {
        let prise = Prise::nouvelle(cable, poste.patience())?;
        let version = interroger(prise, "host:version", jeton)?;
        // Un autre programme peut tenir ce port.
        if u32::from_str_radix(&version, 16).is_err() {
            return Err(Panne::ReponseIllisible);
        }
        if !poste.est_tout_neuf() {
            return Ok(());
        }
    } else if permis {
        poste.demarrer(jeton)?;
    } else {
        return Err(Panne::AucunAppareil);
    }
    let debut = Instant::now();
    let (mut avant, mut calmes) = (Vec::new(), 0);
    loop {
        let vus = joints(poste, jeton)?;
        let mut prets = vus.iter().filter(|joint| joint.panne.is_none());
        let pret = prets.any(|joint| attendu.is_none_or(|serie| *serie == joint.serie));
        calmes = if vus == avant { calmes + 1 } else { 0 };
        // Celui du câble est prêt avant celui du Wi-Fi : le premier venu n'est pas forcément seul.
        let tous_la = attendu.is_some() || calmes >= TOURS_CALMES;
        if pret && tous_la || debut.elapsed() >= poste.patience() {
            // Les siens peuvent suffire à qui n'en attend qu'un ; la liste entière, elle, s'attend encore.
            if attendu.is_none() {
                poste.a_ses_telephones();
            }
            return Ok(());
        }
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        avant = vus;
        thread::sleep(TOUR);
    }
}

fn joints(poste: &dyn Poste, jeton: &Jeton) -> Result<Vec<Joint>, Panne> {
    let texte = interroger(entrer(poste)?, "host:devices-l", jeton)?;
    Ok(adb::appareils(&texte))
}

/// Ce qu'un téléphone sait faire.
pub fn fonctions(poste: &dyn Poste, serie: &Serie, jeton: &Jeton) -> Result<String, Panne> {
    let service = format!("host-serial:{}:features", serie.texte());
    interroger(entrer(poste)?, &service, jeton)
}

/// Une prise dont le téléphone est au bout.
///
/// Avec une `fin`, elle se tait au plus tard à cet instant.
pub fn chez(
    poste: &dyn Poste,
    serie: &Serie,
    fin: Option<Instant>,
    jeton: &Jeton,
) -> Result<Prise, Panne> {
    aller_chez(entrer(poste)?.jusqu_a(fin), serie, jeton)
}

fn aller_chez(mut prise: Prise, serie: &Serie, jeton: &Jeton) -> Result<Prise, Panne> {
    let service = format!("host:transport:{}", serie.texte());
    appeler(&mut prise, service, jeton)?.map_err(|phrase| adb::refus(&phrase))?;
    Ok(prise)
}

/// Ce qu'il dit de lui, en un temps borné : il ne retient pas les autres.
fn se_presenter(poste: &dyn Poste, serie: &Serie, jeton: &Jeton) -> Result<Presentation, Panne> {
    let prise = entrer(poste)?.jusqu_a(Some(Instant::now() + poste.patience()));
    let mut prise = aller_chez(prise, serie, jeton)?;
    if appeler(&mut prise, adb::SE_PRESENTER, jeton)?.is_err() {
        return Ok(Presentation::default());
    }
    let mut dit = Vec::new();
    // La connexion se ferme quand la commande a fini.
    while dit.len() < PRESENTATION_MAX {
        match prise.prendre(PRESENTATION_MAX - dit.len(), jeton) {
            Ok(octets) => dit.extend_from_slice(octets),
            Err(Panne::Coupee) => break,
            Err(panne) => return Err(panne),
        }
    }
    Ok(adb::presentation(&dit))
}

/// `rendu`, ou rien s'il a échoué : seul un arrêt demandé arrête.
fn au_mieux<R: Default>(rendu: Result<R, Panne>) -> Result<R, Panne> {
    match rendu {
        Err(Panne::Arretee) => Err(Panne::Arretee),
        dit => Ok(dit.unwrap_or_default()),
    }
}

/// Un téléphone joint, et ce qui permet de ne pas le montrer deux fois.
struct Vu {
    joint: Joint,
    demarrage: Option<String>,
    liaison: Option<Liaison>,
    nom: String,
}

/// Le même téléphone, par le câble et en Wi-Fi, ne se garde qu'une fois : par le câble, s'il se sait.
fn sans_doublon(vus: Vec<Vu>) -> Vec<Vu> {
    let mut gardes: Vec<Vu> = Vec::new();
    for vu in vus {
        let meme = |garde: &&mut Vu| garde.demarrage.is_some() && garde.demarrage == vu.demarrage;
        match gardes.iter_mut().find(meme) {
            None => gardes.push(vu),
            Some(garde) if vu.liaison == Some(Liaison::Cable) => *garde = vu,
            Some(_) => {}
        }
    }
    gardes
}

/// Ce qui distingue `vu` d'un autre du même nom, joint autrement.
fn precision(vu: &Vu, vus: &[Vu]) -> &'static str {
    let liaison = vu.liaison;
    let homonyme =
        |autre: &Vu| autre.nom == vu.nom && autre.liaison.is_some() && autre.liaison != liaison;
    match liaison {
        Some(Liaison::Cable) if vus.iter().any(homonyme) => " (câble)",
        Some(Liaison::Reseau) if vus.iter().any(homonyme) => " (Wi-Fi)",
        _ => "",
    }
}

/// Les téléphones joints, prêts ou non, chacun avec le nom à montrer.
pub fn telephones(
    poste: &dyn Poste,
    sur_un_geste: bool,
    jeton: &Jeton,
) -> Result<Vec<Appareil>, Panne> {
    eveiller(poste, sur_un_geste, None, jeton)?;
    let joints = joints(poste, jeton)?;
    let liaisons = match joints.len() {
        0 | 1 => Vec::new(),
        // Un serveur plus ancien ne connaît pas ce service.
        _ => {
            let service = "host:track-devices-proto-text";
            let dites = entrer(poste).and_then(|prise| interroger(prise, service, jeton));
            adb::liaisons(&au_mieux(dites)?)
        }
    };
    let mut vus = Vec::new();
    for joint in joints {
        let dit = match joint.panne {
            // Son nom manqué, il reste son modèle : le téléphone, lui, est bien là.
            None => au_mieux(se_presenter(poste, &joint.serie, jeton))?,
            Some(_) => Presentation::default(),
        };
        let nom = dit.nom.or_else(|| joint.modele.clone());
        let nom = nom.unwrap_or_else(|| SANS_NOM.into());
        let siennes = |(numero, _): &&(u64, Liaison)| Some(*numero) == joint.transport;
        vus.push(Vu {
            liaison: liaisons.iter().find(siennes).map(|(_, liaison)| *liaison),
            demarrage: dit.demarrage,
            nom: sans_tromper(nom).into_owned(),
            joint,
        });
    }
    let vus = sans_doublon(vus);
    let appareils = vus.iter().map(|vu| Appareil {
        serie: vu.joint.serie.clone(),
        nom: format!("{}{}", vu.nom, precision(vu, &vus)),
        panne: vu.joint.panne,
    });
    match vus.is_empty() {
        true => Err(Panne::AucunAppareil),
        false => Ok(appareils.collect()),
    }
}
