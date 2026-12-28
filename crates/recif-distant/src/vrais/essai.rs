//! L'annuaire d'un essai à la main : le seul hôte que l'utilisateur a nommé, et aucun autre. Ce que Récif garde pour lui, le carnet
//! des provisoires et une copie des réglages de `ssh`, est dans le dossier temporaire de l'essai : ni `%APPDATA%\Recif`, ni `.ssh`
//! ne changent. La garde des autres essais ([`Vrais`](super::Vrais)) ne s'en trouve pas levée.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::adb::service;
use recif_core::distant::docker::{ActionDocker, Constat, PanneDocker, Parc, Reglages};
use recif_core::distant::{Alias, Hote, Panne, Serie};
use recif_sys::enfant::Enfant;

use crate::adb::{self, Cable, Poste, SessionAdb, cable};
use crate::carnet::{Carnet, Suivi};
use crate::docker::Docker;
use crate::sftp::{PATIENCE, SessionSftp};
use crate::ssh::Ssh;
use crate::{Annuaire, Appareil, Lointain, Serveur};

/// La variable d'environnement qui nomme, dans `~/.ssh/config`, le serveur où aucun essai ne va, sous aucun de ses noms.
/// Sans elle, aucun essai ne part chez un serveur : rien ne dirait que ce n'est pas celui-là.
const INTERDIT: &str = "RECIF_ESSAI_INTERDIT";

/// Ce que la copie des réglages reprend de `ssh -G`. Le reste (rebonds, redirections, commandes) n'y a rien à faire.
const REPRIS: [&str; 13] = [
    "hostname",
    "port",
    "user",
    "identityfile",
    "certificatefile",
    "identitiesonly",
    "identityagent",
    "addressfamily",
    "hostkeyalias",
    "hostkeyalgorithms",
    "pubkeyacceptedalgorithms",
    "userknownhostsfile",
    "globalknownhostsfile",
];

pub struct HoteDEssai {
    hote: Hote,
    carnet: Arc<Carnet>,
    /// La copie des réglages, chez un serveur.
    reglages: PathBuf,
    /// Chaque `ssh.exe` lancé ici, tant qu'il vit.
    lances: Mutex<Vec<Weak<Enfant>>>,
}

impl HoteDEssai {
    fn nouveau(hote: Hote, dossier: &Path) -> Self {
        Self {
            hote,
            carnet: Arc::new(Carnet::nouveau(dossier.join("ailleurs.json"))),
            reglages: dossier.join("config"),
            lances: Mutex::default(),
        }
    }

    /// Le serveur `alias` de `~/.ssh/config`, s'il est permis. Ne le joint pas. `dossier` : celui de l'essai, vide.
    pub fn serveur(alias: &str, dossier: &Path) -> Result<Self, String> {
        let alias = Alias::new(alias).ok_or("ce n'est pas un alias")?;
        let interdit = interdit(env::var(INTERDIT).ok())?;
        let reglages = permis(alias.texte(), &interdit, &Ssh::reglages, &adresses)?;
        let essai = Self::nouveau(Hote::Serveur(alias), dossier);
        fs::write(&essai.reglages, reglages).map_err(|e| e.to_string())?;
        Ok(essai)
    }

    /// Le téléphone de ce numéro, tel que le dit `adb devices`, par le serveur adb qui tourne déjà.
    pub fn telephone(numero: &str, dossier: &Path) -> Result<Self, String> {
        let joints = adb::telephones(&PosteDEssai, false, &Jeton::new(Arc::default(), 0));
        let joints = joints.map_err(|panne| panne.phrase())?;
        let serie = choisir(joints, numero)?;
        Ok(Self::nouveau(Hote::Telephone(serie), dossier))
    }

    pub fn hote(&self) -> &Hote {
        &self.hote
    }

    /// Mène `commande` chez le serveur, par le même `ssh.exe` que Récif et les mêmes réglages ; `None` si elle a échoué.
    pub fn commander(&self, commande: &str) -> Option<String> {
        let Hote::Serveur(alias) = &self.hote else {
            return None;
        };
        Ssh::commander(alias, &self.reglages, commande)
    }

    /// Combien d'octets sont libres dans ce dossier d'un téléphone, que son annuaire ne dit pas.
    pub fn place_du_telephone(&self, dossier: &str) -> Option<u64> {
        let Hote::Telephone(serie) = &self.hote else {
            return None;
        };
        place_libre(&demander(serie, &format!("exec:df -k {dossier}")).ok()?)
    }

