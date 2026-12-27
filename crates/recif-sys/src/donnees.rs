//! Les objets de données (`IDataObject`) du presse-papiers et du glisser :
//! - [`DonneesEnMemoire`], l'objet maison des fichiers copiés ou coupés (R50) : chaque format y est
//!   un bloc de mémoire globale, et rien n'y touche au disque ;
//! - celui du shell ([`donnees_du_shell`]), pour le glisser et les propriétés de plusieurs
//!   éléments ;
//! - la lecture des fichiers et des effets d'un objet venu d'ailleurs (presse-papiers, dépôt), et
//!   les erreurs d'une source qui ne répond plus.
//!
//! Tout se teste en mémoire : le vrai presse-papiers est dans `presse_papiers`.

mod ailleurs;

use std::alloc::{Layout, handle_alloc_error};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr;
#[cfg(test)]
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use recif_core::chemin::memes_chemins;
use recif_core::depot::EffetsDepot;
use windows::Win32::Foundation::{
    CLIPBRD_E_CANT_OPEN, CO_E_OBJNOTCONNECTED, DV_E_DVASPECT, DV_E_FORMATETC, DV_E_TYMED,
    E_INVALIDARG, E_NOTIMPL, GlobalFree, HGLOBAL, OLE_E_ADVISENOTSUPPORTED, RPC_E_DISCONNECTED,
    RPC_E_SERVER_DIED, RPC_E_SERVER_DIED_DNE, S_OK,
};
use windows::Win32::System::Com::{
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl,
    IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, ReleaseStgMedium};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, CFSTR_FILENAMEMAPW, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PASTESUCCEEDED,
    CFSTR_PERFORMEDDROPEFFECT, CFSTR_PREFERREDDROPEFFECT, DROPFILES, DragQueryFileW, HDROP, ILFree,
    IShellItemArray, SHCreateDataObject, SHCreateShellItemArrayFromIDLists, SHCreateStdEnumFmtEtc,
    SHParseDisplayName,
};
use windows_core::{BOOL, HRESULT, PCWSTR, Ref, Result, implement, w};

use crate::erreurs::{erreur_io, message_de_windows};
use crate::incidents::signaler;
use crate::liste::vers_wide;
use crate::ouvrir::refuser_un_nom_change;

pub(crate) use ailleurs::numero as numero_d_ailleurs;
pub use ailleurs::{donnees_d_ailleurs, lire_ailleurs};

/// Des fichiers portés par un objet de données : leurs chemins, et s'ils ont été coupés.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fichiers {
    pub chemins: Vec<PathBuf>,
    pub coupes: bool,
    /// Posés par un autre programme : ils n'ont pas la marque de Récif ([`MARQUE`]).
    pub d_ailleurs: bool,
}

/// Le format, propre à Récif, que portent les fichiers qu'il copie, coupe ou glisse. Il dure autant qu'eux :
/// `OleFlushClipboard` le garde sur le presse-papiers après la fin de Récif.
const MARQUE: PCWSTR = w!("Recif.Source");

/// Ce qui empêche de lire le presse-papiers. Le texte (`Display`) est celui de l'avis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErreurPressePapiers {
    /// Une autre appli tient le presse-papiers ouvert.
    Occupe,
    /// L'appli qui a posé les fichiers est fermée : son objet ne répond plus.
    Injoignable,
    /// Rien n'a été posé : un autre programme lirait un autre élément (`noms::nom_que_windows_change`).
    /// Tout l'avis.
    NomChange(String),
    Autre(String),
}

impl fmt::Display for ErreurPressePapiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Occupe => f.write_str(
                "Le presse-papiers est occupé par une autre appli. Réessayer dans un instant.",
            ),
            Self::Injoignable => f.write_str(
                "Les fichiers copiés ne sont plus disponibles : l'appli qui les a copiés a été \
                 fermée.",
            ),
            Self::NomChange(avis) => f.write_str(avis),
            Self::Autre(message) => write!(f, "Presse-papiers illisible : {message}"),
        }
    }
}

impl std::error::Error for ErreurPressePapiers {}

/// `RPC_S_SERVER_UNAVAILABLE` (1722) : le serveur RPC de la source n'est plus là.
const SERVEUR_RPC_ABSENT: HRESULT = HRESULT::from_win32(1722);

