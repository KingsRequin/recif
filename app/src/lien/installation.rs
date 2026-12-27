//! `recif.exe --installer [--sans-lien]` et `--desinstaller` : muets, ils règlent Windows (`recif_lien::installation`) pour
//! l'exe installé, et lui seul, puis sortent. Le code de sortie : 0, tout est fait ; 1, quelque chose a manqué ; 2, Windows,
//! ou un Récif occupé, n'a pas répondu à temps. Le détail est dans `%APPDATA%\Recif\recif-installation.log`. Une installation en échec laisse Récif utilisable ; une désinstallation en échec
//! ne doit pas être suivie de l'effacement de ses fichiers.

use std::env;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use recif_lien::explorateur::VueDeWindows;
use recif_lien::installation::{Compte, Installation, Lieux};
use recif_lien::lieu;
use recif_lien::paquets::PaquetsDeWindows;
use recif_lien::registre::RegistreDeWindows;
use recif_sys::verrou::Verrou;
use recif_sys::{dossiers, instance, ouvrir, raccourci};

use crate::ailleurs::ouverts::disque::Copies;
use crate::vie::nom::{NOM, dossier_de_la_mise_a_jour, dossier_des_apercus, dossier_des_copies};
use crate::{journal, maj};

const INSTALLER: &str = "--installer";
const DESINSTALLER: &str = "--desinstaller";
const SANS_LIEN: &str = "--sans-lien";
const JOURNAL: &str = "recif-installation.log";
const DESCRIPTION: &str = "Récif, explorateur de fichiers";

/// Le code de sortie d'un délai passé.
const TROP_LONG: i32 = 2;
/// Tout le geste, le tour d'un autre et la fin des opérations de Récif compris ; `scripts/uninstall.ps1` attend un peu plus.
const LIMITE: Duration = Duration::from_secs(15 * 60);
/// Celle du tour d'un autre Récif : la mise à jour, ou une installation.
const LIMITE_DU_TOUR: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Geste {
    Installer { lien: bool },
    Desinstaller,
}

/// Ce que demande la ligne ; rien si ce n'est pas à ce module.
fn lire(arguments: impl Iterator<Item = OsString>) -> Option<io::Result<Geste>> {
    let arguments: Vec<_> = arguments.collect();
    let mots: Vec<_> = arguments.iter().map(|mot| mot.to_str()).collect();
    let geste = match mots[..] {
        [Some(INSTALLER)] => Geste::Installer { lien: true },
        [Some(INSTALLER), Some(SANS_LIEN)] => Geste::Installer { lien: false },
        [Some(DESINSTALLER)] => Geste::Desinstaller,
        // Une faute ne doit pas ouvrir une fenêtre au milieu d'une installation.
        [Some(INSTALLER | DESINSTALLER), ..] => {
            return Some(Err(io::Error::other("option inconnue")));
        }
        _ => return None,
    };
    Some(Ok(geste))
}

/// Fait le geste demandé, s'il y en a un, à la place de Récif.
pub fn servir(arguments: impl Iterator<Item = OsString>) -> Option<io::Result<()>> {
    let geste = lire(arguments)?;
    let donnees = crate::dossier_des_donnees(env::var_os("APPDATA"), dossiers::appdata);
    let niveau = journal::niveau_demande(None);
    // Sans lui, tout va sur la sortie d'erreur.
    let garde = donnees.and_then(|d| journal::demarrer(d.join(JOURNAL), niveau).ok());
    let issue = geste.and_then(|geste| borner(LIMITE, move || faire(geste)));
    if let Err(e) = &issue {
        journal::erreur(e);
        if e.kind() == io::ErrorKind::TimedOut {
            // Le journal s'écrit en entier avant.
            drop(garde);
            process::exit(TROP_LONG);
        }
    }
    Some(issue)
}

