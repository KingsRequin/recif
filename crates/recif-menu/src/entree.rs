//! L'entrée du menu : son titre, son icône, quand elle se montre, et son geste.

use std::cell::RefCell;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;

use recif_core::assistants::Assistant;
use recif_lien::assistants;
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_POINTER};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IServiceProvider};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{
    ECF_DEFAULT, ECS_ENABLED, ECS_HIDDEN, IEnumExplorerCommand, IExplorerCommand,
    IExplorerCommand_Impl, IFolderView, IShellItem, IShellItemArray, SHStrDupW, SIGDN_FILESYSPATH,
};
use windows::core::{BOOL, GUID, HSTRING, IUnknown, Interface, PWSTR, Ref, Result, implement};

use crate::{EnVie, choix, classe_de, porte, rendre, sans_panique};

#[implement(IExplorerCommand, IObjectWithSite, Agile = false)]
pub struct Entree {
    assistant: Assistant,
    /// La fenêtre où le menu s'ouvre, donnée par Windows.
    site: RefCell<Option<IUnknown>>,
    _en_vie: EnVie,
}

impl Entree {
    pub fn nouvelle(assistant: Assistant) -> Self {
        Self {
            assistant,
            site: RefCell::new(None),
            _en_vie: EnVie::nouveau(),
        }
    }

    /// Le dossier où l'assistant s'ouvrirait : le seul élément choisi ; sans choix, dans le fond d'une fenêtre, celui
    /// qu'elle montre. En erreur pour plusieurs éléments, et pour ce qui n'est pas un dossier d'un disque ou du réseau.
    fn dossier(&self, choix: Ref<IShellItemArray>) -> Result<IShellItem> {
        // SAFETY: objets de Windows, appelés sur le fil qui nous les donne.
        unsafe {
            let nombre = match choix.as_ref() {
                Some(choix) => choix.GetCount()?,
                None => 0,
            };
            let element = match nombre {
                0 => self.dossier_montre()?,
                1 => choix.ok()?.GetItemAt(0)?,
                _ => return Err(E_INVALIDARG.into()),
            };
            // Une archive est un dossier pour Windows, et un fichier (SFGAO_STREAM) pour le disque.
            let voulus = SFGAO_FILESYSTEM | SFGAO_FOLDER;
            if element.GetAttributes(voulus | SFGAO_STREAM)? == voulus {
                Ok(element)
            } else {
                Err(E_INVALIDARG.into())
            }
        }
    }

    fn dossier_montre(&self) -> Result<IShellItem> {
        let site = self.site.borrow().clone().ok_or(E_FAIL)?;
        let services: IServiceProvider = site.cast()?;
        // SAFETY: objets de Windows, appelés sur le fil qui nous les donne. La vue répond sous son propre identifiant
        // (SID_SFolderView).
        unsafe {
            let vue: IFolderView = services.QueryService(&IFolderView::IID)?;
            vue.GetFolder()
        }
    }
}

/// Une chaîne que Windows libère.
fn chaine(texte: &HSTRING) -> Result<PWSTR> {
    // SAFETY: chaîne terminée par 0, copiée pendant l'appel.
    unsafe { SHStrDupW(texte) }
}

// En erreur, la caisse `windows` n'écrit pas la sortie, alors que COM la voudrait nulle ; elle n'en laisse pas le moyen.
impl IExplorerCommand_Impl for Entree_Impl {
    fn GetTitle(&self, _choix: Ref<IShellItemArray>) -> Result<PWSTR> {
        sans_panique(|| chaine(&HSTRING::from(self.assistant.titre())))
    }

    fn GetIcon(&self, _choix: Ref<IShellItemArray>) -> Result<PWSTR> {
        sans_panique(|| chaine(&HSTRING::from(assistants::icone(&porte::chemin()?))))
    }

    fn GetToolTip(&self, _choix: Ref<IShellItemArray>) -> Result<PWSTR> {
        sans_panique(|| Err(E_NOTIMPL.into()))
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        sans_panique(|| Ok(classe_de(self.assistant)))
    }

    /// Jamais `E_PENDING` : Windows répond de mémoire sur ce qu'il montre déjà, même pour un serveur injoignable
    /// (`tests/disque.rs`). Ne pas demander ici si le dossier est du réseau : `GetDriveTypeW` attend le serveur. Le choix
    /// de l'utilisateur se relit à chaque fois : éteint, l'entrée part au clic droit suivant.
    fn GetState(&self, choix: Ref<IShellItemArray>, _lent_permis: BOOL) -> Result<u32> {
        sans_panique(|| {
            let montree = choix::montre(self.assistant) && self.dossier(choix).is_ok();
            let etat = if montree { ECS_ENABLED } else { ECS_HIDDEN };
            Ok(etat.0 as u32)
        })
    }

    fn Invoke(&self, choix: Ref<IShellItemArray>, _lien: Ref<IBindCtx>) -> Result<()> {
        sans_panique(|| {
            let element = self.dossier(choix)?;
            // SAFETY: la chaîne rendue est à nous : lue, puis libérée une seule fois.
            let dossier = unsafe {
                let nom = element.GetDisplayName(SIGDN_FILESYSPATH)?;
                let dossier = OsString::from_wide(nom.as_wide());
                CoTaskMemFree(Some(nom.as_ptr().cast()));
                dossier
            };
            porte::lancer(self.assistant, &dossier)
        })
    }

    fn GetFlags(&self) -> Result<u32> {
        sans_panique(|| Ok(ECF_DEFAULT.0 as u32))
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        sans_panique(|| Err(E_NOTIMPL.into()))
    }
}

impl IObjectWithSite_Impl for Entree_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> {
        sans_panique(|| {
            // L'ancien se rend une fois la place libre : sa fin peut nous rappeler.
            let ancien = self.site.replace(site.cloned());
            drop(ancien);
            Ok(())
        })
    }

    fn GetSite(&self, voulue: *const GUID, sortie: *mut *mut c_void) -> Result<()> {
        sans_panique(|| {
            if sortie.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: pointeur de COM, non nul.
            unsafe { *sortie = std::ptr::null_mut() };
            let site = self.site.borrow().clone().ok_or(E_FAIL)?;
            // SAFETY: pointeurs de COM, vérifiés par `rendre`.
            unsafe { rendre(&site, voulue, sortie) }
        })
    }
}