/// Les erreurs qui ont leur propre avis ; `None` pour les autres.
fn erreur_connue(h: HRESULT) -> Option<ErreurPressePapiers> {
    match h {
        CLIPBRD_E_CANT_OPEN => Some(ErreurPressePapiers::Occupe),
        RPC_E_DISCONNECTED
        | RPC_E_SERVER_DIED
        | RPC_E_SERVER_DIED_DNE
        | CO_E_OBJNOTCONNECTED
        | SERVEUR_RPC_ABSENT => Some(ErreurPressePapiers::Injoignable),
        _ => None,
    }
}

/// L'erreur du presse-papiers (ou d'un objet de données) pour un code de Windows.
pub fn erreur_du_presse_papiers(h: HRESULT) -> ErreurPressePapiers {
    erreur_connue(h).unwrap_or_else(|| ErreurPressePapiers::Autre(message_de_windows(h)))
}

/// Les formats qui disent l'effet d'un transfert (un `DWORD` de `DROPEFFECT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatEffet {
    /// « Preferred DropEffect » : ce que la source demande (copier ou couper).
    Prefere,
    /// « Performed DropEffect » : ce que la cible a fait.
    Accompli,
    /// « Logical Performed DropEffect » : ce que l'utilisateur voit qu'elle a fait.
    Logique,
    /// « Paste Succeeded » : le collage est fini.
    CollageReussi,
}

impl FormatEffet {
    fn nom(self) -> PCWSTR {
        match self {
            Self::Prefere => CFSTR_PREFERREDDROPEFFECT,
            Self::Accompli => CFSTR_PERFORMEDDROPEFFECT,
            Self::Logique => CFSTR_LOGICALPERFORMEDDROPEFFECT,
            Self::CollageReussi => CFSTR_PASTESUCCEEDED,
        }
    }

    fn numero(self) -> Option<u16> {
        inscrire(self.nom())
    }
}

/// Le numéro d'un format nommé, inscrit auprès de Windows (`RegisterClipboardFormatW` : une table
/// d'atomes, sans ouvrir le presse-papiers) ; `None` si Windows le refuse (table pleine).
fn inscrire(nom: PCWSTR) -> Option<u16> {
    // SAFETY: chaîne constante terminée par 0.
    let numero = unsafe { RegisterClipboardFormatW(nom) };
    // Les formats inscrits vont de 0xC000 à 0xFFFF ; 0 dit le refus.
    u16::try_from(numero).ok().filter(|&n| n != 0)
}