/// Fait ce geste sur un autre fil, au plus pendant `limite`. Au-delà, il court encore : ce processus n'a plus qu'à sortir.
fn borner(
    limite: Duration,
    geste: impl FnOnce() -> io::Result<()> + Send + 'static,
) -> io::Result<()> {
    let (dire, issue) = mpsc::channel();
    let fil = thread::Builder::new().name("recif-installation".into());
    fil.spawn(move || {
        let _ = dire.send(geste());
    })?;
    match issue.recv_timeout(limite) {
        Ok(issue) => issue,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let dit = "Windows, ou un Récif occupé, n'a pas répondu à temps";
            Err(io::Error::new(io::ErrorKind::TimedOut, dit))
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other("arrêt imprévu")),
    }
}

fn faire(geste: Geste) -> io::Result<()> {
    let lieux = lieux()?;
    match geste {
        Geste::Installer { lien } => avec(lieux, |i| i.installer(lien)),
        Geste::Desinstaller => {
            // Ses opérations se finissent d'abord. Figé, il n'est jamais tué : rien n'a changé.
            let annoncer = || journal::info("Récif finit ses opérations avant de s'arrêter");
            // Aucune mise à jour ne remet Récif derrière nous.
            let mut tenue = None;
            avec(lieux, |i| {
                i.desinstaller(|| {
                    instance::arreter(NOM, &annoncer)?;
                    tenue = Some(maj::tenir_l_installation()?);
                    Ok(())
                })
            })
        }
    }
}

/// Ce que la version neuve a à renouveler dans Windows (R3010) : la porte, le menu court, les clés, le secours. À appeler sur
/// un ouvrier, une fois l'épreuve passée ; et à chaque lancement suivant, hors épreuve, pour reprendre ce qui a manqué (un
/// fichier tenu). Se refait sans risque, et ne change aucun choix de l'utilisateur. Un échec est déjà au journal : il ne fait
/// pas revenir à la version d'avant.
pub fn apres_la_mise_a_jour() -> io::Result<()> {
    avec(lieux()?, |i| i.mettre_a_jour())
}

/// Ceux de l'exe installé ; en erreur pour tout autre, dont une instance d'essai.
fn lieux() -> io::Result<Lieux> {
    let porte = lieu::dossier_de_la_porte()?;
    lieux_de(&env::current_exe()?, porte, dossiers::menu_demarrer())
}

fn lieux_de(exe: &Path, porte: PathBuf, menu_demarrer: Option<PathBuf>) -> io::Result<Lieux> {
    let a_nous = porte.parent().unwrap_or(&porte);
    let local = a_nous.parent().unwrap_or(a_nous);
    let installe = local.join(r"Programs\Recif\recif.exe");
    let casse = |chemin: &Path| chemin.to_string_lossy().to_lowercase();
    if casse(exe) != casse(&installe) {
        return Err(io::Error::other(
            "ce Récif n'est pas celui qui est installé",
        ));
    }
    let version = env!("CARGO_PKG_VERSION");
    Ok(Lieux {
        compagnons: installe.with_file_name("compagnons").join(version),
        nuanceurs: a_nous.join("nuanceurs"),
        maj: a_nous.join(dossier_de_la_mise_a_jour(NOM)),
        apercus: a_nous.join(dossier_des_apercus(NOM)),
        copies: a_nous.join(dossier_des_copies(NOM)),
        exe: installe,
        porte,
        menu_demarrer,
    })
}

fn avec(lieux: Lieux, geste: impl FnOnce(&Installation) -> Compte) -> io::Result<()> {
    // Un Récif qui se met à jour et une installation se déferaient l'un l'autre.
    let _tour = Verrou::prendre("lien", LIMITE_DU_TOUR)?;
    let compte = geste(&Installation {
        classes: &RegistreDeWindows::des_classes(),
        reglages: &RegistreDeWindows::a_nous(),
        demarrage: &RegistreDeWindows::du_demarrage(),
        vue: &VueDeWindows,
        paquets: &PaquetsDeWindows,
        raccourci: &|lien, exe| raccourci::creer(lien, exe, DESCRIPTION),
        ranger_les_copies: &|dossier| Copies::dans(dossier.into()).tout_retirer(),
        lieux,
        installes: ouvrir::assistants_et_terminal().0,
        naissance: instance::naissance_du_processus(process::id()),
        premier_niveau: Installation::PREMIER_NIVEAU,
        allume: Installation::ALLUME,
    });
    dire(compte)
}

