//! La touche du clavier derrière un signe, dans la disposition en cours (AZERTY, QWERTY…), et Alt tenue.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyW, VK_MENU, VK_MULTIPLY,
    VK_SUBTRACT, VkKeyScanW,
};

/// Maj, puis Ctrl et Alt, dans l'octet haut de `VkKeyScanW` ; avec ces deux-ci, le signe demande AltGr.
const AVEC_MAJ: u16 = 0x0100;
const AVEC_ALTGR: u16 = 0x0600;
/// Ce que `MapVirtualKeyW` ajoute à une touche morte.
const MORTE: u32 = 0x8000_0000;

/// Le code virtuel de la touche qui écrit `signe`, seule ou avec Maj : 0x35 pour la touche du 5, dont
/// « 5 » et « ( » en AZERTY, « 5 » et « % » en QWERTY. `None` si aucune ne l'écrit ainsi.
///
/// Pendant le message d'une touche, le « - » et le « * » du pavé numérique se distinguent de ceux du clavier.
pub fn touche_du_signe(signe: char) -> Option<u8> {
    let du_pave = match signe {
        '-' => Some(VK_SUBTRACT),
        '*' => Some(VK_MULTIPLY),
        _ => None,
    };
    // SAFETY: lit l'état d'une touche dans la file du fil, sans pointeur.
    if let Some(touche) = du_pave.filter(|t| unsafe { GetKeyState(t.0.into()) } < 0) {
        return u8::try_from(touche.0).ok();
    }
    chercher(signe).map(|(touche, _)| touche)
}

/// Où s'écrit `signe` : le code virtuel de sa touche, et s'il y faut Maj. `None` si aucune ne l'écrit, ou seulement avec
/// AltGr, ou si elle attend une lettre pour l'écrire (une touche morte).
pub fn place_du_signe(signe: char) -> Option<(u8, bool)> {
    chercher(signe).filter(|(touche, _)| {
        // SAFETY: lit la disposition du fil, sans pointeur.
        unsafe { MapVirtualKeyW(u32::from(*touche), MAPVK_VK_TO_CHAR) & MORTE == 0 }
    })
}

/// La disposition du clavier en cours : une autre valeur, un autre clavier.
pub fn disposition() -> usize {
    // SAFETY: lit la disposition du fil, sans pointeur.
    unsafe { GetKeyboardLayout(0) }.0.addr()
}

fn chercher(signe: char) -> Option<(u8, bool)> {
    let unite = u16::try_from(u32::from(signe)).ok()?;
    // SAFETY: lit la disposition du fil, sans pointeur.
    let trouvee = unsafe { VkKeyScanW(unite) }.cast_unsigned();
    let [touche, _] = trouvee.to_le_bytes();
    (trouvee != u16::MAX && trouvee & AVEC_ALTGR == 0).then_some((touche, trouvee & AVEC_MAJ != 0))
}

/// Vrai si Alt ou AltGr est tenue, pendant le message d'une touche. Windows dit AltGr « Ctrl et Alt » ;
/// Slint, rien.
pub fn alt_tenu() -> bool {
    // SAFETY: lit l'état d'une touche dans la file du fil, sans pointeur.
    unsafe { GetKeyState(VK_MENU.0.into()) < 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_chiffre_est_sur_sa_touche() {
        // Vrai en AZERTY comme en QWERTY.
        for chiffre in '0'..='9' {
            assert_eq!(touche_du_signe(chiffre), Some(chiffre as u8), "{chiffre}");
        }
    }

    #[test]
    fn une_capitale_demande_maj() {
        let (touche, maj) = place_du_signe('t').unwrap();
        assert!(!maj);
        assert_eq!(place_du_signe('T'), Some((touche, true)));
    }

    #[test]
    fn un_signe_qu_aucune_touche_n_ecrit() {
        for signe in ['漢', '🐟'] {
            assert_eq!(touche_du_signe(signe), None, "{signe}");
            assert_eq!(place_du_signe(signe), None, "{signe}");
        }
    }
}
