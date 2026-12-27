//! Les boîtes de Windows où l'utilisateur choisit un dossier ou un fichier. Modales, chacune a son fil, comme
//! « Ouvrir avec » (R173).

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use recif_core::noms::nom_que_windows_change;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FILEOPENDIALOGOPTIONS, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
    FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    SIGDN_FILESYSPATH,
};
use windows::core::{PCWSTR, w};

use super::{Demande, a_part, proprietaire_vivant};
use crate::erreurs::erreur_io;
use crate::liste::vers_wide;
use crate::ouvrir::sans_annulation;

/// Ce qui se choisit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AChoisir {
    Dossier,
    /// Un `.exe`.
    Programme,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boite {
    pub quoi: AChoisir,
    pub titre: String,
    /// Le dossier où elle s'ouvre, s'il existe ; sinon, celui de la dernière fois.
    pub depart: Option<PathBuf>,
}

/// Ce qui reçoit le choix, une fois, d'un autre fil. `None` : la boîte s'est fermée sans rien choisir.
pub type Choisi = Box<dyn FnOnce(io::Result<Option<PathBuf>>) + Send>;

/// Ouvre `boite` au-dessus de la fenêtre `proprietaire`. Rend aussitôt ; `choisi` reçoit le choix quand elle se ferme.
pub fn choisir(boite: Boite, proprietaire: Option<isize>, choisi: Choisi) {
    let case = Arc::new(Mutex::new(None));
    let pour_le_fil = Arc::clone(&case);
    let travail = move || {
        *pour_le_fil.lock().unwrap_or_else(PoisonError::into_inner) =
            montrer(&boite, proprietaire)?;
        Ok(())
    };
    let reponse = move |issue: io::Result<()>| {
        let choix = case.lock().unwrap_or_else(PoisonError::into_inner).take();
        choisi(issue.map(|()| choix));
    };
    let demande = Demande::nouvelle("Boîte de choix".into(), travail, Box::new(reponse));
    a_part("recif-choisir", Duration::ZERO, demande);
}

impl AChoisir {
    /// Celles de Windows, `defaut`, et les siennes. Sans `FOS_NOCHANGEDIR`, la boîte changerait le dossier courant de
    /// Récif, et le tiendrait.
    fn options(self, defaut: FILEOPENDIALOGOPTIONS) -> FILEOPENDIALOGOPTIONS {
        defaut
            | FOS_FORCEFILESYSTEM
            | FOS_NOCHANGEDIR
            | match self {
                Self::Dossier => FOS_PICKFOLDERS,
                Self::Programme | Self::Image => FOS_FILEMUSTEXIST,
            }
    }

    /// Ce que la boîte montre des fichiers : un nom, et ses formes.
    fn filtre(self) -> Option<COMDLG_FILTERSPEC> {
        let (nom, formes) = match self {
            Self::Dossier => return None,
            Self::Programme => (w!("Programmes"), w!("*.exe")),
            Self::Image => (
                w!("Images"),
                w!("*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.ico"),
            ),
        };
        Some(COMDLG_FILTERSPEC {
            pszName: nom,
            pszSpec: formes,
        })
    }
}

fn montrer(boite: &Boite, proprietaire: Option<isize>) -> io::Result<Option<PathBuf>> {
    let titre = vers_wide(OsStr::new(&boite.titre));
    // SAFETY: OLE est initialisé sur ce fil par `a_part`, et la boîte y reste ; chaque chaîne est terminée par 0 et
    // vit pendant son appel, qui la recopie.
    let dialogue: IFileOpenDialog = unsafe {
        let dialogue: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(erreur_io)?;
        dialogue
            .GetOptions()
            .and_then(|defaut| dialogue.SetOptions(boite.quoi.options(defaut)))
            .and_then(|()| dialogue.SetTitle(PCWSTR(titre.as_ptr())))
            .map_err(erreur_io)?;
        if let Some(filtre) = boite.quoi.filtre() {
            dialogue.SetFileTypes(&[filtre]).map_err(erreur_io)?;
        }
        dialogue
    };
    // Sans dossier de départ plutôt que dans un autre.
    let depart = (boite.depart.as_deref()).filter(|d| nom_que_windows_change(d).is_none());
    if let Some(depart) = depart {
        let depart = vers_wide(depart.as_os_str());
        // SAFETY: comme plus haut. Un dossier parti laisse celui de la dernière fois.
        unsafe {
            if let Ok(dossier) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(depart.as_ptr()), None)
            {
                let _ = dialogue.SetFolder(&dossier);
            }
        }
    }
    #[cfg(any(test, feature = "garde-essais"))]
    crate::ouvrir::garde_des_lancements(format_args!("la boîte « {} »", boite.titre));
    // SAFETY: la fenêtre propriétaire est à Récif, ou aucune.
    if let Err(e) = unsafe { dialogue.Show(proprietaire_vivant(proprietaire)) } {
        // Fermée sans rien choisir.
        return sans_annulation(Err(e)).map(|()| None);
    }
    // SAFETY: la boîte s'est fermée sur un choix ; la chaîne que Windows alloue lui est rendue.
    unsafe {
        let choisi = dialogue.GetResult().map_err(erreur_io)?;
        let nom = choisi
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(erreur_io)?;
        let chemin = OsString::from_wide(nom.as_wide());
        CoTaskMemFree(Some(nom.as_ptr().cast()));
        Ok(Some(chemin.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use windows::Win32::UI::Shell::{FOS_NOREADONLYRETURN, FOS_PATHMUSTEXIST};

    use super::*;
    use crate::essais::jamais_au_premier_plan;
    use crate::ouvrir::GARDE_FOU_DES_LANCEMENTS;

    #[test]
    fn chaque_boite_garde_les_options_de_windows_et_le_dossier_courant() {
        let defaut = FOS_PATHMUSTEXIST | FOS_NOREADONLYRETURN;
        for (quoi, sienne) in [
            (AChoisir::Dossier, FOS_PICKFOLDERS),
            (AChoisir::Programme, FOS_FILEMUSTEXIST),
            (AChoisir::Image, FOS_FILEMUSTEXIST),
        ] {
            let attendues = defaut | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | sienne;
            assert_eq!(quoi.options(defaut), attendues, "{quoi:?}");
        }
    }

    /// Chaque boîte se prépare jusqu'au bout ; le garde-fou l'arrête juste avant qu'elle ne se montre.
    #[test]
    fn chaque_boite_se_prepare_et_le_garde_fou_l_arrete() {
        let essai = tempfile::tempdir().unwrap();
        for quoi in [AChoisir::Dossier, AChoisir::Programme, AChoisir::Image] {
            for depart in [None, Some(essai.path().into()), Some(r"Q:\parti".into())] {
                let (envoi, reception) = mpsc::channel();
                let boite = Boite {
                    quoi,
                    titre: "Choisir pour l'essai".into(),
                    depart,
                };
                choisir(
                    boite.clone(),
                    None,
                    Box::new(move |choix| envoi.send(choix).unwrap()),
                );
                let choix = reception.recv_timeout(Duration::from_secs(30)).unwrap();
                let erreur = choix.expect_err("le garde-fou").to_string();
                assert!(erreur.contains(GARDE_FOU_DES_LANCEMENTS), "{erreur}");
                assert!(erreur.contains(&boite.titre), "{erreur}");
            }
        }
        jamais_au_premier_plan("la boîte de choix");
    }
}