/// Le format demandé par Récif : en mémoire globale, pour l'écran (`DVASPECT_CONTENT`), en entier.
fn format_hglobal(numero: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: numero,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Un bloc de mémoire globale à nous, libéré à sa destruction, sauf s'il est cédé.
struct Bloc(HGLOBAL);

// SAFETY: la mémoire globale appartient au processus, et non à un fil : un bloc se lit et se
// libère depuis n'importe lequel. `DonneesEnMemoire` ne touche aux siens que sous son verrou.
unsafe impl Send for Bloc {}

impl Bloc {
    /// Un bloc qui porte une copie de `octets` (au moins un octet, mis à 0 : un bloc vide ne se
    /// verrouille pas).
    fn de_octets(octets: &[u8]) -> Result<Bloc> {
        // SAFETY: allocation, puis copie de `octets` dans le bloc verrouillé, assez grand.
        unsafe {
            let bloc = Bloc(GlobalAlloc(
                GMEM_MOVEABLE | GMEM_ZEROINIT,
                octets.len().max(1),
            )?);
            let adresse = GlobalLock(bloc.0);
            if adresse.is_null() {
                return Err(windows_core::Error::from_thread());
            }
            ptr::copy_nonoverlapping(octets.as_ptr(), adresse.cast::<u8>(), octets.len());
            // Rend 0 au dernier déverrouillage, sans que ce soit une erreur.
            let _ = GlobalUnlock(bloc.0);
            Ok(bloc)
        }
    }

    /// Un bloc qui porte une copie du bloc `h`, qui n'est pas à nous.
    fn copie_de(h: HGLOBAL) -> Result<Bloc> {
        let octets = octets_de(h).ok_or_else(windows_core::Error::from_thread)?;
        Bloc::de_octets(&octets)
    }

    /// Cède le bloc à qui le reçoit : il ne sera plus libéré ici.
    fn ceder(self) -> HGLOBAL {
        ManuallyDrop::new(self).0
    }
}

impl Drop for Bloc {
    fn drop(&mut self) {
        // SAFETY: bloc à nous, libéré une seule fois.
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

/// Une copie de tout le bloc `h` ; `None` s'il ne se verrouille pas (bloc vide ou invalide).
fn octets_de(h: HGLOBAL) -> Option<Vec<u8>> {
    // SAFETY: `h` est un bloc de mémoire globale valide pendant l'appel, lu verrouillé sur sa
    // taille.
    unsafe {
        let taille = GlobalSize(h);
        let adresse = GlobalLock(h);
        if adresse.is_null() {
            return None;
        }
        let octets = std::slice::from_raw_parts(adresse.cast::<u8>(), taille).to_vec();
        let _ = GlobalUnlock(h);
        Some(octets)
    }
}

/// Le support d'un bloc de mémoire globale, sans objet de libération : qui le reçoit le libère.
fn support_hglobal(h: HGLOBAL) -> STGMEDIUM {
    STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: h },
        pUnkForRelease: ManuallyDrop::new(None),
    }
}

/// Un support reçu de `GetData`, rendu par `ReleaseStgMedium` à sa destruction.
struct Support(STGMEDIUM);

impl Support {
    /// Son bloc de mémoire globale, s'il en est un.
    fn bloc(&self) -> Option<HGLOBAL> {
        if self.0.tymed == TYMED_HGLOBAL.0 as u32 {
            // SAFETY: `hGlobal` est le membre valide quand le support est en mémoire globale.
            Some(unsafe { self.0.u.hGlobal })
        } else {
            None
        }
    }

    fn octets(&self) -> Option<Vec<u8>> {
        octets_de(self.bloc()?)
    }
}

impl Drop for Support {
    fn drop(&mut self) {
        // SAFETY: support reçu de `GetData`, à nous, rendu une seule fois.
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

/// `GetData` du format décrit.
fn obtenir(donnees: &IDataObject, format: &FORMATETC) -> Result<Support> {
    // SAFETY: objet valide, format vivant pendant l'appel ; le support rendu est à nous.
    unsafe { donnees.GetData(format) }.map(Support)
}

/// L'objet de données maison : chaque format est un bloc de mémoire globale, copié à chaque
/// `GetData`. Agile (son état est sous verrou) : OLE peut l'appeler depuis n'importe quel fil de
/// Récif sans repasser par celui de l'interface, qui l'a posé.
#[implement(IDataObject)]
pub struct DonneesEnMemoire {
    formats: Mutex<Vec<(u16, Bloc)>>,
    /// Essais : `GetData` échoue avec ce code (0 : jamais), voir [`Self::en_panne`].
    #[cfg(test)]
    panne: AtomicI32,
}

impl DonneesEnMemoire {
    /// Un objet sans aucun format.
    pub fn new() -> Self {
        Self {
            formats: Mutex::default(),
            #[cfg(test)]
            panne: AtomicI32::new(0),
        }
    }

    fn formats(&self) -> MutexGuard<'_, Vec<(u16, Bloc)>> {
        self.formats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Pose le format `numero`, ou le remplace.
    fn poser(&self, numero: u16, bloc: Bloc) {
        let mut formats = self.formats();
        match formats.iter_mut().find(|(n, _)| *n == numero) {
            Some(place) => place.1 = bloc,
            None => formats.push((numero, bloc)),
        }
    }

    /// Pose une copie de `octets`. Un bloc que Windows refuse (mémoire épuisée) arrête Récif comme
    /// toute allocation de Rust qui échoue.
    fn poser_octets(&self, numero: u16, octets: &[u8]) {
        match Bloc::de_octets(octets) {
            Ok(bloc) => self.poser(numero, bloc),
            Err(_) => handle_alloc_error(
                Layout::array::<u8>(octets.len().max(1)).unwrap_or(Layout::new::<u8>()),
            ),
        }
    }

    /// Essais : la source fermée depuis. `GetData` échoue avec `h`, alors que `QueryGetData`
    /// annonce toujours ses formats.
    #[cfg(test)]
    fn en_panne(&self, h: HRESULT) {
        self.panne.store(h.0, Ordering::Relaxed);
    }

    /// Le bloc du format demandé, ou l'erreur que rendent `GetData` et `QueryGetData`.
    fn chercher(
        formats: &[(u16, Bloc)],
        demande: *const FORMATETC,
    ) -> std::result::Result<&Bloc, HRESULT> {
        // SAFETY: COM donne un FORMATETC valide pendant l'appel, ou un pointeur nul.
        let demande = unsafe { demande.as_ref() }.ok_or(E_INVALIDARG)?;
        let (_, bloc) = formats
            .iter()
            .find(|(n, _)| *n == demande.cfFormat)
            .ok_or(DV_E_FORMATETC)?;
        if demande.dwAspect != DVASPECT_CONTENT.0 {
            return Err(DV_E_DVASPECT);
        }
        if demande.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            return Err(DV_E_TYMED);
        }
        Ok(bloc)
    }

    /// `SetData` : garde tout format reçu en mémoire globale. Cédé (`fRelease`) sans objet de
    /// libération, le bloc est gardé tel quel ; sinon une copie est gardée, et un support cédé est
    /// rendu. En cas d'erreur, rien n'est pris : le support reste à l'appelant.
    fn recevoir(
        &self,
        format: *const FORMATETC,
        support: *const STGMEDIUM,
        cede: bool,
    ) -> Result<()> {
        // SAFETY: COM donne des pointeurs valides pendant l'appel, ou nuls.
        let (Some(description), Some(medium)) =
            (unsafe { format.as_ref() }, unsafe { support.as_ref() })
        else {
            return Err(E_INVALIDARG.into());
        };
        if description.dwAspect != DVASPECT_CONTENT.0 {
            return Err(DV_E_DVASPECT.into());
        }
        if medium.tymed != TYMED_HGLOBAL.0 as u32 {
            return Err(DV_E_TYMED.into());
        }
        // SAFETY: le support est en mémoire globale.
        let h = unsafe { medium.u.hGlobal };
        if h.is_invalid() {
            return Err(E_INVALIDARG.into());
        }
        let bloc = if cede && medium.pUnkForRelease.is_none() {
            Bloc(h)
        } else {
            let copie = Bloc::copie_de(h)?;
            if cede {
                // SAFETY: support cédé, rendu par la voie qu'il prévoit (`pUnkForRelease`).
                unsafe { ReleaseStgMedium(support.cast_mut()) };
            }
            copie
        };
        self.poser(description.cfFormat, bloc);
        Ok(())
    }
}

impl Default for DonneesEnMemoire {
    fn default() -> Self {
        Self::new()
    }
}

impl IDataObject_Impl for DonneesEnMemoire_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> Result<STGMEDIUM> {
        #[cfg(test)]
        match self.panne.load(Ordering::Relaxed) {
            0 => {}
            panne => return Err(HRESULT(panne).into()),
        }
        let formats = self.formats();
        let bloc = DonneesEnMemoire::chercher(&formats, pformatetcin)?;
        let copie = Bloc::copie_de(bloc.0)?;
        Ok(support_hglobal(copie.ceder()))
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        match DonneesEnMemoire::chercher(&self.formats(), pformatetc) {
            Ok(_) => S_OK,
            Err(h) => h,
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(
        &self,
        pformatetc: *const FORMATETC,
        pmedium: *const STGMEDIUM,
        frelease: BOOL,
    ) -> Result<()> {
        self.recevoir(pformatetc, pmedium, frelease.as_bool())
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> Result<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let formats: Vec<FORMATETC> = self
            .formats()
            .iter()
            .map(|(numero, _)| format_hglobal(*numero))
            .collect();
        // Un objet sans format rend un énumérateur vide valide : `SHCreateStdEnumFmtEtc` accepte
        // zéro entrée (essai `objet_sans_format_enumere_rien`).
        // SAFETY: tableau vivant pendant l'appel, recopié par Windows.
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// « Preferred DropEffect » d'une copie, comme l'explorateur la pose.
const COPIE_OU_LIEN: EffetsDepot = EffetsDepot(EffetsDepot::COPIE.0 | EffetsDepot::LIEN.0);

/// Une coupe : le déplacement sans la copie.
fn est_une_coupe(effet: EffetsDepot) -> bool {
    effet.contient(EffetsDepot::DEPLACEMENT) && !effet.contient(EffetsDepot::COPIE)
}

/// Les fichiers copiés (`COPIE`) ou coupés (`DEPLACEMENT`), comme l'explorateur les pose : leur
/// liste (`CF_HDROP`, chemins en unités UTF-16 exactes) et « Preferred DropEffect » (COPIE|LIEN
/// pour une copie, DEPLACEMENT pour une coupe), et la marque de Récif. Aucun accès au disque.
pub fn donnees_de_fichiers(chemins: &[PathBuf], effet: EffetsDepot) -> IDataObject {
    marquees(fichiers_en_memoire(chemins, effet).into())
}

/// `donnees`, dont chaque fichier arrivera dans l'Explorateur sous le nom de même rang dans `noms`, et non sous
/// le sien (« FileNameMapW ») : un élément jeté reprend ainsi le nom que son contenu `$R…` a perdu. Sans `noms`,
/// rien ne change ; deux noms égaux feraient demander à Windows lequel garder. L'Explorateur ne lit ces noms que
/// si `donnees` n'a pas de « Shell IDList Array » : voir [`donnees_a_glisser`]. Un autre programme ne connaît que
/// les chemins, comme depuis la corbeille de Windows.
pub fn nommees(donnees: IDataObject, noms: &[OsString]) -> io::Result<IDataObject> {
    if !noms.is_empty() {
        let octets: Vec<u8> = liste_large(noms).collect();
        poser_format(&donnees, CFSTR_FILENAMEMAPW, &octets)?;
    }
    Ok(donnees)
}

/// L'objet de données d'un glisser : celui du shell. Avec des `noms` (voir [`nommees`]), il ne porte que la liste
/// des chemins et ces noms : la liste d'identifiants du shell l'emporterait, et chaque élément arriverait sous le
/// nom de son contenu `$R…`. Il reçoit quand même l'image du glisser, ce que [`DonneesEnMemoire`] ne sait pas.
/// Des noms sans chemins, ceux d'éléments d'un lieu distant : il ne porte que la marque de Récif : aucun autre programme n'y trouve rien.
pub fn donnees_a_glisser(chemins: &[PathBuf], noms: &[OsString]) -> io::Result<IDataObject> {
    if noms.is_empty() {
        return donnees_du_shell(chemins);
    }
    for chemin in chemins {
        refuser_un_nom_change(chemin)?;
    }
    // SAFETY: ni dossier, ni éléments, ni objet intérieur : un objet du shell vide.
    let vide =
        unsafe { SHCreateDataObject(None, None, None::<&IDataObject>) }.map_err(erreur_io)?;
    if chemins.is_empty() {
        poser_format(&vide, MARQUE, &[1])?;
        return Ok(vide);
    }
    poser_numero(&vide, CF_HDROP.0, &liste_de_depot(chemins))?;
    nommees(marquees(vide), noms)
}

/// Vrai si `donnees` vient de Récif, de cette instance ou d'une autre.
pub fn est_de_recif(donnees: &IDataObject) -> bool {
    lire_format(donnees, MARQUE).is_some()
}

/// Chacun de ces textes en UTF-16, unité pour unité, terminé par 0, puis un 0 final.
fn liste_large<T: AsRef<OsStr>>(textes: &[T]) -> impl Iterator<Item = u8> {
    let unites = textes
        .iter()
        .flat_map(|t| t.as_ref().encode_wide().chain([0]));
    unites.chain([0]).flat_map(u16::to_le_bytes)
}

/// `donnees`, avec la marque de Récif. Sans elle, refusée par Windows, ses fichiers passeraient pour ceux
/// d'un autre programme : leur collage consulterait les extensions de copie, rien de plus.
fn marquees(donnees: IDataObject) -> IDataObject {
    if let Err(e) = poser_format(&donnees, MARQUE, &[1]) {
        signaler(format_args!("Fichiers sans la marque de Récif : {e}"));
    }
    donnees
}

fn fichiers_en_memoire(chemins: &[PathBuf], effet: EffetsDepot) -> DonneesEnMemoire {
    let donnees = DonneesEnMemoire::new();
    donnees.poser_octets(CF_HDROP.0, &liste_de_depot(chemins));
    let prefere = if est_une_coupe(effet) {
        EffetsDepot::DEPLACEMENT
    } else {
        COPIE_OU_LIEN
    };
    if let Some(numero) = FormatEffet::Prefere.numero() {
        donnees.poser_octets(numero, &prefere.0.to_le_bytes());
    }
    donnees
}

/// Des fichiers à copier, posés par un autre programme.
#[cfg(any(test, feature = "garde-essais"))]
pub fn fichiers_d_un_autre(chemins: &[PathBuf]) -> IDataObject {
    fichiers_en_memoire(chemins, EffetsDepot::COPIE).into()
}

/// La liste de fichiers de `CF_HDROP` : un `DROPFILES` large, puis chaque chemin en unités UTF-16
/// terminé par 0, puis un 0 final.
fn liste_de_depot(chemins: &[PathBuf]) -> Vec<u8> {
    const ENTETE: usize = size_of::<DROPFILES>();
    const _: () = assert!(ENTETE == 20, "DROPFILES : pFiles, pt (x, y), fNC, fWide");
    let mut octets = Vec::new();
    octets.extend((ENTETE as u32).to_le_bytes()); // pFiles : où commencent les noms
    octets.extend([0; 8]); // pt : aucun point de dépôt
    octets.extend(0u32.to_le_bytes()); // fNC
    octets.extend(1u32.to_le_bytes()); // fWide : noms en UTF-16
    octets.extend(liste_large(chemins));
    octets
}

/// Un texte en UTF-16 terminé par 0 (`CF_UNICODETEXT`), unité pour unité : un nom hors Unicode
/// (moitié de paire isolée) garde les siennes.
fn texte_large(texte: &OsStr) -> Vec<u8> {
    texte
        .encode_wide()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// Du texte seul (`CF_UNICODETEXT`), tel quel : un chemin hors Unicode passe exactement.
pub fn donnees_de_texte(texte: impl AsRef<OsStr>) -> IDataObject {
    let donnees = DonneesEnMemoire::new();
    donnees.poser_octets(CF_UNICODETEXT.0, &texte_large(texte.as_ref()));
    donnees.into()
}

/// L'objet de données du shell pour ces éléments (`BindToHandler(BHID_DataObject)` de leur
/// tableau), avec tous les formats du shell (« Shell IDList Array », `CF_HDROP`…) et la marque de Récif : celui du
/// glisser (tâche 13) et des propriétés de plusieurs éléments (tâche 10). Le shell analyse chaque
/// chemin : un élément introuvable est une erreur, comme une liste vide.
pub fn donnees_du_shell(chemins: &[PathBuf]) -> io::Result<IDataObject> {
    let tableau = tableau_du_shell(chemins, "l'objet de données du shell")?;
    // SAFETY: tableau valide, sans contexte de liaison.
    let donnees = unsafe { tableau.BindToHandler(None::<&IBindCtx>, &BHID_DataObject) };
    donnees.map(marquees).map_err(erreur_io)
}

/// Le tableau d'éléments du shell (`IShellItemArray`) de ces chemins, pour l'objet de données
/// ([`donnees_du_shell`]) et le menu de Windows (`menu_windows`). Une liste vide est une erreur
/// qui nomme `pour_quoi`, comme un chemin que le shell ne sait pas analyser.
pub(crate) fn tableau_du_shell(
    chemins: &[PathBuf],
    pour_quoi: &str,
) -> io::Result<IShellItemArray> {
    if chemins.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("aucun élément pour {pour_quoi}"),
        ));
    }
    let listes = chemins
        .iter()
        .map(|chemin| ListeIds::de(chemin))
        .collect::<io::Result<Vec<_>>>()?;
    let pointeurs: Vec<*const ITEMIDLIST> = listes.iter().map(ListeIds::pointeur).collect();
    // SAFETY: listes valides tant que `listes` vit, recopiées par le shell.
    unsafe { SHCreateShellItemArrayFromIDLists(&pointeurs) }.map_err(erreur_io)
}

/// La liste d'identifiants (PIDL) absolue d'un chemin, libérée à sa destruction.
pub(crate) struct ListeIds(*mut ITEMIDLIST);

impl ListeIds {
    /// La liste du chemin, analysé par le shell ; en erreur s'il en lirait un autre.
    pub(crate) fn de(chemin: &Path) -> io::Result<Self> {
        refuser_un_nom_change(chemin)?;
        let large = vers_wide(chemin.as_os_str());
        let mut liste = ptr::null_mut();
        // SAFETY: chaîne terminée par 0, vivante pendant l'appel ; la liste rendue est à nous.
        unsafe { SHParseDisplayName(PCWSTR(large.as_ptr()), None, &mut liste, 0, None) }
            .map_err(erreur_io)?;
        Ok(Self(liste))
    }

    /// La liste, valide tant que `self` vit.
    pub(crate) fn pointeur(&self) -> *const ITEMIDLIST {
        self.0.cast_const()
    }
}

impl Drop for ListeIds {
    fn drop(&mut self) {
        // SAFETY: liste rendue par le shell, libérée une seule fois.
        unsafe { ILFree(Some(self.0.cast_const())) };
    }
}

/// Les fichiers d'un objet de données venu d'ailleurs (presse-papiers, dépôt) : leurs chemins
/// (`CF_HDROP`, par `DragQueryFileW`, qui lit aussi les listes ANSI) et s'ils ont été coupés
/// (« Preferred DropEffect » : le déplacement sans la copie ; sans lui, une copie). `Ok(None)` sans
/// `CF_HDROP`. Une source fermée, ou un presse-papiers occupé, rend son erreur.
pub fn lire_fichiers(
    donnees: &IDataObject,
) -> std::result::Result<Option<Fichiers>, ErreurPressePapiers> {
    let format = format_hglobal(CF_HDROP.0);
    // SAFETY: objet valide, format vivant pendant l'appel.
    let annonce = unsafe { donnees.QueryGetData(&format) };
    if annonce != S_OK {
        // Pas de fichiers, sauf si c'est la source qui ne répond plus.
        return erreur_connue(annonce).map_or(Ok(None), Err);
    }
    let support = obtenir(donnees, &format).map_err(|e| erreur_du_presse_papiers(e.code()))?;
    let liste = support.bloc().ok_or_else(|| {
        ErreurPressePapiers::Autre("liste de fichiers hors de la mémoire globale".to_string())
    })?;
    let chemins = chemins_du_depot(HDROP(liste.0));
    let coupes = lire_effet(donnees, FormatEffet::Prefere).is_some_and(est_une_coupe);
    Ok(Some(Fichiers {
        chemins,
        coupes,
        d_ailleurs: !est_de_recif(donnees),
    }))
}

/// Les chemins d'une liste `CF_HDROP`, unité pour unité.
fn chemins_du_depot(liste: HDROP) -> Vec<PathBuf> {
    // SAFETY: `liste` est un bloc CF_HDROP valide pendant l'appel ; chaque nom est copié dans un
    // tampon de sa longueur plus le 0 final.
    unsafe {
        let nombre = DragQueryFileW(liste, u32::MAX, None);
        (0..nombre)
            .filter_map(|i| {
                let longueur = DragQueryFileW(liste, i, None) as usize;
                let mut tampon = vec![0u16; longueur + 1];
                let copies = DragQueryFileW(liste, i, Some(&mut tampon)) as usize;
                (copies > 0)
                    .then(|| PathBuf::from(OsString::from_wide(&tampon[..copies.min(longueur)])))
            })
            .collect()
    }
}

/// Pose l'effet `effet` dans `format` (`SetData`, bloc cédé à l'objet).
pub fn poser_effet(
    donnees: &IDataObject,
    format: FormatEffet,
    effet: EffetsDepot,
) -> io::Result<()> {
    poser_format(donnees, format.nom(), &effet.0.to_le_bytes())
}

/// L'effet porté par `format`, s'il y est.
pub fn lire_effet(donnees: &IDataObject, format: FormatEffet) -> Option<EffetsDepot> {
    let octets = lire_format(donnees, format.nom())?;
    Some(EffetsDepot(u32::from_le_bytes(*octets.first_chunk()?)))
}

/// Pose `octets` dans le format nommé `nom` (`SetData` en mémoire globale, bloc cédé à l'objet).
pub(crate) fn poser_format(donnees: &IDataObject, nom: PCWSTR, octets: &[u8]) -> io::Result<()> {
    let numero = inscrire(nom).ok_or_else(io::Error::last_os_error)?;
    poser_numero(donnees, numero, octets)
}

fn poser_numero(donnees: &IDataObject, numero: u16, octets: &[u8]) -> io::Result<()> {
    let bloc = Bloc::de_octets(octets).map_err(erreur_io)?;
    let support = support_hglobal(bloc.0);
    // SAFETY: objet valide, format et support vivants pendant l'appel. Le bloc n'est cédé
    // qu'après réussite ; sinon il reste à nous, et se libère ici.
    unsafe { donnees.SetData(&format_hglobal(numero), &support, true) }.map_err(erreur_io)?;
    bloc.ceder();
    Ok(())
}

/// Les octets du format nommé `nom`, s'il est porté en mémoire globale.
pub(crate) fn lire_format(donnees: &IDataObject, nom: PCWSTR) -> Option<Vec<u8>> {
    obtenir(donnees, &format_hglobal(inscrire(nom)?))
        .ok()?
        .octets()
}

/// Vrai si l'objet annonce des fichiers (`QueryGetData` de `CF_HDROP`), sans les lire.
pub fn porte_des_fichiers(donnees: &IDataObject) -> bool {
    // SAFETY: objet valide, format vivant pendant l'appel.
    unsafe { donnees.QueryGetData(&format_hglobal(CF_HDROP.0)) == S_OK }
}

/// Après le collage des fichiers de `donnees` (l'objet du presse-papiers), le dit à leur source
/// comme l'explorateur, et rend vrai si le presse-papiers est à vider :
/// - copier-coller : « Performed DropEffect », « Logical Performed DropEffect » et « Paste
///   Succeeded » valent COPIE ;
/// - couper-coller : Récif a déplacé les fichiers lui-même (déplacement optimisé) : « Performed
///   DropEffect » vaut AUCUN, pour que la source n'efface rien (R76, R106), les deux autres
///   DEPLACEMENT ; et leurs anciens chemins n'existent plus : le presse-papiers est à vider (R51).
///
/// `chemins` sont les fichiers collés, tels que l'objet les portait au collage. Si l'objet ne les
/// porte plus, de la même sorte (le presse-papiers a changé depuis : un autre ensemble coupé
/// pendant un long collage, une copie, du texte ; ou sa source ne répond plus), rien n'est posé ni
/// à vider (R107). La comparaison se fait en ensemble et sans casse ([`memes_chemins`]).
pub(crate) fn marquer_le_collage(
    donnees: &IDataObject,
    chemins: &[PathBuf],
    coupes: bool,
) -> io::Result<bool> {
    match lire_fichiers(donnees) {
        Ok(Some(fichiers))
            if fichiers.coupes == coupes && memes_chemins(&fichiers.chemins, chemins) => {}
        Ok(_) => return Ok(false),
        Err(erreur) => {
            signaler(format_args!(
                "Collage fait, mais sa source n'a pas pu en être avertie : {erreur}"
            ));
            return Ok(false);
        }
    }
    let (accompli, vu) = if coupes {
        (EffetsDepot::AUCUN, EffetsDepot::DEPLACEMENT)
    } else {
        (EffetsDepot::COPIE, EffetsDepot::COPIE)
    };
    poser_effet(donnees, FormatEffet::Accompli, accompli)?;
    poser_effet(donnees, FormatEffet::Logique, vu)?;
    // En dernier : la source réagit à « Paste Succeeded » en lisant les deux autres.
    poser_effet(donnees, FormatEffet::CollageReussi, vu)?;
    Ok(coupes)
}

#[cfg(test)]
mod tests;
