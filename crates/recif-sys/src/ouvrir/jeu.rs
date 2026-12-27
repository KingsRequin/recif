//! Lancer un jeu : par son magasin, dont Windows connaît l'adresse ou l'application, ou par le programme que
//! l'utilisateur a choisi. Seul un [`ALancer`] y mène : chacun de ses identifiants a passé sa vérification.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use recif_core::magasins::Cible;
use recif_core::pages::ALancer;
use windows::Win32::Foundation::ERROR_ELEVATION_REQUIRED;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    AO_NONE, ApplicationActivationManager, IApplicationActivationManager,
};
use windows::core::{PCWSTR, w};

use super::processus::{Environnement, creer, ligne_des_arguments};
use super::{MASQUE_D_OUVERTURE, executer, exiger_present, sans_annulation};
use crate::com::ComSta;
use crate::erreurs::erreur_io;
use crate::liste::vers_wide;

/// Les seules adresses qu'un jeu puisse demander, celles des magasins. À part de [`super::ouvrir_adresse`] : aucune
/// ne doit pouvoir venir d'un document.
const SCHEMAS: [&str; 4] = ["steam", "com.epicgames.launcher", "origin2", "uplay"];

/// Lance ce jeu, dont `dossier` est celui où il est installé. S'il vient de disparaître, ou son programme, rien ne
/// part ([`super::Absent`]).
pub fn lancer_un_jeu(dossier: &Path, jeu: &ALancer) -> io::Result<()> {
    exiger_present(dossier)?;
    match jeu.cible() {
        Cible::Adresse(adresse) => demander_au_magasin(&adresse),
        Cible::Application(application) => activer(&application),
        Cible::Programme {
            programme,
            arguments,
            dossier,
        } => {
            exiger_present(&programme)?;
            let arguments: Vec<OsString> = arguments.into_iter().map(OsString::from).collect();
            let environnement = Environnement::actuel();
            match creer(&programme, &arguments, &dossier, &environnement) {
                Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED.0 as i32) => {
                    en_administrateur(&programme, &arguments, &dossier)
                }
                issue => issue,
            }
        }
    }
}

fn demander_au_magasin(adresse: &str) -> io::Result<()> {
    let schema = adresse.split_once(':').map(|(schema, _)| schema);
    if !schema.is_some_and(|schema| SCHEMAS.contains(&schema)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ce n'est l'adresse d'aucun magasin",
        ));
    }
    let _com = ComSta::initialiser();
    let large = vers_wide(OsStr::new(adresse));
    #[cfg(any(test, feature = "garde-essais"))]
    super::garde_des_lancements(adresse);
    let ouvrir = Some(w!("open"));
    sans_annulation(executer(&large, None, None, ouvrir, MASQUE_D_OUVERTURE).0)
}

/// Lance une application de Windows, d'après son AUMID.
fn activer(application: &str) -> io::Result<()> {
    let _com = ComSta::initialiser();
    let large = vers_wide(OsStr::new(application));
    #[cfg(any(test, feature = "garde-essais"))]
    super::garde_des_lancements(format_args!("l'application {application}"));
    // SAFETY: COM est initialisé sur ce fil, et l'objet y reste.
    let activation: IApplicationActivationManager =
        unsafe { CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER) }
            .map_err(erreur_io)?;
    // SAFETY: chaîne terminée par 0, vivante pendant l'appel ; aucun argument.
    unsafe { activation.ActivateApplication(PCWSTR(large.as_ptr()), PCWSTR::null(), AO_NONE) }
        .map(|_| ())
        .map_err(erreur_io)
}