    /// Arrête les `ssh.exe` que cet annuaire a lancés, par leur poignée, et rend combien vivaient encore.
    pub fn couper(&self) -> usize {
        let lances = self.lances.lock().unwrap_or_else(PoisonError::into_inner);
        let vivants = lances.iter().filter_map(Weak::upgrade);
        let vivants = vivants.filter(|enfant| !enfant.fini());
        vivants.map(|enfant| enfant.tuer()).count()
    }
}

impl Annuaire for HoteDEssai {
    fn serveurs(&self) -> Vec<Serveur> {
        Vec::new()
    }

    fn sait_joindre_un_telephone(&self) -> bool {
        matches!(self.hote, Hote::Telephone(_))
    }

    fn telephones(&self, _: bool, _: &Jeton) -> Result<Vec<Appareil>, Panne> {
        Err(Panne::AucunAppareil)
    }

    /// # Panics
    /// Chez un autre que le sien.
    fn ouvrir(&self, hote: &Hote, jeton: &Jeton) -> Result<Box<dyn Lointain>, Panne> {
        assert!(*hote == self.hote, "un essai a voulu joindre un autre hôte");
        let suivi = Suivi::nouveau(Arc::clone(&self.carnet), hote.clone());
        match hote {
            Hote::Serveur(alias) => {
                let (bouts, lance) = Ssh::joindre_d_apres(alias, &self.reglages)?;
                let mut lances = self.lances.lock().unwrap_or_else(PoisonError::into_inner);
                lances.retain(|enfant| enfant.strong_count() > 0);
                lances.push(lance);
                drop(lances);
                let mut session = SessionSftp::ouvrir(bouts, PATIENCE, jeton)?;
                session.noter_dans(suivi);
                Ok(Box::new(session))
            }
            Hote::Telephone(serie) => {
                let mut session = SessionAdb::ouvrir(Arc::new(PosteDEssai), serie, jeton)?;
                session.noter_dans(suivi);
                Ok(Box::new(session))
            }
            Hote::Multimedia(_) => Err(Panne::NonPrisEnCharge),
        }
    }

    fn docker(&self) -> &dyn Docker {
        self
    }
}

/// Un essai de fichiers ne touche à aucun conteneur : rien n'est joint.
impl Docker for HoteDEssai {
    fn parc(&self, _: &Alias, _: &Jeton) -> Result<Parc, PanneDocker> {
        Err(PanneDocker::Lieu(Panne::NonPrisEnCharge))
    }

    fn parc_et_reglages(&self, _: &Alias, _: &Jeton) -> Result<(Parc, Reglages), PanneDocker> {
        Err(PanneDocker::Lieu(Panne::NonPrisEnCharge))
    }

    fn reessayer(&self, _: &Alias) {}

    fn agir(&self, _: &Alias, _: &ActionDocker, _: &Jeton) -> Result<Constat, PanneDocker> {
        Err(PanneDocker::Lieu(Panne::NonPrisEnCharge))
    }
}

/// Le serveur que nomme [`INTERDIT`].
fn interdit(variable: Option<String>) -> Result<String, String> {
    let nomme = variable.as_deref().and_then(Alias::new);
    let nomme = nomme.map(|alias| alias.texte().to_owned());
    nomme.ok_or_else(|| format!("{INTERDIT} ne nomme pas le serveur où aucun essai ne va"))
}

/// Les réglages à écrire pour `alias`, ou pourquoi aucun essai n'y va. `lire` rend ce que dit `ssh -G`, `adresses` ce que vaut un nom
/// de machine : aucun des deux ne joint l'hôte.
fn permis(
    alias: &str,
    interdit: &str,
    lire: &dyn Fn(&Alias) -> Option<String>,
    adresses: &dyn Fn(&str) -> Vec<IpAddr>,
) -> Result<String, String> {
    let refus = || format!("aucun essai ne va chez {interdit}, sous aucun nom");
    if alias.eq_ignore_ascii_case(interdit) {
        return Err(refus());
    }
    let reglages = |alias: &str| Alias::new(alias).and_then(|alias| lire(&alias));
    let siens = reglages(alias).ok_or("`ssh -G` ne dit rien de cet alias")?;
    for detour in ["proxyjump", "proxycommand"] {
        if valeur(&siens, detour).is_some_and(|par| !par.eq_ignore_ascii_case("none")) {
            return Err(
                "cet alias passe par une autre machine : rien ne dit où il mène".to_owned(),
            );
        }
    }
    let machine = valeur(&siens, "hostname").ok_or("`ssh -G` ne dit pas son adresse")?;
    let la = adresses(machine);
    if la.is_empty() || la.iter().any(IpAddr::is_loopback) {
        return Err("son adresse ne dit pas où il mène".to_owned());
    }
    let a_eviter = reglages(interdit);
    let a_eviter = (a_eviter.as_deref()).and_then(|texte| valeur(texte, "hostname"));
    let a_eviter = a_eviter.map(adresses).unwrap_or_default();
    if a_eviter.is_empty() {
        return Err(format!(
            "l'adresse de {interdit} ne se sait pas : rien ne dit que ce n'est pas lui"
        ));
    }
    if la.iter().any(|adresse| a_eviter.contains(adresse)) {
        return Err(refus());
    }
    let repris = siens.lines().filter(|ligne| {
        let cle = ligne.split_whitespace().next().unwrap_or_default();
        REPRIS.contains(&cle)
    });
    Ok(repris.map(|ligne| format!("{ligne}\n")).collect())
}

