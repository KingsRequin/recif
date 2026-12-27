//! Ce que la porte fait hors d'elle : parler à Récif, ouvrir un programme, montrer une boîte. Un essai en a un faux.
//! Chaque question posée au disque, au shell ou à Récif a un délai : aucune ne retient l'ouverture d'un dossier.

#[cfg(test)]
pub mod faux;
mod inscription;
mod marques;
mod shell;
mod vue;

use std::cell::RefCell;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use recif_core::assistants::{Assistant, Permissions};
use recif_lien::reglages::{self, Reglages};
use recif_sys::instance::{self, Choix, Demande, DepuisWindows, Quoi, Reponse};
use recif_sys::signal::{Signal, horloge};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_SETFOREGROUND, MessageBoxW};
use windows::core::{HSTRING, Owned, w};

use self::inscription::FenetresDuShell;
use self::marques::Marques;
use crate::lien;
use crate::passage::{Marque, Passage, Retour, empreinte};

/// L'instance installée, la seule que Windows ouvre.
const INSTANCE: &str = "recif";

/// Ce qu'un chemin désigne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Dossier,
    Fichier,
    Absent,
    /// Le disque n'a pas répondu à temps.
    Muet,
}

/// Un objet du shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolu {
    /// Son nom entier.
    pub nom: OsString,
    /// S'il est sur un disque.
    pub chemin: Option<PathBuf>,
    /// Il contient des éléments. Un programme ou un réglage, sinon : l'ouvrir le lancerait.
    pub dossier: bool,
}

/// Pourquoi le shell ne dit rien d'un objet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
    /// Il ne le connaît pas.
    Inconnu,
    /// Il n'a pas répondu à temps.
    Muet,
}

/// Comment une porte apprend qu'un objet a déjà été rendu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suivi {
    /// Une variable d'environnement, dont héritent les programmes que le moyen lance : trouvée, elle prouve le retour.
    Herite,
    /// Un fichier de plus : le programme lancé passe l'objet à un autre, qui n'hérite de rien.
    Fichier,
}

/// Ce qu'a donné une demande à Récif.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Montre,
    /// Rien n'est montré à temps ; la demande, lue plus tard, ne fera rien.
    Muette,
    Absente,
    Incomprise,
}

pub trait Monde {
    fn est_un_dossier(&self, chemin: &Path) -> bool;
    fn genre(&self, chemin: &Path) -> Genre;
    fn resoudre(&self, objet: &OsStr) -> Result<Resolu, Silence>;
    /// Demande à l'instance qui tourne, et attend qu'elle montre.
    fn demander(&self, quoi: &Quoi, patience: Duration) -> Issue;
    /// De même, à celle qui vient d'être lancée et n'est peut-être pas encore née.
    fn demander_au_neuf(&self, quoi: &Quoi, patience: Duration) -> Issue;
    /// L'élément qu'une autre appli choisit dans ce dossier, qui vient de se montrer : le nom arrive après, ou jamais.
    /// Vide, il est illisible.
    fn attendre_un_choix(&self, dossier: &Path) -> Option<OsString>;
    /// Dit à Récif de choisir cet élément dans ce dossier. Faux s'il ne s'y montre plus, ou si Récif ne répond pas.
    fn choisir(&self, dossier: &Path, nom: &OsStr) -> bool;
    fn installation_en_cours(&self) -> bool;
    /// `recif.exe`, s'il est encore là où l'installation l'a mis.
    fn recif(&self) -> Option<PathBuf>;
    /// Sur ce dossier, ou en fond. En fond, il ne naît ni en administrateur, ni dans le groupe de processus de l'appli
    /// qui ouvre le dossier : il vivrait et mourrait avec elle.
    fn lancer_recif(&self, recif: &Path, dossier: Option<&Path>) -> io::Result<()>;
    /// Éteint « Ouvrir les dossiers de Windows dans Récif ».
    fn rendre_les_cles(&self) -> io::Result<()>;
    /// Cet objet a été rendu à l'Explorateur il y a peu, et le revoici.
    fn retour(&self, objet: Option<&OsStr>) -> Option<Retour>;
    fn marquer(&self, objet: Option<&OsStr>, passage: Passage, suivi: Suivi) -> io::Result<()>;
    /// L'Explorateur sur cet objet, ou sur « Ce PC », par la clé de la machine, que la nôtre ne cache pas. En erreur
    /// `TimedOut`, il peut encore s'ouvrir.
    fn par_la_cle_de_la_machine(&self, objet: Option<&OsStr>) -> io::Result<()>;
    /// La suite de ce `TimedOut` : elle se perdrait avec la porte. `TimedOut` encore, Windows ne répondra plus.
    fn attendre_la_cle_de_la_machine(&self) -> io::Result<()>;
    /// `explorer.exe` sur cet objet, ou là où il s'ouvre d'ordinaire.
    fn ouvrir_l_explorateur(&self, objet: Option<&OsStr>) -> io::Result<()>;
    /// Ce que la page de réglages dit des permissions d'un assistant.
    fn permissions(&self) -> io::Result<Permissions>;
    fn ouvrir_l_assistant(
        &self,
        assistant: Assistant,
        permissions: Permissions,
        dossier: &Path,
    ) -> io::Result<()>;
    /// Le script de secours, là où l'installation l'a copié.
    fn secours(&self) -> PathBuf;
    /// Une boîte courte, qui attend d'être fermée, [`BOITE`] au plus ; rien si une autre porte en montre déjà une.
    fn dire(&self, texte: &str);
}