/// Un programme qui demande les droits d'administrateur ne naît que par le shell, qui pose la question de Windows.
/// La refuser n'est pas une erreur.
fn en_administrateur(programme: &Path, arguments: &[OsString], dossier: &Path) -> io::Result<()> {
    let _com = ComSta::initialiser();
    let fichier = vers_wide(programme.as_os_str());
    let arguments = ligne_des_arguments(arguments)?;
    let dossier = vers_wide(dossier.as_os_str());
    #[cfg(any(test, feature = "garde-essais"))]
    super::garde_des_lancements(programme.display());
    let (issue, _) = executer(
        &fichier,
        Some(&arguments),
        Some(&dossier),
        Some(w!("open")),
        MASQUE_D_OUVERTURE,
    );
    sans_annulation(issue)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use recif_core::magasins::{
        ArticleEpic, ContenuEa, Galaxy, Lancement, LogicielXbox, Numero, NumeroSteam,
        ProgrammeChoisi, ProgrammeGog,
    };

    use super::*;
    use crate::incidents::message_de_panique;
    use crate::ouvrir::{GARDE_FOU_DES_LANCEMENTS, chemin_absent};

    /// Ce que le garde-fou des essais a arrêté : ce qui serait parti.
    fn arrete(dossier: &Path, jeu: &ALancer) -> String {
        let panique = catch_unwind(AssertUnwindSafe(|| lancer_un_jeu(dossier, jeu)))
            .expect_err("le garde-fou panique");
        let message = message_de_panique(&*panique);
        let debut = format!("{GARDE_FOU_DES_LANCEMENTS} : un essai allait ouvrir ");
        let parti = message.strip_prefix(&debut);
        parti.expect("le début du garde-fou").to_owned()
    }

    #[test]
    fn chaque_magasin_recoit_son_adresse_exacte() {
        let essai = tempfile::tempdir().unwrap();
        let dossier = essai.path();
        let exe = dossier.join("jeu.exe");
        let client = dossier.join("GalaxyClient.exe");
        for programme in [&exe, &client] {
            fs::write(programme, "").unwrap();
        }
        let (en_texte, client) = (dossier.to_str().unwrap(), client.to_str().unwrap());
        let numero = Numero::lire("44").unwrap();
        for (lancement, attendu) in [
            (
                Lancement::Steam(NumeroSteam::lire("10").unwrap()),
                "steam://rungameid/10".to_owned(),
            ),
            (
                Lancement::Epic(ArticleEpic::lire("esp", "art", "App").unwrap()),
                "com.epicgames.launcher://apps/esp%3Aart%3AApp?action=launch&silent=true".into(),
            ),
            (
                Lancement::Ea(ContenuEa::lire("OFB-EAST:12").unwrap()),
                "origin2://game/launch?offerIds=OFB-EAST:12".into(),
            ),
            (Lancement::Ubisoft(numero), "uplay://launch/44/0".to_owned()),
            (
                Lancement::Xbox(LogicielXbox::lire("Studio.Phare", "CN=Essai", "Game").unwrap()),
                {
                    let logiciel = LogicielXbox::lire("Studio.Phare", "CN=Essai", "Game").unwrap();
                    format!("l'application {}!Game", logiciel.famille())
                },
            ),
            (
                Lancement::Gog(ProgrammeGog::lire(exe.to_str().unwrap(), dossier).unwrap()),
                exe.display().to_string(),
            ),
            (
                Lancement::Galaxy(Galaxy::lire(client, numero, en_texte).unwrap()),
                client.to_owned(),
            ),
        ] {
            let magasin = lancement.magasin();
            let parti = arrete(dossier, &ALancer::Magasin(lancement));
            assert_eq!(parti, attendu, "{magasin:?}");
        }
        let choisi = ProgrammeChoisi::lire(&exe).unwrap();
        let parti = arrete(dossier, &ALancer::Programme(choisi));
        assert_eq!(parti, exe.display().to_string());
    }

    #[test]
    fn un_jeu_dont_le_dossier_a_disparu_ne_se_lance_pas() {
        let essai = tempfile::tempdir().unwrap();
        let parti = essai.path().join("parti");
        let steam = Lancement::Steam(NumeroSteam::lire("10").unwrap());
        let refus = lancer_un_jeu(&parti, &ALancer::Magasin(steam)).unwrap_err();
        assert_eq!(chemin_absent(&refus), Some(parti.as_path()));
        // Son dossier est là, mais plus son programme.
        let exe = essai.path().join("jeu.exe");
        let choisi = ALancer::Programme(ProgrammeChoisi::lire(&exe).unwrap());
        let refus = lancer_un_jeu(essai.path(), &choisi).unwrap_err();
        assert_eq!(chemin_absent(&refus), Some(exe.as_path()));
    }
}
