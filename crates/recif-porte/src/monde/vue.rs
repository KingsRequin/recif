//! La « fenêtre » que l'appli qui demande croit trouver : un objet COM sans rien à l'écran, qui ne sait que recevoir
//! l'élément à choisir. Le shell de l'appelant suit `Document`, `QueryService`, puis `SelectItem`.
//!
//! Ce déroulé et les interfaces nécessaires viennent du lanceur de Files (files-community/Files, licence MIT,
//! `src/Files.App.Launcher/OpenInFolder.cpp`) : Microsoft ne les documente pas.

use std::ffi::c_void;
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::{
    E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND, LPARAM, RECT, S_FALSE, SHANDLE_PTR,
    VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE,
};
use windows::Win32::System::Com::{
    DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl, IServiceProvider,
    IServiceProvider_Impl, ITypeInfo,
};
use windows::Win32::System::Ole::{IOleWindow_Impl, LoadRegTypeLib};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    _SVGIO, FOLDERSETTINGS, ILGetSize, IShellBrowser, IShellView, IShellView_Impl,
    IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl, SVSI_SELECT,
};
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::core::{
    BOOL, BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement,
};
use windows_core::IUnknownImpl;

/// Le nom d'un élément tient dans bien moins.
const LISTE_LA_PLUS_LONGUE: u32 = 8192;

/// Attaché à son fil : les appels des autres applis y arrivent par ses messages.
#[implement(IWebBrowserApp, IServiceProvider, IShellView, Agile = false)]
pub struct Vue {
    /// Une fenêtre du fil de la porte, jamais montrée.
    pub fenetre: HWND,
    /// Les octets de chaque élément à choisir, une liste d'identifiants relative au dossier.
    pub choisis: Sender<Vec<u8>>,
}

impl Vue_Impl {
    fn moi(&self) -> Result<IDispatch> {
        Ok(self.to_interface::<IWebBrowserApp>().into())
    }
}

impl IServiceProvider_Impl for Vue_Impl {
    fn QueryService(
        &self,
        _service: *const GUID,
        interface: *const GUID,
        objet: *mut *mut c_void,
    ) -> Result<()> {
        if interface.is_null() || objet.is_null() {
            return Err(E_POINTER.into());
        }
        let moi: IUnknown = self.to_interface();
        // SAFETY: les deux pointeurs viennent de COM, non nuls ; `query` écrit `objet` dans tous les cas.
        unsafe { moi.query(interface, objet) }.ok()
    }
}

impl IOleWindow_Impl for Vue_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.fenetre)
    }

    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IShellView_Impl for Vue_Impl {
    /// Rend aussitôt : l'appli qui demande attend ce retour.
    fn SelectItem(&self, element: *const ITEMIDLIST, gestes: u32) -> Result<()> {
        // Tout désélectionner se demande sans élément.
        if gestes & SVSI_SELECT.0 as u32 == 0 {
            return Ok(());
        }
        if element.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: liste bien formée : COM l'a relue en la passant d'un processus à l'autre.
        let taille = unsafe { ILGetSize(Some(element)) };
        if taille > LISTE_LA_PLUS_LONGUE {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: la liste compte `taille` octets, son zéro final compris.
        let octets = unsafe { std::slice::from_raw_parts(element.cast::<u8>(), taille as usize) };
        let _ = self.choisis.send(octets.to_vec());
        Ok(())
    }

    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        S_FALSE
    }

    fn EnableModeless(&self, _: BOOL) -> Result<()> {
        Ok(())
    }

    fn UIActivate(&self, _: u32) -> Result<()> {
        Ok(())
    }

    fn Refresh(&self) -> Result<()> {
        Ok(())
    }

    fn CreateViewWindow(
        &self,
        _: Ref<IShellView>,
        _: *const FOLDERSETTINGS,
        _: Ref<IShellBrowser>,
        _: *const RECT,
    ) -> Result<HWND> {
        Err(E_NOTIMPL.into())
    }

    fn DestroyViewWindow(&self) -> Result<()> {
        Ok(())
    }

    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> {
        Ok(FOLDERSETTINGS::default())
    }

    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SaveViewState(&self) -> Result<()> {
        Ok(())
    }

    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        Err(E_NOINTERFACE.into())
    }
}