fn dire(compte: Compte) -> io::Result<()> {
    compte.dits.iter().for_each(journal::info);
    compte.avis.iter().for_each(journal::avertissement);
    compte.manques.iter().for_each(journal::erreur);
    if compte.manques.is_empty() {
        Ok(())
    } else if compte.delai {
        let dit = "le lien avec Windows n'est pas complet : une réponse n'est pas venue à temps";
        Err(io::Error::new(io::ErrorKind::TimedOut, dit))
    } else {
        Err(io::Error::other("le lien avec Windows n'est pas complet"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seules_les_lignes_exactes_se_servent() {
        let lue = |ligne: &str| lire(ligne.split_whitespace().map(OsString::from));
        let geste = |ligne: &str| lue(ligne).unwrap().unwrap();
        assert_eq!(geste("--installer"), Geste::Installer { lien: true });
        let sans = geste("--installer --sans-lien");
        assert_eq!(sans, Geste::Installer { lien: false });
        assert_eq!(geste("--desinstaller"), Geste::Desinstaller);
        for fausse in ["--installer --autre", "--desinstaller --sans-lien"] {
            assert!(lue(fausse).unwrap().is_err(), "{fausse}");
        }
        for ailleurs in ["", "--fond", r"C:\ --installer"] {
            assert!(lue(ailleurs).is_none(), "{ailleurs}");
        }
    }

    #[test]
    fn seul_l_exe_installe_touche_a_windows() {
        let porte = || PathBuf::from(r"C:\Local\Recif\porte");
        let lieux = |exe: &str| lieux_de(Path::new(exe), porte(), None);
        let ici = lieux(r"c:\local\programs\recif\RECIF.exe").unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let compagnons = format!(r"C:\Local\Programs\Recif\compagnons\{version}");
        assert_eq!(ici.compagnons, Path::new(&compagnons));
        assert_eq!(ici.nuanceurs, Path::new(r"C:\Local\Recif\nuanceurs"));
        assert_eq!(ici.maj, Path::new(r"C:\Local\Recif\maj"));
        assert_eq!(ici.apercus, Path::new(r"C:\Local\Recif\apercus"));
        assert_eq!(ici.copies, Path::new(r"C:\Local\Recif\ailleurs"));
        assert!(lieux(r"D:\depot\target\release\recif.exe").is_err());
        // Celui des essais n'est jamais installé.
        assert!(super::lieux().is_err());
        assert!(apres_la_mise_a_jour().is_err());
    }

    #[test]
    fn ce_qui_manque_fait_un_echec() {
        assert!(dire(Compte::default()).is_ok());
        let avis = Compte {
            avis: vec!["un avis".into()],
            ..Compte::default()
        };
        assert!(dire(avis).is_ok());
        let manque = Compte {
            manques: vec!["la porte : tenue".into()],
            ..Compte::default()
        };
        assert_eq!(dire(manque).unwrap_err().kind(), io::ErrorKind::Other);
        let trop_long = Compte {
            manques: vec!["le menu court".into()],
            delai: true,
            ..Compte::default()
        };
        let echec = dire(trop_long).unwrap_err();
        assert_eq!(echec.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn un_geste_a_une_limite() {
        let large = Duration::from_secs(60);
        assert!(borner(large, || Ok(())).is_ok());
        let echec = borner(large, || Err(io::Error::other("refus"))).unwrap_err();
        assert_eq!(echec.to_string(), "refus");
        let (retenir, tenu) = mpsc::channel::<()>();
        let sans_fin = move || {
            let _ = tenu.recv();
            Ok(())
        };
        let echec = borner(Duration::from_millis(20), sans_fin).unwrap_err();
        assert_eq!(echec.kind(), io::ErrorKind::TimedOut);
        drop(retenir);
        assert!(LIMITE > LIMITE_DU_TOUR);
    }
}