/// La première valeur de `cle` dans ce que dit `ssh -G`.
fn valeur<'a>(reglages: &'a str, cle: &str) -> Option<&'a str> {
    let mut lignes = reglages.lines().filter_map(|ligne| ligne.split_once(' '));
    lignes
        .find(|(la, _)| *la == cle)
        .map(|(_, valeur)| valeur.trim())
}

fn adresses(machine: &str) -> Vec<IpAddr> {
    let trouvees = (machine, 22).to_socket_addrs();
    let trouvees = trouvees.into_iter().flatten();
    trouvees
        .map(|adresse| adresse.ip().to_canonical())
        .collect()
}

/// Celui que l'on a nommé, et aucun autre à sa place ; l'erreur ne dit pas son numéro.
pub(super) fn choisir(appareils: Vec<Appareil>, voulu: &str) -> Result<Serie, &'static str> {
    let mut nommes = appareils.into_iter().filter(|a| a.serie.texte() == voulu);
    match (nommes.next(), nommes.next()) {
        (Some(seul), None) if seul.panne.is_none() => Ok(seul.serie),
        (Some(_), None) => Err("ce téléphone n'est pas prêt"),
        (Some(_), Some(_)) => Err("plusieurs téléphones portent ce numéro"),
        (None, _) => Err("aucun téléphone joint ne porte ce numéro"),
    }
}

/// Le serveur adb de ce PC, tel qu'il tourne : un essai n'en démarre jamais.
struct PosteDEssai;

const ICI: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), adb::PORT);
const ACCUEIL: Duration = Duration::from_millis(300);
const SILENCE: Duration = Duration::from_secs(5);
const ECRITURE: Duration = Duration::from_secs(30);

impl Poste for PosteDEssai {
    fn joindre(&self) -> Result<Option<Cable>, Panne> {
        let Ok(flux) = TcpStream::connect_timeout(&ICI, ACCUEIL) else {
            return Ok(None);
        };
        cable(flux, ECRITURE)
            .map(Some)
            .map_err(|_| Panne::ConnexionEchouee)
    }

    fn demarrer(&self, _: &Jeton) -> Result<(), Panne> {
        Err(Panne::AucunAppareil)
    }

    fn est_tout_neuf(&self) -> bool {
        false
    }

    fn a_ses_telephones(&self) {}

    fn patience(&self) -> Duration {
        SILENCE
    }
}