/// La description d'une fenêtre du shell (« Microsoft Internet Controls », exdisp.idl), que Windows inscrit : elle relie
/// les noms qu'écrit un script aux méthodes ci-dessous.
fn description() -> Result<ITypeInfo> {
    const LIBID_SHDOCVW: GUID = GUID::from_u128(0xeab22ac0_30c1_11cf_a7eb_0000c05bae0b);
    // SAFETY: des lectures ; identifiants constants.
    unsafe { LoadRegTypeLib(&LIBID_SHDOCVW, 1, 1, 0)?.GetTypeInfoOfGuid(&IWebBrowserApp::IID) }
}

/// Un script qui énumère les fenêtres du shell ne reçoit pas d'erreur sur celle-ci.
impl IDispatch_Impl for Vue_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(1)
    }

    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        description()
    }

    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        noms: *const PCWSTR,
        combien: u32,
        _: u32,
        numeros: *mut i32,
    ) -> Result<()> {
        // SAFETY: tableaux de l'appelant, passés tels quels.
        unsafe { description()?.GetIDsOfNames(noms, combien, numeros) }
    }

    fn Invoke(
        &self,
        numero: i32,
        _: *const GUID,
        _: u32,
        gestes: DISPATCH_FLAGS,
        parametres: *const DISPPARAMS,
        rendu: *mut VARIANT,
        exception: *mut EXCEPINFO,
        fautif: *mut u32,
    ) -> Result<()> {
        let moi: IWebBrowserApp = self.to_interface();
        // SAFETY: l'interface même que décrit `description`, vivante ; pointeurs de l'appelant, passés tels quels.
        unsafe {
            description()?.Invoke(
                moi.as_raw(),
                numero,
                gestes,
                parametres.cast_mut(),
                rendu,
                exception,
                fautif,
            )
        }
    }
}

/// Un programme qui énumère les fenêtres du shell lit une fenêtre vide et cachée ; aucun geste n'y agit.
impl IWebBrowser_Impl for Vue_Impl {
    fn Application(&self) -> Result<IDispatch> {
        self.moi()
    }

    fn Parent(&self) -> Result<IDispatch> {
        self.moi()
    }

    fn Container(&self) -> Result<IDispatch> {
        self.moi()
    }

    fn Document(&self) -> Result<IDispatch> {
        self.moi()
    }

    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }

    fn Type(&self) -> Result<BSTR> {
        Ok("Récif".into())
    }

    fn LocationName(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn LocationURL(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn Busy(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn Left(&self) -> Result<i32> {
        Ok(0)
    }

    fn Top(&self) -> Result<i32> {
        Ok(0)
    }

    fn Width(&self) -> Result<i32> {
        Ok(0)
    }

    fn Height(&self) -> Result<i32> {
        Ok(0)
    }

    fn SetLeft(&self, _: i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetTop(&self, _: i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetWidth(&self, _: i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetHeight(&self, _: i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoBack(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoForward(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoHome(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoSearch(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Navigate(
        &self,
        _: &BSTR,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Refresh(&self) -> Result<()> {
        Ok(())
    }

    fn Refresh2(&self, _: *const VARIANT) -> Result<()> {
        Ok(())
    }

    fn Stop(&self) -> Result<()> {
        Ok(())
    }
}

impl IWebBrowserApp_Impl for Vue_Impl {
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.fenetre.0 as isize))
    }

    fn Name(&self) -> Result<BSTR> {
        Ok("Récif".into())
    }

    fn FullName(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn Path(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn Quit(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetProperty(&self, _: &BSTR) -> Result<VARIANT> {
        Err(E_NOTIMPL.into())
    }

    fn Visible(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn StatusBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn MenuBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn FullScreen(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn ToolBar(&self) -> Result<i32> {
        Ok(0)
    }

    fn StatusText(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn SetVisible(&self, _: VARIANT_BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetStatusText(&self, _: &BSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetToolBar(&self, _: i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
