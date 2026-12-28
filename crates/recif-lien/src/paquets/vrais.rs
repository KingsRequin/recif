//! Les vrais paquets, par `PackageManager`. Un essai n'y touche jamais, même pour les lire : il panique ici.

use std::fmt::Write;
use std::fs;
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use windows::Foundation::Uri;
use windows::Management::Deployment::{DeploymentResult, PackageManager, RegisterPackageOptions};
use windows::core::{HRESULT, HSTRING};

use super::{Inscrit, Paquets};
use crate::registre::lire_de_la_machine;

/// Celui des manifestes : inventé, le paquet n'est pas signé.
const EDITEUR: &str = "CN=Recif";
const MODE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock";

const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

pub struct PaquetsDeWindows;

/// Le seul nom qu'un essai peut donner à Windows (`essai_reel`), et le début de ce qui en vient.
const ESSAI: &str = "Recif.MenuDeWindows.Essai";

/// Windows peut encore remplacer un menu en cours d’utilisation après une minute.
/// Deux minutes par opération laissent les deux menus dans le délai global de l’installation.
const LIMITE: Duration = Duration::from_secs(120);
const SONDAGE: Duration = Duration::from_millis(50);

/// Le seul chemin vers les paquets de Windows, pour celui de ce nom.
#[track_caller]
fn gerant(nom: &str) -> io::Result<PackageManager> {
    if crate::EN_ESSAI && !nom.starts_with(ESSAI) {
        panic!("garde-fou des paquets : un essai allait toucher à ceux de Windows");
    }
    PackageManager::new().map_err(refus)
}

/// Le nom du paquet de ce manifeste, pour le garde-fou.
fn nom_du_manifeste(manifeste: &Path) -> String {
    let texte = fs::read_to_string(manifeste).unwrap_or_default();
    let suite = texte.split_once("<Identity Name=\"");
    let nom = suite.and_then(|(_, suite)| suite.split_once('"'));
    nom.map(|(nom, _)| nom.to_owned()).unwrap_or_default()
}

/// Attend la fin d'une demande faite à Windows, puis en rend l'issue ; trop longue, elle s'annule, mais peut finir quand même.
fn attendre<T>(
    limite: Duration,
    finie: impl Fn() -> windows::core::Result<bool>,
    annuler: impl Fn(),
    issue: impl FnOnce() -> windows::core::Result<T>,
) -> io::Result<T> {
    let fin = Instant::now() + limite;
    while !finie().map_err(refus)? {
        if Instant::now() >= fin {
            annuler();
            let dit = "Windows ne répond pas pour le paquet";
            return Err(io::Error::new(io::ErrorKind::TimedOut, dit));
        }
        thread::sleep(SONDAGE.min(limite));
    }
    issue().map_err(refus)
}

/// Les deux demandes rendent un type que `windows` ne nomme pas.
macro_rules! finir {
    ($demande:expr) => {{
        let demande = $demande.map_err(refus)?;
        attendre(
            LIMITE,
            // 0 : elle court encore.
            || Ok(demande.Status()?.0 != 0),
            || drop(demande.Cancel()),
            || demande.GetResults(),
        )
        .and_then(issue)
    }};
}

impl Paquets for PaquetsDeWindows {
    fn mode_developpeur(&self) -> io::Result<bool> {
        let permis = lire_de_la_machine(MODE, "AllowDevelopmentWithoutDevLicense")?;
        Ok(permis.and_then(|brut| brut.en_nombre()) == Some(1))
    }

    fn windows(&self) -> String {
        let lire = |nom| lire_de_la_machine(VERSION, nom).ok().flatten();
        let nombre = lire("UBR").and_then(|brut| brut.en_nombre());
        let version = lire("CurrentBuildNumber").and_then(|brut| brut.en_texte());
        format!(
            "{}.{}",
            version.unwrap_or_default(),
            nombre.unwrap_or_default()
        )
    }

    fn inscrits(&self, nom: &str) -> io::Result<Vec<Inscrit>> {
        let gerant = gerant(nom)?;
        // Sans numéro d'utilisateur, celui-ci : les autres demanderaient l'administrateur.
        let (ici, nom, editeur) = (HSTRING::new(), nom.into(), EDITEUR.into());
        let trouves = gerant.FindPackagesByUserSecurityIdNamePublisher(&ici, &nom, &editeur);
        let trouves = trouves.map_err(refus)?.into_iter();
        let inscrit = |paquet: windows::ApplicationModel::Package| {
            Ok(Inscrit {
                nom_entier: paquet.Id()?.FullName()?.to_string(),
                // Abîmé, il ne les dit pas toujours : il est inscrit quand même.
                dossier: (paquet.InstalledPath().unwrap_or_default().to_os_string()).into(),
                entier: (paquet.Status()).is_ok_and(|etat| etat.VerifyIsOK().unwrap_or(false)),
            })
        };
        let inscrits: windows::core::Result<_> = trouves.map(inscrit).collect();
        inscrits.map_err(refus)
    }

