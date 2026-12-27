//! Un seul à la fois touche à une installation : le veilleur, tant qu'il vit, ou un Récif qui répare ce qu'une coupure a
//! laissé. Windows le rend quand le processus meurt, de n'importe quelle façon.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

use sha2::{Digest, Sha256};

use crate::lieux::Lieux;

pub struct Verrou(HANDLE);

impl Verrou {
    /// `None` : un autre le tient.
    pub fn prendre(lieux: &Lieux) -> Option<Self> {
        let lieu = lieux.programme.to_string_lossy().to_lowercase();
        let empreinte: String = Sha256::digest(lieu.as_bytes())[..8]
            .iter()
            .map(|octet| format!("{octet:02x}"))
            .collect();
        let nom = HSTRING::from(format!(r"Local\Recif-pose-{empreinte}"));
        // SAFETY: nom vivant pendant l'appel ; l'erreur se lit juste après, avant tout autre appel.
        let (mutex, erreur) = unsafe { (CreateMutexW(None, false, &nom), GetLastError()) };
        let verrou = Self(mutex.ok()?);
        (erreur != ERROR_ALREADY_EXISTS).then_some(verrou)
    }

    pub fn est_tenu(lieux: &Lieux) -> bool {
        Self::prendre(lieux).is_none()
    }
}

impl Drop for Verrou {
    fn drop(&mut self) {
        // SAFETY: ouvert par `prendre`, fermé une fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