/// Le vrai ; `dossier` est celui où vit la porte.
pub struct MondeDeWindows {
    dossier: PathBuf,
    /// La marque de la porte dont celle-ci descend.
    heritee: Option<String>,
    /// L'ouverture que Windows n'a pas encore finie.
    ouverture: RefCell<Option<Receiver<io::Result<()>>>>,
}

/// « <empreinte de l'objet> <marque> ».
const RENDU: &str = "RECIF_PORTE_RENDU";

/// Le temps laissé au disque et au shell.
const REPONSE: Duration = Duration::from_secs(1);
/// Le temps laissé à Windows pour ouvrir l'Explorateur : au-delà, une boîte le dit.
const OUVERTURE: Duration = Duration::from_secs(30);
/// Le temps qu'il a encore, une fois la boîte fermée.
const DERNIERE_CHANCE: Duration = Duration::from_secs(5 * 60);
/// Au-delà, une boîte oubliée se ferme : elle tait celles des autres portes. Assez pour taper le secours.
const BOITE: Duration = Duration::from_secs(5 * 60);

impl MondeDeWindows {
    pub fn ici() -> Self {
        let exe = env::current_exe().unwrap_or_default();
        Self::dans(exe.parent().unwrap_or(&exe), env::var(RENDU).ok())
    }

    fn dans(dossier: &Path, heritee: Option<String>) -> Self {
        Self {
            dossier: dossier.to_owned(),
            heritee,
            ouverture: RefCell::default(),
        }
    }

    /// La marque de cet objet, que porte l'environnement de ce processus.
    fn heritee(&self, objet: Option<&OsStr>) -> Option<Marque> {
        let (sienne, marque) = self.heritee.as_ref()?.split_once(' ')?;
        (sienne == empreinte(objet)).then(|| Marque::lire(marque))?
    }

    /// Ce que donne l'ouverture en cours, si elle finit avant `delai`.
    fn suivre_l_ouverture(&self, delai: Duration) -> io::Result<()> {
        let ouverture = self.ouverture.borrow();
        let recu = ouverture.as_ref().map(|o| o.recv_timeout(delai));
        match recu {
            Some(Ok(issue)) => issue,
            Some(Err(RecvTimeoutError::Timeout)) => Err(io::ErrorKind::TimedOut.into()),
            Some(Err(RecvTimeoutError::Disconnected)) | None => {
                Err(io::Error::other("l'ouverture a échoué"))
            }
        }
    }

    fn marques(&self) -> Marques<'_> {
        Marques(&self.dossier)
    }

    fn demander_avant(&self, quoi: &Quoi, patience: Duration, au_neuf: bool) -> Issue {
        garde_des_essais();
        let fin = Instant::now() + patience;
        let reste = || fin.saturating_duration_since(Instant::now());
        let Ok(signal) = Signal::nouveau() else {
            return Issue::Muette;
        };
        let demande = DepuisWindows::nouvelle(quoi.clone(), signal.nom(), patience);
        let demande = Demande::DepuisWindows(demande);
        loop {
            return match instance::demander(INSTANCE, &demande, reste()) {
                Ok(Reponse::Acceptee) if signal.attendre(reste()) => Issue::Montre,
                Ok(Reponse::Absente) if au_neuf && !reste().is_zero() => {
                    thread::sleep(Duration::from_millis(25));
                    continue;
                }
                Ok(Reponse::Absente) => Issue::Absente,
                Ok(Reponse::Incomprise) => Issue::Incomprise,
                Ok(Reponse::Acceptee | Reponse::Muette) | Err(_) => Issue::Muette,
            };
        }
    }
}