/// Ce que ce téléphone répond à un service qui se ferme de lui-même.
fn demander(serie: &Serie, quoi: &str) -> io::Result<String> {
    let mut flux = TcpStream::connect_timeout(&ICI, ACCUEIL)?;
    flux.set_read_timeout(Some(SILENCE))?;
    for demande in [&format!("host:transport:{}", serie.texte()), quoi] {
        flux.write_all(&service(demande))?;
        let mut marque = [0; 4];
        flux.read_exact(&mut marque)?;
        if marque != *b"OKAY" {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
    }
    let mut dit = String::new();
    flux.take(4096).read_to_string(&mut dit)?;
    Ok(dit)
}

/// Les octets libres que dit `df -k` d'un seul dossier.
fn place_libre(dit: &str) -> Option<u64> {
    let [titres, volume] = dit.lines().collect::<Vec<_>>()[..] else {
        return None;
    };
    let rang = titres
        .split_whitespace()
        .position(|titre| titre == "Available")?;
    let blocs: u64 = volume.split_whitespace().nth(rang)?.parse().ok()?;
    blocs.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALPHA: &str = "host alpha\nuser essai\nhostname 192.0.2.7\nport 22\nidentityfile ~/.ssh/cle\n\
                         localforward 8080 [127.0.0.1]:80\npermitlocalcommand no\n";

    /// Celui que nomme la variable d'environnement.
    const PIEGE: &str = "piege";

    /// Ce que dirait `ssh -G` de chaque alias ; un nom de machine vaut les adresses qu'il porte, séparées par « + ».
    fn juger(alias: &str, dits: &[(&str, &str)]) -> Result<String, String> {
        let lire = |alias: &Alias| {
            let dit = dits.iter().find(|(nom, _)| *nom == alias.texte());
            dit.map(|(_, texte)| (*texte).to_owned())
        };
        let adresses = |machine: &str| machine.split('+').filter_map(|a| a.parse().ok()).collect();
        permis(alias, PIEGE, &lire, &adresses)
    }

    #[test]
    fn un_alias_permis_garde_ses_seuls_reglages_de_connexion() {
        let dits = [("alpha", ALPHA), (PIEGE, "hostname 192.0.2.66\n")];
        let attendu = "user essai\nhostname 192.0.2.7\nport 22\nidentityfile ~/.ssh/cle\n";
        assert_eq!(juger("alpha", &dits).unwrap(), attendu);
    }

    #[test]
    fn sans_serveur_interdit_aucun_essai_ne_part() {
        for absent in [None, Some(String::new()), Some("deux mots".to_owned())] {
            let refus = interdit(absent).unwrap_err();
            assert!(refus.contains(INTERDIT), "{refus}");
        }
        assert_eq!(interdit(Some(PIEGE.to_owned())).unwrap(), PIEGE);
    }

    /// Sous son nom, sous un autre, par un détour, ou dès que rien ne dit que ce n'est pas lui.
    #[test]
    fn l_hote_interdit_se_refuse_sous_tous_ses_noms() {
        let la = "hostname 192.0.2.66\n";
        let refuses: &[(&str, &[(&str, &str)])] = &[
            ("piege", &[("piege", ALPHA)]),
            ("PIEGE", &[("PIEGE", ALPHA), ("piege", la)]),
            ("autre", &[("autre", la), ("piege", la)]),
            (
                "autre",
                &[("autre", "hostname 192.0.2.66\nport 2222\n"), ("piege", la)],
            ),
            (
                "autre",
                &[("autre", "hostname 192.0.2.7+192.0.2.66\n"), ("piege", la)],
            ),
            (
                "autre",
                &[
                    ("autre", "hostname 192.0.2.7\nproxyjump x\n"),
                    ("piege", la),
                ],
            ),
            (
                "autre",
                &[
                    ("autre", "hostname 192.0.2.7\nproxycommand x\n"),
                    ("piege", la),
                ],
            ),
            // Un tunnel de ce PC mène n'importe où.
            (
                "autre",
                &[("autre", "hostname 127.0.0.1\nport 2222\n"), ("piege", la)],
            ),
            ("alpha", &[("alpha", ALPHA)]),
            ("alpha", &[("alpha", ALPHA), ("piege", "hostname piege\n")]),
            ("alpha", &[("alpha", "hostname inconnue\n"), ("piege", la)]),
            ("alpha", &[("alpha", "port 22\n"), ("piege", la)]),
            ("alpha", &[("piege", la)]),
        ];
        for (alias, dits) in refuses {
            assert!(juger(alias, dits).is_err(), "{alias} {dits:?}");
        }
    }

    #[test]
    fn un_essai_ne_joint_que_le_sien() {
        let dossier = tempfile::tempdir().unwrap();
        let hote = |alias| Hote::Serveur(Alias::new(alias).unwrap());
        let essai = HoteDEssai::nouveau(hote("alpha"), dossier.path());
        let jeton = Jeton::new(Arc::default(), 0);
        let autre = std::panic::AssertUnwindSafe(|| essai.ouvrir(&hote("beta"), &jeton).err());
        assert!(std::panic::catch_unwind(autre).is_err());
        assert_eq!(essai.couper(), 0);
        assert!(essai.serveurs().is_empty() && essai.telephones(true, &jeton).is_err());
    }

    #[test]
    fn la_place_d_un_telephone_se_lit() {
        let dit = "Filesystem     1K-blocks     Used Available Use% Mounted on\n\
                   /dev/fuse       1000000   400000    600000  40% /storage/emulated\n";
        assert_eq!(place_libre(dit), Some(600_000 * 1024));
        for autre in ["", "df: /sdcard: Permission denied\n", "a b\nc d\n"] {
            assert_eq!(place_libre(autre), None, "{autre}");
        }
    }
}
