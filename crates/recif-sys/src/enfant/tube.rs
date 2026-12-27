//! Les tubes d'un enfant.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::core::{BOOL, PCWSTR};

use crate::erreurs::erreur_io;
use crate::liste::vers_wide;

/// La place de chaque tube : une page de PDF y passe en quelques morceaux.
pub const TUBE: u32 = 1 << 20;

/// Le bout qui se lit, et celui qui s'écrit ; aucun ne s'hérite.
pub type Tube = (OwnedHandle, OwnedHandle);

pub fn tube() -> io::Result<Tube> {
    // Sa fonction de `windows` (`Win32_System_Pipes`) recompilerait Slint : la voici.
    windows::core::link!("kernel32.dll" "system" fn CreatePipe(lire: *mut *mut c_void, ecrire: *mut *mut c_void, securite: *const c_void, taille: u32) -> BOOL);
    let (mut lire, mut ecrire) = (ptr::null_mut(), ptr::null_mut());
    // SAFETY: deux places locales, qui reçoivent deux poignées à nous.
    unsafe {
        CreatePipe(&mut lire, &mut ecrire, ptr::null(), TUBE)
            .ok()
            .map_err(erreur_io)?;
        Ok((
            OwnedHandle::from_raw_handle(lire),
            OwnedHandle::from_raw_handle(ecrire),
        ))
    }
}

/// Un [`tube`] dont le bout qui se lit permet aussi de lire sans attendre : il faut pour cela qu'il porte un nom.
///
/// Nul autre n'en lit rien : le nom doit être neuf, une seule place s'y prend, et c'est nous qui la prenons, ou rien ne se lance.
pub fn sans_attente() -> io::Result<Tube> {
    // Comme pour [`tube`].
    windows::core::link!("kernel32.dll" "system" fn CreateNamedPipeW(nom: *const u16, ouverture: u32, mode: u32, places: u32, sortie: u32, entree: u32, delai: u32, securite: *const c_void) -> *mut c_void);
    const NOTRE_BOUT_ECRIT: u32 = 2;
    const NOM_NEUF: u32 = 0x8_0000;
    const PERSONNE_D_AILLEURS: u32 = 8;
    static RANG: AtomicU32 = AtomicU32::new(0);

    let (nous, rang) = (std::process::id(), RANG.fetch_add(1, Ordering::Relaxed));
    let nom = vers_wide(format!(r"\\.\pipe\recif-{nous}-{rang}").as_ref());
    // SAFETY: `nom` finit par un zéro et vit pendant les deux appels ; chaque poignée rendue, vérifiée, est à nous.
    unsafe {
        let ouverture = NOTRE_BOUT_ECRIT | NOM_NEUF;
        let ecrire = CreateNamedPipeW(
            nom.as_ptr(),
            ouverture,
            PERSONNE_D_AILLEURS,
            1,
            TUBE,
            0,
            0,
            ptr::null(),
        );
        if ecrire == INVALID_HANDLE_VALUE.0 {
            return Err(io::Error::last_os_error());
        }
        let ecrire = OwnedHandle::from_raw_handle(ecrire);
        let lire = CreateFileW(
            PCWSTR(nom.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        .map_err(erreur_io)?;
        Ok((OwnedHandle::from_raw_handle(lire.0), ecrire))
    }
}