    fn inscrire(&self, manifeste: &Path, externe: &Path) -> io::Result<()> {
        let gerant = gerant(&nom_du_manifeste(manifeste))?;
        let demande = || {
            let comment = RegisterPackageOptions::new()?;
            comment.SetDeveloperMode(true)?;
            comment.SetExternalLocationUri(&uri(externe)?)?;
            gerant.RegisterPackageByUriAsync(&uri(manifeste)?, &comment)
        };
        finir!(demande())
    }

    fn retirer(&self, nom_entier: &str) -> io::Result<()> {
        let gerant = gerant(nom_entier)?;
        finir!(gerant.RemovePackageAsync(&nom_entier.into()))
    }
}

/// Un refus peut venir dans le résultat, sans que l'appel échoue.
fn issue(rendu: DeploymentResult) -> io::Result<()> {
    let code = rendu.ExtendedErrorCode();
    code.and_then(HRESULT::ok).map_err(refus)
}

/// Le code seul : le texte de Windows peut nommer un dossier de l'utilisateur, et le journal le garderait.
fn refus(erreur: windows::core::Error) -> io::Error {
    io::Error::other(format!(
        "Windows refuse le paquet ({:#010X})",
        erreur.code().0
    ))
}

/// « file:///C:/… », où ce qui aurait un sens dans une adresse est écrit en chiffres. Un accent reste tel quel : Windows lit
/// ses chiffres octet par octet, et le perdrait.
fn uri(chemin: &Path) -> windows::core::Result<Uri> {
    let mut adresse = String::from("file:///");
    for lettre in chemin.to_string_lossy().chars() {
        match lettre {
            '\\' => adresse.push('/'),
            ' ' | '#' | '%' => {
                write!(adresse, "%{:02X}", u32::from(lettre)).expect("un texte s'écrit toujours");
            }
            _ => adresse.push(lettre),
        }
    }
    Uri::CreateUri(&HSTRING::from(adresse))
}

#[cfg(test)]
mod essai_reel;

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn une_attente_a_une_limite() {
        let annulee = Cell::new(false);
        let attendre = |limite, tours: usize| {
            let passes = Cell::new(0);
            let finie = || Ok(passes.replace(passes.get() + 1) >= tours);
            attendre(limite, finie, || annulee.set(true), || Ok(7))
        };
        assert_eq!(attendre(Duration::from_secs(60), 2).unwrap(), 7);
        assert!(!annulee.get());
        let echec = attendre(Duration::from_millis(1), usize::MAX).unwrap_err();
        assert_eq!(echec.kind(), io::ErrorKind::TimedOut);
        assert!(annulee.get());
    }

    #[test]
    fn un_chemin_devient_une_adresse() {
        let uri = uri(Path::new(r"C:\Users\É a#1%\[x]\AppxManifest.xml")).unwrap();
        // AbsoluteUri réaffiche parfois %23 sous forme de # selon la version de Windows.
        // Vérifier le texte remis à Windows et que la fin du chemin reste dans le nom.
        let ecrite = uri.RawUri().unwrap().to_string();
        assert_eq!(ecrite, "file:///C:/Users/É%20a%231%25/[x]/AppxManifest.xml");
        assert!(uri.Fragment().unwrap().is_empty());
        assert!(
            uri.Path()
                .unwrap()
                .to_string()
                .ends_with("/AppxManifest.xml")
        );
        assert_eq!(uri.Extension().unwrap(), ".xml");
    }

    #[test]
    fn un_essai_ne_touche_pas_aux_paquets_de_windows() {
        let vrais = PaquetsDeWindows;
        let ici = Path::new(r"C:\");
        let gestes: [&dyn Fn() -> io::Result<()>; 3] = [
            &|| vrais.inscrits("Recif.MenuDeWindows").map(drop),
            &|| vrais.inscrire(ici, ici),
            &|| vrais.retirer("Recif.MenuDeWindows"),
        ];
        for geste in gestes {
            let panique = std::panic::catch_unwind(std::panic::AssertUnwindSafe(geste));
            assert!(panique.is_err());
        }
    }
}