impl Monde for MondeDeWindows {
    fn est_un_dossier(&self, chemin: &Path) -> bool {
        chemin.is_dir()
    }

    fn genre(&self, chemin: &Path) -> Genre {
        let chemin = chemin.to_owned();
        let lu = avant(REPONSE, move || match fs::metadata(chemin) {
            Ok(lu) if lu.is_dir() => Genre::Dossier,
            Ok(_) => Genre::Fichier,
            Err(_) => Genre::Absent,
        });
        lu.unwrap_or(Genre::Muet)
    }

    fn resoudre(&self, objet: &OsStr) -> Result<Resolu, Silence> {
        let objet = objet.to_owned();
        let resolu = avant(REPONSE, move || shell::resoudre(&objet));
        resolu.ok_or(Silence::Muet)?.ok_or(Silence::Inconnu)
    }

    fn demander(&self, quoi: &Quoi, patience: Duration) -> Issue {
        self.demander_avant(quoi, patience, false)
    }

    fn demander_au_neuf(&self, quoi: &Quoi, patience: Duration) -> Issue {
        self.demander_avant(quoi, patience, true)
    }

    fn attendre_un_choix(&self, dossier: &Path) -> Option<OsString> {
        garde_des_essais();
        let dossier = dossier.to_owned();
        // Un Explorateur figé retiendrait l'inscription : la porte finit quand même.
        let recu = avant(inscription::DUREE + REPONSE, move || {
            inscription::attendre(FenetresDuShell::ouvrir, &dossier, inscription::DUREE)
        });
        recu?.ok()?
    }

    fn choisir(&self, dossier: &Path, nom: &OsStr) -> bool {
        garde_des_essais();
        let fin = Instant::now() + REPONSE;
        let Some((choix, verdict)) = Choix::nouveau(dossier, nom, REPONSE) else {
            return false;
        };
        let recue = instance::demander(INSTANCE, &Demande::Choisir(choix), REPONSE);
        let reste = fin.saturating_duration_since(Instant::now());
        matches!(recue, Ok(Reponse::Acceptee)) && verdict.attendre(reste) == Some(true)
    }

    fn installation_en_cours(&self) -> bool {
        self.marques().installation_en_cours()
    }

    fn recif(&self) -> Option<PathBuf> {
        let ecrit = fs::read_to_string(self.dossier.join("chemin-recif.txt")).ok()?;
        let recif = PathBuf::from(ecrit.trim());
        (recif.is_absolute() && recif.is_file()).then_some(recif)
    }

    fn lancer_recif(&self, recif: &Path, dossier: Option<&Path>) -> io::Result<()> {
        garde_des_essais();
        const FOND: &str = "--fond";
        if let Some(dossier) = dossier {
            return recif_sys::ouvrir::lancer_recif(recif, dossier.as_os_str());
        }
        let sien = recif.to_owned();
        match avant(REPONSE, move || shell::lancer_par_le_bureau(&sien, FOND)) {
            Some(Ok(())) => Ok(()),
            // Administrateur, il le resterait, et plus aucune appli ordinaire ne lui parlerait.
            _ if recif_sys::systeme::est_administrateur() => {
                Err(io::ErrorKind::PermissionDenied.into())
            }
            // Le Bureau ne répond pas. Lancé deux fois, le second laisse la place au premier.
            _ => recif_sys::ouvrir::lancer_recif(recif, FOND.as_ref()),
        }
    }

    fn rendre_les_cles(&self) -> io::Result<()> {
        garde_des_essais();
        lien::rendre_les_cles(&self.dossier)
    }

    fn retour(&self, objet: Option<&OsStr>) -> Option<Retour> {
        let maintenant = horloge();
        let prouve = self.heritee(objet).and_then(|m| m.retour(maintenant, None));
        prouve.or_else(|| {
            let marque = self.marques().lire(objet)?;
            marque.retour(maintenant, Some(recif_sys::systeme::dernier_geste()))
        })
    }

    fn marquer(&self, objet: Option<&OsStr>, passage: Passage, suivi: Suivi) -> io::Result<()> {
        garde_des_essais();
        let marque = Marque {
            passage,
            heure: horloge(),
        };
        let texte = format!("{} {}", empreinte(objet), marque.ecrire());
        // SAFETY: sous Windows, l'environnement se change sans danger pour les autres fils.
        unsafe { env::set_var(RENDU, texte) };
        match suivi {
            Suivi::Herite => Ok(()),
            Suivi::Fichier => self.marques().ecrire(objet, marque),
        }
    }

