//! Le jeton du processus : au nom de quel utilisateur Récif tourne.

use std::sync::OnceLock;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    GetSidIdentifierAuthority, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    PSID, TOKEN_ACCESS_MASK, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::incidents::signaler;

/// Le jeton du processus, fermé à sa destruction.
pub(crate) struct Jeton(pub(crate) HANDLE);

impl Jeton {
    pub(crate) fn du_processus(acces: TOKEN_ACCESS_MASK) -> windows::core::Result<Self> {
        let mut jeton = HANDLE::default();
        // SAFETY: pseudo-poignée du processus courant ; `jeton` reçoit une poignée à nous.
        unsafe { OpenProcessToken(GetCurrentProcess(), acces, &mut jeton) }?;
        Ok(Self(jeton))
    }
}

impl Drop for Jeton {
    fn drop(&mut self) {
        // SAFETY: poignée ouverte par `OpenProcessToken`, fermée une seule fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Le SID de l'utilisateur (`S-1-5-21-…`), relevé une fois : il ne change pas tant que Récif tourne.
pub(crate) fn sid_de_l_utilisateur() -> Option<&'static str> {
    static SID: OnceLock<String> = OnceLock::new();
    retenir(&SID, lire_le_sid)
}

/// Le SID de `retenu`, sinon celui que rend `lire`. Un échec se signale et ne se retient pas.
fn retenir(
    retenu: &OnceLock<String>,
    lire: impl FnOnce() -> windows::core::Result<String>,
) -> Option<&str> {
    if retenu.get().is_none() {
        match lire() {
            Ok(sid) => drop(retenu.set(sid)),
            Err(e) => signaler(format_args!(
                "Le SID de l'utilisateur ne se lit pas : erreur 0x{:08X}",
                e.code().0 as u32
            )),
        }
    }
    retenu.get().map(String::as_str)
}

fn lire_le_sid() -> windows::core::Result<String> {
    let jeton = Jeton::du_processus(TOKEN_QUERY)?;
    // Le plus long SID (68 octets) suit la structure dans le tampon, aligné comme elle.
    let mut tampon = [0u64; 16];
    let mut longueur = 0;
    // SAFETY: le tampon est passé avec sa taille ; rempli, il commence par un `TOKEN_USER` dont le SID,
    // valide, pointe dans le tampon.
    unsafe {
        GetTokenInformation(
            jeton.0,
            TokenUser,
            Some(tampon.as_mut_ptr().cast()),
            size_of_val(&tampon) as u32,
            &mut longueur,
        )?;
        Ok(ecrire_le_sid(
            (*tampon.as_ptr().cast::<TOKEN_USER>()).User.Sid,
        ))
    }
}

/// # Safety
/// `sid` est valide, et le reste pendant l'appel.
pub(crate) unsafe fn ecrire_le_sid(sid: PSID) -> String {
    // SAFETY: promis par l'appelant ; `i` ne dépasse pas le nombre que le SID annonce.
    unsafe {
        let autorite = (*GetSidIdentifierAuthority(sid)).Value;
        let nombre = u32::from(*GetSidSubAuthorityCount(sid));
        let suite: Vec<u32> = (0..nombre).map(|i| *GetSidSubAuthority(sid, i)).collect();
        texte_du_sid(autorite, &suite)
    }
}

/// Un SID tel que Windows l'écrit (`ConvertSidToStringSidW`, dont le module n'est pas compilé ici) :
/// l'autorité sur six octets, le plus fort d'abord, en hexadécimal au-delà de 32 bits.
fn texte_du_sid(autorite: [u8; 6], suite: &[u32]) -> String {
    let autorite = autorite.iter().fold(0, |n, &o| n << 8 | u64::from(o));
    let mut texte = match u32::try_from(autorite) {
        Ok(autorite) => format!("S-1-{autorite}"),
        Err(_) => format!("S-1-0x{autorite:012X}"),
    };
    for nombre in suite {
        texte.push_str(&format!("-{nombre}"));
    }
    texte
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_sid_s_ecrit_comme_windows() {
        let suite = [21, 1_111_111_111, 2_222_222_222, 3_333_333_333, 1001];
        assert_eq!(
            texte_du_sid([0, 0, 0, 0, 0, 5], &suite),
            "S-1-5-21-1111111111-2222222222-3333333333-1001"
        );
        assert_eq!(texte_du_sid([0, 0, 0, 0, 0, 1], &[0]), "S-1-1-0");
        assert_eq!(texte_du_sid([1, 0, 0, 0, 0, 5], &[]), "S-1-0x010000000005");
    }

    #[test]
    fn un_echec_se_signale_et_ne_se_retient_pas() {
        use windows::Win32::Foundation::ERROR_NO_SYSTEM_RESOURCES;

        let signales = || {
            let tous = crate::incidents::signales();
            let est_le_mien = |texte: &&String| texte.contains("0x800705AA");
            tous.iter().filter(est_le_mien).count()
        };
        assert_eq!(signales(), 0);
        let retenu = OnceLock::new();
        let rate = || Err(ERROR_NO_SYSTEM_RESOURCES.to_hresult().into());
        assert_eq!(retenir(&retenu, rate), None);
        assert_eq!(signales(), 1);
        assert_eq!(retenir(&retenu, || Ok("S-1".to_owned())), Some("S-1"));
        // La réussite, elle, se garde.
        assert_eq!(retenir(&retenu, rate), Some("S-1"));
        assert_eq!(signales(), 1);
    }

    #[test]
    fn le_sid_de_l_utilisateur_est_celui_que_windows_connait() {
        use windows::Win32::System::Registry::{
            HKEY, HKEY_USERS, KEY_READ, RegCloseKey, RegOpenKeyExW,
        };
        use windows::core::HSTRING;

        let sid = sid_de_l_utilisateur().expect("le SID");
        // Windows ouvre à la session une ruche du registre à son nom.
        let mut cle = HKEY::default();
        // SAFETY: lecture seule ; la clé ouverte est fermée aussitôt.
        unsafe {
            RegOpenKeyExW(HKEY_USERS, &HSTRING::from(sid), None, KEY_READ, &mut cle)
                .ok()
                .expect("la ruche de l'utilisateur");
            let _ = RegCloseKey(cle);
        }
    }
}
