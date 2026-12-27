use std::ffi::c_void;

use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL, POINT};
use windows::Win32::System::Com::{IServiceProvider, IServiceProvider_Impl};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{_SVGIO, IFolderView, IFolderView_Impl, IShellItem};
use windows::core::{GUID, IUnknownImpl, Interface, Result, implement};

/// Une fenêtre de l'Explorateur, réduite au dossier qu'elle montre.
#[implement(IServiceProvider, IFolderView, Agile = false)]
pub struct Fenetre(pub IShellItem);

impl IServiceProvider_Impl for Fenetre_Impl {
    fn QueryService(
        &self,
        service: *const GUID,
        voulue: *const GUID,
        sortie: *mut *mut c_void,
    ) -> Result<()> {
        // SAFETY: pointeurs de l'appelant, valides.
        unsafe {
            if *service != IFolderView::IID {
                return Err(E_NOINTERFACE.into());
            }
            self.to_interface::<IFolderView>()
                .query(voulue, sortie)
                .ok()
        }
    }
}

impl IFolderView_Impl for Fenetre_Impl {
    fn GetFolder(&self, voulue: *const GUID, sortie: *mut *mut c_void) -> Result<()> {
        // SAFETY: pointeurs de l'appelant, valides.
        unsafe { self.0.query(voulue, sortie) }.ok()
    }
    fn GetCurrentViewMode(&self) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn SetCurrentViewMode(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Item(&self, _: i32) -> Result<*mut ITEMIDLIST> {
        Err(E_NOTIMPL.into())
    }
    fn ItemCount(&self, _: &_SVGIO) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn Items(&self, _: &_SVGIO, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetSelectionMarkedItem(&self) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn GetFocusedItem(&self) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn GetItemPosition(&self, _: *const ITEMIDLIST) -> Result<POINT> {
        Err(E_NOTIMPL.into())
    }
    fn GetSpacing(&self, _: *mut POINT) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetDefaultSpacing(&self) -> Result<POINT> {
        Err(E_NOTIMPL.into())
    }
    fn GetAutoArrange(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SelectItem(&self, _: i32, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SelectAndPositionItems(
        &self,
        _: u32,
        _: *const *const ITEMIDLIST,
        _: *const POINT,
        _: u32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