    fn par_la_cle_de_la_machine(&self, objet: Option<&OsStr>) -> io::Result<()> {
        garde_des_essais();
        let objet = objet
            .unwrap_or(OsStr::new("shell:MyComputerFolder"))
            .to_owned();
        let ouverture = poser(move || shell::par_la_cle_de_la_machine(&objet))?;
        self.ouverture.replace(Some(ouverture));
        self.suivre_l_ouverture(OUVERTURE)
    }

    fn attendre_la_cle_de_la_machine(&self) -> io::Result<()> {
        self.suivre_l_ouverture(DERNIERE_CHANCE)
    }

    fn ouvrir_l_explorateur(&self, objet: Option<&OsStr>) -> io::Result<()> {
        garde_des_essais();
        // Son chemin entier : jamais un « explorer.exe » du dossier courant.
        let mut explorateur = Command::new(dossier_de_windows()?.join("explorer.exe"));
        if let Some(objet) = objet {
            // Toujours cité, sans rien doubler : il sépare ses arguments aux virgules, et lit la ligne brute. Un
            // objet lu par `ligne` n'a pas de guillemet.
            let mut cite = OsString::from("\"");
            cite.push(objet);
            cite.push("\"");
            explorateur.raw_arg(cite);
        }
        explorateur.spawn().map(drop)
    }

    fn permissions(&self) -> io::Result<Permissions> {
        match reglages::registre() {
            Some(registre) => Reglages(&registre).permissions(),
            None => Ok(Permissions::default()),
        }
    }

    fn ouvrir_l_assistant(
        &self,
        assistant: Assistant,
        permissions: Permissions,
        dossier: &Path,
    ) -> io::Result<()> {
        garde_des_essais();
        recif_sys::ouvrir::ouvrir_l_assistant(assistant, permissions, dossier)
    }

    fn secours(&self) -> PathBuf {
        self.dossier
            .parent()
            .unwrap_or(&self.dossier)
            .join("rendre-windows.ps1")
    }

    fn dire(&self, texte: &str) {
        garde_des_essais();
        // Dix dossiers ouverts d'un coup disent dix fois la même chose. Le mutex se ferme avec la boîte.
        // SAFETY: nom terminé par 0 ; aucun fil ne le prend, seule compte son existence ; la poignée est à nous.
        let _seule = unsafe {
            let seule = CreateMutexW(None, false, w!(r"Local\Recif-porte-boite"));
            // Lu aussitôt après la création.
            let deja = GetLastError() == ERROR_ALREADY_EXISTS;
            let seule = seule.map(|mutex| Owned::new(mutex));
            if seule.is_ok() && deja {
                return;
            }
            seule
        };
        let texte = HSTRING::from(texte);
        // Oubliée, elle finit avec la porte.
        avant(BOITE, move || {
            let style = MB_ICONWARNING | MB_SETFOREGROUND;
            // SAFETY: chaînes terminées par 0, vivantes pendant l'appel ; sans fenêtre mère.
            unsafe { MessageBoxW(None, &texte, w!("Récif"), style) };
        });
    }
}

/// Ce que rend `question`, si elle répond avant `delai`.
fn avant<T: Send + 'static>(
    delai: Duration,
    question: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    poser(question).ok()?.recv_timeout(delai).ok()
}

/// Pose `question` sur un fil à part. Muet, il finit avec la porte.
fn poser<T: Send + 'static>(
    question: impl FnOnce() -> T + Send + 'static,
) -> io::Result<Receiver<T>> {
    let (envoi, reponse) = mpsc::channel();
    thread::Builder::new().spawn(move || envoi.send(question()))?;
    Ok(reponse)
}

/// La porte lancée par un essai n'ouvre ni programme, ni boîte, et ne parle pas à Récif : elle panique avant.
fn garde_des_essais() {
    if recif_lien::EN_ESSAI {
        panic!("garde-fou de la porte : un essai allait ouvrir quelque chose");
    }
}

/// L'essai réel de l'inscription, et lui seul, touche aux fenêtres du shell : elles sont à l'Explorateur.
const VRAI: &str = "RECIF_ESSAI_FENETRES_DU_SHELL";

fn garde_du_shell() {
    if recif_lien::EN_ESSAI && env::var_os(VRAI).is_none() {
        panic!("garde-fou de la porte : un essai allait s'inscrire parmi les fenêtres du shell");
    }
}

