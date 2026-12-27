//! La corbeille : retrouver un élément qui y a été mis, effacer sa fiche après l'avoir
//! restauré, et (en essai) l'en retirer pour de bon.
//!
//! Constaté sur Windows 11 (`IFileOperation` en STA) :
//! - le `psiNewlyCreated` de `PostDeleteItem` est le fichier `$R…` lui-même
//!   (`C:\$Recycle.Bin\<SID>\$RHF21O0.txt`), en `SIGDN_DESKTOPABSOLUTEPARSING` comme en
//!   `SIGDN_FILESYSPATH`, et non l'élément de l'espace de noms de la corbeille ;
//! - déplacer ce `$R…` (restaurer) ou l'effacer (retirer) laisse sa fiche `$I…` (l'origine, la
//!   taille et la date) dans la corbeille, que l'élément soit pris par ce chemin, par l'analyse
//!   relative à `FOLDERID_RecycleBinFolder` ou par l'énumération de la corbeille, et même après
//!   5 s de messages pompés. La corbeille ne montre plus l'élément, mais la fiche reste sur le
//!   disque : Récif l'efface lui-même, une fois le `$R…` parti.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use recif_core::annulation::ALaCorbeille;
use recif_core::chemin::meme_chemin;
use recif_core::corbeille::{Fiche, fiche_de};

use crate::erreurs::dit_introuvable;
use crate::liste::chemin_etendu;

/// Un élément présent dans la corbeille : son contenu (`$R…`, fichier ou dossier) et sa fiche
/// (`$I…`).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Inscription {
    pub(super) contenu: PathBuf,
    pub(super) fiche: PathBuf,
}

/// L'inscription de `element`, s'il est encore dans la corbeille : son contenu existe, et sa
/// fiche dit bien qu'il vient de `element.origine`.
pub(super) fn reperer(element: &ALaCorbeille) -> Option<Inscription> {
    let (inscription, origine) = lire_l_inscription(&element.dans_la_corbeille)?;
    meme_chemin(&origine, &element.origine).then_some(inscription)
}

/// L'inscription du contenu `$R…`, s'il est encore dans la corbeille, et le chemin d'où il vient.
pub(super) fn lire_l_inscription(contenu: &Path) -> Option<(Inscription, PathBuf)> {
    let fiche = fiche_de(contenu)?;
    fs::symlink_metadata(chemin_etendu(contenu)).ok()?;
    let origine = Fiche::lire(&fs::read(chemin_etendu(&fiche)).ok()?)
        .ok()?
        .origine;
    let contenu = contenu.to_owned();
    Some((Inscription { contenu, fiche }, origine))
}

/// Vrai si `chemin` est le contenu `$R…` d'un élément jeté, d'après sa seule forme.
pub(super) fn est_jete(chemin: &Path) -> bool {
    fiche_de(chemin).is_some()
}

/// Efface la fiche d'un élément sorti de la corbeille ; déjà absente, rien à faire.
pub(crate) fn effacer_la_fiche(fiche: &Path) -> io::Result<()> {
    deja_absente_ou(fs::remove_file(chemin_etendu(fiche)))
}

/// Une fiche que Windows dit introuvable est déjà effacée ; toute autre erreur en reste une,
/// y compris un partage qui hoquette ou un disque débranché (`dit_introuvable`).
fn deja_absente_ou(effacement: io::Result<()>) -> io::Result<()> {
    match effacement {
        Err(e) if dit_introuvable(&e) => Ok(()),
        autre => autre,
    }
}

/// Supprime pour de bon ces seuls éléments de la corbeille (contenu et fiche), après avoir lu
/// dans la fiche qu'ils viennent bien de leur origine, et que cette origine est sous le dossier
/// temporaire. Un élément déjà absent n'est pas une erreur ; sa fiche restée seule s'efface. Réservé aux essais : ne passe pas
/// par `lancer`.
#[cfg(any(test, feature = "garde-essais"))]
pub fn retirer_de_la_corbeille(elements: &[ALaCorbeille]) -> io::Result<()> {
    let _com = crate::com::ComSta::initialiser();
    let mut resultat = Ok(());
    for element in elements {
        let essai = if sous_le_dossier_temporaire(&element.origine) {
            match reperer(element) {
                Some(inscription) => effacer_pour_de_bon(&inscription.contenu)
                    .and_then(|()| effacer_la_fiche(&inscription.fiche)),
                None => effacer_la_fiche_restee_seule(element),
            }
        } else {
            Err(io::Error::other(format!(
                "{} : hors du dossier temporaire, laissé dans la corbeille",
                element.origine.display()
            )))
        };
        resultat = resultat.and(essai);
    }
    resultat
}

/// Efface la fiche de `element`, dont le contenu est parti sans elle : le shell la laisse quand il l'emporte.
#[cfg(any(test, feature = "garde-essais"))]
fn effacer_la_fiche_restee_seule(element: &ALaCorbeille) -> io::Result<()> {
    let contenu = &element.dans_la_corbeille;
    let Some(fiche) = fiche_de(contenu).filter(|_| super::trace::disparu(contenu)) else {
        return Ok(());
    };
    let lue = fs::read(chemin_etendu(&fiche))
        .ok()
        .and_then(|o| Fiche::lire(&o).ok());
    match lue {
        Some(lue) if meme_chemin(&lue.origine, &element.origine) => effacer_la_fiche(&fiche),
        _ => Ok(()),
    }
}

