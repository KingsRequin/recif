//! Une source de glisser qui sait attendre la fin du dépôt, pour les essais : en mémoire, sans glisser réel.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::System::Com::{
    FORMATETC, IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA,
    STGMEDIUM,
};
use windows::Win32::UI::Shell::{IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl};
use windows_core::{BOOL, HRESULT, Ref, Result, implement};

use crate::donnees::fichiers_d_un_autre;

/// Ce que la source asynchrone d'essai a vu : l'opération en cours, et sa fin.
#[derive(Default)]
pub struct VuParLaSource {
    pub(super) commencee: Cell<bool>,
    pub(super) fin: Cell<Option<(HRESULT, u32)>>,
}

impl VuParLaSource {
    /// Vrai si le dépôt lui a demandé de garder ses fichiers.
    pub fn a_commence(&self) -> bool {
        self.commencee.get()
    }

    /// Ce que la fin du dépôt lui a dit : fait, ou raté. Rien, tant qu'elle attend.
    pub fn reussie(&self) -> Option<bool> {
        self.fin.get().map(|(issue, _)| issue.is_ok())
    }
}

/// Une source asynchrone, comme une archive qui garde ses fichiers jusqu'à la fin du dépôt :
/// ses données sont celles d'un objet en mémoire.
#[implement(IDataObject, IDataObjectAsyncCapability)]
struct SourceAsynchrone {
    interieur: IDataObject,
    asynchrone: bool,
    vu: Rc<VuParLaSource>,
}

impl IDataObject_Impl for SourceAsynchrone_Impl {
    fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
        // SAFETY: format donné par l'appelant pour la durée de l'appel.
        unsafe { self.interieur.GetData(format) }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        // SAFETY: format donné par l'appelant pour la durée de l'appel.
        unsafe { self.interieur.QueryGetData(format) }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(
        &self,
        format: *const FORMATETC,
        support: *const STGMEDIUM,
        cede: BOOL,
    ) -> Result<()> {
        // SAFETY: format et support donnés par l'appelant pour la durée de l'appel.
        unsafe { self.interieur.SetData(format, support, cede.as_bool()) }
    }

    fn EnumFormatEtc(&self, sens: u32) -> Result<IEnumFORMATETC> {
        // SAFETY: simple appel.
        unsafe { self.interieur.EnumFormatEtc(sens) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

impl IDataObjectAsyncCapability_Impl for SourceAsynchrone_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> Result<()> {
        Ok(())
    }

    fn GetAsyncMode(&self) -> Result<BOOL> {
        Ok(self.asynchrone.into())
    }

    fn StartOperation(&self, _: Ref<IBindCtx>) -> Result<()> {
        self.vu.commencee.set(true);
        Ok(())
    }

    fn InOperation(&self) -> Result<BOOL> {
        Ok((self.vu.commencee.get() && self.vu.fin.get().is_none()).into())
    }

    fn EndOperation(&self, issue: HRESULT, _: Ref<IBindCtx>, effets: u32) -> Result<()> {
        self.vu.fin.set(Some((issue, effets)));
        Ok(())
    }
}

/// Ces données, telles que les donne une source qui sait attendre (`asynchrone`) ou non.
pub(super) fn source_de(
    interieur: IDataObject,
    asynchrone: bool,
) -> (IDataObject, Rc<VuParLaSource>) {
    let vu = Rc::new(VuParLaSource::default());
    let source = SourceAsynchrone {
        interieur,
        asynchrone,
        vu: Rc::clone(&vu),
    };
    (source.into(), vu)
}

/// Des fichiers à copier, glissés depuis un autre programme qui les garde jusqu'à la fin du dépôt.
pub fn source_qui_attend(chemins: &[PathBuf]) -> (IDataObject, Rc<VuParLaSource>) {
    source_de(fichiers_d_un_autre(chemins), true)
}