fn dossier_de_windows() -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut chemin = [0; 260];
    // SAFETY: tampon local, passé avec sa longueur.
    match unsafe { GetWindowsDirectoryW(Some(&mut chemin)) } as usize {
        n if n > 0 && n < chemin.len() => Ok(OsString::from_wide(&chemin[..n]).into()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_question_sans_reponse_a_un_delai() {
        let (_garde, jamais) = mpsc::channel::<()>();
        assert_eq!(avant(Duration::ZERO, move || jamais.recv().is_ok()), None);
        assert_eq!(avant(Duration::from_secs(60), || 1), Some(1));
    }

    #[test]
    fn recif_est_la_ou_l_installation_l_a_mis() {
        let dossier = tempfile::tempdir().unwrap();
        let monde = MondeDeWindows::dans(dossier.path(), None);
        assert_eq!(monde.recif(), None);
        let recif = dossier.path().join("à moi [1].exe");
        let ecrit = dossier.path().join("chemin-recif.txt");
        fs::write(&ecrit, recif.to_str().unwrap()).unwrap();
        assert_eq!(monde.recif(), None, "renommé, ou parti");
        fs::write(&recif, "").unwrap();
        assert_eq!(monde.recif(), Some(recif));
        fs::write(&ecrit, "recif.exe").unwrap();
        assert_eq!(monde.recif(), None);
    }

    /// Annoncée par la boîte, l'ouverture tardive se suit encore.
    #[test]
    fn une_ouverture_tardive_garde_sa_suite() {
        let monde = MondeDeWindows::dans(Path::new(""), None);
        let genre = |issue: io::Result<()>| issue.unwrap_err().kind();
        assert_eq!(
            genre(monde.suivre_l_ouverture(Duration::ZERO)),
            io::ErrorKind::Other
        );
        let (lache, retenue) = mpsc::channel::<()>();
        let ouverture = poser(move || retenue.recv().map_err(io::Error::other)).unwrap();
        monde.ouverture.replace(Some(ouverture));
        assert_eq!(
            genre(monde.suivre_l_ouverture(Duration::ZERO)),
            io::ErrorKind::TimedOut
        );
        lache.send(()).unwrap();
        monde.suivre_l_ouverture(Duration::from_secs(60)).unwrap();
    }

    /// Le shell répond pour de vrai, sans rien ouvrir.
    #[test]
    fn le_shell_nomme_ses_objets() {
        let resolu = |objet: &str| shell::resoudre(OsStr::new(objet));
        let windows = dossier_de_windows().unwrap();
        let chemin = resolu("shell:Windows").unwrap().chemin.unwrap();
        assert!(chemin.as_os_str().eq_ignore_ascii_case(&windows));
        for (objet, nom) in [
            (
                "shell:RecycleBinFolder",
                "::{645FF040-5081-101B-9F08-00AA002F954E}",
            ),
            (
                "shell:MyComputerFolder",
                "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            ),
        ] {
            let resolu = resolu(objet).unwrap();
            assert!(resolu.nom.eq_ignore_ascii_case(nom), "{resolu:?}");
            assert_eq!(resolu.chemin, None);
        }
        assert_eq!(resolu("shell:n'existe pas"), None);
        assert!(resolu("shell:Windows").unwrap().dossier);
        let nom = format!(
            r"::{{20D04FE0-3AEA-1069-A2D8-08002B30309D}}\{}\explorer.exe",
            windows.display()
        );
        let programme = resolu(&nom).unwrap();
        assert!(
            !programme.dossier && programme.chemin.is_some(),
            "{programme:?}"
        );
    }

    #[test]
    fn une_porte_reconnait_l_objet_de_celle_dont_elle_descend() {
        let (dossier, objet) = (tempfile::tempdir().unwrap(), OsStr::new(r"C:\a"));
        let marque = Marque {
            passage: Passage::default(),
            heure: horloge(),
        };
        let monde = |heritee: String| MondeDeWindows::dans(dossier.path(), Some(heritee));
        let sienne = monde(format!("{} {}", empreinte(Some(objet)), marque.ecrire()));
        let retour = sienne.retour(Some(objet)).unwrap();
        assert!(!retour.geste && retour.passage.seuls == 1);
        assert_eq!(sienne.retour(Some(OsStr::new(r"C:\b"))), None);
        assert_eq!(monde("n'importe quoi".into()).retour(Some(objet)), None);
    }
}