/// Vrai si `chemin` est sous le dossier temporaire, nommé court (`PETITR~1`) ou long.
#[cfg(any(test, feature = "garde-essais"))]
fn sous_le_dossier_temporaire(chemin: &Path) -> bool {
    use recif_core::depot::est_dans;
    let temporaire = std::env::temp_dir();
    est_dans(chemin, &temporaire)
        || fs::canonicalize(&temporaire).is_ok_and(|reel| est_dans(chemin, &reel))
}

/// Efface pour de bon le contenu `$R…` par le moteur de Windows, sans fenêtre.
#[cfg(any(test, feature = "garde-essais"))]
fn effacer_pour_de_bon(contenu: &Path) -> io::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows::Win32::UI::Shell::{FOF_NO_UI, FileOperation, IFileOperation};

    use crate::erreurs::erreur_io;

    let element = super::mise_en_file::element_du_shell(contenu).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} introuvable", contenu.display()),
        )
    })?;
    // SAFETY: COM est initialisé en STA sur ce fil (garde de l'appelant) ; l'opération et
    // l'élément vivent pendant les appels. Sans FOF_ALLOWUNDO, l'effacement est définitif.
    unsafe {
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(erreur_io)?;
        operation.SetOperationFlags(FOF_NO_UI).map_err(erreur_io)?;
        operation.DeleteItem(&element, None).map_err(erreur_io)?;
        operation.PerformOperations().map_err(erreur_io)?;
    }
    match fs::symlink_metadata(chemin_etendu(contenu)) {
        Err(e) if dit_introuvable(&e) => Ok(()),
        _ => Err(io::Error::other(format!(
            "{} est resté dans la corbeille",
            contenu.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::fiche_de_corbeille;

    #[test]
    fn reperer_verifie_contenu_et_origine() {
        let dossier = tempfile::tempdir().unwrap();
        // Une fausse corbeille, dans le dossier de l'essai.
        let sid = dossier.path().join("$Recycle.Bin").join("S-1-5-21-1");
        fs::create_dir_all(&sid).unwrap();
        let origine = dossier.path().join("x.txt");
        let contenu = sid.join("$RABCDEF.txt");
        fs::write(&contenu, "x").unwrap();
        fs::write(sid.join("$IABCDEF.txt"), fiche_de_corbeille(&origine, 0, 1)).unwrap();
        let element = |origine: &Path| ALaCorbeille {
            origine: origine.to_path_buf(),
            dans_la_corbeille: contenu.clone(),
        };

        assert_eq!(
            reperer(&element(&origine)),
            Some(Inscription {
                contenu: contenu.clone(),
                fiche: sid.join("$IABCDEF.txt"),
            })
        );
        // Une autre origine : ce n'est pas lui.
        assert_eq!(reperer(&element(&dossier.path().join("y.txt"))), None);
        // Fiche effacée deux fois : pas d'erreur.
        effacer_la_fiche(&sid.join("$IABCDEF.txt")).unwrap();
        effacer_la_fiche(&sid.join("$IABCDEF.txt")).unwrap();
        assert_eq!(reperer(&element(&origine)), None);
    }

    /// Sur une fausse corbeille : la fiche d'un autre élément, ou d'un contenu encore là, reste.
    #[test]
    fn retirer_efface_la_fiche_restee_sans_contenu() {
        let dossier = tempfile::tempdir().unwrap();
        let sid = dossier.path().join("$Recycle.Bin").join("S-1-5-21-1");
        fs::create_dir_all(&sid).unwrap();
        let fiche = sid.join("$IABCDEF.txt");
        let origine = dossier.path().join("x.txt");
        fs::write(&fiche, fiche_de_corbeille(&origine, 0, 1)).unwrap();
        let element = |origine: PathBuf| ALaCorbeille {
            origine,
            dans_la_corbeille: sid.join("$RABCDEF.txt"),
        };

        retirer_de_la_corbeille(&[element(dossier.path().join("y.txt"))]).unwrap();
        assert!(fiche.exists(), "la fiche d'un autre");
        retirer_de_la_corbeille(&[element(origine)]).unwrap();
        assert!(!fiche.exists());
    }

    #[test]
    fn fiche_deja_absente_seulement_quand_windows_dit_introuvable() {
        use windows::Win32::Foundation::{
            ERROR_ACCESS_DENIED, ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH, ERROR_FILE_NOT_FOUND,
            ERROR_INVALID_DRIVE, ERROR_PATH_NOT_FOUND,
        };
        let echec = |code: windows::Win32::Foundation::WIN32_ERROR| {
            deja_absente_ou(Err(io::Error::from_raw_os_error(code.0 as i32)))
        };
        assert!(deja_absente_ou(Ok(())).is_ok());
        for absente in [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND] {
            assert!(echec(absente).is_ok(), "{absente:?}");
        }
        // std range ceux-ci sous `NotFound` : ils ne prouvent pas que la fiche est partie.
        for douteuse in [
            ERROR_BAD_NETPATH,
            ERROR_BAD_NET_NAME,
            ERROR_INVALID_DRIVE,
            ERROR_ACCESS_DENIED,
        ] {
            let erreur = echec(douteuse).unwrap_err();
            assert_eq!(erreur.raw_os_error(), Some(douteuse.0 as i32));
        }
    }

    #[test]
    fn retrait_refuse_hors_du_dossier_temporaire() {
        let element = ALaCorbeille {
            origine: PathBuf::from(r"C:\Windows\x.txt"),
            dans_la_corbeille: r"C:\$Recycle.Bin\S-1-5-21-1\$RZZZZZZ.txt".into(),
        };
        let erreur = retirer_de_la_corbeille(&[element]).unwrap_err();
        assert!(erreur.to_string().contains("hors du dossier temporaire"));
    }
}
